fn store_source_cases(e: &mut crate::Emu) {
    use crate::{cpu::BlockCache, hle::heap::Heap, mem::{HEAP_END, STACK_BASE}};
    use std::mem::replace;

    assert!(!e.mem.watching());
    let (cpu, count, origin) = (e.cpu.clone(), e.icount, e.mem.store_origin);
    let site = STACK_BASE + 8192;
    let start = HEAP_END - 256;
    let cache = replace(&mut e.cache, BlockCache::new(site, site + 80));
    let heap = replace(&mut e.hle.heap, Heap::new(start, HEAP_END));
    let slot = site + 128;
    let saved = [(0, 8), (start, 256), (site, 80), (slot, 12)]
        .map(|(addr, len)| (addr, e.mem.slice(addr, len).to_vec()));
    e.mem.fill(0, 0, 8);
    e.mem.watch_frame(28);
    e.hle.heap.mark_epoch(2, 28);
    let field = e.hle.heap.malloc(&mut e.mem, 8);
    assert_ne!(field, 0);

    // Each prefix ends with STR r1,[r0,#4], optionally followed by a
    // distinct STR r2,[r0]. MOVNE executes with the initial Z flag clear.
    const STR: u32 = 0xe5801004;
    let cases: &[(&[u32], u32, &str)] = &[
        (&[0xe3a01000, STR], 1, "immediate-zero"), // MOV r1,#0
        (&[0xe5901000, STR], 1, "load"),           // LDR r1,[r0]
        (&[STR], 0, "block-entry"),
        (&[0xe1a01003, STR], 1, "block-entry"),    // MOV r1,r3
        (&[0x13a01000, STR], 1, "immediate-zero"), // MOVNE r1,#0
        (&[0xe3a01000, STR, 0xe5802000], 1, "immediate-zero"),
        (&[0xe8900006, STR], 1, "multiple-load"), // LDM r0,{r1,r2}
        (&[0xe3a01000, 0xe8800004, STR], 1, "immediate-zero"), // STM r0,{r2}
        (&[0xe3a01000, 0xe890000c, STR], 1, "immediate-zero"), // LDM r0,{r2,r3}
    ];
    for &(prefix, r1, source) in cases {
        e.cache.invalidate();
        e.mem.write_epoch(28);
        e.mem.fill(field, 0, 8);
        let loads = [0xe5900004, 0xe5900000, 0xe590f004];
        for (i, &op) in prefix.iter().chain(&loads).enumerate() {
            e.mem.w32(site + 4 * i as u32, op);
        }
        e.mem.write_epoch(120);
        e.cpu = cpu.clone();
        e.cpu.pc = site;
        e.cpu.thumb = false;
        e.cpu.z = false;
        e.cpu.r[0] = field;
        e.cpu.r[1] = r1;
        e.cpu.r[2] = 1;
        e.cpu.r[3] = 0;
        let expected = format!("store_match=exact store_source={source} store_block=current");
        assert!(matches!(e.run_slice((prefix.len() + loads.len()) as u64),
            crate::Stop::Fault(s) if s.contains("parent_field=live")
                && s.contains("last_write=arm-store last_frame=120")
                && s.contains(&expected)), "{expected} prefix={prefix:x?}");
        assert_eq!(e.mem.r32(field + 4), 0);
        assert_eq!(e.mem.r32(field),u32::from(prefix.contains(&0xe5802000)||prefix.contains(&0xe8800004)));
        assert_eq!(e.mem.store_origin, 0);
    }

    // Count only earlier reads of the exact field, excluding the final
    // LDR r0,[r0,#4] and any reads of its neighbor.
    const READ: u32 = 0xe5902004; // LDR r2,[r0,#4]
    const USE: [u32;3] = [0xe5900004,0xe5900000,0xe590f004];
    let timing:&[(&[u32],bool,u32,u32,u32)]=&[
        (&[STR],false,0,0,0),
        (&[STR,READ,0xe5902000,READ],false,0,0,2),
        (&[STR,B],true,1,0,0),
        (&[STR,0xeb000002],false,2,1,0), // BL past USE to BX lr
        (&[STR,READ,0xe3520000,0x1a000002],false,1,0,1), // BNE falls through
        (&[STR,READ,0xe3520000,0x0a000002],false,1,0,1), // BEQ skips USE
    ];
    for &(prefix,split,blocks,calls,loads) in timing {
        e.cache.invalidate();
        for (i,&op) in prefix.iter().chain(&USE).enumerate() {
            e.mem.w32(site+4*i as u32,op);
        }
        e.mem.w32(site+4*(prefix.len()+USE.len()) as u32,0xe12fff1e); // BX lr
        e.mem.w32(field+4,1);
        e.cpu=cpu.clone();
        e.cpu.pc=site;
        e.cpu.thumb=false;
        e.cpu.r[0]=field;
        e.cpu.r[1]=0;
        e.cpu.r[2]=1;
        if split {
            assert!(matches!(e.run_slice(2),crate::Stop::Budget));
            assert_eq!(e.cpu.pc,site+8);
        }
        if prefix.last()==Some(&0x0a000002) {
            assert!(matches!(e.run_slice(4),crate::Stop::Budget));
            assert_eq!((e.cpu.pc,e.cpu.r[2],e.mem.r32(field+4)),(site+28,0,0));
            continue;
        }
        let slices=u32::from(split);
        let expected=format!("use_blocks={blocks} use_slices={slices} use_hle=0 use_calls={calls} use_returns={calls} previous_loads={loads}");
        assert!(matches!(e.run_slice(10),crate::Stop::Fault(s)
            if s.contains("store_match=exact") && s.contains(&expected)),"{expected} prefix={prefix:x?}");
        assert_eq!(e.mem.r32(field+4),0);
    }

    // LDR r1,[r0]; MOVNE r1,#0; CMP r2,#1; STR. The CMP flips Z after
    // MOVNE, so rechecking flags at the store would reverse the decision.
    // Reuse the decoded block to catch stale execution masks in both directions.
    e.cache.invalidate();
    for (i,op) in [0xe5901000,0x13a01000,0xe3520001,STR,0xe5900004,0xe5900000,0xe590f004]
        .into_iter().enumerate() {
        e.mem.w32(site+4*i as u32,op);
    }
    for z in [false,true,false] {
        e.mem.fill(field,0,8);
        e.cpu=cpu.clone();
        e.cpu.pc=site;
        e.cpu.thumb=false;
        e.cpu.z=z;
        e.cpu.r[0]=field;
        e.cpu.r[1]=1;
        e.cpu.r[2]=u32::from(!z);
        let source=if z {"load"}else{"immediate-zero"};
        let expected=format!("store_match=exact store_source={source} store_block=current");
        assert!(matches!(e.run_slice(7),crate::Stop::Fault(s) if s.contains(&expected)),"{expected}");
        assert_eq!(e.cpu.z,!z);
        assert_eq!(e.mem.r32(field+4),0);
    }

    // MOV r0,#0 then BX lr; the next block stores the incoming r0.
    // A scheduler boundary must discard the earlier transfer attribution.
    e.cache.invalidate();
    for (i,op) in [0xe3a00000,0xe12fff1e,0xe5830004,0xe5930004,0xe5900000,0xe590f004]
        .into_iter().enumerate() {
        e.mem.w32(site+4*i as u32,op);
    }
    for split in [false,true] {
        e.mem.fill(field,0,8);
        e.cpu=cpu.clone();
        e.cpu.pc=site;
        e.cpu.thumb=false;
        e.cpu.r[0]=1;
        e.cpu.r[3]=field;
        e.cpu.r[14]=site+8;
        let expected=if split {
            assert!(matches!(e.run_slice(2),crate::Stop::Budget));
            "via=result-slot incoming=slice-entry prior_source=unknown"
        }else{"via=result-slot incoming=bx-lr prior_source=immediate-zero"};
        assert!(matches!(e.run_slice(6),crate::Stop::Fault(s)
            if s.contains("store_match=exact store_source=block-entry store_block=current")
                && s.contains(expected)),"{expected}");
    }
    // A taken B into the store carries r1 rather than the ABI result slot.
    // A skipped MOVNE leaves the predecessor's incoming value untouched.
    for (producer,z,origin) in [
        (0xe3a01000,false,"immediate-zero"),
        (0x13a01000,false,"immediate-zero"),
        (0x13a01000,true,"block-entry"),
    ] {
        e.cache.invalidate();
        for (i,op) in [producer,0xeaffffff,STR,0xe5900004,0xe5900000,0xe590f004]
            .into_iter().enumerate(){
            e.mem.w32(site+4*i as u32,op);
        }
        e.mem.fill(field,0,8);
        e.cpu=cpu.clone();
        e.cpu.pc=site;
        e.cpu.thumb=false;
        e.cpu.z=z;
        e.cpu.r[0]=field;
        e.cpu.r[1]=u32::from(!z);
        let expected=format!("via=other-slot incoming=branch prior_source={origin}");
        assert!(matches!(e.run_slice(6),crate::Stop::Fault(s) if s.contains(&expected)),"{expected}");
    }
    // Branches consume the predicate outcome of that block execution.
    for (op,branch,z,chain) in [
        (0x13a01000,0xeaffffff,false,"immediate-zero"),
        (0x13a01000,0xeaffffff,true,"boundary"),
        (0xe3a01000,0x1affffff,true,"immediate-zero"),
    ] {
        e.cache.invalidate();
        for (i,word) in [op,branch,0xeaffffff,STR,0xe5900004,0xe5900000,0xe590f004]
            .into_iter().enumerate(){
            e.mem.w32(site+4*i as u32,word);
        }
        e.mem.fill(field,0,8);
        e.cpu=cpu.clone();
        e.cpu.pc=site;
        e.cpu.thumb=false;
        e.cpu.z=z;
        e.cpu.r[0]=field;
        e.cpu.r[1]=u32::from(!z);
        let expected=format!("prior_source=block-entry chain_source={chain}");
        assert!(matches!(e.run_slice(7),crate::Stop::Fault(s) if s.contains(&expected)),"{expected}");
    }
    // LDMIA sp!,{r1,pc} then a branch to the consuming block. Compare a
    // real stack slot with a guest heap slot temporarily addressed via SP.
    let other=e.hle.heap.malloc(&mut e.mem,8);
    assert_ne!(other,0);
    e.cache.invalidate();
    for (i,op) in [0xe8bd8002,0xeaffffff,STR,0xe5900004,0xe5900000,0xe590f004]
        .into_iter().enumerate(){
        e.mem.w32(site+4*i as u32,op);
    }
    for (sp,expected) in [(slot,"stack-pop-pc"),(other,"sp-outside-stack")] {
        e.mem.w32(sp,0);
        e.mem.w32(sp+4,site+4);
        e.mem.fill(field,0,8);
        e.cpu=cpu.clone();
        e.cpu.pc=site;
        e.cpu.thumb=false;
        e.cpu.r[0]=field;
        e.cpu.r[1]=1;
        e.cpu.r[13]=sp;
        assert!(matches!(e.run_slice(6),crate::Stop::Fault(s)
            if s.contains(&format!("prior_source=block-entry chain_source={expected}"))),"{expected}");
        assert_eq!(e.cpu.r[13],sp+8);
    }
    // PUSH {r1,lr}, clobber r1, branch, then POP {r1,pc}. A store of
    // the same zero to the saved slot breaks the pair despite equal data.
    for (middle,split,write) in [
        (0xe1a02002,false,"paired"),       // MOV r2,r2
        (0xe58d2000,false,"overwritten"),  // STR r2,[sp]
        (0xe5cd2001,false,"overwritten"),  // STRB r2,[sp,#1]
        (0xe58d2008,false,"paired"),       // STR r2,[sp,#8]
        (0xe1a02002,true,"unconfirmed"),
    ] {
        e.cache.invalidate();
        for (i,op) in [0xe92d4002,0xe3a01001,0xeaffffff,middle,0xe8bd8002,
                       0xeaffffff,STR,0xe5900004,0xe5900000,0xe590f004]
            .into_iter().enumerate(){
            e.mem.w32(site+4*i as u32,op);
        }
        e.mem.fill(slot,0xff,12);
        e.mem.fill(field,0,8);
        e.cpu=cpu.clone();
        e.cpu.pc=site;
        e.cpu.thumb=false;
        e.cpu.r[0]=field;
        e.cpu.r[1]=0;
        e.cpu.r[2]=0;
        e.cpu.r[13]=slot+8;
        e.cpu.r[14]=site+20;
        if split {
            assert!(matches!(e.run_slice(3),crate::Stop::Budget));
            assert_eq!((e.cpu.pc,e.cpu.r[13],e.cpu.r[1]),(site+12,slot,1));
        }
        let mut expected=format!("chain_source=stack-pop-pc stack_write={write}");
        if write=="paired" {expected.push_str(" saved_source=boundary");}
        assert!(matches!(e.run_slice(10),crate::Stop::Fault(s)
            if s.contains("incoming=branch prior_source=block-entry") && s.contains(&expected)),
            "{expected} middle={middle:x}");
        assert_eq!((e.cpu.r[13],e.cpu.r[1],e.mem.r32(field+4)),(slot+8,0,0));
        assert_eq!(e.mem.r32(slot+8),if middle==0xe58d2008 {0}else{u32::MAX});
    }
    // Copy r0 into r4, call a routine that saves and clobbers r4, then
    // consume the restored word. All controls still store the same zero.
    for (copy,redirect,nested,confirmed) in [
        (0xe1a04000,false,0,true),  // MOV r4,r0
        (0xe1a04002,false,0,false), // MOV r4,r2 (another zero)
        (0x11a04000,false,0,false), // MOVNE r4,r0 skipped with Z set
        (0xe1a04000,true,0,false),  // saved return PC does not match BL
        (0xe1a04000,false,1,true),  // nested BL returns to its continuation
        (0xe1a04000,false,2,false), // nested return skips one instruction
    ] {
        e.cache.invalidate();
        let ops=[
            copy,if redirect {0xeb000004}else{0xeb000005}, // BL to word 7 or 8
            0xe5854004,0xe5950004,0xe5900000,0xe590f004,  // STR r4,[r5,#4]; loads
            0xeafffffa,0xe1a0e003, // word 6: B to STR; word 7: MOV lr,r3
            0xe92d4010,0xe3a04001,0xe8bd8010, // PUSH {r4,lr}; MOV r4,#1; POP {r4,pc}
        ];
        for (i,op) in ops.into_iter().enumerate(){e.mem.w32(site+4*i as u32,op)}
        if nested!=0 {
            // BL to word 12, MOV r4,#1, POP {r4,pc}. The second
            // variant changes only the nested link by one word.
            for (i,op) in [0xeb000001,0xe3a04001,0xe8bd8010,
                if nested==1 {0xe1a0e00e}else{0xe28ee004},0xe12fff1e].into_iter().enumerate(){
                e.mem.w32(site+(9+i as u32)*4,op);
            }
        }
        e.mem.fill(slot,0xff,8);
        e.mem.w32(field+4,1);
        e.cpu=cpu.clone();
        e.cpu.pc=site;
        e.cpu.thumb=false;
        e.cpu.z=true;
        e.cpu.r[0]=0;
        e.cpu.r[2]=0;
        e.cpu.r[3]=site+24;
        e.cpu.r[4]=u32::from(copy!=0x11a04000);
        e.cpu.r[5]=field;
        e.cpu.r[13]=slot+8;
        let crate::Stop::Fault(s)=e.run_slice(12) else{panic!("missing restored-field fault")};
        assert!(s.contains("chain_source=stack-pop-pc stack_write=paired"),"{s}");
        assert_eq!(s.contains("copy_stack=confirmed"),confirmed,"copy={copy:x} redirect={redirect} {s}");
        if nested==1 {assert!(s.contains("nested_calls=1"),"{s}")}
        assert_eq!(e.mem.r32(slot+4),if redirect {site+24}else{site+8});
        assert_eq!((e.cpu.r[13],e.cpu.r[4],e.mem.r32(field+4)),(slot+8,0,0));
    }
    // The r0 copy precedes the saving call by a branch or a completed
    // BL/BX lr round trip. The old same-block check cannot establish it.
    for (copy,transfer,middle,confirmed) in [
        (0xe1a04000,B,         0xe1a02002,true),  // MOV r4,r0; B; MOV r2,r2
        (0xe1a04000,0xeb000009,0xe1a02002,true),  // BL to BX lr
        (0x11a04000,B,         0xe1a02002,false), // skipped MOVNE, r4 already zero
        (0xe1a04000,B,         0xe3a04000,false), // overwrite r4 before saving
        (0xe1a04000,0xeb000008,0xe1a02002,false), // earlier callee overwrites r4
    ] {
        e.cache.invalidate();
        let ops=[
            copy,transfer,middle,0xeb000003, // saving BL at word 3 targets word 8
            0xe5854004,0xe5950004,0xe5900000,0xe590f004,
            0xe92d4010,0xe3a04001,0xe8bd8010, // PUSH {r4,lr}; clobber; POP {r4,pc}
            0xe3a04000,0xe12fff1e, // optional earlier call enters at word 11 or 12
        ];
        for (i,op) in ops.into_iter().enumerate(){e.mem.w32(site+4*i as u32,op)}
        e.mem.fill(slot,0xff,8);
        e.mem.w32(field+4,1);
        e.cpu=cpu.clone();
        e.cpu.pc=site;
        e.cpu.thumb=false;
        e.cpu.z=true;
        e.cpu.r[0]=0;
        e.cpu.r[4]=u32::from(copy!=0x11a04000);
        e.cpu.r[5]=field;
        e.cpu.r[13]=slot+8;
        let crate::Stop::Fault(s)=e.run_slice(16) else{panic!("missing delayed-copy fault")};
        assert!(s.contains("chain_source=stack-pop-pc stack_write=paired"),"{s}");
        assert!(!s.contains("copy_stack=confirmed"),"{s}");
        assert_eq!(s.contains("copy_trace=confirmed"),confirmed,"ops={ops:x?} {s}");
        assert_eq!(e.mem.r32(slot+4),site+16);
        assert_eq!((e.cpu.r[13],e.cpu.r[4],e.mem.r32(field+4)),(slot+8,0,0));
    }
    // The store belongs to a still active callee. It may consume the
    // restored register, but its own continuation hasn't run yet.
    e.cache.invalidate();
    let active=[
        0xe1a04000,0xeb000005, // copy, BL to word 8
        0xeb000000,0xe12fff1e, // BL to word 4 (never returns)
        0xe5854004,0xe5950004,0xe5900000,0xe590f004,
        0xe92d4010,0xe3a04001,0xe8bd8010,
    ];
    for (i,op) in active.into_iter().enumerate(){e.mem.w32(site+4*i as u32,op)}
    e.mem.w32(field+4,1);
    e.cpu=cpu.clone();
    e.cpu.pc=site;
    e.cpu.thumb=false;
    e.cpu.r[0]=0;
    e.cpu.r[5]=field;
    e.cpu.r[13]=slot+8;
    let crate::Stop::Fault(s)=e.run_slice(16) else{panic!("missing active-copy fault")};
    assert!(s.contains("copy_trace=active-call") && s.contains("trace_calls=2 trace_returns=1"),"{s}");
    // Use the same register for an immediate before PUSH and a load after
    // PUSH. The read after the POP must resolve to the pre-save producer.
    for (push,expected) in [
        (0xe92d4002,"stack_write=paired saved_source=immediate-zero"),
        (0xe92d4004,"stack_write=unconfirmed"), // r2 instead of r1
    ] {
        e.cache.invalidate();
        for (i,op) in [0xe3a01000,push,0xe5901000,0xeaffffff,0xe8bd8002,
                       0xeaffffff,STR,0xe5900004,0xe5900000,0xe590f004].into_iter().enumerate(){
            e.mem.w32(site+4*i as u32,op);
        }
        e.mem.w32(field,1);
        e.mem.w32(field+4,0);
        e.cpu=cpu.clone();
        e.cpu.pc=site;
        e.cpu.thumb=false;
        e.cpu.r[0]=field;
        e.cpu.r[1]=1;
        e.cpu.r[2]=0;
        e.cpu.r[13]=slot+8;
        e.cpu.r[14]=site+20;
        assert!(matches!(e.run_slice(10),crate::Stop::Fault(s) if s.contains(expected)),"{expected}");
    }
    // The intervening loop reuses one block many times. A surviving stack
    // pair cannot justify attributing a save that has fallen out of history.
    e.cache.invalidate();
    for (i,op) in [0xe3a01000,0xe92d4002,0xe2522001,0x1afffffd,0xe8bd8002,
                   0xeaffffff,STR,0xe5900004,0xe5900000,0xe590f004].into_iter().enumerate(){
        e.mem.w32(site+4*i as u32,op);
    }
    for (count,source) in [(48,"immediate-zero"),(crate::mem::BLOCK_LIMIT as u32+4,"window-limit")] {
        e.mem.fill(field,0,8);
        e.cpu=cpu.clone();
        e.cpu.pc=site;
        e.cpu.thumb=false;
        e.cpu.r[0]=field;
        e.cpu.r[1]=1;
        e.cpu.r[2]=count;
        e.cpu.r[13]=slot+8;
        e.cpu.r[14]=site+20;
        let expected=format!("stack_write=paired saved_source={source}");
        assert!(matches!(e.run_slice(16+2*u64::from(count)),crate::Stop::Fault(s)
            if s.contains(&expected)),"{expected}");
    }
    // The zero producer has its own predicate and incoming edge. BNE to
    // the next instruction deliberately gives both outcomes the same PC.
    const ZERO: u32 = 0xe3a01000; // MOV r1,#0
    const B: u32 = 0xeaffffff;
    const BNE: u32 = 0x1affffff;
    let zeros: &[(&[u32],bool,&str,&str,&str)] = &[
        (&[0x13a01000],false,"conditional","none","boundary"),
        (&[ZERO,0x13a01001],true,"always","write","boundary"),
        (&[ZERO,0x13a02001],true,"always","none","boundary"),
        // MOV r2,#0; skipped MOVNE r2,#1; MOV r1,r2; B
        (&[0xe3a02000,0x13a02001,0xe1a01002,B],true,"always","write","boundary"),
        (&[B,ZERO],false,"always","none","branch"),
        (&[BNE,ZERO,B],false,"always","none","conditional-taken"),
        (&[BNE,ZERO,B],true,"always","none","conditional-fallthrough"),
        // A skipped write between PUSH and POP cannot affect the saved r1.
        (&[ZERO,0xe92d4002,0x13a01001,B,0xe8bd8002,B],true,"always","none","boundary"),
    ];
    for &(prefix,z,predicate,skipped,incoming) in zeros {
        e.cache.invalidate();
        let tail=[STR,0xe5900004,0xe5900000,0xe590f004];
        for (i,&op) in prefix.iter().chain(&tail).enumerate() {
            e.mem.w32(site+4*i as u32,op);
        }
        e.mem.fill(field,0,8);
        e.cpu=cpu.clone();
        e.cpu.pc=site;
        e.cpu.thumb=false;
        e.cpu.z=z;
        e.cpu.r[0]=field;
        e.cpu.r[1]=1;
        e.cpu.r[2]=1;
        e.cpu.r[13]=slot+8;
        e.cpu.r[14]=site+20;
        let expected=format!("zero_predicate={predicate} zero_skipped={skipped} zero_incoming={incoming}");
        assert!(matches!(e.run_slice(10),crate::Stop::Fault(s)
            if s.contains(&expected) && (!prefix.contains(&0xe92d4002)
                || s.contains("stack_write=paired saved_source=immediate-zero"))),
            "{expected} prefix={prefix:x?}");
        assert_eq!((e.mem.r32(field+4),e.cpu.r[13]),(0,slot+8));
    }
    // The alternative is not evaluated. A skipped CMP must not replace
    // the real flags source, and MOVS may replace the flags itself.
    let guards:&[(&[u32],&str)]=&[
        // Same signed predicate, different sources in the preceding block.
        (&[0xe3a02000,B,0xe3520000,0xd3a01000],
            "le zero_flags=cmp-zero zero_operand=other-slot zero_sibling=unconfirmed zero_operand_source=immediate-zero"),
        (&[0xe5902000,B,0xe3520000,0xd3a01000],
            "le zero_flags=cmp-zero zero_operand=other-slot zero_sibling=unconfirmed zero_operand_source=load"),
        (&[0xe3e02000,B,0xe3520000,0xb3a01000],
            "lt zero_flags=cmp-zero zero_operand=other-slot zero_sibling=unconfirmed zero_operand_source=alu operand_alu=not-immediate operand_predicate=always operand_incoming=boundary"),
        (&[B,0xe2422001,B,0xe3520000,0xb3a01000],
            "lt zero_flags=cmp-zero zero_operand=other-slot zero_sibling=unconfirmed zero_operand_source=alu operand_alu=subtract operand_predicate=always operand_incoming=branch"),
        (&[0xe3520000,0x03a01000,0x11a01003],"eq zero_flags=cmp-zero zero_operand=other-slot zero_sibling=register"),
        (&[0xe3520000,0x15901000,0x03a01000],"eq zero_flags=cmp-zero zero_operand=other-slot zero_sibling=load"),
        (&[0xe5902000,0xe3520001,0x03500000,0x13a01000,0x03a01001],
            "ne zero_flags=cmp-immediate zero_operand=load zero_sibling=immediate"),
        (&[0xe3520000,0x03b01000,0x13a01001],"eq zero_flags=cmp-zero zero_operand=other-slot zero_sibling=unconfirmed"),
    ];
    for &(prefix,expected) in guards {
        e.cache.invalidate();
        let tail=[STR,0xe5900004,0xe5900000,0xe590f004];
        for (i,&op) in prefix.iter().chain(&tail).enumerate() {
            e.mem.w32(site+4*i as u32,op);
        }
        e.mem.fill(field,0,8);
        e.cpu=cpu.clone();
        e.cpu.pc=site;
        e.cpu.thumb=false;
        e.cpu.r[0]=field;
        e.cpu.r[1]=1;
        e.cpu.r[2]=0;
        let expected=format!("zero_test={expected}");
        assert!(matches!(e.run_slice(10),crate::Stop::Fault(s) if s.contains(&expected)),
            "{expected} prefix={prefix:x?}");
        assert_eq!(e.mem.r32(field+4),0);
    }
    // MVN r2,#0; B; CMP r2,#0; MOVLT r1,#0. The value and signed
    // comparison are identical on every path into the MVN block.
    let countdown=[0xe2522001,0x1afffffd]; // SUBS r2,r2,#1; BNE back
    let paths:&[(&[u32],bool,u32,&str,&str,&str)]=&[
        (&[BNE],false,0,"conditional-taken","taken","unseen"),
        (&[BNE],true,0,"conditional-fallthrough","fallthrough","unseen"),
        (&[BNE,B],false,0,"branch","taken","unseen"),
        // Same opcode at two PCs must not count as a repeated branch.
        (&[BNE,BNE],false,0,"conditional-taken","taken","unseen"),
        (&countdown,false,1,"conditional-fallthrough","fallthrough","unseen"),
        (&countdown,false,4,"conditional-fallthrough","fallthrough","opposite"),
    ];
    for &(prefix,z,count,edge,branch,repeat) in paths {
        e.cache.invalidate();
        let tail=[0xe3e02000,B,0xe3520000,0xb3a01000,STR,0xe5900004,0xe5900000,0xe590f004];
        for (i,&op) in prefix.iter().chain(&tail).enumerate() {
            e.mem.w32(site+4*i as u32,op);
        }
        e.mem.fill(field,0,8);
        e.cpu=cpu.clone();
        e.cpu.pc=site;
        e.cpu.thumb=false;
        e.cpu.z=z;
        e.cpu.r[0]=field;
        e.cpu.r[1]=1;
        e.cpu.r[2]=count;
        let expected=format!("operand_incoming={edge} path_branch={branch} path_test=ne path_repeat={repeat}");
        assert!(matches!(e.run_slice(10+2*u64::from(count)),crate::Stop::Fault(s)
            if s.contains("zero_test=lt zero_flags=cmp-zero") && s.contains(&expected)),
            "{expected} prefix={prefix:x?} count={count}");
        assert_eq!((e.cpu.r[2],e.mem.r32(field+4)),(u32::MAX,0));
    }
    // A word comparison inside a bounded loop. A match branches to the
    // budget stop, while three misses reach the synthetic negative result.
    e.mem.watch_initialization();
    e.cache.invalidate();
    for (i,op) in [0xe7903005,0xe3530001,0x1a000000,0xeafffffe,
                    0xe2844001,0xe1540002,0x1afffff8,
                    0xe3e02000,B,0xe3520000,0xb3a01000,STR,0xe5900004,0xe5900000,0xe590f004]
                    .into_iter().enumerate() {
        e.mem.w32(site+4*i as u32,op);
    }
    for hit in [true,false,true] {
        e.mem.w32(field,u32::from(hit));
        e.mem.w32(field+4,1);
        e.cpu=cpu.clone();
        e.cpu.pc=site;
        e.cpu.thumb=false;
        e.cpu.r[0]=field;
        e.cpu.r[2]=3;
        e.cpu.r[4]=0;
        e.cpu.r[5]=0;
        if hit {
            assert!(matches!(e.run_slice(4),crate::Stop::Budget));
            assert_eq!((e.cpu.pc,e.cpu.r[4],e.mem.r32(field+4)),(site+12,0,1));
        } else {
            let crate::Stop::Fault(s)=e.run_slice(30) else{panic!("missing synthetic fault")};
            assert!(s.contains("path_branch=fallthrough path_test=ne path_repeat=opposite path_flags=cmp path_left=add-in-place"),"{s}");
            assert!(s.contains("path_incoming=conditional-taken inner_test=ne inner_flags=cmp inner_left=load-word inner_right=immediate"),"{s}");
            assert!(s.contains("inner_outcomes=same inner_area=heap inner_mode=indexed inner_field=live inner_activity=2 inner_frame=28"),"{s}");
            assert!(s.contains("inner_writes=nonzero inner_kind="),"{s}");
            assert!(s.contains("indexed_samples=3 zero_only=0 ever_nonzero=3 step=same coverage=starts-at-base"),"{s}");
            assert_eq!((e.cpu.r[4],e.mem.r32(field+4)),(3,0));
        }
    }
    // Use three different words, initialized before the selected frame.
    // The second pass clears one previously nonzero word before searching.
    e.hle.heap.mark_epoch(1,0);
    e.mem.write_epoch(0);
    let table=e.hle.heap.malloc(&mut e.mem,12);
    assert_ne!(table,0);
    e.mem.fill(table,0,12);
    e.mem.write_epoch(28);
    e.hle.heap.mark_epoch(2,28);
    e.cache.invalidate();
    e.mem.w32(site,0xe7963104); // LDR r3,[r6,r4,LSL #2]
    const NO_EXTRA_READS:&str="site_interleaved=0 site_until_store=0 site_after_store=0";
    for (previous,expected) in [(false,"zero_only=3 ever_nonzero=0"),(true,"zero_only=2 ever_nonzero=1")] {
        if previous {
            e.mem.w32(table+4,1);
            e.mem.w32(table+4,0);
        }
        e.cpu=cpu.clone();
        e.cpu.pc=site;
        e.cpu.thumb=false;
        e.cpu.r[0]=field;
        e.cpu.r[2]=3;
        e.cpu.r[4]=0;
        e.cpu.r[6]=table;
        let crate::Stop::Fault(s)=e.run_slice(30) else{panic!("missing synthetic fault")};
        assert!(s.contains("inner_activity=1 inner_frame=0 inner_writes=zero-only inner_kind=fill inner_last_write=fill inner_last_frame=0"),"{s}");
        assert!(s.contains(&format!("indexed_samples=3 {expected} step=next-word coverage=whole")),"{s}");
        let earlier=if previous {3}else{0};
        assert!(s.contains(&format!("prior_zero_stores={}",u8::from(previous))),"{s}");
        assert!(s.contains(&format!("site_before={earlier} site_first_frame=28 other_sites=0 site_peers=0")),"{s}");
        assert!(s.contains(NO_EXTRA_READS),"{s}");
    }
    // Examine the first word of each two-word record. Changes in gaps
    // must not be attributed to the word visited by the comparison.
    e.hle.heap.mark_epoch(1,0);
    let pairs=e.hle.heap.malloc(&mut e.mem,24);
    assert_ne!(pairs,0);
    e.mem.fill(pairs,0,24);
    e.cache.invalidate();
    e.mem.w32(site,0xe7963184); // LDR r3,[r6,r4,LSL #3]
    for expected in ["zero-only","nonzero"] {
        if expected=="nonzero" {e.mem.w32(pairs+12,1)}
        e.cpu=cpu.clone();
        e.cpu.pc=site;
        e.cpu.thumb=false;
        e.cpu.r[0]=field;
        e.cpu.r[2]=3;
        e.cpu.r[4]=0;
        e.cpu.r[6]=pairs;
        let crate::Stop::Fault(s)=e.run_slice(30) else{panic!("missing synthetic fault")};
        assert!(s.contains(&format!("indexed_samples=3 zero_only=3 ever_nonzero=0 step=fixed-gap coverage=full-stride gaps_at_fault={expected}")),"{s}");
        assert!(s.contains(NO_EXTRA_READS),"{s}");
    }
    // Three misses for r1=1 produce and store r1=0. Restart at index zero:
    // the same LDR now hits, branching to the fault loads without another STR.
    e.cache.invalidate();
    let twice=[
        0xe7963104,0xe1530001,0x1a000000,0xea000009, // CMP r3,r1; BNE miss; B fault
        0xe2844001,0xe1540002,0x1afffff8,            // miss: advance or finish
        0xe3e02000,B,0xe3520000,0xb3a01000,STR,
        0xe3a04000,0xeafffff1,                       // MOV r4,#0; B site
        0xe5900004,0xe5900000,0xe590f004,
    ];
    for (i,op) in twice.into_iter().enumerate(){e.mem.w32(site+4*i as u32,op)}
    e.mem.w32(field+4,1);
    e.cpu=cpu.clone();
    e.cpu.pc=site;
    e.cpu.thumb=false;
    e.cpu.r[0]=field;
    e.cpu.r[1]=1;
    e.cpu.r[2]=3;
    e.cpu.r[4]=0;
    e.cpu.r[6]=table;
    let crate::Stop::Fault(s)=e.run_slice(40) else{panic!("missing second lookup fault")};
    assert!(s.contains("indexed_samples=3 zero_only=2 ever_nonzero=1 step=next-word coverage=whole"),"{s}");
    assert!(s.contains("site_interleaved=0 site_until_store=0 site_after_store=1"),"{s}");
    assert_eq!((e.cpu.r[4],e.mem.r32(field+4)),(0,0));
    // Two identical scans return to two distinct callers. The second
    // runs before the STR, without changing the zero from the first.
    e.cache.invalidate();
    let calls=[
        0xeb000007,0xe3530000,0xb3a01000,0xeb000004,B,
        STR,0xe5900004,0xe5900000,0xe590f004,
        0xe3a04000,0xe7963104,0xe3530001,0x1a000000,0xe1a00000,
        0xe2844001,0xe1540002,0x1afffff8,0xe3e03000,0xe12fff1e,
    ];
    for (i,op) in calls.into_iter().enumerate(){e.mem.w32(site+4*i as u32,op)}
    e.cpu=cpu.clone();
    e.cpu.pc=site;
    e.cpu.thumb=false;
    e.cpu.r[0]=field;
    e.cpu.r[1]=1;
    e.cpu.r[2]=3;
    e.cpu.r[6]=table;
    let crate::Stop::Fault(s)=e.run_slice(60) else{panic!("missing nested scan fault")};
    assert!(s.contains("site_interleaved=0 site_until_store=3 site_after_store=0 after_shape=none next_scan=same-exit-other-target"),"{s}");
    assert!(s.contains("scan_exits=2 r0_zero=0 r0_minus_one=0 r0_other_negative=0 r0_positive=2 exit_targets=multiple"),"{s}");
    assert!(s.contains("caller_targets=2 caller_before=0 caller_after=0"),"{s}");
    assert_eq!(e.mem.r32(field+4),0);
    // Read r4=0 and r6=table together. The final STR clears the actual
    // reference slot after both scans, before the synthetic fault.
    e.cache.invalidate();
    e.mem.w32(site+36,0xe8970050); // LDMIA r7,{r4,r6}
    e.mem.w32(field,0);
    e.mem.w32(field+4,table);
    e.cpu=cpu.clone();
    e.cpu.pc=site;
    e.cpu.thumb=false;
    e.cpu.r[0]=field;
    e.cpu.r[1]=1;
    e.cpu.r[2]=3;
    e.cpu.r[7]=field;
    let crate::Stop::Fault(s)=e.run_slice(60) else{panic!("missing indirect scan fault")};
    assert!(s.contains("index_origin=base index_producer=multiple-load"),"{s}");
    assert!(s.contains("index_area=heap ref_matched=2 ref_total=2 ref_switches=0 ref_state=zero"),"{s}");
    assert!(s.contains("ref_touches=1 ref_prev_at_fault=zero ref_next_at_fault=not-loaded"),"{s}");
    // Reuse the table address with a new lifetime. A single STMIA is
    // three primitive writes, not three executions of the instruction.
    assert!(e.hle.heap.free(&mut e.mem,table));
    let table=e.hle.heap.malloc(&mut e.mem,12);
    assert_ne!(table,0);
    e.mem.fill(table,0,12);
    e.cache.invalidate();
    e.mem.w32(site,0xe8860380); // STMIA r6,{r7-r9}
    e.mem.w32(site+4,B);
    e.cpu=cpu.clone();
    e.cpu.pc=site;
    e.cpu.thumb=false;
    e.cpu.r[6]=table;
    e.cpu.r[7..10].fill(0);
    assert!(matches!(e.run_slice(1),crate::Stop::Budget));
    e.cache.invalidate();
    // CMP r7,#0 before BX lr controls only the harmless MOVNE r8,r8.
    // The following CMP r0,#0 and MOVLT still consume the same -1.
    let mut again=[0;20];
    again[..calls.len()].copy_from_slice(&calls);
    again[1..5].copy_from_slice(&[0x11a08008,0xe3500000,0xb3a01000,0xeb000003]);
    again[5]=0xe5851004; // STR r1,[r5,#4]
    again[6]=0xe5950004; // LDR r0,[r5,#4]
    again[17]=0xe3e00000; // MVN r0,#0
    again[18]=0xe3570000; // CMP r7,#0
    again[19]=0xe12fff1e; // BX lr
    for (i,op) in again.into_iter().enumerate(){e.mem.w32(site+4*i as u32,op)}
    e.cpu.pc=site;
    e.cpu.r[1]=1;
    e.cpu.r[2]=3;
    e.cpu.r[5]=field;
    let entry=e.cpu.clone();
    let crate::Stop::Fault(s)=e.run_slice(60) else{panic!("missing STM scan fault")};
    assert!(s.contains("payload_writes=4 before_index=4 after_index=0 nonzero_writes=0 fills=1 transfers=0 cpu_parts=3 cpu_ops=1 cpu_kind=stm cpu_sites=one cpu_sweep=requested"),"{s}");
    assert!(s.contains("scan_exits=2 r0_zero=0 r0_minus_one=2 r0_other_negative=0 r0_positive=0 exit_targets=multiple"),"{s}");
    assert!(s.contains("caller_targets=2 caller_before=0 caller_after=0"),"{s}");
    // Keep both code and allocation live. Only the third execution changes
    // the skip mask on the first return path, without changing either target.
    for (r7,before,same) in [(0,1,1),(1,2,0)] {
        e.cpu=entry.clone();
        e.cpu.r[7]=r7;
        let crate::Stop::Fault(s)=e.run_slice(60) else{panic!("missing repeat scan fault")};
        assert!(s.contains(&format!("caller_targets=2 caller_before={before} caller_after=0")),"{s}");
        assert!(s.contains(&format!("caller_same_path={same}")),"{s}");
    }
    // A signed comparison after POP {r4,pc}. Check the interpreter against
    // host signed ordering at both extremes, zero, and either side of zero.
    // Only the negative path continues to the synthetic low-address fault.
    for (op,value) in [(0xe3e00000,-1i32),(0xe3a00102,i32::MIN),(0xe3a00000,0),
                       (0xe3a00001,1),(0xe3e00102,i32::MAX)] {
        e.cache.invalidate();
        let ops=[B,op,0xe8bd8010,0xe3500000,0xb3a01000,0xa3a01001,0xe5831004,
                 if value<0 {0xe5930004}else{B},0xe5900000,0xe590f004];
        for (i,word) in ops.into_iter().enumerate() {e.mem.w32(site+4*i as u32,word)}
        e.mem.fill(field,0,8);
        e.mem.w32(slot,0);
        e.mem.w32(slot+4,site+12);
        e.cpu=cpu.clone();
        e.cpu.pc=site;
        e.cpu.thumb=false;
        e.cpu.r[1]=2;
        e.cpu.r[3]=field;
        e.cpu.r[13]=slot;
        let stop=e.run_slice(8);
        if value<0 {
            let expected=if value== -1 {"operand_alu=not-immediate operand_predicate=always operand_incoming=branch"}
                else {"zero_operand_source=immediate"};
            assert!(matches!(stop,crate::Stop::Fault(s) if s.contains(expected)
                && s.contains("zero_predicate=conditional zero_skipped=write zero_incoming=stack-pc")
                && s.contains("zero_test=lt zero_flags=cmp-zero zero_operand=result-slot zero_sibling=immediate")));
        }else{
            assert!(matches!(stop,crate::Stop::Budget));
            assert_eq!(e.cpu.r[0],value as u32);
        }
        assert_eq!(e.mem.r32(field+4),u32::from(value>=0));
        assert_eq!((e.cpu.n,e.cpu.z,e.cpu.v),(value<0,value==0,false));
    }
    e.mem.stop_watching();
    for (addr, bytes) in saved {
        e.mem.write_bytes(addr, &bytes);
    }
    e.mem.store_origin = origin;
    e.hle.heap = heap;
    e.cache = cache;
    e.cpu = cpu;
    e.icount = count;
}
