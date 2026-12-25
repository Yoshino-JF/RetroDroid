// Diagnostic only. Look backwards from an operand producer, not the fault.
// No guest address or operand is retained in the resulting classification.
fn condition_name(cond:u8)->&'static str {
    ["eq","ne","cs","cc","mi","pl","vs","vc","hi","ls","ge","lt","gt","le"]
        .get(cond as usize).copied().unwrap_or("unknown")
}

fn flag_writer(b:&Block,pos:usize,mask:u128)->Result<usize,&'static str> {
    if pos>128 {return Err("unknown-condition-limit")}
    for (i,prev) in b.insts[..pos].iter().enumerate().rev() {
        if mask&(1u128<<i)!=0 {continue}
        match prev.inst {
            Inst::Nop|Inst::Alu{s:false,..}|Inst::Ld{..}|Inst::St{..}
                |Inst::Stm{..}|Inst::Ldm{..}|Inst::Movt{..}=>continue,
            Inst::Alu{s:true,..}=>return Ok(i),
            _=>return Err("unknown"),
        }
    }
    Err("block-entry")
}

fn producer_kind(inst:Inst)->&'static str {
    match inst {
        Inst::Ld{sz:Sz::B|Sz::Sb,..}=>"load-byte",
        Inst::Ld{sz:Sz::H|Sz::Sh,..}=>"load-half",
        Inst::Ld{sz:Sz::W,..}=>"load-word",
        Inst::Alu{op:Alu::Mvn,op2:Op2::Imm(_)|Op2::ImmC(..),..}=>"not-immediate",
        Inst::Alu{op:Alu::Mvn,..}=>"not-register",
        Inst::Alu{op:Alu::Sub|Alu::Rsb|Alu::Sbc|Alu::Rsc,..}=>"subtract",
        Inst::Alu{op:Alu::Add,op2:Op2::Imm(_)|Op2::ImmC(..),rd,rn,..} if rd==rn=>"add-in-place",
        Inst::Alu{op:Alu::Add,op2:Op2::Imm(_)|Op2::ImmC(..),..}=>"add-immediate",
        Inst::Alu{op:Alu::Add|Alu::Adc,..}=>"add",
        Inst::Alu{op:Alu::Mov,..}=>"shift",
        Inst::Alu{..}=>"logical",
        _=>"unknown",
    }
}

fn branch_path(blocks:&[Block],history:&crate::mem::BlockHistory,at:usize)->crate::mem::BranchPath {
    let mut path=crate::mem::BranchPath{
        branch:if history.len()==crate::mem::BLOCK_LIMIT {"window-limit"}else{"boundary"},
        repeat:"unknown",incoming:"unknown",inner:None,
        check:crate::mem::BranchCheck{test:"unknown",flags:"unknown",left:"unknown",right:"unknown",read:None,outcomes:"unknown",field:None,run:None},
    };
    // Traverse only ordinary unconditional edges. A call, return, indirect
    // transfer or unsupported conditional must not borrow an older test.
    for k in (0..at).rev() {
        let (idx,_,edge,..)=history[k];
        let Some(b)=blocks.get(idx) else{path.branch="unknown";break};
        let Some(last)=b.insts.last() else{path.branch="unknown";break};
        let direction=zero_incoming(blocks,history,k+1);
        path.branch=match direction {
            "conditional-taken"=>"taken",
            "conditional-fallthrough"=>"fallthrough",
            "branch" if last.cond==COND_AL=>continue,
            "fallthrough" if !matches!(last.inst,Inst::Cbz{..}|Inst::Bx{..}|Inst::Bl{..}
                |Inst::BlxReg{..}|Inst::BlxImm{..}|Inst::Tb{..})=>continue,
            _=>{path.branch=if edge=="fallthrough" {"unknown"}else{direction};break},
        };
        path.check=branch_check(blocks,history,k,b,last);
        path.incoming=zero_incoming(blocks,history,k);
        path.repeat="unseen";
        // A branch can be reached from two different block starts. Match
        // its instruction and mode, not just the cache slot or destination.
        for earlier in (0..k).rev() {
            let Some(prev)=blocks.get(history[earlier].0) else{path.repeat="unknown";break};
            let Some(tail)=prev.insts.last() else{continue};
            if b.arm!=prev.arm || last.pc!=tail.pc {continue}
            let prior=zero_incoming(blocks,history,earlier+1);
            path.repeat=if last.cond!=tail.cond || !matches!(prior,"conditional-taken"|"conditional-fallthrough") {
                "unknown"
            }else if direction==prior {"same"}else{"opposite"};
            // Only an adjacent conditional edge strictly between the two
            // visits can be called the inner check. Do not cross a call.
            if path.repeat!="unknown" && k>earlier+1 &&
                matches!(path.incoming,"conditional-taken"|"conditional-fallthrough") {
                if let Some(inner)=blocks.get(history[k-1].0) {
                    if let Some(term)=inner.insts.last() {
                        let mut c=branch_check(blocks,history,k-1,inner,term);
                        c.outcomes="once";
                        for j in (0..k-1).rev() {
                            let Some(old)=blocks.get(history[j].0) else{c.outcomes="unknown";break};
                            let Some(t)=old.insts.last() else{continue};
                            if old.arm!=inner.arm || t.pc!=term.pc {continue}
                            let prior=zero_incoming(blocks,history,j+1);
                            if t.cond!=term.cond || !matches!(prior,"conditional-taken"|"conditional-fallthrough") {
                                c.outcomes="unknown";break
                            }
                            if prior!=path.incoming {c.outcomes="mixed";break}
                            c.outcomes="same"
                        }
                        c.run=index_run(blocks,history,k-1,inner,term,&c);
                        path.inner=Some(c);
                    }
                }
            }
            break
        }
        break
    }
    path
}

fn branch_check(blocks:&[Block],history:&crate::mem::BlockHistory,k:usize,b:&Block,last:&Decoded)->crate::mem::BranchCheck {
    let mut check=crate::mem::BranchCheck{test:condition_name(last.cond),flags:"unknown",left:"unknown",right:"unknown",read:None,outcomes:"unknown",field:None,run:None};
    let mask=history[k].1;
    let i=match flag_writer(b,b.insts.len()-1,mask) {
        Err(reason)=>{check.flags=reason;return check},
        Ok(i)=>i,
    };
    let Inst::Alu{op,rn,op2,..}=b.insts[i].inst else{return check};
    check.flags=match op {
        Alu::Cmp=>"cmp",Alu::Cmn=>"cmn",Alu::Tst=>"tst",Alu::Teq=>"teq",
        Alu::Sub=>"subs",Alu::Add=>"adds",Alu::Mov=>"movs",_=>"alu",
    };
    let input=|mut r:u8,mut detail:Option<&mut crate::mem::BranchCheck>| {
        let mut scan=|b:&Block,end,r:&mut u8,m,block:usize| {
            let mut tmp=ZeroScan{producer:None,skipped:"none"};
            let kind=register_source(b,end,r,m,&mut tmp);
            if let Some(i)=tmp.producer.filter(|_|matches!(kind,"alu"|"load")) {
                if let Inst::Ld{a,..}=b.insts[i].inst {
                    let area=history[block].5.areas.get(i).and_then(|n|n.checked_sub(1))
                        .map(|n|AREAS[n as usize]).unwrap_or("unknown");
                    let mode=match a {
                        Addr::Lit(_)=>"literal",
                        Addr::Imm{pre:false,..}|Addr::Reg{pre:false,..}=>"post",
                        Addr::Imm{off:0,..}=>"base",
                        Addr::Imm{..}=>"offset",
                        Addr::Reg{..}=>"indexed",
                    };
                    if let Some(c)=detail.as_deref_mut() {
                        c.read=Some((area,mode));
                        if let Some((pos,field))=history[block].5.indexed {
                            if i==pos {c.field=Some(field)}
                        }
                    }
                }
                return producer_kind(b.insts[i].inst)
            }
            kind
        };
        let local=scan(b,i,&mut r,mask,k);
        if local!="block-entry" {return local}
        let prev=trace_origin(blocks,history,k,r,scan);
        prev.saved_source.unwrap_or(prev.chain)
    };
    check.left=if matches!(op,Alu::Mov|Alu::Mvn) {"unused"}else{input(rn,Some(&mut check))};
    check.right=match op2 {
        Op2::Imm(0)|Op2::ImmC(0,_)=>"immediate-zero",
        Op2::Imm(_)|Op2::ImmC(..)=>"immediate",
        Op2::Reg(r)=>input(r,None),
        _=>"shifted",
    };
    check
}

// Summarize only consecutive visits to this check that consumed a word in
// the same live allocation. Repeated visits need not mean distinct words.
fn index_run(blocks:&[Block],history:&crate::mem::BlockHistory,k:usize,b:&Block,term:&Decoded,
             check:&crate::mem::BranchCheck)->Option<crate::mem::IndexRun> {
    let field=check.field?;
    let (serial,end,size)=field.position?;
    let mut first=end;
    let mut gap=None;
    let mut run=crate::mem::IndexRun{base:Default::default(),samples:1,zeros:0,nonzero:0,step:"single",coverage:"partial",
        before:field.visit.map(|v|v.1),follow:"unknown"};
    let count=|run:&mut crate::mem::IndexRun,f:crate::mem::IndexedField| {
        match f.writes.and_then(|w|w.observed_nonzero()) {
            Some(true)=>run.nonzero+=1,
            Some(false)=>run.zeros+=1,
            None=>(),
        }
    };
    count(&mut run,field);
    for j in (0..k).rev() {
        if run.samples>=64 {break}
        if !matches!(history[j].2,"branch"|"fallthrough") {break}
        let Some(old)=blocks.get(history[j].0) else{break};
        let Some(t)=old.insts.last() else{continue};
        if old.arm!=b.arm || t.pc!=term.pc {continue}
        if t.cond!=term.cond || !matches!(zero_incoming(blocks,history,j+1),
            "conditional-taken"|"conditional-fallthrough") {break}
        let previous=branch_check(blocks,history,j,old,t);
        if previous.flags!=check.flags || previous.read!=check.read {break}
        let Some(f)=previous.field else{break};
        let Some((id,offset,extent))=f.position else{break};
        if id!=serial || size!=extent {break}
        run.before=match (run.before,field.visit,f.visit) {
            (Some(prev),Some((site,_)),Some((prior,n))) if site==prior && n<prev=>Some(n),
            _=>break,
        };
        let step=if offset==first {"same"}else if offset+4==first {"next-word"}
            else if offset>first {"backward"}else if offset+4>first {"overlap"}
            else if *gap.get_or_insert(first-offset)==first-offset {"fixed-gap"}else{"mixed"};
        run.step=if run.samples==1 || step==run.step {step}else{"mixed"};
        run.samples+=1;
        count(&mut run,f);
        first=offset;
    }
    if first==0 && end+4==size && matches!(run.step,"single"|"next-word") {
        run.coverage="whole"
    }else if first==0 && run.step=="fixed-gap" && gap.and_then(|n|end.checked_add(n))==Some(size) {
        run.coverage="full-stride"
    }else if end+4==size {run.coverage="reaches-end"}
    else if first==0 {run.coverage="starts-at-base"}
    if matches!(run.coverage,"whole"|"full-stride") {
        run.base=index_base(blocks,history,field,run.before).unwrap_or_default();
        run.follow=repeat_path(blocks,history,field,&run).unwrap_or("unknown");
    }
    Some(run)
}

// The first sample, rather than the terminal one, can establish
// equivalence with the allocation base without storing register values.
fn index_base(blocks:&[Block],history:&crate::mem::BlockHistory,field:crate::mem::IndexedField,
              before:Option<u64>)->Option<crate::mem::IndexBase> {
    let (serial,_,size)=field.position?;
    let first=(field.visit?.0,before?);
    let k=history.iter().rposition(|v|v.5.indexed.is_some_and(|(_,f)|
        f.position==Some((serial,0,size)) && f.visit==Some(first)))?;
    let (idx,mask,_,_,_,reads)=history[k];
    let b=blocks.get(idx)?;
    let i=reads.indexed?.0;
    let Inst::Ld{a:Addr::Reg{rn,rm,pre:true,..},sz:Sz::W,..}=b.insts.get(i)?.inst else{return None};
    let mut base=crate::mem::IndexBase::default();
    let mut reg=match reads.equal {
        1=>{base.role="base";rn},
        2=>{base.role="index";rm},
        3=>{base.role="both";return Some(base)},
        _=>{base.role="neither";return Some(base)},
    };
    let mut scan=|blk:&Block,end,r:&mut u8,skip,at:usize|{
        let mut tmp=ZeroScan{producer:None,skipped:"none"};
        let kind=register_source(blk,end,r,skip,&mut tmp);
        if let Some(pos)=tmp.producer.filter(|_|matches!(kind,"load"|"multiple-load")) {
            if let Inst::Ld{sz:Sz::W,rt,..}=blk.insts[pos].inst {
                base.load=Some((history[at].4,pos,rt));
                base.area=history[at].5.areas.get(pos).and_then(|n|n.checked_sub(1))
                    .map(|n|AREAS[n as usize]).unwrap_or("unknown");
            }else if let Inst::Ldm{list,..}=blk.insts[pos].inst {
                base.load=Some((history[at].4,pos,*r));
                let lower=(1u32<<*r)-1;
                base.adjacent=(u32::from(list)&lower!=0,u32::from(list)>>(1+*r)!=0);
            }
        }
        kind
    };
    let local=scan(b,i,&mut reg,mask,k);
    base.kind=if local=="block-entry" {
        let prev=trace_origin(blocks,history,k,reg,scan);
        prev.saved_source.unwrap_or(prev.chain)
    }else{local};
    Some(base)
}

// Does another visit to the same word sequence occur before this store?
// Require consecutive per-site samples and matching relative positions.
// The comparison stops at the first observed return-like transfer. It
// cannot establish an ABI return value or the purpose of either lookup.
fn repeat_path(blocks:&[Block],history:&crate::mem::BlockHistory,field:crate::mem::IndexedField,
               run:&crate::mem::IndexRun)->Option<&'static str> {
    let (id,_,size)=field.position?;
    let (site,n)=field.visit?;
    let stride=size.checked_div(run.samples as u32)?;
    let mut last=None;
    let mut seen=0usize;
    for (k,entry) in history.iter().enumerate() {
        let Some((_,f))=entry.5.indexed else{continue};
        let (Some((serial,off,len)),Some((pc,ordinal)))=(f.position,f.visit) else{continue};
        if (id,size,site)!=(serial,len,pc) {continue}
        if ordinal==n {last=Some(k);continue}
        if ordinal<n {continue}
        let first=last?;
        if ordinal!=n+1+seen as u64 || off!=seen as u32*stride {return Some("different-span")}
        seen+=1;
        if seen!=run.samples {continue}
        for delta in 0..16 {
            let a=history.get(first+delta)?;
            let Some(b)=history.get(k+delta) else{return Some("same-span-short")};
            if a.0!=b.0 || a.1!=b.1 || a.2!=b.2 {return Some("same-span-different-path")}
            if blocks.get(a.0)?.insts.len()>128 {return Some("same-span-unknown")}
            if matches!(a.2,"stack-pc"|"bx-lr") {
                let Some(next)=history.get(k+delta+1) else{return Some("same-span-short")};
                return Some(if history.get(first+delta+1)?.0==next.0 {"same-exit-same-target"}else{"same-exit-other-target"})
            }
            if !matches!(a.2,"branch"|"fallthrough") {break}
        }
        return Some("same-span-unknown")
    }
    Some(if seen==0 {"none-observed"}else{"partial"})
}
