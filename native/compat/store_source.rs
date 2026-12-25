include!("branch_path.rs");
// Classify the register producer, before the executed store's own writeback
// and before narrowing to a byte or halfword. Never infer a loaded value.
fn store_source(blk:&Block,d:&Decoded,blocks:&[Block],history:&crate::mem::BlockHistory,skipped:u128,
                zero:&mut Option<crate::mem::ZeroPath>)
    -> (&'static str,Option<crate::mem::Origin>) {
    let Inst::St { rt, .. } = d.inst else {
        return ("unknown",None);
    };
    let mut reg=rt;
    let Some(pos)=blk.insts.iter().position(|x|x.pc==d.pc) else{return ("unknown",None)};
    let mut path=ZeroScan{producer:None,skipped:"none"};
    // Capture copies only when the reverse walk actually follows them.
    // The guard's independent register walk must not supply a candidate.
    let mut first=None;
    let mut relay=None;
    let mut moves=0usize;
    let mut scan=|b:&Block,end,reg:&mut u8,mask,at:usize| {
        let source=walk_source(b,end,reg,mask,&mut path,|i,rd,src|{
            if rd==src {return}
            moves+=1;
            if src==0 && (1..=12).contains(&rd) && at<history.len() {
                first=Some((at,i,rd,moves,relay));
            }
            let dest=match rd {0=>"result",1..=3=>"argument",4..=11=>"saved",_=>"other"};
            relay=Some((at,dest,b.insts[i].cond!=COND_AL));
        });
        if let Some(pos)=path.producer.filter(|_|source=="immediate-zero") {
            let conditional=b.insts[pos].cond!=COND_AL;
            *zero=Some(crate::mem::ZeroPath{
                predicate:if conditional {"conditional"}else{"always"},
                skipped:path.skipped,incoming:zero_incoming(blocks,history,at),
                guard:conditional.then(||zero_guard(b,pos,end,mask,|input| {
                    // Follow a comparison operand from this block's own
                    // entry. Do not recurse into guards on earlier zeros.
                    let mut tmp=ZeroScan{producer:None,skipped:"none"};
                    let mut alu=None;
                    let prev=trace_origin(blocks,history,at,input,|b,end,r,m,k| {
                        let kind=register_source(b,end,r,m,&mut tmp);
                        if let Some(i)=tmp.producer.filter(|_|kind=="alu") {
                            let d=&b.insts[i];
                            let op=producer_kind(d.inst);
                            let pred=if d.cond==COND_AL {"always"}else{"conditional"};
                            alu=Some(crate::mem::OperandAlu{op,pred,edge:zero_incoming(blocks,history,k),
                                path:branch_path(blocks,history,k)});
                        }
                        kind
                    });
                    (prev.saved_source.unwrap_or(prev.chain),alu)
                })),
            });
        }
        source
    };
    let source=scan(blk,pos,&mut reg,skipped,history.len());
    if source!="block-entry" {return (source,None)}
    let mut origin=trace_origin(blocks,history,history.len(),reg,scan);
    if let Some((pop,reg))=origin.pair {
        origin.copy=copy_stack(blk,blocks,history,pop,reg,&mut origin.copy_status);
        if let Some((at,i,rd,count,relay))=first {
            origin.trace_status="slot";
            let calls=history.range(at..).filter(|v|v.2=="branch-link").count();
            let returns=history.range(at..).filter(|v|matches!(v.2,"bx-lr"|"stack-pc")).count();
            let saved=history[pop].3.and_then(|r|history.iter().position(|v|v.4==r.saved_at.0));
            let distance=saved.and_then(|k|k.checked_sub(at+1));
            origin.trace_counts=[count,history.len()-at,calls,returns,distance.unwrap_or(0)];
            if let Some(slot)=saved.filter(|_|distance.is_some() && origin.pair_count==1 &&
                matches!(origin.copy_status,"confirmed"|"preserved"|"alias"|"other-copy")) {
                origin.trace_status="return";
                if let Some((total,open))=checked_calls(blk,blocks,history,at,history.len(),false) {
                    // An active callee can consume the register before
                    // returning. Do not claim its future return is known.
                    origin.trace_status=if open==0 {"confirmed"}else{"active-call"};
                    // A move in the current store block has no completed
                    // history entry yet. Its serial follows the last one.
                    let relay=relay.map(|(k,dest,conditional)|{
                        let serial=history.get(k).map_or_else(||history.back().unwrap().4+1,|v|v.4);
                        (serial,dest,conditional)
                    });
                    origin.trace=Some(crate::mem::CopyLink{instruction:(history[at].4,i,rd),relay,
                        restored:history[pop].4,nested:total.saturating_sub(1),saved:history[slot].4});
                }
            }
        }
    }
    (source,Some(origin))
}

// Require the call in the same block as the copy, the save in the
// callee's entry block and an intact return slot. Nested calls must
// return to their own continuation in the correct mode, in LIFO order.
fn copy_stack(current:&Block,blocks:&[Block],history:&crate::mem::BlockHistory,pop:usize,reg:u8,
              status:&mut &'static str)
    ->Option<crate::mem::CopyLink> {
    *status="slot";
    if !(1..=12).contains(&reg) {return None}
    let (_,_,edge,stack,restored,_)=*history.get(pop)?;
    let read=stack?;
    if edge!="stack-pc" || read.classify(reg)!="paired" || read.classify(14)!="paired" {return None}
    let (serial,pos)=read.saved_at;
    let saved=history.iter().rposition(|v|v.4==serial)?;
    if saved==0 || saved>pop {return None}
    *status="prologue";
    let (idx,mask,_,_,_,_)=history[saved];
    let owner=blocks.get(idx)?;
    if !matches!(owner.insts.get(pos)?.inst,Inst::Stm{rn:13,wb:true,db:true,shifted:false,list} if list&(1<<reg)!=0) {return None}
    for input in [reg,14] {
        let mut r=input;
        let mut path=ZeroScan{producer:None,skipped:"none"};
        if register_source(owner,pos,&mut r,mask,&mut path)!="block-entry" || r!=input {return None}
    }
    let (idx,mask,edge,_,block,_)=history[saved-1];
    let caller=blocks.get(idx)?;
    *status="call";
    if edge!="branch-link" || caller.insts.len()>128 {return None}
    *status="return";
    let (calls,_)=checked_calls(current,blocks,history,saved-1,pop+1,true)?;
    *status="source";
    let mut path=ZeroScan{producer:None,skipped:"none"};
    let mut tracked=reg;
    let mut copied=None;
    let kind=walk_source(caller,caller.insts.len()-1,&mut tracked,mask,&mut path,|i,rd,src|{
        if src==0 && rd==reg {copied=Some((block,i,rd))}
    });
    if kind!="block-entry" {*status=kind;return None}
    if tracked!=0 {*status=if tracked==reg {"preserved"}else{"alias"};return None}
    *status="other-copy";
    let instruction=copied?;
    *status="confirmed";
    Some(crate::mem::CopyLink{instruction,restored,nested:calls-1,saved:serial,relay:None})
}

fn checked_calls(current:&Block,blocks:&[Block],history:&crate::mem::BlockHistory,
                 start:usize,end:usize,single:bool)->Option<(usize,usize)> {
    let mut expected=[(0u32,false);16];
    let (mut depth,mut calls)=(0usize,0usize);
    for k in start..end {
        let (i,_,out,..)=history[k];
        match out {
            "branch-link"=>{
                let b=blocks.get(i)?;
                let link=b.insts.last()?;
                let len=match link.inst {
                    Inst::BlxReg{..} if !b.arm=>2,
                    Inst::Bl{..}|Inst::BlxReg{..}|Inst::BlxImm{..}=>4,
                    _=>return None,
                };
                *expected.get_mut(depth)?=(link.pc.checked_add(len)?,b.arm);
                depth+=1;
                calls+=1;
            }
            "bx-lr"|"stack-pc"=>{
                depth=depth.checked_sub(1)?;
                if single && depth==0 && k+1!=end {return None}
                let resumed=if k+1==history.len(){current}else{blocks.get(history[k+1].0)?};
                if (resumed.insts.first()?.pc,resumed.arm)!=expected[depth] {return None}
            }
            "branch"|"fallthrough"=>(),
            _=>return None,
        }
    }
    (!single || depth==0).then_some((calls,depth))
}

fn trace_origin(blocks:&[Block],history:&crate::mem::BlockHistory,at:usize,mut reg:u8,
                mut scan:impl FnMut(&Block,usize,&mut u8,u128,usize)->&'static str)->crate::mem::Origin {
    let via=if reg==0 {"result-slot"}else{"other-slot"};
    let boundary=if history.len()==crate::mem::BLOCK_LIMIT {"window-limit"}else{"boundary"};
    let mut origin=crate::mem::Origin{via,upstream:"unknown",chain:boundary,stack_write:None,saved_source:None,pair:None,pair_count:0,copy:None,copy_status:"none",
        trace:None,trace_status:"none",trace_counts:[0;5]};
    let mut cursor=at;
    while cursor>0 {
        cursor-=1;
        let (index,mask,edge,stack,..)=history[cursor];
        let Some(b)=blocks.get(index) else{break};
        let mut result=if edge=="fallthrough" {
            scan(b,b.insts.len(),&mut reg,mask,cursor)
        }else if matches!(edge,"bx-lr"|"bx"|"branch"|"branch-link"|"stack-pc") {
            let Some(last)=b.insts.last() else{break};
            match last.inst {
                Inst::Ldm{list,wb:true,db:false,shifted:false,..} if list&(1<<reg)!=0=>"stack-pop-pc",
                Inst::Ldm{list,..} if list&(1<<reg)!=0=>"stack-restore",
                Inst::Ldm{rn,wb:true,..} if rn==reg=>"unknown-writeback",
                Inst::Bl{..}|Inst::BlxReg{..}|Inst::BlxImm{..} if reg==14=>"link",
                _=>scan(b,b.insts.len()-1,&mut reg,mask,cursor),
            }
        }else{"unknown-transfer"};
        if matches!(result,"stack-pop-pc"|"stack-restore") {
            result=match stack {
                Some(read) if read.inside=>result,
                Some(_)=>"sp-outside-stack",
                None=>"sp-range-unknown",
            }
        }
        if cursor+1==at {origin.upstream=result}
        if result=="block-entry" {continue}
        if origin.saved_source.is_some() {origin.saved_source=Some(result)}
        else {origin.chain=result}
        if result!="stack-pop-pc" {break}
        let Some(read)=stack else{break};
        let status=read.classify(reg);
        // Walk backwards through all intact slots. The earliest pair
        // on this data path is the one closest to the original copy.
        if status=="paired" {
            origin.pair=Some((cursor,reg));
            origin.pair_count+=1;
        }
        origin.stack_write.get_or_insert(status);
        if status!="paired" {break}
        // Resume before the *executed* save, never at a callee assignment
        // to the restored register. Dynamic block IDs disambiguate loops.
        let (serial,pos)=read.saved_at;
        origin.saved_source=Some("window-limit");
        let Some(saved)=history.iter().rposition(|v|v.4==serial) else{break};
        if saved>cursor {break}
        let (idx,conditions,..)=history[saved];
        let Some(owner)=blocks.get(idx) else{break};
        let Some(push)=owner.insts.get(pos) else{break};
        if !matches!(push.inst,Inst::Stm{rn:13,wb:true,db:true,shifted:false,list} if list&(1<<reg)!=0) {
            origin.saved_source=Some("unknown");
            break
        }
        let before=scan(owner,pos,&mut reg,conditions,saved);
        origin.saved_source=Some(before);
        if before!="block-entry" {break}
        origin.saved_source=Some(boundary);
        cursor=saved;
    }
    origin
}

// The edge on a history entry leaves that block. Look one entry further
// back, including when the producer was found before a paired stack save.
fn zero_incoming(blocks:&[Block],history:&crate::mem::BlockHistory,at:usize)->&'static str {
    if at==0 {return if history.len()==crate::mem::BLOCK_LIMIT {"window-limit"}else{"boundary"}}
    let (idx,mask,edge,..)=history[at-1];
    let Some(b)=blocks.get(idx) else{return "unknown"};
    let Some(last)=b.insts.last() else{return "unknown"};
    if matches!(last.inst,Inst::B{..}) && last.cond!=COND_AL {
        let pos=b.insts.len()-1;
        if pos>=128 {return "unknown"}
        return match (edge,mask&(1u128<<pos)!=0) {
            ("branch",false)=>"conditional-taken",
            ("fallthrough",true)=>"conditional-fallthrough",
            _=>"unknown",
        }
    }
    edge
}

// Local to the producer block. Only call a skipped instruction an
// alternative when its inverse condition tested the same flags, next to
// the zero MOV, and the destination register agrees. Do not evaluate it.
fn zero_guard(b:&Block,pos:usize,end:usize,mask:u128,
              from_entry:impl Fn(u8)->(&'static str,Option<crate::mem::OperandAlu>))->crate::mem::ZeroGuard {
    let d=&b.insts[pos];
    let test=condition_name(d.cond);
    let mut guard=crate::mem::ZeroGuard{test,flags:"block-entry",operand:"unknown",sibling:"unconfirmed",upstream:None,alu:None,prior:None};
    let Inst::Alu{rd,s,..}=d.inst else{return guard};
    for i in [pos+1,pos.wrapping_sub(1)] {
        if i>=end || i>=128 || mask&(1u128<<i)==0 || (i>pos && s) {continue}
        let sibling=&b.insts[i];
        if sibling.cond!=(d.cond^1) {continue}
        guard.sibling=match sibling.inst {
            Inst::Alu{op:Alu::Mov,rd:r,op2,..} if r==rd=>match op2 {
                Op2::Reg(_)=>"register",
                Op2::Imm(0)|Op2::ImmC(0,_)=>"immediate-zero",
                Op2::Imm(_)|Op2::ImmC(..)=>"immediate",
                _=>"shift",
            },
            Inst::Ld{rt,..} if rt==rd=>"load",
            Inst::Alu{op:Alu::Cmp|Alu::Cmn|Alu::Tst|Alu::Teq,..}=>continue,
            Inst::Alu{rd:r,..} if r==rd=>"alu",
            _=>continue,
        };
        break
    }
    // pos < 128 for a proven conditional producer. Honor its dynamic
    // skip mask, including skipped comparisons, not the flags at STR.
    match flag_writer(b,pos,mask) {
      Err(reason)=>guard.flags=reason,
      Ok(i)=>{
        let prev=&b.insts[i];
        guard.flags=match prev.inst {
            Inst::Alu{op:Alu::Cmp,mut rn,op2,..}=>{
                let mut tmp=ZeroScan{producer:None,skipped:"none"};
                guard.operand=match register_source(b,i,&mut rn,mask,&mut tmp) {
                    "block-entry"=>{
                        let (kind,alu)=from_entry(rn);
                        guard.upstream=Some(kind);
                        guard.alu=alu;
                        if rn==0 {"result-slot"}else{"other-slot"}
                    },
                    source=>source,
                };
                match op2 {
                    Op2::Imm(0)|Op2::ImmC(0,_)=>"cmp-zero",
                    Op2::Imm(_)|Op2::ImmC(..)=>"cmp-immediate",
                    _=>"cmp-register",
                }
            },
            Inst::Alu{op:Alu::Tst|Alu::Teq,..}=>"test",
            Inst::Alu{..}=>"alu",
            _=>"unknown",
        };
      }
    }
    guard
}

struct ZeroScan {
    producer:Option<usize>,
    skipped:&'static str,
}

// Classify skipped destinations, never speculate about their values.
// This walks the register being tracked at this point, not the final STR
// operand. An unexecuted MOV does not redirect the backwards walk.
impl ZeroScan {
    fn skip(&mut self,inst:Inst,reg:u8) {
        if self.skipped=="write" {return}
        let writeback=|a|matches!(a,Addr::Imm{rn,wb:true,..}|Addr::Reg{rn,wb:true,..} if rn==reg);
        let writes=match inst {
            Inst::Alu{op:Alu::Cmp|Alu::Cmn|Alu::Tst|Alu::Teq,..}
                |Inst::Nop|Inst::B{..}|Inst::Bx{..}|Inst::Cbz{..}=>false,
            Inst::Alu{rd,..}|Inst::Movt{rd,..}|Inst::Mul{rd,..}|Inst::Mla{rd,..}=>rd==reg,
            Inst::Bl{..}|Inst::BlxImm{..}|Inst::BlxReg{..}=>reg==14,
            Inst::Ld{rt,a,..}=>rt==reg || writeback(a),
            Inst::Ldrd{rt,rt2,a}=>rt==reg || rt2==reg || writeback(a),
            Inst::St{a,..}|Inst::Strd{a,..}|Inst::VMem{a,..}=>writeback(a),
            Inst::Ldm{rn,wb,list,..}=>wb && rn==reg || list&(1<<reg)!=0,
            Inst::Stm{rn,wb,..}|Inst::VMulti{rn,wb,..}=>wb && rn==reg,
            Inst::Neon(neon::Op::Transfer{rn,rm,..})=>rm!=15 && rn==reg,
            Inst::Neon(neon::Op::Move32{..})=>false,
            _=>{self.skipped="unknown";return}
        };
        if writes {self.skipped="write"}
    }
}

fn register_source(blk:&Block,pos:usize,reg:&mut u8,skipped:u128,path:&mut ZeroScan)->&'static str {
    walk_source(blk,pos,reg,skipped,path,|_,_,_|{})
}
fn walk_source(blk:&Block,pos:usize,reg:&mut u8,skipped:u128,path:&mut ZeroScan,
               mut copied:impl FnMut(usize,u8,u8))->&'static str {
    let mut rt=*reg;
    if rt == 15 {
        return "unknown";
    }
    // Only the prefix before an executed instruction is examined. Each
    // earlier predicate was already tested in this execution of the block.
    for (i,prev) in blk.insts[..pos].iter().enumerate().rev() {
        if prev.cond != COND_AL {
            if i>=128 {return "unknown-condition-limit"}
            if skipped&(1u128<<i)!=0 {path.skip(prev.inst,rt);continue}
        }
        match prev.inst {
            Inst::Nop => (),
            Inst::St { a, .. } | Inst::Ld { a, .. } => {
                if matches!(a, Addr::Imm { rn, wb: true, .. } | Addr::Reg { rn, wb: true, .. } if rn == rt)
                {
                    return "unknown-writeback";
                }
                if let Inst::Ld { rt: dest, .. } = prev.inst {
                    if dest == 15 {
                        return "unknown";
                    }
                    if dest == rt {
                        path.producer=Some(i);
                        return "load";
                    }
                }
            }
            Inst::Alu { op: Alu::Cmp | Alu::Cmn | Alu::Tst | Alu::Teq, .. } => (),
            Inst::Alu { rd: 15, .. } => return "unknown",
            Inst::Alu { rd, .. } if rd != rt => (),
            Inst::Alu { op: Alu::Mov, op2, .. } => match op2 {
                Op2::Imm(0) | Op2::ImmC(0, _) => {
                    path.producer=Some(i);
                    return "immediate-zero"
                }
                Op2::Imm(_) | Op2::ImmC(..) => return "immediate",
                Op2::Reg(15) => return "unknown",
                Op2::Reg(src) => {copied(i,rt,src);rt=src},
                _ => {path.producer=Some(i);return "alu"},
            },
            Inst::Alu { .. } => {path.producer=Some(i);return "alu"},
            Inst::Ldm{rn,wb,..}|Inst::Stm{rn,wb,..}=>{
                if wb && rn==rt {return "unknown-writeback"}
                if let Inst::Ldm{list,..}=prev.inst {
                    if list&(1<<rt)!=0 {
                        path.producer=Some(i);
                        *reg=rt;
                        return if rn==13 {"stack-restore"}else{"multiple-load"};
                    }
                }
            }
            Inst::Ldrd{..}|Inst::Strd{..}=>return "unknown-pair",
            Inst::Neon(neon::Op::Move32{..})=>continue,
            Inst::VMem{..}|Inst::VMulti{..}|Inst::Neon(neon::Op::Transfer{..})=>return "unknown-vmem",
            _ => return "unknown-effect",
        }
    }
    *reg=rt;
    "block-entry"
}

// Classify the actual transfer, without assuming a branch was a call or
// that an ABI result register necessarily carries a return value.
fn transfer_source(blk:&Block,d:&Decoded)->&'static str {
    if blk.insts.last().map(|x|x.pc)!=Some(d.pc) {return "other"}
    match d.inst {
        Inst::Bx{rm:14}=>"bx-lr",
        Inst::Bx{..}=>"bx",
        Inst::B{..}=>"branch",
        Inst::Bl{..}|Inst::BlxReg{..}|Inst::BlxImm{..}=>"branch-link",
        Inst::Ldm{rn:13,..}=>"stack-pc",
        _=>"other",
    }
}
