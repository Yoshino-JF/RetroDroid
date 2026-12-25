// Bounded, private identities. Only counts, edge kinds and register
// classes leave the interpreter. A transfer doesn't prove arrival.
type ScanKey=(u64,u32,u32,u32);
include!("scan_io.rs");

#[cfg(compat_test)]
pub(crate) fn caller_cases() {
    use crate::cpu::inst::{Addr,Alu,Block,Decoded,Inst,Op2,Sz,COND_AL};
    let block=|pc,arm,inst|Block{insts:vec![Decoded{pc,cond:COND_AL,inst}],end:pc+4,arm};
    let inner=block(0x20000,true,Inst::Alu{op:Alu::Cmp,rn:0,rd:0,s:true,op2:Op2::Imm(0)});
    let key=(1,16,4,8);
    let mut callers=Callers::default();
    for ordinal in 0..3 {
        callers.start(ScanExit{key,ordinal,target:if ordinal==0 {0x20001}else{0x20000},
            io:Default::default(),
            exit_site:0x30000,restored:false,result:"minus-one",frame:1,path:vec![],stop:"open",
            outer:vec![],outer_stop:"open",outer_copy:None,returned:None});
        let pc=0x40000+ordinal as u32*4;
        callers.advance(&inner,CallerStep{idx:1,skipped:0,edge:"stack-pc",target:pc|1,result:"zero",action:"unknown"});
        if ordinal==0 {assert!(!callers.active);continue} // wrong mode is not an arrival
        let outer=block(pc,false,Inst::St{sz:Sz::W,rt:0,a:Addr::Imm{rn:4,off:0,pre:true,wb:false}});
        callers.advance(&outer,CallerStep{idx:2,skipped:0,edge:"branch-link",target:0x50000,result:"zero",action:"unknown"});
    }
    let msg=callers.summary(key,2,3);
    assert!(msg.contains("caller_arrivals=2 caller_unconfirmed=1 caller_targets=1 caller_before=1"),"{msg}");
    assert!(msg.contains("caller_action=compare-zero outer_arrivals=2 outer_targets=2 outer_zero=2 outer_before=0 outer_next=absent earlier_shape=1 outer_action=store outer_stop=branch-link"),"{msg}");
    assert_eq!(callers.summary(key,2,4)," caller_history=limited");
    scan_io_cases(&mut callers);
    let copy=(12,1,4);
    callers.recent[1].outer_copy=Some(copy);
    callers.recent[2].returned=Some(22);
    let mut link=CopyLink{instruction:copy,relay:Some((24,"argument",true)),saved:15,restored:20,nested:0};
    let msg=callers.copy_summary(key,1,Some((link,27)));
    assert!(msg.contains("outer_copy=confirmed restore_scan=before-next next_to_store=5"),"{msg}");
    assert!(msg.contains("relay=after-next relay_dest=argument relay_conditional=true"),"{msg}");
    link.instruction.0+=1;
    assert_eq!(callers.copy_summary(key,1,Some((link,27)))," outer_copy=unmatched");
    link.instruction=copy;
    assert!(callers.copy_summary(key,1,Some((link,21))).contains("restore_scan=unconfirmed"));
    println!("PASS scan return targets, mode mismatch and outer paths");
}

#[derive(PartialEq)]
struct CallerStep {
    idx:usize,
    skipped:u128,
    edge:&'static str,
    target:u32,
    result:&'static str,
    action:&'static str,
}
struct ScanExit {
    io:ScanIo,
    key:ScanKey,
    ordinal:u64,
    target:u32,
    exit_site:u32,
    restored:bool,
    result:&'static str,
    frame:u16,
    path:Vec<CallerStep>,
    stop:&'static str,
    outer:Vec<CallerStep>,
    outer_stop:&'static str,
    outer_copy:Option<(u64,usize,u8)>,
    returned:Option<u64>,
}

#[derive(Default)]
struct Callers {
    recent:std::collections::VecDeque<ScanExit>,
    active:bool,
}

fn result_kind(x:u32)->&'static str {
    match x {
        0=>"zero",
        u32::MAX=>"minus-one",
        x if (x as i32)<0=>"negative",
        x if (HEAP_BASE..HEAP_END).contains(&x)=>"heap-range",
        _=>"positive",
    }
}

// Classify only the first executed instruction touching R0 in a block.
// Do not follow aliases or look through unsupported instruction families.
fn first_action(b:&crate::cpu::inst::Block,skip:u128)->&'static str {
    use crate::cpu::inst::{Addr,Alu,Inst,Op2};
    for (i,d) in b.insts.iter().enumerate() {
        if skip&(1u128<<i)!=0 {continue}
        match d.inst {
            Inst::Nop|Inst::B{..}=>(),
            Inst::Alu{op:Alu::Cmp,rn:0,op2:Op2::Imm(0)|Op2::ImmC(0,_),..}=>return "compare-zero",
            Inst::Alu{op:Alu::Mov,op2:Op2::Reg(0),rd,..} if rd!=0=>return "copy",
            Inst::Alu{op,rd,rn,op2,..}=>{
                let reads=(!matches!(op,Alu::Mov|Alu::Mvn) && rn==0) ||
                    matches!(op2,Op2::Reg(0)|Op2::Shift(0,..)|Op2::ShiftReg(0,..)|Op2::ShiftReg(_,_,0));
                let test=matches!(op,Alu::Cmp|Alu::Cmn|Alu::Tst|Alu::Teq);
                if reads {return if test {"test"}else{"alu"}}
                if !test && rd==0 {return "replace"}
            }
            Inst::Ld{a,..}|Inst::St{a,..}=>{
                if matches!(a,Addr::Imm{rn:0,..}|Addr::Reg{rn:0,..}|Addr::Reg{rm:0,..}) {return "address"}
                if matches!(d.inst,Inst::St{rt:0,..}) {return "store"}
                if matches!(d.inst,Inst::Ld{rt:0,..}) {return "replace"}
            }
            Inst::Bl{..}|Inst::BlxReg{..}|Inst::BlxImm{..}=>return "call",
            _=>return "unknown",
        }
    }
    "none"
}

impl Callers {
    fn finish(&mut self,reason:&'static str) {
        if self.active {
            if let Some(last)=self.recent.back_mut(){
                if last.stop=="open" {last.stop=reason}
                else {last.outer_stop=reason}
            }
            self.active=false;
        }
    }
    fn start(&mut self,exit:ScanExit) {
        self.finish("next-scan");
        if self.recent.len()==4096 {self.recent.pop_front();}
        self.recent.push_back(exit);
        self.active=true;
    }
    #[cfg(compat_test)]
    fn advance(&mut self,b:&crate::cpu::inst::Block,step:CallerStep) {
        self.observe(0,b,step)
    }
    fn observe(&mut self,block:u64,b:&crate::cpu::inst::Block,mut step:CallerStep) {
        let Some(exit)=self.recent.back_mut() else{return};
        let expected=exit.outer.last().or_else(||exit.path.last()).map_or(exit.target,|s|s.target);
        if b.insts.first().map(|d|d.pc|u32::from(!b.arm))!=Some(expected) {
            self.finish("discontinuity");
            return
        }
        if b.insts.len()>128 {self.finish("mask-limit");return}
        step.action=first_action(b,step.skipped);
        let edge=step.edge;
        let inner=exit.stop=="open";
        if !inner && exit.outer.is_empty() && step.action=="copy" {
            use crate::cpu::inst::{Inst,Alu,Op2};
            exit.outer_copy=b.insts.iter().enumerate().find_map(|(i,d)|match d.inst {
                Inst::Alu{op:Alu::Mov,rd,op2:Op2::Reg(0),..} if rd!=0 && step.skipped&(1u128<<i)==0=>Some((block,i,rd)),
                _=>None,
            });
        }
        let path=if inner {&mut exit.path}else{&mut exit.outer};
        path.push(step);
        let full=path.len()==8;
        if inner && matches!(edge,"bx-lr"|"stack-pc") {
            exit.returned=Some(block);
            exit.stop=edge;
            return
        }
        if !matches!(edge,"branch"|"fallthrough") {self.finish(edge)}
        else if full {self.finish("window")}
    }
    fn copy_summary(&self,key:ScanKey,ordinal:u64,link:Option<(CopyLink,u64)>)->String {
        let Some((link,store))=link else{return " outer_copy=unconfirmed".into()};
        let mut visits=self.recent.iter().filter(|v|v.key==key && v.ordinal>=ordinal);
        let Some(v)=visits.next() else{return " outer_copy=unknown".into()};
        if v.ordinal!=ordinal || v.outer_copy!=Some(link.instruction) {return " outer_copy=unmatched".into()}
        let Some(next)=visits.next().filter(|n|!n.outer.is_empty() && n.returned.is_some_and(|t|t<store)) else {
            return " outer_copy=confirmed restore_scan=unconfirmed".into()
        };
        let t=next.returned.unwrap();
        let timing=if t==link.restored {"next"}else if t<link.saved {"save-after-next"}
            else if t<link.restored {"within-save"}else{"before-next"};
        let mut msg=format!(" outer_copy=confirmed restore_scan={timing} next_to_store={} next_action={} next_stop={}",
            store-t,next.outer[0].action,next.outer_stop);
        if let Some((k,dest,conditional))=link.relay {
            let when=if k>t {"after-next"}else if k==t {"return-block"}else if k<=link.saved {"by-save-block"}
                else if k<=link.restored {"by-restore-block"}else{"before-next"};
            msg.push_str(&format!(" relay={when} relay_dest={dest} relay_conditional={conditional}"));
        }
        msg
    }
    fn summary(&self,key:ScanKey,ordinal:u64,total:u64)->String {
        let tracked:Vec<_>=self.recent.iter().filter(|v|v.key==key).collect();
        if tracked.len() as u64!=total {return " caller_history=limited".into()}
        let arrivals:Vec<_>=tracked.iter().copied().filter(|v|!v.path.is_empty()).collect();
        let mut msg=format!(" caller_arrivals={} caller_unconfirmed={}",arrivals.len(),tracked.len()-arrivals.len());
        let Some(&current)=arrivals.iter().find(|v|v.ordinal==ordinal) else{return msg};
        let targets=arrivals.iter().map(|v|v.target).collect::<std::collections::BTreeSet<_>>().len();
        let sites=arrivals.iter().map(|v|v.exit_site).collect::<std::collections::BTreeSet<_>>().len();
        let restored=arrivals.iter().filter(|v|v.restored).count();
        let same=|v:&&ScanExit|v.target==current.target;
        let mut before=0;
        let mut after=0;
        let mut prior_frames=0u128;
        let mut identical=0;
        let mut next_path="absent";
        for v in arrivals.iter().copied().filter(same) {
            let equal=v.path==current.path && v.stop==current.stop && v.result==current.result
                && v.exit_site==current.exit_site && v.restored==current.restored;
            if v.ordinal<ordinal {
                before+=1;
                if v.frame!=current.frame && v.frame!=0 {prior_frames|=1u128<<v.frame}
                if equal {identical+=1}
            }else if v.ordinal>ordinal {
                if after==0 {next_path=if equal {"same"}else{"different"}}
                after+=1;
            }
        }
        let last=current.path.last().unwrap();
        let returned=|v:&&ScanExit|matches!(v.stop,"stack-pc"|"bx-lr") && !v.outer.is_empty();
        let returns:Vec<_>=arrivals.iter().copied().filter(same).filter(returned).collect();
        let outer_targets=returns.iter().map(|v|v.path.last().unwrap().target).collect::<std::collections::BTreeSet<_>>().len();
        let zeros=returns.iter().filter(|v|v.path.last().unwrap().result=="zero").count();
        let mut like=0;
        let mut prior_outer=0;
        let mut next_outer="absent";
        for v in &returns {
            let end=v.path.last().unwrap();
            if v.ordinal<ordinal {
                if end.target==last.target {prior_outer+=1}
                if v.path.len()==current.path.len() && v.stop==current.stop && v.path.iter().zip(&current.path)
                    .all(|(a,b)| (a.idx,a.skipped,a.edge,a.result,a.action)==(b.idx,b.skipped,b.edge,b.result,b.action)) {
                    like+=1;
                }
            }else if v.ordinal>ordinal && next_outer=="absent" {
                next_outer=if end.target==last.target {"same"}else{"different"};
            }
        }
        let prior_frames=prior_frames.count_ones();
        msg.push_str(&format!(" caller_targets={targets} caller_before={before} caller_after={after} caller_earlier_draws={prior_frames} caller_same_path={identical} caller_next_path={next_path} exit_sites={sites} exit_r0_restored={restored} caller_blocks={} caller_stop={} caller_end_r0={}",
            current.path.len(),current.stop,last.result));
        msg.push_str(&format!(" caller_action={}",current.path[0].action));
        if let Some(first)=current.outer.first() {
            msg.push_str(&format!(" outer_arrivals={} outer_targets={outer_targets} outer_zero={zeros} outer_before={prior_outer} outer_next={next_outer} earlier_shape={like} outer_action={} outer_stop={} outer_blocks={} outer_end_r0={}",
                returns.len(),first.action,current.outer_stop,current.outer.len(),current.outer.last().unwrap().result));
        }
        // Do not extend the fault report beyond the host's 4096-byte cap.
        #[cfg(compat_probe)]
        {
            let now=Milestone::now();
            let frame=now.io.diff(now.frame_start).map_or_else(||"unknown".into(),ScanIo::counts);
            crate::probe::emit(&format!("Guest scan{} io_epoch={frame}",io_summary(&tracked,current,now.io)));
        }
        msg
    }
}
