use crate::{direct::{Direct,Roots,check_segment},mem::{Memory,LIB_BASE,STATIC_BASE},platform::{Platform,JValue},hle};
use std::{cell::Cell, rc::Rc};
include!("storage_cases.rs");
include!("activity_cases.rs");
include!("heap_cases.rs");
include!("heap_write_cases.rs");
include!("guest_buffers.rs");
#[path="field_window.rs"] mod field_window;
include!("store_source_cases.rs");
include!("sort_cases.rs");
include!("jump_cases.rs");

// Link a reviewed file as bytes only. No Emu, CPU, host platform, or guest calls.
fn link_report() -> Result<(),String> {
    let mut args=std::env::args_os().skip(1);
    let path=args.next().ok_or("missing library")?;
    if path=="--amz" {
        let file=args.next().ok_or("missing archive")?;
        let keys:Vec<_>=args.collect();
        if keys.is_empty(){return Err("expected member names".into())}
        return amz_probe(file.as_ref(),keys).map_err(|e|e.to_string());
    }
    if path=="--mount" {
        let index=args.next().ok_or("missing resource index")?;
        let payload=args.next().ok_or("missing payload")?;
        if args.next().is_some(){return Err("expected index and payload".into());}
        let mut pack=crate::storage::Pack::open(index.as_ref(),payload.as_ref())?;
        let (files,bytes,probes)=pack.probe().map_err(|e|e.to_string())?;
        println!("PASS read-only mount files={files} bytes={bytes} boundaryReads={probes} executed=0");
        return Ok(());
    }
    if path=="--group" {
        let files:Vec<_>=args.collect();
        if files.is_empty() || files.len()>32 {return Err("expected 1..32 libraries".into());}
        let bytes = files.iter().map(|p|std::fs::read(p).map_err(|e|e.to_string()))
            .collect::<Result<Vec<_>,_>>()?;
        let parts:Vec<_>=bytes.iter().map(|b|b.as_slice()).collect();
        let linked=crate::bundle::Linked::link(&parts)?;
        for row in linked.report(){println!("{row}");}
        println!("PASS group-link libraries={} executed=0",parts.len());
        return Ok(());
    }
    if args.next().is_some() {return Err("use --group for multiple libraries".into());}
    let bytes=std::fs::read(path).map_err(|err|err.to_string())?;
    crate::direct::check_elf(&bytes)?;
    let mut mem=Memory::new();
    let mut state=hle::State::new(&mut mem);
    let mut imports=std::collections::BTreeSet::new();
    let lib=crate::loader::load_elf(&mut mem,&bytes,LIB_BASE,&mut |name,func|{
        imports.insert(name.to_owned());
        state.resolve_import(name,func)
    })?;
    if !state.missing.is_empty() {
        return Err(format!("unregistered imports: {}",state.missing.join(", ")));
    }
    for pc in &lib.init_array {
        if !(lib.base..lib.base+lib.size).contains(&(pc & !1)) {
            return Err("constructor outside library".into());
        }
    }
    let jni=lib.exports.keys().filter(|n|n.starts_with("Java_")||*n=="JNI_OnLoad").count();
    println!("PASS link-only imports={} JNI={} end=0x{:x} constructors={} executed=0",
        imports.len(),jni,lib.base+lib.size,lib.init_array.len());
    Ok(())
}

#[no_mangle]
pub extern "C" fn link_only() -> i32 {
    match link_report() {
        Ok(()) => 0,
        Err(err) => { eprintln!("link-only: {err}"); 1 }
    }
}

#[derive(Default)]
struct Seen {saved:Cell<bool>,gl:Cell<u32>,read:Cell<bool>,logs:Cell<u8>,events:std::cell::RefCell<Vec<String>>,
    fault_reads:std::cell::RefCell<[Vec<u64>;FAULT_FILES.len()]>,
    shared_stores:Cell<usize>,
    scan_file:std::cell::RefCell<Option<Vec<u8>>>,
    seek_file:std::cell::RefCell<Option<Vec<u8>>>,
    checkpoints:Cell<usize>,
    reject_checkpoint:Cell<bool>,
    clock_ms:Cell<f64>,
    #[cfg(compat_gles)] surface:std::cell::RefCell<Option<Pbuffer>>}
struct Host(Rc<Seen>);
// Every guest instance gets separate cold files. The second read of a
// completed chunk must not hit the host. A failed fill must restart at zero.
const FAULT_FILES:[&str;12]=["fault/short","fault/fd","fault/stream","fault/partial","fault/map",
    "fault/ahead","fault/cross","fault/line","fault/scan","fault/scan-ahead",
    "fault/scan-partial","fault/scan-short"];
const FIRST_CHUNK:u64=128*1024;
const FAULT_BYTES:&[u8]=b"ABCDEF";
fn wide_bounds(e: &mut crate::Emu) {
    let old = e.cpu.r;
    let last = crate::mem::GUEST_SIZE as u32 - 4;
    let target = e.hle.scratch;
    e.mem.w32(last, 0x754c);
    e.mem.w32(target, 42);
    for (name, args) in [
        ("wmemset", [target, 1, u32::MAX]),
        ("wmemcpy", [target, last, 2]),
        ("wmemmove", [last, target, 2]),
        ("wmemcmp", [last, target, 2]),
        ("wcscmp", [last, last, 0]),
        ("wcsncpy", [target, last, 2]),
    ] {
        let f = e.hle.registry[name];
        e.cpu.r[..3].copy_from_slice(&args);
        assert!(matches!(f(e), hle::Flow::Fault(_)), "{name} must reject an invalid range");
        assert_eq!(e.mem.r32(target), 42);
        assert_eq!(e.mem.r32(last), 0x754c);
    }
    e.mem.w32(last, 0);
    e.mem.w32(target, 0);
    e.cpu.r = old;
}
fn thumb_predicate_cases(e:&mut crate::Emu) {
    use crate::cpu::{thumb,inst::Inst,BlockCache};
    use crate::Stop;
    let p=crate::mem::GUEST_SIZE as u32-128;
    let saved=e.cpu.clone();
    let cycles=e.icount;
    let before=[e.mem.r64(p),e.mem.r64(p+8)];
    let old_cache=std::mem::replace(&mut e.cache,BlockCache::new(p,p+16));
    // When a skipped operation normally terminates decoding, the next
    // instruction must still obey its predicate and implicit flag rules.
    for trap in [&[0xde00u16][..],&[0xdf00][..],&[0xef80,0x0811][..]] {
        for (it,mov,expected) in [(0xbf04,0x2001,9),(0xbf0c,0x2000,0)] {
            let mut words=vec![it];
            words.extend_from_slice(trap);
            words.extend_from_slice(&[mov,0x4770]);
            for (i,&h) in words.iter().enumerate() {e.mem.w16(p+2*i as u32,h);}
            e.cache=BlockCache::new(p,p+16);
            e.cache.max_len=1;
            for z in [false,true,false] {
                e.cpu=saved.clone();
                e.cpu.pc=p;
                e.cpu.thumb=true;
                e.cpu.z=z;
                e.cpu.r[0]=9;
                let start=e.icount;
                let result=e.run_slice(1);
                if z {
                    assert!(matches!(result,Stop::Fault(_)));
                    assert_eq!((e.cpu.pc,e.cpu.r[0],e.icount-start),(p+2,9,1));
                }else{
                    assert!(matches!(result,Stop::Budget));
                    assert_eq!((e.cpu.pc-p,e.cpu.r[0],e.cpu.z,e.icount-start),
                        (4+2*trap.len() as u32,expected,false,2),"IT {it:04x} trap {trap:04x?}");
                }
            }
        }
    }
    // Condition bit 0 is supplied by each subsequent mask bit. An IT
    // group is indivisible even if the nominal cache limit is one.
    for cond in 0u16..14 {
        for mask in 1u16..16 {
            let n=4-mask.trailing_zeros() as usize;
            let b=thumb::decode_block(&|a|if a==p {0xbf00|cond<<4|mask}else{0x2001},p,1);
            assert_eq!(b.insts.len(),n);
            for (i,d) in b.insts.iter().enumerate() {
                let c=if i==0 {cond}else{(cond&14)|((mask>>(4-i))&1)};
                assert_eq!(d.cond,c as u8);
                assert!(matches!(d.inst,Inst::Alu{s:false,..}));
            }
        }
    }
    // A second IT must not overwrite the live predicate or permit an
    // unbounded chain of prefixes to bypass the block limit.
    for (first,second,at) in [(0xbf08,0xbf08,2),(0xbf04,0xbf18,2),(0xbff8,0x2001,0)] {
        let b=thumb::decode_block(&|a|match a-p {0=>first,2=>second,_=>0x2001},p,1);
        let mut c=saved.clone();
        c.thumb=true;
        c.z=false;
        c.r[0]=9;
        assert_eq!(c.exec_block(&mut e.mem,&b),p+at);
        assert!(c.fault.is_some());
        assert_eq!(c.r[0],9);
    }
    e.mem.w64(p,before[0]);
    e.mem.w64(p+8,before[1]);
    e.cache=old_cache;
    e.cpu=saved;
    e.icount=cycles;
    println!("PASS Thumb IT 210 predicate masks, skipped traps, warm cache, early failure accounting and nested IT rejection");
}

fn zero_guest_budget(e:&mut crate::Emu,jit:bool) {
    let saved=e.cpu.clone();
    let start=e.icount;
    e.setup_call(e.lib.exports["compat_scalar_probe"],&[],crate::mem::RETURN_MAGIC);
    let entry=e.cpu.pc;
    let regs=e.cpu.r;
    assert!(matches!(e.run_slice(0),crate::Stop::Budget));
    assert_eq!((e.cpu.pc,e.cpu.r,e.icount),(entry,regs,start),"zero guest budget jit={jit}");
    e.cpu=saved;
    println!("PASS zero guest budget jit={jit} preserves PC, registers and cycles");
}

fn fetch_boundaries(e:&mut crate::Emu) {
    use crate::{cpu::{arm,thumb,BlockCache},mem::{GUEST_SIZE,RETURN_MAGIC}};
    use std::cell::RefCell;
    let top=GUEST_SIZE as u32;
    let seen=RefCell::new(Vec::new());
    let arm_block=arm::decode_block(&|a|{seen.borrow_mut().push(a);0xe3a00007},top-4,3);
    assert_eq!(seen.take(),[top-4],"A32 fetch crossed guest end");
    assert_eq!((arm_block.insts.len(),arm_block.end),(1,top));
    for (start,first,second,count,end,reads) in [
        (top-2,0x2007,0,1,top,vec![top-2]),
        (top-2,0xf240,0,0,top-2,vec![top-2]),
        (top-4,0x2007,0xf240,1,top-2,vec![top-4,top-2]),
        (top-4,0xf240,0x0001,1,top,vec![top-4,top-2]),
        (top-2,0xbf08,0,0,top,vec![top-2]),
    ] {
        let block=thumb::decode_block(&|a|{
            seen.borrow_mut().push(a);
            if a==start {first}else{second}
        },start,3);
        assert_eq!(seen.take(),reads,"T32 fetch {first:04x}");
        assert_eq!((block.insts.len(),block.end),(count,end));
    }
    let saved=e.cpu.clone();
    let cycles=e.icount;
    let old_cache=std::mem::replace(&mut e.cache,BlockCache::new(0,0));
    let low=e.mem.r32(0);
    let tail=e.mem.r32(top-4);
    let marker=e.lib.text_start|1;
    e.mem.w32(0,marker);
    for (thumb,pc,word,expect_pc,expect_r0) in [
        (false,top,0,top,99),
        (true,u32::MAX-1,0,u32::MAX-1,99),
        (false,top-4,0xe3a00007,top,7),
        (true,top-2,0x20070000,top,7),
        (true,top-4,0x0001f240,top,1),
        (true,top-2,0xf2400000,top-2,99),
        (true,top-4,0xf2402007,top-2,7),
        (true,top-2,0xbf080000,top,99),
    ] {
        e.mem.w32(top-4,word);
        e.cache=BlockCache::new(0,0);
        for _ in 0..2 {
            e.cpu=saved.clone();
            e.cpu.pc=pc;
            e.cpu.thumb=thumb;
            e.cpu.r[0]=99;
            let before=e.icount;
            assert!(matches!(e.run_slice(1),crate::Stop::Fault(s) if s.contains("instruction fetch outside guest memory")),
                    "unexpected fetch result at {pc:08x} word={word:08x}");
            assert_eq!((e.cpu.pc,e.cpu.r[0]),(expect_pc,expect_r0));
            if expect_r0==99 {assert_eq!(before,e.icount);}
            assert_eq!(e.backtrace(),"invalid guest PC (register dump omitted)");
        }
    }
    // An odd PC must not hit a cached Thumb block at the preceding address.
    e.cpu=saved.clone();
    e.cpu.pc=top-7;
    e.cpu.thumb=true;
    let before=e.icount;
    assert!(matches!(e.run_slice(1),crate::Stop::Fault(s) if s.contains("unaligned guest instruction")));
    assert_eq!(before,e.icount);
    // Even at a budget boundary a completed HLE call cannot hand back a
    // PC above the guest. strlen uses a single in-bounds NUL byte.
    e.cpu=saved.clone();
    e.mem.w32(top-4,0);
    e.cpu.pc=e.hle.thunk_for("strlen");
    e.cpu.r[0]=top-4;
    e.cpu.r[14]=top|1;
    assert!(matches!(e.run_slice(0),crate::Stop::Fault(s) if s.contains("instruction fetch outside guest memory")));
    assert_eq!((e.cpu.pc,e.cpu.r[0]),(top,0));
    // A branch in the last complete instruction must still be able to leave.
    for (thumb,pc,word) in [(false,top-4,0xe12fff1e),(true,top-2,0x47700000)] {
        e.mem.w32(top-4,word);
        e.cache=BlockCache::new(0,0);
        e.cpu=saved.clone();
        e.cpu.thumb=thumb;
        e.cpu.pc=pc;
        e.cpu.r[14]=RETURN_MAGIC|1;
        assert!(matches!(e.run_slice(32),crate::Stop::Return));
    }
    e.cpu=saved.clone();
    e.cpu.pc=LIB_BASE;
    e.mem.w32(top-4,marker);
    for sp in [top-4,top,top+4,u32::MAX-3] {
        e.cpu.r[13]=sp;
        assert_eq!(e.backtrace().matches("[sp+").count(),usize::from(sp==top-4));
    }
    e.mem.w32(top-4,tail);
    e.mem.w32(0,low);
    e.cache=old_cache;
    e.icount=cycles;
    e.cpu=saved;
    println!("PASS bounded ARM and Thumb fetch, complete prefix, truncated wide instruction, IT, warm cache and backtrace");
}

fn division_instructions(mem:&mut Memory) {
    use crate::cpu::{arm,thumb,Cpu,inst::Inst};
    let pc=LIB_BASE;
    // Decode all three register fields independently, including aliases.
    // Only inspect the decode here: SP operands do not touch the live stack.
    for bits in 0u32..4096 {
        let (d,n,m)=(bits>>8,(bits>>4)&15,bits&15);
        for (a,t,signed) in [(0xe710f010,0xfb90f0f0,true),(0xe730f010,0xfbb0f0f0,false)] {
            let a=a|(d<<16)|(m<<8)|n;
            let t=t|(n<<16)|(d<<8)|m;
            for inst in [arm::decode(a,pc),thumb::decode((t>>16) as u16,t as u16,pc,false).0] {
                if [d,n,m].contains(&15) {
                    assert!(matches!(inst,Inst::Invalid(_)));
                }else if let Inst::Div{signed:s,rd,rn,rm}=inst {
                    assert_eq!((s,rd,rn,rm),(signed,d as u8,n as u8,m as u8));
                }else{panic!("division register decode {bits:03x} signed={signed}");}
            }
        }
    }
    for word in [0xe712e311,0xe71ff311,0xe712f31f,0xe732ff11] {
        assert!(matches!(arm::decode(word,pc),Inst::Invalid(_)),"A32 {word:08x}");
    }
    for word in [0xfb91e2f3u32,0xfb91fff3,0xfb9ff2f3,0xfbb1f2ff] {
        assert!(matches!(thumb::decode((word>>16) as u16,word as u16,pc,false).0,Inst::Invalid(_)),"T32 {word:08x}");
    }
    assert!(matches!(thumb::decode(0xfb81,0x2403,pc,false).0,Inst::MulL{..}));
    for (a,t,q) in [(0xe712f311,0xfb91f2f3u32,(-5i32) as u32),(0xe732f311,0xfbb1f2f3,0x5555554f)] {
        let blocks=[
            arm::decode_block(&|_|a,pc,1),
            thumb::decode_block(&|p|if p==pc {(t>>16) as u16}else{t as u16},pc,1),
            arm::decode_block(&|_|a&0x0fffffff,pc,1),
        ];
        for (i,block) in blocks.iter().enumerate() {
            for flags in 0..32 {
                let mut c=Cpu::new();
                c.thumb=i==1;
                c.set_nzcv(flags<<27);
                c.q=flags&1!=0;
                c.r[1]=(-17i32) as u32;
                c.r[2]=123;
                c.r[3]=3;
                let status=c.cpsr();
                let expected=if i==2 && !c.z {123}else{q};
                assert_eq!(c.exec_block(mem,block),pc+4);
                assert!(c.fault.is_none());
                assert_eq!((c.r[1],c.r[2],c.r[3],c.cpsr()),((-17i32) as u32,expected,3,status));
            }
        }
    }
    println!("PASS SDIV/UDIV 16384 register combinations, malformed fields, NZCVQ and conditional execution");
}

fn scalar_boundaries(mem:&mut Memory) {
    use crate::cpu::{arm,thumb,Cpu};
    let top=crate::mem::GUEST_SIZE as u32;
    let guard=|m:&Memory|[0,LIB_BASE,top-8].map(|a|m.r64(a));
    let saved=guard(mem);
    let pc=LIB_BASE+0x100;
    let decode=|t,op:u32|if t {
        thumb::decode_block(&|p|if p==pc {(op>>16) as u16}else{op as u16},pc,1)
    } else {arm::decode_block(&|_|op,pc,1)};
    // Post-indexing can legitimately leave r0 one past the last byte.
    // A rejected access must not reach the masked memory primitives.
    for (a32,t32,width,store,expected) in [
        (0xe4801004,0xf8401b04,4,true,0),
        (0xe4c01001,0xf8001b01,1,true,0),
        (0xe0c010b2,0xf8201b02,2,true,0),
        (0xe4901004,0xf8501b04,4,false,0x88888888),
        (0xe4d01001,0xf8101b01,1,false,0x88),
        (0xe0d010d1,0xf9101b01,1,false,0xffffff88),
        (0xe0d010b2,0xf8301b02,2,false,0x8888),
        (0xe0d010f2,0xf9301b02,2,false,0xffff8888),
    ] {
        for (t,op) in [(false,a32),(true,t32)] {
            let block=decode(t,op);
            for a in [top-width+1,top+LIB_BASE,u32::MAX,top-width,top-width-1] {
                let mut c=Cpu::new();
                c.thumb=t;
                c.r[0]=a;
                c.r[1]=0x12345678;
                mem.w64(top-8,0x8888888888888888);
                let before=guard(mem);
                let next=c.exec_block(mem,&block);
                if a>top-width {
                    assert_eq!(next,pc,"unexpected completion {op:08x} at {a:08x}");
                    assert_eq!(c.fault.as_deref(),Some("scalar transfer outside guest memory"),"{op:08x}");
                    assert_eq!((c.r[0],c.r[1]),(a,0x12345678));
                    assert_eq!(guard(mem),before);
                } else {
                    assert_eq!(next,pc+4,"{op:08x} {:?}",c.fault);
                    assert!(c.fault.is_none());
                    assert_eq!(c.r[0],a+width);
                    let mut after=before;
                    if store {
                        let shift=(a-(top-8))*8;
                        let mask=(1u64<<(8*width))-1;
                        after[2]=(before[2]&!(mask<<shift))|((0x12345678&mask)<<shift);
                    }
                    assert_eq!(c.r[1],if store {0x12345678}else{expected});
                    assert_eq!(guard(mem),after);
                }
                assert_eq!(c.thumb,t);
            }
        }
    }
    // Includes PC destinations, pre-index writeback, SWP/B and TBB/H.
    for (t,op,a) in [
        (false,0xe490f004,top-3),(true,0xf850fb04,top-3),
        (false,0xe5b01004,top-4),(false,0xe5a01004,top-4),
        (false,0xe1001092,top),(false,0xe1401092,top),
        (true,0xe8d0f001,top),(true,0xe8d0f011,top-1),
    ] {
        let mut c=Cpu::new();
        c.thumb=t;
        c.r[0]=a;
        c.r[1]=0;
        c.r[2]=123;
        let regs=c.r;
        let before=guard(mem);
        assert_eq!(c.exec_block(mem,&decode(t,op)),pc,"{op:08x}");
        assert_eq!(c.fault.as_deref(),Some("scalar transfer outside guest memory"),"{op:08x}");
        assert_eq!(c.thumb,t);
        assert_eq!(c.r[..15],regs[..15]);
        assert_eq!(guard(mem),before);
    }
    // Only the effective address is constrained. The table index is a
    // guest register, so scale it with 32-bit arithmetic before checking.
    mem.w32(top-4,0x01234567);
    for (op,index,entry) in [(0xe8d0f001,3,1),(0xe8d0f011,1,0x123),(0xe8d0f011,0x80000001,0x123)] {
        let mut c=Cpu::new();
        c.thumb=true;
        c.r[0]=top-4;
        c.r[1]=index;
        assert_eq!(c.exec_block(mem,&decode(true,op)),pc+4+2*entry);
        assert!(c.fault.is_none());
    }
    let mut c=Cpu::new();
    c.thumb=false;
    c.r[0]=top;
    // LDR r1,[r0,#-4]! reads the last word, even with a one-past base.
    assert_eq!(c.exec_block(mem,&decode(false,0xe5301004)),pc+4);
    assert_eq!((c.r[0],c.r[1]),(top-4,0x01234567));
    assert!(c.fault.is_none());
    // STREQ r1,[r0,#4]! is invalid only if executed.
    c.z=false;
    assert_eq!(c.exec_block(mem,&decode(false,0x05a01004)),pc+4);
    assert_eq!(c.r[0],top-4);
    assert!(c.fault.is_none());
    assert_eq!(mem.r32(top-4),0x01234567);
    mem.w64(top-8,saved[2]);
    assert_eq!(guard(mem),saved);
    println!("PASS scalar upper bounds, signed loads, unaligned accesses, writeback, PC isolation, SWP and table branches");
}

fn multiple_boundaries(e:&mut crate::Emu) {
    use crate::cpu::{arm,thumb};
    use crate::mem::{GUEST_SIZE,THUNK_BASE};
    let top=GUEST_SIZE as u32;
    let guards=|m:&Memory|[0,THUNK_BASE-8,THUNK_BASE,THUNK_BASE+8,top-16,top-8].map(|a|m.r64(a));
    let saved=guards(&e.mem);
    // Each row specifies ISA, store opcode, load opcode and the offset
    // from the first accessed word to the base. The list is {r1,r5}.
    for (t,st,ld,bias,down) in [
        (false,0xe8a00022u32,0xe8b00022u32,0i32,false),
        (false,0xe9a00022,0xe9b00022,-4,false),
        (false,0xe8200022,0xe8300022,4,true),
        (false,0xe9200022,0xe9300022,8,true),
        (true,0xe8a00022,0xe8b00022,0,false),
        (true,0xe9200022,0xe9300022,8,true),
        (true,0xc022,0xc822,0,false),
        // LDRD/STRD r2,r3,[r0],#8
        (false,0xe0c020f8,0xe0c020d8,0,false),
        (true,0xe8e02302,0xe8f02302,0,false),
    ] {
        let (lo,hi)=if ld==0xe0c020d8 || ld==0xe8f02302 {(2,3)}else{(1,5)};
        for start in [top-4,THUNK_BASE-4,0,u32::MAX-3,THUNK_BASE+2,THUNK_BASE,top-8,THUNK_BASE+4] {
            let base=start.wrapping_add_signed(bias);
            let valid=[THUNK_BASE,THUNK_BASE+4,top-8].contains(&start);
            let original=if valid {e.mem.r64(start)}else{0};
            for op in [st,ld] {
                let block=if t {
                    thumb::decode_block(&|p|if op>0xffff && p==LIB_BASE {(op>>16) as u16}else{op as u16},LIB_BASE,1)
                }else{arm::decode_block(&|_|op,LIB_BASE,1)};
                let mut c=e.cpu.clone();
                c.thumb=t;
                c.r[0]=base;
                c.r[lo]=if op==st {0x12345678}else{0};
                c.r[hi]=if op==st {0xfedcba98}else{0};
                let regs=c.r;
                let pc=c.exec_block(&mut e.mem,&block);
                assert_eq!(c.thumb,t);
                if !valid {
                    assert_eq!(pc,LIB_BASE,"unexpected completion {op:08x} start={start:08x}");
                    assert_eq!(c.fault.as_deref(),Some("invalid integer transfer range"),"{op:08x}");
                    assert_eq!(c.r[..15],regs[..15]);
                    assert_eq!(guards(&e.mem),saved);
                } else {
                    assert_eq!(pc,LIB_BASE+if op>0xffff {4}else{2},"{op:08x} {:?}",c.fault);
                    assert!(c.fault.is_none());
                    assert_eq!(c.r[0],if down {base-8}else{base+8});
                    assert_eq!(e.mem.r64(start),0xfedcba9812345678);
                    assert_eq!((c.r[lo],c.r[hi]),(0x12345678,0xfedcba98));
                }
            }
            if valid {e.mem.w64(start,original);}
            assert_eq!(guards(&e.mem),saved);
        }
    }
    // A skipped STMEQ must neither fault on its address nor write back.
    let mut skipped=e.cpu.clone();
    skipped.z=false;
    skipped.r[0]=top-4;
    let conditional=arm::decode_block(&|_|0x08a00022,LIB_BASE,1);
    assert_eq!(skipped.exec_block(&mut e.mem,&conditional),LIB_BASE+4);
    assert!(skipped.fault.is_none());
    assert_eq!(skipped.r[0],top-4);
    assert_eq!(guards(&e.mem),saved);
    // Empty Thumb16 register lists must stop even with a valid base.
    for word in [0xc000,0xc800,0xb400,0xbc00] {
        let mut c=e.cpu.clone();
        c.thumb=true;
        c.r[0]=THUNK_BASE;
        let block=thumb::decode_block(&|_|word,LIB_BASE,1);
        assert_eq!(c.exec_block(&mut e.mem,&block),LIB_BASE);
        assert!(c.fault.is_some());
    }
    // A faulting POP must not restore PC or count as a successful return.
    assert!(!e.mem.watching());
    let pop=thumb::decode_block(&|_|0xbd01,LIB_BASE,1);
    let target=LIB_BASE+0x200;
    e.mem.w32(top-8,123);
    e.mem.w32(top-4,target|1);
    e.mem.watch_frame(1);
    for valid in [false,true] {
        let mut c=e.cpu.clone();
        c.thumb=true;
        c.r[0]=67;
        c.r[13]=if valid {top-8}else{top-4};
        let next=c.exec_block(&mut e.mem,&pop);
        assert_eq!(next,if valid {target}else{LIB_BASE});
        assert_eq!(c.fault.is_none(),valid);
        assert_eq!(c.r[0],if valid {123}else{67});
        assert_eq!(c.r[13],if valid {top}else{top-4});
        assert_eq!(e.mem.observed_returns(),u64::from(valid));
    }
    e.mem.stop_watching();
    e.mem.w64(top-8,saved[5]);
    assert_eq!(guards(&e.mem),saved);
    println!("PASS integer multiple and paired transfers: 9 encoding pairs, exact edges, alignment, skipped stores, empty lists and POP isolation");
}

fn division_policy(e:&mut crate::Emu) {
    // Test only the explicit local policy for zero divisors and signed
    // overflow. No host or guest C division is evaluated for these cases.
    let saved=e.cpu.r;
    for (name,args,output) in [
        ("idiv",    [0x80000000,0,7,8], &[0][..]),
        ("uidiv",   [0x81234567,0,7,8], &[0][..]),
        ("idivmod", [0xffffffef,0,7,8], &[0,0xffffffef][..]),
        ("uidivmod",[0x81234567,0,7,8], &[0,0x81234567][..]),
        ("ldivmod", [0x12345678,0xffffffff,0,0], &[0,0,0x12345678,0xffffffff][..]),
        ("uldivmod",[0x89abcdef,0xfedcba98,0,0], &[0,0,0x89abcdef,0xfedcba98][..]),
        ("idiv",    [0x80000000,u32::MAX,7,8], &[0x80000000][..]),
        ("idivmod", [0x80000000,u32::MAX,7,8], &[0x80000000,0][..]),
        ("ldivmod", [0,0x80000000,u32::MAX,u32::MAX], &[0,0x80000000,0,0][..]),
    ] {
        e.cpu.r[..4].copy_from_slice(&args);
        let f=e.hle.registry[format!("__aeabi_{name}").as_str()];
        assert!(matches!(f(e),hle::Flow::Ret));
        assert_eq!(&e.cpu.r[..output.len()],output,"{name}");
        assert_eq!(e.cpu.r[4..],saved[4..]);
    }
    e.cpu.r=saved;
    println!("PASS six AEABI integer HLE helpers: local zero-divisor and signed overflow policy");
}

fn numeric_cases(e:&mut crate::Emu){
    let mut run=|suffix:&str,first:u64,second:u64|->Option<u64>{
        let f=e.hle.registry[format!("__aeabi_{suffix}").as_str()];
        let old=e.cpu.r;
        e.cpu.r[..4].copy_from_slice(&[first as u32,(first>>32)as u32,second as u32,(second>>32)as u32]);
        let result=match f(e){
            hle::Flow::Ret=>Some(e.arg64(0)),
            hle::Flow::Fault(_)=>None,
            _=>panic!("unexpected helper control flow"),
        };
        e.cpu.r=old;result
    };
    let pair=|a:f32,b:f32|a.to_bits() as u64|((b.to_bits() as u64)<<32);
    for (op,v) in [("add",9.0f64),("sub",3.),("mul",18.),("div",2.)]{
        assert_eq!(run(&format!("d{op}"),6f64.to_bits(),3f64.to_bits()),Some(v.to_bits()));
        assert_eq!(run(&format!("f{op}"),pair(6.,3.),0).unwrap() as u32,(v as f32).to_bits());
    }
    for (a,b) in [(1f64,2f64),(2.,1.),(-0.,0.),(f64::NAN,1.)]{
        for (op,v) in [("eq",a==b),("ge",a>=b),("gt",a>b),("le",a<=b),("lt",a<b)]{
            assert_eq!(run(&format!("dcmp{op}"),a.to_bits(),b.to_bits()).unwrap() as u32,v as u32);
            assert_eq!(run(&format!("fcmp{op}"),pair(a as f32,b as f32),0).unwrap() as u32,v as u32);
        }
    }
    assert_eq!(run("lmul",u64::MAX,3),Some(u64::MAX-2));
    assert_eq!(run("f2d",pair(-1.25,0.),0),Some((-1.25f64).to_bits()));
    assert_eq!(run("d2f",2.5f64.to_bits(),0).unwrap() as u32,2.5f32.to_bits());
    for (stem,v) in [("i2",-1f64),("ui2",u32::MAX as f64)]{
        assert_eq!(run(&format!("{stem}d"),u32::MAX as u64,0),Some(v.to_bits()));
        assert_eq!(run(&format!("{stem}f"),u32::MAX as u64,0).unwrap() as u32,(v as f32).to_bits());
    }
    assert_eq!(run("f2iz",pair(-4.75,0.),0).unwrap() as i32,-4);
    assert_eq!(run("d2uiz",4294967295.75f64.to_bits(),0).unwrap() as u32,u32::MAX);
    assert_eq!(run("d2iz",(-4.75f64).to_bits(),0).unwrap() as i32,-4);
    assert_eq!(run("d2lz",(-4294967296.5f64).to_bits(),0).unwrap() as i64,-4294967296);
    for (v,expected) in [
        (-0.0,0),(-0.875,0),(2147483647.99,0x7fff_ffff),(2147483648.,0x8000_0000),
        (-2147483649.,0x7fff_ffff),(4294967295.75,0xffff_ffff),(-4294967295.75,1),
        (4294967296.,0x7fff_ffff),(-4294967296.,0x8000_0000),
        (1700000007698.03,0x7fff_ffff),(-1700000007698.03,0x8000_0000),
        (f64::INFINITY,0x7fff_ffff),(f64::NEG_INFINITY,0x8000_0000),
        (f64::from_bits(0x7ff8_0000_0000_0000),0x7fff_ffff),
        (f64::from_bits(0xfff8_0000_0000_0000),0x8000_0000),
    ]{
        assert_eq!(run("d2iz",v.to_bits(),0).unwrap() as u32,expected);
    }
    assert_eq!(run("d2lz",f64::INFINITY.to_bits(),0),None);
    assert_eq!(run("d2uiz",(-1f64).to_bits(),0),None);
    assert_eq!(run("f2iz",pair(f32::INFINITY,0.),0),None);
}
impl Platform for Host{
    fn checkpoint(&mut self)->Result<(),String>{
        self.0.checkpoints.set(self.0.checkpoints.get()+1);
        if self.0.reject_checkpoint.get(){return Err("synthetic commit unavailable".into());}
        Ok(())
    }
    fn log(&mut self,msg:&str){
        if let Some(event)=msg.strip_prefix("[stdout] bundle:") {
            self.0.events.borrow_mut().push(event.to_owned());
            return;
        }
        match msg {
            "[stdout] 世界:42" => self.0.logs.set(self.0.logs.get()|1),
            "[syslog 6] probe 27" => self.0.logs.set(self.0.logs.get()|2),
            _ => eprintln!("{}",msg),
        }
    }
    fn now_ms(&mut self)->f64{self.0.clock_ms.get()}
    fn advance_idle(&mut self,deadline_ms:f64){
        self.0.clock_ms.set(self.0.clock_ms.get().max(deadline_ms));
    }
    fn wall_time(&mut self)->f64{1700000000.0+self.now_ms()/1000.}
    fn file_size(&mut self,key:&str)->Option<u64>{
        if key=="fault/cross" {return Some(FIRST_CHUNK+FAULT_BYTES.len() as u64)}
        if FAULT_FILES.contains(&key) {return Some(FAULT_BYTES.len() as u64)}
        (key=="data/file").then_some(3)
    }
    fn file_read(&mut self,key:&str,offset:u64,out:&mut[u8])->usize{
        if let Some(i)=FAULT_FILES.iter().position(|&path|path==key) {
            let mut calls=self.0.fault_reads.borrow_mut();
            let step=calls[i].len();
            calls[i].push(offset);
            if i==6 && offset==0 {
                assert_eq!(out.len(),FIRST_CHUNK as usize);
                out.fill(b'X');
                return out.len()
            }
            let offset=if i==6 {offset-FIRST_CHUNK}else{offset};
            let limit=match (i,step) {
                (0|11,_)|(3|4|5|9|10,0)|(6,1)=>2,
                (7,0)=>1,
                (1|2|8,0)|(3|4|5|9|10,1)|(6,2)|(7,1|2)=>0,
                _=>FAULT_BYTES.len(),
            };
            let bytes=FAULT_BYTES.get(offset as usize..).unwrap_or_default();
            let n=out.len().min(bytes.len()).min(limit);
            out[..n].copy_from_slice(&bytes[..n]);
            return n
        }
        assert_eq!(key,"data/file");assert_eq!(offset,0);
        out[..3].copy_from_slice(b"abc");self.0.read.set(true);3
    }
    fn save_load(&mut self,key:&str)->Option<Vec<u8>>{
        match key {
            "app/scan" => self.0.scan_file.borrow().clone(),
            "app/seek-fixture" => self.0.seek_file.borrow().clone(),
            _ => None,
        }
    }
    fn save_store(&mut self,key:&str,bytes:&[u8]){
        if key=="app/scan" {self.0.scan_file.replace(Some(bytes.to_vec()));return}
        if key=="app/shared" {
            assert_eq!(bytes,b"ABCDE");
            self.0.shared_stores.set(self.0.shared_stores.get()+1);
            return
        }
        if key=="app/stdio-write" {assert_eq!(bytes,b"Z");return}
        if key=="app/seek-fixture" {
            assert_eq!(bytes,b"abc");
            self.0.seek_file.replace(Some(bytes.to_vec()));
            return
        }
        assert_eq!(key,"app/slot");assert_eq!(bytes,b"abc");self.0.saved.set(true);
    }
    fn save_delete(&mut self,key:&str){
        if key=="app/seek-fixture" {
            assert!(self.0.seek_file.take().is_some());
            return
        }
        assert_eq!(key,"app/scan");
        assert!(self.0.scan_file.take().is_some());
    }
    fn gl(&mut self,_memory:&mut Memory,id:u32,a:&[u32])->u32{
        if matches!(id,0xffff_0001|0xffff_0002) {
            #[cfg(compat_gles)]
            if let Some(gl)=self.0.surface.borrow_mut().as_mut(){
                return gl.read_buffer(_memory,a);
            }
            return u32::MAX;
        }
        #[cfg(compat_gles)]
        if let Some(gl)=self.0.surface.borrow_mut().as_mut(){
            return gl.call(_memory,hle::gl::GL_FUNCS[id as usize],a);
        }
        let i=self.0.gl.get();
        match (i,hle::gl::GL_FUNCS[id as usize]) {
            (0,"glClear")=>assert_eq!(a[0],0x4000),
            (1,"glFlush")=>(),
            _=>panic!("unexpected GL dispatch"),
        }
        self.0.gl.set(i+1);0
    }
    fn java_call(&mut self,class:&str,name:&str,sig:&str,args:&[JValue])->JValue{
        match (class,name,sig,args) {
            ("sample/one/Game","GetCurrentTime","()J",[]) => JValue::Long(111),
            ("sample/two/Game","GetCurrentTime","()J",[]) => JValue::Long(222),
            ("sample/one/Game","input","(BZSI)I",
                [JValue::Int(-3),JValue::Int(1),JValue::Int(-300),JValue::Int(42)]) => JValue::Int(123),
            _ => panic!("unexpected Java call {class}.{name}{sig} {args:?}"),
        }
    }
}
// Separate basic blocks let us inject a real scheduling or callback
// boundary between an exclusive load and its corresponding store.
fn exclusive_step(e:&mut crate::Emu,word:u32,addr:u32,value:u32)->u32 {
    let pc=LIB_BASE;
    let b=crate::cpu::thumb::decode_block(&|a|if a==pc {(word>>16) as u16}else{word as u16},pc,1);
    e.cpu.r[0]=addr;
    e.cpu.r[1]=value;
    assert_eq!(e.cpu.exec_block(&mut e.mem,&b),pc+4,"exclusive instruction {word:08x}");
    assert!(e.cpu.fault.is_none());
    e.cpu.r[2]
}
const LOAD_WORD:u32=0xe850_2f00;
const STORE_WORD:u32=0xe840_1200;
fn slice_exclusive(e:&mut crate::Emu,name:&str,jit:bool) {
    use crate::hle::thread::run_background;
    let saved=e.cpu.clone();
    let dst=e.hle.scratch+256;
    let old=e.mem.r32(dst);
    let start=e.lib.exports["compat_slice_load"];
    let store=start+8;
    let mut results=Vec::new();
    enum Between { Idle, Worker, Nested, Fresh, Host, Changed, Adjacent, Restored }
    use Between::*;
    for mode in [Idle,Worker,Nested,Fresh,Host,Changed,Adjacent,Restored] {
        if matches!(mode,Worker) {assert_eq!(e.call_export("compat_worker_start",&[]).unwrap(),0);}
        e.mem.w32(dst,42);
        e.setup_call(start,&[dst,67],crate::mem::RETURN_MAGIC);
        let split=e.run_slice(1);
        if let crate::Stop::Fault(ref why)=split {panic!("split {name} jit={jit}: {why}");}
        assert!(matches!(split,crate::Stop::Budget),"split {name} jit={jit} pc={:x} start={start:x} value={}",e.cpu.pc,e.mem.r32(dst));
        assert_eq!(e.cpu.pc,store&!1);
        assert_eq!(e.cpu.r[3],42);
        let switches=e.hle.threads.switches;
        let neighbor=e.mem.r8(dst+4);
        match mode {
            Idle=>run_background(e,0).unwrap(),
            Worker=>run_background(e,4096).unwrap(),
            Changed=>e.mem.w8(dst+3,1),
            Adjacent=>e.mem.w8(dst+4,!neighbor),
            // The desktop bridge compares bytes. It cannot detect a write
            // restored before the conditional store.
            Restored=>{e.mem.w32(dst,43);e.mem.w32(dst,42);}
            // Same PC and registers, but a new guest call cannot inherit LDREX.
            Fresh=>e.setup_call(store,&[dst,67],crate::mem::RETURN_MAGIC),
            Nested|Host=>{
                let callback=e.lib.exports["compat_exclusive_attempt"];
                let status=if matches!(mode,Nested) {e.call_nested(callback,&[dst,99]).0}
                           else {e.call(callback,&[dst,99]).unwrap()};
                assert_eq!(status,1);
                // The host ABI returns r0/r1 in the restored caller.
                e.cpu.r[0]=dst;
                e.cpu.r[1]=67;
            }
        }
        assert_eq!(e.hle.threads.switches!=switches,matches!(mode,Worker));
        assert!(matches!(e.run_slice(4096),crate::Stop::Return));
        assert_eq!(e.mem.r8(dst+4),if matches!(mode,Adjacent){!neighbor}else{neighbor});
        if matches!(mode,Adjacent) {e.mem.w8(dst+4,neighbor);}
        results.push((e.cpu.r[0],e.mem.r32(dst)));
    }
    e.cpu=saved;e.mem.w32(dst,old);
    assert_eq!(results,[(0,67),(1,42),(1,42),(1,42),(1,42),(1,0x0100002a),(0,67),(0,67)],"split {name} jit={jit}");
    println!("PASS {name} jit={jit} exclusive budget continuation, worker and call isolation, changed, adjacent and restored bytes");
}

fn exclusive_boundaries(e:&mut crate::Emu) {
    use crate::cpu::{arm,thumb,inst::Inst};
    for word in [0xe1902f91,0xe1b03f9f,0xe1b0ef9f,0xe1801f91,0xe1800f91,0xe1af0f92] {
        assert!(matches!(arm::decode(word,LIB_BASE),Inst::Invalid(_)),"unexpected exclusive {word:08x}");
    }
    for word in [0xe850_2200u32,0xe840_1100,0xe8d0_2f41,0xe8d0_227f,0xe8c0_2373] {
        assert!(matches!(thumb::decode((word>>16) as u16,word as u16,LIB_BASE,false).0,Inst::Invalid(_)));
    }
    let saved=e.cpu.clone();
    let addr=e.hle.scratch+256;
    let old=e.mem.r32(addr);
    // Neither a sentinel address nor a partially accessible doubleword
    // may create a reservation, modify memory or report a successful store.
    let edge=crate::mem::GUEST_SIZE as u32;
    let guard=|m:&Memory|[0,4,edge-4].map(|a|m.r32(a));
    let before=guard(&e.mem);
    for (op,base) in [(0xe1902f9f,4),(0xe1802f91,addr+1),(0xe1b02f9f,edge-4),(0xe1c02f91,u32::MAX)] {
        let mut cpu=saved.clone();
        cpu.r[0]=base;
        cpu.r[2]=42;
        let block=arm::decode_block(&|_|op,LIB_BASE,1);
        assert_eq!(cpu.exec_block(&mut e.mem,&block),LIB_BASE);
        assert_eq!(cpu.fault.as_deref(),Some("unaligned or out-of-range exclusive access"));
        assert_eq!(cpu.r[2],42);
        assert_eq!(guard(&e.mem),before);
    }
    e.mem.w32(addr,37);
    // Independent blocks on the same CPU keep a reservation. Any attempted
    // store consumes it, even when the address or width does not match.
    assert_eq!(exclusive_step(e,LOAD_WORD,addr,0),37);
    assert_eq!(exclusive_step(e,STORE_WORD,addr,42),0);
    assert_eq!(exclusive_step(e,STORE_WORD,addr,55),1);
    assert_eq!(e.mem.r32(addr),42);
    let callback=e.lib.exports["compat_exclusive_attempt"];
    let mut results=Vec::new();
    for nested in [true,false] {
        e.mem.w32(addr,42);
        exclusive_step(e,LOAD_WORD,addr,0);
        let status=if nested {e.call_nested(callback,&[addr,67]).0}
                   else {e.call(callback,&[addr,67]).unwrap()};
        let after=exclusive_step(e,STORE_WORD,addr,77);
        results.push((status,after,e.mem.r32(addr)));
    }
    e.mem.w32(addr,42);
    exclusive_step(e,LOAD_WORD,addr,0);
    let byte=exclusive_step(e,0xe8c0_1f42,addr,0xab);
    results.push((byte,exclusive_step(e,STORE_WORD,addr,77),e.mem.r32(addr)));
    assert_eq!(results,[(1,1,42);3],"nested, host and width mismatch");
    exclusive_step(e,LOAD_WORD,addr,0);
    assert_eq!(exclusive_step(e,STORE_WORD,addr+4,99),1);
    assert_eq!(exclusive_step(e,STORE_WORD,addr,77),1);
    assert_eq!(e.mem.r32(addr),42);
    println!("PASS exclusive decode, bounds, separate blocks, callback isolation and width mismatch");
    e.mem.w32(addr,old);
    e.cpu=saved;
}

fn neon_boundaries(original:&crate::cpu::Cpu,mem:&mut Memory) {
    use crate::cpu::{arm,thumb,inst::Inst,neon::Op};
    let mut cpu=original.clone();
    let p=LIB_BASE;
    // Every imm8, every legal byte shift, both encodings, top D/Q registers.
    for b in 0..256u32 {
        for shift in 0..4 {
            for (dest,reg,q) in [(0xf000,31,false),(0xe040,30,true)] {
                let bits=0x00c00010|dest|(b&15)|((b&112)<<12)|(shift<<9);
                let a=0xf2000000|bits|((b>>7)<<24);
                let t=0xef000000|bits|((b>>7)<<28);
                for inst in [arm::decode(a,p),thumb::decode((t>>16) as u16,t as u16,p,false).0] {
                    assert!(matches!(inst,Inst::Neon(Op::Move32{first,quad,lane})
                        if first==reg && quad==q && lane==b<<(8*shift)));
                }
            }
        }
    }
    // F91x continues to select signed scalar byte loads.
    assert!(matches!(thumb::decode(0xf991,0x0000,p,false).0, Inst::Ld{..}));
    let cond=thumb::decode_block(&|pc|[0xbf08,0xefc0,0x0050][((pc-p)/2) as usize],p,1);
    cpu.thumb=true;
    cpu.s.fill(!0);
    cpu.fpscr=0x1234;
    cpu.q=true;
    cpu.z=false;
    assert_eq!(cpu.exec_block(mem,&cond),p+6);
    assert_eq!(cpu.s,[!0;64]);
    cpu.z=true;
    let flags=cpu.cpsr();
    assert_eq!(cpu.exec_block(mem,&cond),p+6);
    assert_eq!(&cpu.s[32..36],&[0;4]);
    assert_eq!((cpu.s[31],cpu.s[36],cpu.cpsr(),cpu.fpscr),(!0,!0,flags,0x1234));
    assert!(cpu.fault.is_none());
    let end=crate::mem::GUEST_SIZE as u32;
    cpu.thumb=false;
    cpu.s.fill(0x5a5a_5a5a);
    // Exactly the last 32 bytes are valid. A four-register VST1 followed by
    // a VLD1 must reach D31 and advance the base to the exclusive end.
    let saved:[u64;4]=std::array::from_fn(|i|mem.r64(end-32+8*i as u32));
    for op in [0xf441c2cd,0xf461c2cd] {
        let block=arm::decode_block(&|_|op,p,1);
        cpu.r[1]=end-32;
        assert_eq!(cpu.exec_block(mem,&block),p+4);
        assert!(cpu.fault.is_none());
        assert_eq!(cpu.r[1],end);
        assert_eq!(&cpu.s[56..64],&[0x5a5a_5a5a;8]);
        cpu.s[56..64].fill(0);
    }
    for (i,v) in saved.into_iter().enumerate(){mem.w64(end-32+8*i as u32,v);}
    let guard=|m:&Memory|[0,4,end-8,end-4].map(|a|m.r32(a));
    let before=guard(mem);
    for base in [0,4,end-8,u32::MAX-7] {
        for op in [0xf4410acd,0xf4610acd] {
            let blk=arm::decode_block(&|_|op,p,1);
            let mut trial=cpu.clone();
            trial.r[1]=base;
            assert_eq!(trial.exec_block(mem,&blk),p);
            assert_eq!(trial.fault.as_deref(),Some("NEON transfer outside guest data range"));
            assert_eq!(trial.r[1],base);
            assert_eq!(trial.s,cpu.s);
            assert_eq!(guard(mem),before);
        }
    }
    println!("PASS NEON 4096 immediate decodes, Thumb IT, scalar separation, D31 and no partial fault writes");
    // Reject a partial transfer before writeback or touching any register.
    for (op,base) in [(0xecb00b04,end-8),(0xeca00b04,end-8),
                      (0xed300b04,8),(0xed200b04,8),(0xed900b00,end-4),(0xed800b00,4)] {
        let mut trial=cpu.clone();
        trial.r[0]=base;
        let blk=arm::decode_block(&|_|op,p,1);
        assert_eq!(trial.exec_block(mem,&blk),p);
        assert_eq!(trial.fault.as_deref(),Some("VFP transfer outside guest data range"));
        assert_eq!(trial.r[0],base);
        assert_eq!(trial.s,cpu.s);
        assert_eq!(guard(mem),before);
    }
    println!("PASS VFP rejects invalid lists and partial transfers before writeback");
}

fn bundle_cases() {
    use crate::bundle::Linked;
    let peer = std::fs::read("libpeer.so").unwrap();
    let client = std::fs::read("libclient.so").unwrap();
    let wrong = std::fs::read("libwrong.so").unwrap();
    let roots = || Roots::new("org.synthetic.bundle","/sdcard/bundle/").unwrap();
    assert!(Linked::link(&[&client]).err().unwrap().contains("missing dependency libpeer.so"));
    assert!(Linked::link(&[&peer,&peer]).err().unwrap().contains("duplicate SONAME"));
    // Only mutate in-memory copies of our own fixtures.
    let mut cycle=client.clone();
    let soname=b"libclient.so\0";
    let offset=cycle.windows(soname.len()).position(|b|b==soname).unwrap();
    cycle[offset..offset+11].copy_from_slice(b"libpeer.so\0");
    assert!(Linked::link(&[&cycle]).err().unwrap().contains("cyclic dependencies"));
    let mut full=peer.clone();
    let ph=u32::from_le_bytes(full[28..32].try_into().unwrap()) as usize;
    let count=u16::from_le_bytes(full[44..46].try_into().unwrap()) as usize;
    let load=(ph..ph+count*32).step_by(32).rev().find(|&p|full[p..p+4]==1u32.to_le_bytes()).unwrap();
    let va=u32::from_le_bytes(full[load+8..load+12].try_into().unwrap());
    full[load+20..load+24].copy_from_slice(&(STATIC_BASE-LIB_BASE-va).to_le_bytes());
    let failure=Linked::link(&[&client,&full]).err().unwrap();
    assert!(failure.contains("libclient.so exceeds shared library window"),"{failure}");
    println!("PASS bundle rejected missing dependency, duplicate SONAME, cycle and aggregate overflow");
    for jit in [false,true] {
        let seen = Rc::new(Seen::default());
        let linked = Linked::link(&[&client,&peer]).unwrap();
        let rows=linked.report();
        assert!(rows[0].starts_with("libpeer.so ") && rows[1].contains(" peer=2 "), "{rows:?}");
        let mut rt=linked.attach(roots(),Box::new(Host(seen.clone())),jit).unwrap();
        assert!(rt.call("libclient.so","exercise",&[]).is_err());
        assert!(rt.start(&["absent.so"]).is_err());
        assert!(seen.events.borrow().is_empty());
        rt.start(&["libpeer.so","libclient.so","libclient.so"]).unwrap();
        assert!(rt.start(&[]).is_err());
        assert_eq!(rt.call("libclient.so","same_name",&[]).unwrap(),22);
        assert_eq!(rt.call("libpeer.so","same_name",&[]).unwrap(),11);
        assert!(rt.call("libpeer.so","JNI_OnLoad",&[]).is_err());
        assert!(rt.call("libpeer.so","peer_value",&[]).is_err());
        let line = rt.call("libclient.so","exercise",&[]).unwrap();
        assert_eq!(line,0,"client.c:{line}");
        assert_eq!(rt.call_static_ints("demo/Client","value","(I)I",&[1]).unwrap(),Some(42));
        assert_eq!(rt.call_static_ints("demo/Client","value","(III)I",&[1,-3,5]).unwrap(),Some(44));
        assert!(rt.call_static_ints("demo/Client","value","(I)I",&[]).is_err());
        assert!(rt.call_static_ints("other/Client","value","(I)I",&[1]).is_err());
        assert!(rt.call_static_ints("demo/Client","unexpected","(I)I",&[1]).is_err());
        assert_eq!(rt.call_static_ints("demo/Client","clear","()V",&[]).unwrap(),None);
        assert!(rt.call_static_ints("demo/Client","value","(I)I",&[1]).is_err());
        seen.reject_checkpoint.set(true);
        for _ in 0..2 {
            assert_eq!(rt.shutdown().unwrap_err(),"synthetic commit unavailable");
            assert!(rt.call("libclient.so","exercise",&[]).is_err());
            assert!(rt.checkpoint().is_err());
        }
        seen.reject_checkpoint.set(false);
        rt.shutdown().unwrap();
        assert!(rt.shutdown().is_err());
        assert_eq!(seen.checkpoints.get(),3);
        assert!(rt.call("libclient.so","exercise",&[]).is_err());
        assert_eq!(&*seen.events.borrow(), &["peer-init","client-init","peer-load","client-load","cleared",
            "client-unload","peer-unload","client-fini","peer-fini"]);
        println!("PASS shutdown jit={jit} retry after two failures, single unload and finalizer sequence");
        drop(rt);
        seen.events.borrow_mut().clear();
        let mut later=Linked::link(&[&client,&peer]).unwrap().attach(roots(),Box::new(Host(seen.clone())),jit).unwrap();
        assert!(later.load_java_library("libpeer.so").is_err());
        later.start(&["libpeer.so"]).unwrap();
        assert!(later.load_java_library("absent.so").is_err());
        assert!(later.call_static_ints("demo/Client","value","(I)I",&[1]).is_err());
        later.load_java_library("libclient.so").unwrap();
        later.load_java_library("libclient.so").unwrap();
        assert_eq!(later.call_static_ints("demo/Client","value","(I)I",&[1]).unwrap(),Some(42));
        later.shutdown().unwrap();
        assert!(later.load_java_library("libclient.so").is_err());
        assert_eq!(&*seen.events.borrow(),&["peer-init","client-init","peer-load","client-load",
            "client-unload","peer-unload","client-fini","peer-fini"]);
        println!("PASS staged JNI load jit={jit} prelinked modules, once per image");
        drop(later);
        seen.events.borrow_mut().clear();
        let mut implicit=Linked::link(&[&client,&peer]).unwrap().attach(roots(),Box::new(Host(seen.clone())),jit).unwrap();
        implicit.start(&["libclient.so"]).unwrap();
        implicit.shutdown().unwrap();
        assert_eq!(&*seen.events.borrow(),&["peer-init","client-init","client-load","client-unload","client-fini","peer-fini"]);
        drop(implicit);
        seen.events.borrow_mut().clear();
        let mut bad=Linked::link(&[&peer,&wrong]).unwrap().attach(roots(),Box::new(Host(seen.clone())),jit).unwrap();
        assert!(bad.start(&["libpeer.so","libwrong.so"]).unwrap_err().contains("rejected JNI version 0x7777"));
        assert!(bad.call("libwrong.so","exercise",&[]).is_err());
        assert!(bad.start(&[]).is_err());
        assert_eq!(&*seen.events.borrow(),&["peer-init","client-init","peer-load","client-load","peer-unload","client-fini","peer-fini"]);
        println!("PASS bundle jit={jit} ARM+Thumb function/data dynamic lookup JNI registration, order and rollback");
    }
}

fn float_prefix_cases() {
    use crate::hle::libc::float_prefix::parse;
    let check = |s: String, bits: u64| {
        let (v, n, _) = parse(s.as_bytes());
        assert_eq!((v.to_bits(), n), (bits, s.len()-1), "{s}");
    };
    // Construct expected bits directly. Exercise every finite exponent with
    // exact decimal round trips, exact hex, halfway and just-above-halfway.
    for biased in 0..=2046u64 {
        let high = biased << 52;
        let e = biased.max(1) as i32 - 1023;
        let lead = u8::from(biased != 0);
        let fraction = (biased.wrapping_mul(0x9e3779b97f4a7c15) >> 12) & !1;
        let even = high | fraction;
        let sign = (biased & 1) << 63;
        check(format!(" {:+e}!", f64::from_bits(sign | even)), sign | even);
        check(format!("-0X{lead}.{fraction:013x}P{e}!"), (1 << 63) | even);
        check(format!("0x{lead}.{fraction:013x}8p{e}!"), even);
        check(format!("0x{lead}.{fraction:013x}8000000001p{e}!"), even + 1);
        check(format!("0x{lead}.fffffffffffff8p{e}!"), high + (1 << 52));
    }
    let zeros = "0".repeat(4096);
    check(format!("0x1{zeros}p-16384!"), 1.0f64.to_bits());
    check(format!("0x.{zeros}1p16388!"), 1.0f64.to_bits());
    check(format!("0x1p-{zeros}4!"), 0.0625f64.to_bits());
    println!("PASS 10238 floating input cases across all finite exponents, rounding and long tokens");
}

#[no_mangle]
pub extern "C" fn compat_smoke(){
    crate::hle::gl::atc::tests::palette_order_and_partial_blocks();
    crate::hle::gl::atc::tests::alpha_nibbles_and_both_interpolation_tables();
    println!("PASS ATC palettes, clipped blocks and alpha selectors");
    float_prefix_cases();
    heap_cases();
    heap_write_cases();
    field_window::cases();
    crate::mem::caller_cases();
    crate::pcm::tests::run();
    amz_cases();
    storage_cases();
    crate::storage::ProbeSaves::cases();
    activity_cases();
    bundle_cases();
    use crate::cpu::{arm::decode, inst::Inst};
    for option in 0..16 {
        assert!(matches!(decode(0xf57f_f040|option,LIB_BASE),Inst::Nop));
        assert!(matches!(decode(0xf57f_f050|option,LIB_BASE),Inst::Nop));
    }
    assert!(matches!(decode(0xf57f_f01f,LIB_BASE),Inst::Clrex));
    for word in [0xf57f_f030,0xf57f_f070,0xf57f_f15b] {
        assert!(matches!(decode(word,LIB_BASE),Inst::Invalid(_)));
    }
    println!("PASS A32 DMB and DSB options, distinct CLREX and adjacent rejected encodings");
    for opcode in [0xe6bf_0f30, 0xe6bf_0fb0, 0xe6ff_0f30, 0xe6ff_0fb0] {
        for word in [opcode | 0xf000, opcode | 0xf] {
            assert!(matches!(crate::cpu::arm::decode(word,LIB_BASE), crate::cpu::inst::Inst::Invalid(w) if w==word));
        }
    }
    println!("PASS A32 byte/bit reversal rejects PC operands");
    // Empty or wrapped lists, excessive D counts, unsupported legacy
    // odd-length extended transfers and scalar-pair register overflow.
    for op in [0xecb00a00,0xecf0fa02,0xecf0fb04,0xecb00b22,0xecb00b03,0xec510a3f] {
        assert!(matches!(decode(op,0),Inst::Invalid(word) if word==op),"unexpected A32 VFP {op:08x}");
        assert!(matches!(crate::cpu::thumb::decode((op>>16) as u16,op as u16,0,false).0,Inst::Invalid(_)),
                "unexpected T32 VFP {op:08x}");
    }
    for op in [0xf2c00050,0xf4410acd,0xf4420ac3] {
        assert!(matches!(decode(op,0), Inst::Neon(_)));
    }
    // Odd Q, VMVN, VORR, explicit alignment, VST4, PC base and D-list overrun.
    for op in [0xf2c01050,0xf2c00070,0xf2c00150,0xf4410add,0xf441008d,0xf44f0acd,0xf441fa8d,0xf441d28d] {
        assert!(matches!(decode(op,0), Inst::Invalid(word) if word==op));
        let tw=(if op>>24==0xf2 {0xef000000} else {0xf9000000}) | (op&0xffffff);
        assert!(matches!(crate::cpu::thumb::decode((tw>>16) as u16,tw as u16,0,false).0,
            Inst::Invalid(word) if word==tw));
    }
    assert!(matches!(decode(0xfa000000,0), Inst::BlxImm{..}));
    use crate::cpu::inst::{Addr,MulL};
    assert!(matches!(decode(0xe1630c83,0),Inst::SmulXY{rd:3,rn:3,rm:12,nt:false,mt:false,ra:15}));
    assert!(matches!(decode(0xe1032ce1,0),Inst::SmulXY{rd:3,rn:1,rm:12,nt:true,mt:true,ra:2}));
    assert!(matches!(decode(0xe7cf6412,0),Inst::Bfi{rd:6,rn:2,lsb:8,width:8}));
    assert!(matches!(decode(0xe7c7601f,0),Inst::Bfi{rd:6,rn:15,lsb:0,width:8}));
    assert!(matches!(decode(0xe7c06412,0),Inst::Invalid(_)));
    {
        use crate::cpu::{Cpu,inst::{Block,Decoded,COND_AL}};
        let mut cpu=Cpu::new();
        let mut mem=Memory::new();
        let block=|word|Block{arm:true,insts:vec![Decoded{inst:decode(word,0),pc:0,cond:COND_AL}],end:4};
        let p=LIB_BASE;
        neon_boundaries(&cpu,&mut mem);
        scalar_boundaries(&mut mem);
        division_instructions(&mut mem);
        // STRB r1,[r3,r2,ASR #20] with a negative offset. Address shifts must
        // preserve carry and write only the selected byte.
        cpu.r[1]=0x43;
        cpu.r[2]=0xaa000000;
        cpu.r[3]=p+0x560;
        cpu.c=true;
        mem.w32(p,0x11111111);
        cpu.exec_block(&mut mem,&block(0xe7c31a42));
        assert_eq!((cpu.r[3],mem.r32(p)),(p+0x560,0x11111143));
        assert!(cpu.fault.is_none() && cpu.c);
        // LSR #32 yields zero. RRX rotates carry into the high bit. ROR
        // rotates the least significant byte back to the bottom here.
        for (word,base,index) in [(0xe7c31022,p,0xffff_ffff),
                                  (0xe7c31062,p.wrapping_add(0x80000000),0),
                                  (0xe7c31462,p,0x100)]{
            cpu.r[3]=base;
            cpu.r[2]=index;
            mem.w32(p,0);
            cpu.exec_block(&mut mem,&block(word));
            assert_eq!(mem.r32(p),if word==0xe7c31462 {0x4300}else{0x43});
            assert!(cpu.fault.is_none() && cpu.c);
        }
        println!("PASS A32 STRB with ASR, LSR, RRX, ROR and preserved carry");
        mem.w32(p,0x12345678);
        cpu.r[5]=p;
        cpu.r[6]=0x77665544;
        cpu.exec_block(&mut mem,&block(0xe1053096));
        assert_eq!((cpu.r[3],mem.r32(p)),(0x12345678,0x77665544));
        cpu.r[5]+=1;
        cpu.exec_block(&mut mem,&block(0xe1456096));
        assert_eq!((cpu.r[6],mem.r32(p)),(0x55,0x77664444));
        cpu.exec_block(&mut mem,&block(0xe1053096));
        assert!(cpu.fault.is_some());
        assert!(matches!(decode(0xe1055096,0),Inst::Invalid(_)));
        println!("PASS A32 SWP, SWPB, overlap and alignment");
    }
    assert!(matches!(decode(0xe7e71452,0),Inst::Bfx{signed:false,rd:1,rn:2,lsb:8,width:8}));
    assert!(matches!(decode(0xe7a71452,0),Inst::Bfx{signed:true,rd:1,rn:2,lsb:8,width:8}));
    assert!(matches!(decode(0xe7ff1452,0),Inst::Invalid(_)));
    assert!(matches!(decode(0xe6e23073,0),Inst::Ext{k:crate::cpu::inst::ExtK::Uxtb,rd:3,rn:2,rm:3,rot:0}));
    assert!(matches!(decode(0xe6bf3873,0),Inst::Ext{k:crate::cpu::inst::ExtK::Sxth,rd:3,rn:15,rm:3,rot:16}));
    assert!(matches!(decode(0xe0d320d1,0),Inst::Ld{sz:crate::cpu::inst::Sz::Sb,rt:2,a:Addr::Imm{rn:3,off:1,pre:false,wb:true}}));
    assert!(matches!(decode(0xe19320f1,0),Inst::Ld{sz:crate::cpu::inst::Sz::Sh,rt:2,a:Addr::Reg{rn:3,rm:1,pre:true,wb:false,..}}));
    assert!(matches!(decode(0xeddf7a04,0x1000),Inst::VMem{load:true,dbl:false,vd:15,a:Addr::Lit(0x1018)}));
    assert!(matches!(decode(0xe0c30293,0),Inst::MulL{k:MulL::Smull,lo:0,hi:3,rn:3,rm:2}));
    assert!(matches!(decode(0xe0d30293,0),Inst::Invalid(_)));
    assert!(matches!(decode(0xe0000291,0),Inst::Mul{s:false,rd:0,rn:1,rm:2}));
    assert!(matches!(decode(0xe9840084,0),Inst::Stm{rn:4,list:0x84,wb:false,db:false,shifted:true}));
    assert!(matches!(decode(0xe8140084,0),Inst::Ldm{rn:4,list:0x84,wb:false,db:true,shifted:true}));
    assert!(matches!(decode(0xe0203291,0),Inst::Mla{sub:false,rd:0,ra:3,rn:1,rm:2}));
    let state=hle::State::new(&mut Memory::new());
    let mut names:Vec<_>=state.registry.keys().chain(state.data_syms.keys()).copied().collect();
    names.sort_unstable();names.dedup();
    std::fs::write("registry.txt",names.join("\n")).unwrap();
    println!("HLE names={} GL slots={}",names.len(),hle::gl::GL_FUNCS.len());
    let room=STATIC_BASE-LIB_BASE;
    assert!(check_segment(LIB_BASE,0,room,4).is_ok());
    assert!(check_segment(LIB_BASE,0,room+1,4).is_err());
    assert!(check_segment(LIB_BASE,u32::MAX,2,0).is_err());
    assert!(Roots::new("org.synthetic.one","/data/").is_err());
    assert!(Roots::new("org.synthetic.one","/sdcard/../").is_err());
    for name in ["arm","thumb","missing","oversize"]{
        let bytes=std::fs::read(format!("{name}.so")).unwrap();
        for jit in [false,true]{
            let seen=Rc::new(Seen::default());
            let roots=Roots::new("org.synthetic.one","/sdcard/vendor/title/").unwrap();
            let result=Direct::load(&bytes,roots,Box::new(Host(seen.clone())),jit);
            if name=="missing"||name=="oversize"{
                let msg=result.err().expect("invalid library accepted");
                assert!(msg.contains(if name=="missing"{"absent_import"}else{"PT_LOAD"}),"{msg}");
                println!("PASS rejected {name} jit={jit} {msg}");continue;
            }
            let mut runtime=result.unwrap();
            if !jit {
                fetch_boundaries(&mut runtime.emu);
                thumb_predicate_cases(&mut runtime.emu);
            }
            zero_guest_budget(&mut runtime.emu,jit);
            let saved_pc=runtime.emu.cpu.pc;
            for pc in [0,crate::mem::THUNK_BASE-4] {
                runtime.emu.cpu.pc=pc;
                let before=runtime.emu.icount;
                assert!(matches!(runtime.emu.run_slice(1),crate::Stop::Fault(s)
                    if s.contains("guest PC below code range")));
                assert_eq!(runtime.emu.icount,before);
            }
            runtime.emu.cpu.pc=saved_pc;
            if !jit {
                store_source_cases(&mut runtime.emu);
                // Synthetic ARM BLX r0 to address zero must fail in the same
                // slice, even if the instruction budget has just expired.
                let e=&mut runtime.emu;
                let saved=e.cpu.clone();
                let site=crate::mem::STACK_BASE+4096;
                let word=e.mem.r32(site);
                e.mem.w32(site,0xe12fff30);
                e.cpu.pc=site;
                e.cpu.thumb=false;
                e.cpu.r[0]=0;
                assert!(matches!(e.run_slice(1),crate::Stop::Fault(s)
                    if s.contains("null=true after ARM indirect call")));
                // LDR pc,[r0] with a zero word in a separate stack slot.
                let data=site+64;
                let old=e.mem.r32(data);
                let prev=e.mem.r32(site+4);
                e.mem.w32(data,0);
                e.mem.w32(site+4,0xe590f000);
                e.cpu.pc=site+4;
                e.cpu.r[0]=data;
                assert!(matches!(e.run_slice(1),crate::Stop::Fault(s)
                    if s.contains("null=true after ARM load into PC source=stack zero_word=true")));
                // Distinguish the original base from the effective address and writeback.
                let low=[e.mem.r32(0),e.mem.r32(4)];
                e.mem.w32(0,0);
                e.mem.w32(4,0);
                for (offset,op,base,after,detail) in [
                    (8,0xe590f004,0,0,"mode=imm-pre base_zero=true address_zero=false"), // [r0,#4]
                    (12,0xe710f001,4,4,"mode=reg-pre base_zero=false address_zero=true"), // [r0,-r1]
                    (16,0xe490f004,0,4,"mode=imm-post base_zero=true address_zero=true"), // [r0],#4
                ] {
                    let pc=site+offset;
                    let saved_word=e.mem.r32(pc);
                    e.mem.w32(pc,op);
                    e.cpu=saved.clone();
                    e.cpu.pc=pc;
                    e.cpu.thumb=false;
                    e.cpu.r[0]=base;
                    e.cpu.r[1]=4;
                    assert!(matches!(e.run_slice(1),crate::Stop::Fault(s)
                        if s.contains("null=true after ARM load into PC source=low zero_word=true")
                            && s.contains(detail)),"{detail}");
                    assert_eq!((e.cpu.r[0],e.cpu.r[1]),(after,4),"{detail}");
                    e.mem.w32(pc,saved_word);
                }
                // LDR r0,[r0] then LDR pc,[r0,#4]. The base of the
                // second load is zero in all cases, but the first read may
                // be from a live stack slot, address zero or unconfirmed.
                for (offset,op,ptr,detail) in [
                    (20,0xe5900000,data,"base_from=load-at-base base_source=stack parent_from=block-entry"),
                    (28,0xe5900000,0,"base_from=load-at-base base_source=zero parent_from=block-entry"),
                    (36,0x15900000,0,"base_from=unknown"),
                ] {
                    let pc=site+offset;
                    let pair=[e.mem.r32(pc),e.mem.r32(pc+4)];
                    e.mem.w32(pc,op);
                    e.mem.w32(pc+4,0xe590f004);
                    e.cpu=saved.clone();
                    e.cpu.pc=pc;
                    e.cpu.thumb=false;
                    e.cpu.z=true; // skip the conditional LDRNE
                    e.cpu.r[0]=ptr;
                    assert!(matches!(e.run_slice(2),crate::Stop::Fault(s)
                        if s.contains("mode=imm-pre base_zero=true address_zero=false")
                            && s.contains(detail)),"{detail}");
                    e.mem.w32(pc,pair[0]);
                    e.mem.w32(pc+4,pair[1]);
                }
                // All three loads reuse r0. The last two use zero bases,
                // yet the original pointer was read from a stack field.
                let pc=site+44;
                let prior=[e.mem.r32(pc),e.mem.r32(pc+4),e.mem.r32(pc+8)];
                e.mem.w32(pc,0xe5900004);
                e.mem.w32(pc+4,0xe5900000);
                e.mem.w32(pc+8,0xe590f004);
                e.cpu=saved.clone();
                e.cpu.pc=pc;
                e.cpu.thumb=false;
                e.cpu.r[0]=data-4;
                assert!(matches!(e.run_slice(3),crate::Stop::Fault(s)
                    if s.contains("base_from=load-at-base base_source=zero parent_from=offset-load parent_source=stack")));
                // The very same code must classify a four-byte heap read
                // relative to the requested length, including a recycled slot.
                let mut field=e.hle.heap.malloc(&mut e.mem,8);
                assert_ne!(field,0);
                e.mem.w32(field+4,0);
                for status in ["live","freed","crossing"] {
                    if status=="freed" {assert!(e.hle.heap.free(&mut e.mem,field));}
                    if status=="crossing" {
                        let recycled=e.hle.heap.malloc(&mut e.mem,7);
                        assert_eq!(recycled,field);
                        field=recycled;
                    }
                    e.cpu=saved.clone();
                    e.cpu.pc=pc;
                    e.cpu.thumb=false;
                    e.cpu.r[0]=field;
                    assert!(matches!(e.run_slice(3),crate::Stop::Fault(s)
                        if s.contains(&format!("parent_source=heap parent_field={status}"))));
                    assert!(e.cpu.heap_read.is_none());
                }
                assert!(e.hle.heap.free(&mut e.mem,field));
                // ARM STR r1,[r0,#4] supplies zero to the same three-load
                // sequence. The final report must distinguish it from fill.
                e.mem.watch_frame(28);
                e.hle.heap.mark_epoch(2,28);
                e.mem.write_epoch(28);
                let watched=e.hle.heap.malloc(&mut e.mem,8);
                assert_ne!(watched,0);
                e.mem.fill(watched,0,8);
                let chain=site+80;
                let before=[e.mem.r32(chain),e.mem.r32(chain+4),e.mem.r32(chain+8),e.mem.r32(chain+12)];
                for (i,op) in [0xe5801004,0xe5900004,0xe5900000,0xe590f004].into_iter().enumerate(){
                    e.mem.w32(chain+4*i as u32,op);
                }
                e.mem.write_epoch(120);
                e.cpu=saved.clone();
                e.cpu.pc=chain;
                e.cpu.thumb=false;
                e.cpu.r[0]=watched;
                e.cpu.r[1]=0;
                assert!(matches!(e.run_slice(4),crate::Stop::Fault(s)
                    if s.contains("field_writes=zero-only write_kind=scalar+fill last_write=arm-store last_frame=120")));
                assert_eq!(e.mem.store_origin,0);
                for (i,op) in before.into_iter().enumerate(){e.mem.w32(chain+4*i as u32,op)}
                assert!(e.hle.heap.free(&mut e.mem,watched));
                e.mem.stop_watching();
                e.hle.heap.mark_epoch(0,0);
                e.mem.w32(pc,prior[0]);
                e.mem.w32(pc+4,prior[1]);
                e.mem.w32(pc+8,prior[2]);
                e.mem.w32(0,low[0]);
                e.mem.w32(4,low[1]);
                e.mem.w32(data,old);
                e.mem.w32(site+4,prev);
                e.mem.w32(site,word);
                e.cpu=saved;
            }
            numeric_cases(&mut runtime.emu);
            if !jit && name=="arm" {division_policy(&mut runtime.emu);}
            wide_bounds(&mut runtime.emu);
            if !jit {multiple_boundaries(&mut runtime.emu);}
            assert!(runtime.emu.lib.size>0x700000);
            runtime.emu.run_init_array().unwrap();
            runtime.begin_frame();
            if !jit {exclusive_boundaries(&mut runtime.emu);}
            let line=runtime.emu.call_export("compat_long_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} long_probe.h:{line}");
            println!("PASS {name} jit={jit} 32-bit long ranges, bases, errno and end pointer");
            let line=runtime.emu.call_export("compat_float_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} float_probe.h:{line}");
            println!("PASS {name} jit={jit} strtod, atof and sscanf range, rounding and consumed bytes");
            let line=runtime.emu.call_export("compat_scan_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} scan_probe.h:{line}");
            println!("PASS {name} jit={jit} fscanf assignments, positions, pushback, mismatch, EOF and bad streams");
            let line=runtime.emu.call_export("compat_print_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} print_probe.h:{line}");
            println!("PASS {name} jit={jit} snprintf and vsnprintf truncation, variadic alignment and numeric formatting");
            let line=runtime.emu.call_export("compat_print_limits_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} print_probe.h:{line}");
            println!("PASS {name} jit={jit} formatted output limits, guest spans, wide buffers and file errors");
            let line=runtime.emu.call_export("compat_print_roundtrip_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} print_probe.h:{line}");
            println!("PASS {name} jit={jit} 4094 bit-exact hex and decimal print/parse round trips");
            let line=runtime.emu.call_export("compat_sort_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} sort_probe.h:{line}");
            println!("PASS {name} jit={jit} qsort live pointers, odd stride, duplicate keys and nested ARM/Thumb callbacks");
            sort_cases(&mut runtime.emu);
            for op in 0..5 {
                let line=runtime.emu.call_export("compat_jump_probe",&[op]).unwrap();
                assert_eq!(line,0,"{name} jit={jit} jump_probe.h:{line} op={op}");
                assert_eq!((runtime.emu.hle.callback_depth,runtime.emu.hle.sort_bytes),(0,0));
                assert!(runtime.emu.hle.callback_frames.jump_to.is_none());
            }
            println!("PASS {name} jit={jit} setjmp, longjmp and exits across one or two sort callbacks");
            println!("PASS {name} jit={jit} jump restores SP, R4-R11, D8-D15 and FPSCR rounding controls");
            jump_cases(&mut runtime.emu);
            let line=runtime.emu.call_export("compat_integer_div_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} integer_div_probe.h:{line}");
            println!("PASS {name} jit={jit} SDIV and UDIV signed, unsigned, overlap and edge inputs");
            let line=runtime.emu.call_export("compat_aeabi_div_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} aeabi_div_probe.h:{line}");
            println!("PASS {name} jit={jit} six AEABI division imports, 17 quotient and remainder vectors");
            let line=runtime.emu.call_export("compat_scalar_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} scalar_probe.h:{line}");
            println!("PASS {name} jit={jit} scalar unaligned loads, sign extension and writeback");
            let line=runtime.emu.call_export("compat_multiple_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} multiple_probe.h:{line}");
            println!("PASS {name} jit={jit} integer multiple order, writeback and adjacent guards");
            let line=runtime.emu.call_export("compat_exclusive_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} exclusive_probe.h:{line}");
            println!("PASS {name} jit={jit} exclusive byte, halfword, word, doubleword, CLREX, changed values and adjacent stores");
            let line=runtime.emu.call_export("compat_neon_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} neon_probe.h:{line}");
            println!("PASS {name} jit={jit} NEON fill, unaligned copy, writeback and guard bytes");
            let line=runtime.emu.call_export("compat_vfp_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} vfp_probe.h:{line}");
            println!("PASS {name} jit={jit} VFP D31 and S31, addressing modes and register aliasing");
            let before=seen.clock_ms.get();
            let guard=|e:&crate::Emu| [0,4,8,crate::mem::GUEST_SIZE as u32-4].map(|a|e.mem.r32(a));
            let saved_words=guard(&runtime.emu);
            for which in [0,1,2,3,4,6,7,8,5] {
                let line=runtime.emu.call_export("compat_time_case",&[which]).unwrap();
                assert_eq!(line,0,"{name} jit={jit} time case {which} failed at time_probe.h:{line}");
                let delta=seen.clock_ms.get()-before;
                if which!=5 {
                    assert_eq!(delta,0.0);
                    assert_eq!(guard(&runtime.emu),saved_words,"time case {which} modified a guard word");
                }
                else {assert!((delta-2124.999999).abs()<1e-7,"clock delta {delta}");}
            }
            println!("PASS {name} jit={jit} ARM32 time bounds, UTC calendar and exact synthetic sleep deadline");
            crate::mem::mark_probe(|m|*m=Default::default());
            let value=runtime.emu.call_export("compat_probe",&[17]).unwrap();
            assert_eq!(value,118);assert!(seen.saved.get()&&seen.read.get()&&seen.gl.get()==2);
            assert_eq!(runtime.emu.call_export("numeric_probe",&[(-17i32) as u32]).unwrap(),1);
            let line=runtime.emu.call_export("bionic_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} failed at bionic.c:{line}");
            assert_eq!(seen.logs.get(),3);
            crate::mem::mark_probe(|m|m.io.check_fixture());
            for probe in ["aux_probe","cond_probe","read_fault_probe"] {
                let line=runtime.emu.call_export(probe,&[]).unwrap();
                assert_eq!(line,0,"{name} jit={jit} {probe} failed at posix_probe.c:{line}");
            }
            let expected:[&[u64];FAULT_FILES.len()]=[&[0,2,4],&[0,0],&[0,0],&[0,2,0],&[0,2,0],
                &[0,2,0],&[0,FIRST_CHUNK,FIRST_CHUNK+2,FIRST_CHUNK],&[0,1,0,0],
                &[0,0],&[0,2,0],&[0,2,0],&[0,2,4]];
            for (i,calls) in seen.fault_reads.borrow().iter().enumerate() {
                assert_eq!(calls.as_slice(),expected[i],"{name} jit={jit} {}",FAULT_FILES[i]);
            }
            println!("PASS {name} jit={jit} VFS positive short reads, cache reuse, EIO and retry after failed read/fread/mmap/fscanf");
            let line=runtime.emu.call_export("stdio_bounds_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} stdio_bounds_probe failed at posix_probe.c:{line}");
            println!("PASS {name} jit={jit} stdio item overflow, partial EOF, direction errors and write bounds");
            let line=runtime.emu.call_export("shared_stream_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} shared_stream_probe failed at posix_probe.c:{line}");
            assert_eq!(seen.shared_stores.get(),1);
            println!("PASS {name} jit={jit} shared raw fd and stream, append, exclusive open, metadata under EMFILE, single store");
            let env = runtime.emu.hle.jni.env;
            let line=runtime.emu.call_export("jni_probe",&[env]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} JNI failed at posix_probe.c:{line}");
            println!("PASS {name} jit={jit} JNI pending exception identity, message, thread isolation and reattach");
            slice_exclusive(&mut runtime.emu,name,jit);
            let start=runtime.emu.hle.threads.list.len();
            let mutex=runtime.emu.call_export("compat_mutex_probe",&[]).unwrap();
            assert_eq!(mutex,0,"{name} jit={jit} mutex_probe.h:{mutex}");
            let mutex_workers=&runtime.emu.hle.threads.list[start..];
            assert_eq!(mutex_workers.len(),2);
            assert!(mutex_workers.iter().all(|t|t.state==hle::thread::TState::Done));
            println!("PASS {name} jit={jit} mutex attributes, owner checks, recursion limits and busy destroy");
            for op in 1..=4 {
                let line=runtime.emu.call_export("compat_guard_probe",&[op]).unwrap();
                assert_eq!(line,0,"{name} jit={jit} C++ static guard op {op}: {line}");
            }
            println!("PASS {name} jit={jit} C++ static guard ownership, abort/retry and ARM completion bit");
            for op in 0..=1 {
                let line=runtime.emu.call_export("compat_once_probe",&[op]).unwrap();
                assert_eq!(line,0,"{name} jit={jit} pthread_once case {op}: {line}");
            }
            println!("PASS {name} jit={jit} pthread_once nested init, waiting and owner exit");
            let line=runtime.emu.call_export("compat_reorder_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} reversal probe line {line}");
            println!("PASS {name} jit={jit} byte and bit reversal");
            let line=runtime.emu.call_export("compat_seek_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} invalid seek probe line {line}");
            println!("PASS {name} jit={jit} invalid seek errno, offset overflow and retained stream state");
            for op in 1..=2 {
                let code=runtime.emu.call_export("compat_exit_probe",&[op]).unwrap();
                assert_eq!(code,0,"{name} jit={jit} finalization case {op}: {code}");
            }
            println!("PASS {name} jit={jit} C++ finalizers, filtering, reentry and interleaving");
            let line=runtime.emu.call_export("compat_calloc_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} calloc probe line {line}");
            println!("PASS {name} jit={jit} calloc zeroing, overflow and guest ENOMEM");
            let line=runtime.emu.call_export("compat_alloc_errno_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} allocation errno probe line {line}");
            println!("PASS {name} jit={jit} allocation errno, retained data and posix_memalign return contract");
            let start=runtime.emu.hle.threads.list.len();
            let line=runtime.emu.call_export("compat_tls_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} tls_probe.h:{line}");
            let threads=&runtime.emu.hle.threads.list[start..];
            assert_eq!(threads.len(),9);
            assert!(threads.iter().all(|t|t.tls.is_empty() && t.state==hle::thread::TState::Done));
            println!("PASS {name} jit={jit} TLS destructors, explicit exit, key deletion, yield and four-pass limit");
            let start=runtime.emu.hle.threads.list.len();
            assert_eq!(runtime.emu.call_export("compat_tls_pair",&[0]).unwrap(),0);
            let saved=(runtime.emu.cpu.pc,runtime.emu.cpu.r);
            let mut slices=0;
            for _ in 0..512 {
                if runtime.emu.hle.threads.list[start..].iter().all(|t|t.state==hle::thread::TState::Done) {break}
                hle::thread::run_background(&mut runtime.emu,8).unwrap();
                assert_eq!(runtime.emu.hle.threads.cur,0);
                assert_eq!((runtime.emu.cpu.pc,runtime.emu.cpu.r),saved);
                slices+=1;
            }
            let pair=&runtime.emu.hle.threads.list[start..];
            assert_eq!(pair.len(),2);
            assert!(slices>1 && pair.iter().all(|t|t.state==hle::thread::TState::Done && t.tls.is_empty()));
            let line=runtime.emu.call_export("compat_tls_pair",&[1]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} TLS pair tls_probe.h:{line}");
            println!("PASS {name} jit={jit} TLS cleanup on two workers, {slices} short background slices");
            if !jit {
                use crate::hle::thread::run_background;
                let e=&mut runtime.emu;
                assert_eq!(e.call_export("compat_worker_start",&[]).unwrap(),0);
                // The worker's 20 ms delay is relative to the current clock.
                let start_ms=seen.clock_ms.get();
                assert!(crate::pcm::defer_worker(e,20_000).is_none());
                let saved=e.cpu.clone();
                let worker=e.hle.threads.list.len()-1;
                e.hle.threads.cur=worker;
                for thumb in [0,1] {
                    e.cpu.r[0]=3528;
                    e.cpu.r[14]=0x100000|thumb;
                    assert!(crate::pcm::defer_worker(e,0).is_none());
                    assert!(matches!(crate::pcm::defer_worker(e,20_000),Some(crate::hle::Flow::Block)));
                    assert_eq!((e.cpu.r[0],e.cpu.pc,e.cpu.thumb),(3528,0x100000,thumb!=0));
                    assert_eq!(e.hle.threads.list[worker].state,crate::hle::thread::TState::Sleeping(start_ms+20.));
                    assert_eq!(seen.clock_ms.get(),start_ms);
                    e.hle.threads.list[worker].state=crate::hle::thread::TState::Ready;
                }
                e.cpu=saved;
                e.hle.threads.cur=0;
                for _ in 0..3 {assert_eq!(e.call_export("compat_worker_poll",&[]).unwrap(),0)}
                run_background(e,0).unwrap();
                assert_eq!(e.call_export("compat_worker_poll",&[]).unwrap(),0);
                let context=e.cpu.clone();
                let target=e.hle.scratch+256;
                let value=e.mem.r32(target);
                exclusive_step(e,LOAD_WORD,target,0);
                run_background(e,0).unwrap();
                assert_eq!(exclusive_step(e,STORE_WORD,target,value),0);
                exclusive_step(e,LOAD_WORD,target,0);
                let switches=e.hle.threads.switches;
                let regs=e.cpu.r;
                let pc=e.cpu.pc;
                let before=e.icount;
                run_background(e,4096).unwrap();
                assert_eq!((e.hle.threads.cur,e.cpu.pc,e.cpu.r),(0,pc,regs));
                assert!(e.icount>before && e.icount-before<=4096);
                assert!(e.hle.threads.switches>switches);
                assert_eq!(exclusive_step(e,STORE_WORD,target,!value),1);
                assert_eq!(e.mem.r32(target),value);
                e.cpu=context;
                println!("PASS {name} exclusive reservation cleared on worker switch, preserved on zero budget");
                assert_eq!(e.call_export("compat_worker_poll",&[]).unwrap(),1);
                // Two very small budgets must not both be handed to the
                // first worker. Execution stops at a basic-block boundary.
                let start=e.hle.threads.list.len();
                for _ in 0..2 {assert_eq!(e.call_export("compat_worker_start",&[]).unwrap(),0)}
                for i in start..start+2 {
                    let pc=e.hle.threads.list[i].ctx.as_ref().unwrap().pc;
                    run_background(e,1).unwrap();
                    assert_eq!(e.hle.threads.cur,0);
                    assert_ne!(e.hle.threads.list[i].ctx.as_ref().unwrap().pc,pc);
                }
                run_background(e,4096).unwrap();
                let elapsed=e.call_export("compat_sleep_probe",&[]).unwrap();
                assert!((19_999..=20_001).contains(&elapsed),"guest sleep {elapsed} us");
                println!("PASS {name} joined sleeping worker elapsed={elapsed} us");
                // An invalid return from a synthetic worker propagates
                // failure and still gives control back to the main CPU.
                assert_eq!(e.call_export("compat_worker_start",&[]).unwrap(),0);
                e.hle.threads.list.last_mut().unwrap().ctx.as_mut().unwrap().pc=crate::mem::RETURN_MAGIC;
                let pc=e.cpu.pc;
                assert!(run_background(e,4096).unwrap_err().contains("background thread returned"));
                assert_eq!((e.hle.threads.cur,e.cpu.pc),(0,pc));
                println!("PASS {name} short calls leave worker pending, idle budget completes it");
            }
            println!("PASS {name} jit={jit} span={:x} result={value} VFS save glClear glFlush AEABI Bionic EXIDX cond JNI",runtime.emu.lib.size);
        }
    }
}
