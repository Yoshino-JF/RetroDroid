// Cumulative read-only data VFS counters. Include positive and negative
// size-cache hits. Never retain keys, buffers or guest addresses here.
#[derive(Default,Clone,Copy,Debug)]
pub(crate) struct ScanIo {
    yes:u64,no:u64,cold_yes:u64,cold_no:u64,
    chunks:u64,cold_chunks:u64,
    bytes:u64,requests:u64,at_eof:u64,clipped:u64,short:u64,
    bytes_at_miss:u64,
}
impl ScanIo {
    #[cfg(compat_probe)]
    pub(crate) fn totals(self)->(u64,u64) {(self.requests,self.bytes)}
    pub(crate) fn lookup(&mut self,found:bool,cold:bool) {
        if found {self.yes+=1;self.cold_yes+=cold as u64;}
        else {self.no+=1;self.cold_no+=cold as u64;self.bytes_at_miss=self.bytes;}
    }
    pub(crate) fn chunk(&mut self,cold:bool) {
        self.chunks+=1;
        self.cold_chunks+=cold as u64;
    }
    pub(crate) fn transfer(&mut self,size:u64,pos:u64,want:usize,n:usize) {
        if want==0 {return}
        let expected=size.saturating_sub(pos).min(want as u64);
        self.requests+=1;
        self.at_eof+=u64::from(expected==0);
        self.clipped+=u64::from(expected>0 && expected<want as u64);
        self.short+=u64::from((n as u64)<expected);
        self.bytes+=n as u64;
    }
    #[cfg(compat_test)]
    pub(crate) fn check_fixture(self) {
        assert!(self.yes>=2 && self.cold_yes==1 && self.no>=1 && self.cold_no==1,"{self:?}");
        assert!(self.chunks>=2 && self.cold_chunks==1 && self.bytes>=4 && self.requests>=2 && self.short==0,"{self:?}");
    }
    fn diff(self,start:Self)->Option<Self> {
        let d=Self {
            yes:self.yes.checked_sub(start.yes)?,no:self.no.checked_sub(start.no)?,
            cold_yes:self.cold_yes.checked_sub(start.cold_yes)?,cold_no:self.cold_no.checked_sub(start.cold_no)?,
            chunks:self.chunks.checked_sub(start.chunks)?,cold_chunks:self.cold_chunks.checked_sub(start.cold_chunks)?,
            bytes:self.bytes.checked_sub(start.bytes)?,bytes_at_miss:self.bytes_at_miss.saturating_sub(start.bytes),
            requests:self.requests.checked_sub(start.requests)?,at_eof:self.at_eof.checked_sub(start.at_eof)?,
            clipped:self.clipped.checked_sub(start.clipped)?,short:self.short.checked_sub(start.short)?,
        };
        if d.cold_yes>d.yes || d.cold_no>d.no || d.cold_chunks>d.chunks ||
            (d.no>0 && !(start.bytes..=self.bytes).contains(&self.bytes_at_miss)) {return None}
        Some(d)
    }
    fn counts(self)->String {
        format!("{}/{}/{}/{}/{}/{}/{}/{}/{}/{}/{}",self.yes,self.no,self.cold_yes,self.cold_no,self.chunks,self.cold_chunks,self.bytes,
            self.requests,self.at_eof,self.clipped,self.short)
    }
    fn quiet(self)->bool {
        self.yes==0 && self.no==0 && self.chunks==0 && self.requests==0
    }
}

// Each count describes intervals, not individual calls. Events may overlap.
#[derive(Default)]
struct WindowCounts {
    n:usize,quiet:usize,hit:usize,miss:usize,data:usize,after_miss:usize,cold:usize,
}
impl WindowCounts {
    fn account(&mut self,d:ScanIo) {
        self.n+=1;
        self.quiet+=usize::from(d.quiet());
        self.hit+=usize::from(d.yes!=0);
        self.miss+=usize::from(d.no!=0);
        self.data+=usize::from(d.bytes!=0);
        self.after_miss+=usize::from(d.no!=0 && d.bytes>d.bytes_at_miss);
        self.cold+=usize::from(d.cold_chunks!=0);
    }
    fn counts(&self)->String {
        format!("{}/{}/{}/{}/{}/{}/{}",self.n,self.quiet,self.hit,self.miss,self.data,self.after_miss,self.cold)
    }
}

fn io_summary(tracked:&[&ScanExit],current:&ScanExit,end:ScanIo)->String {
    let Some(first)=tracked.first() else{return String::new()};
    let (_,size,_,stride)=current.key;
    if stride==0 || size%stride!=0 {return " scan_io=unknown".into()}
    let samples=u64::from(size/stride);
    let mut groups:Vec<(u32,WindowCounts,WindowCounts)>=Vec::new();
    for exit in tracked.iter().filter(|v|!v.path.is_empty()) {
        if !groups.iter().any(|v|v.0==exit.target) {
            if groups.len()==8 {return " scan_io=limited".into()}
            groups.push((exit.target,WindowCounts::default(),WindowCounts::default()));
        }
    }
    let mut all=WindowCounts::default();
    let mut gaps=0;
    let mut quiet_suffix=0;
    let mut before="absent".to_owned();
    let mut after="absent".to_owned();
    // Pair before filtering by arrival or target. Otherwise a missing
    // arrival or an intervening consumer silently expands the interval.
    for pair in tracked.windows(2) {
        let (a,b)=(pair[0],pair[1]);
        let delta=b.io.diff(a.io).filter(|_|b.ordinal.checked_sub(a.ordinal)==Some(samples));
        if b.ordinal==current.ordinal {before=delta.map_or_else(||"unknown".into(),ScanIo::counts)}
        if a.ordinal==current.ordinal {after=delta.map_or_else(||"unknown".into(),ScanIo::counts)}
        let Some(d)=delta else{gaps+=1;quiet_suffix=0;continue};
        if d.quiet() {quiet_suffix+=1}else{quiet_suffix=0}
        all.account(d);
        for (target,incoming,outgoing) in &mut groups {
            if !a.path.is_empty() && a.target==*target {outgoing.account(d)}
            if !b.path.is_empty() && b.target==*target {incoming.account(d)}
        }
    }
    let tail=end.diff(tracked.last().unwrap().io).map_or_else(||"unknown".into(),ScanIo::counts);
    let mut msg=format!(" scan_io={} io_gaps={gaps} io_start={} io_before={before} io_after={after} io_tail={tail} io_total={}",
        all.counts(),first.io.counts(),end.counts());
    msg.push_str(&format!(" io_quiet_suffix={quiet_suffix}"));
    for (i,(target,incoming,outgoing)) in groups.iter().enumerate() {
        let name=if *target==current.target {"current".into()}else{format!("group{}",i+1)};
        msg.push_str(&format!(" io_{name}_in={} io_{name}_out={}",incoming.counts(),outgoing.counts()));
    }
    msg
}

#[cfg(compat_test)]
fn scan_io_cases(callers:&Callers) {
    let mk=|i:usize,ordinal,io|{
        let old=&callers.recent[i];
        ScanExit{key:old.key,ordinal,target:old.target,exit_site:old.exit_site,io,
            restored:false,result:"zero",frame:1,path:if i==0 {vec![]}else{vec![CallerStep{
                idx:1,skipped:0,edge:"stack-pc",target:0,result:"zero",action:"unknown"}]},
            stop:"open",outer:vec![],outer_stop:"open",outer_copy:None,returned:None}
    };
    let mut io=ScanIo::default();
    io.lookup(true,true);
    let a=mk(1,1,io);
    io.lookup(false,true);
    io.lookup(false,false);
    io.chunk(true);
    io.transfer(3,0,3,3);
    let mut b=mk(2,3,io);
    b.target+=4;
    io.chunk(false);
    io.transfer(3,1,3,2);
    io.lookup(false,false);
    let c=mk(1,5,io);
    let d=mk(0,7,io);
    io.lookup(true,false);
    let e=mk(1,11,io);
    let msg=io_summary(&[&a,&b,&c,&d,&e],&c,io);
    assert!(msg.contains("scan_io=3/1/0/2/2/1/1 io_gaps=1"),"{msg}");
    assert!(msg.contains("io_before=0/1/0/0/1/0/2/1/0/1/0 io_after=0/0/0/0/0/0/0"),"{msg}");
    assert!(msg.contains("io_quiet_suffix=0"),"{msg}");
    assert!(io_summary(&[&a,&b,&c,&d],&c,io).contains("io_quiet_suffix=1"));
    assert!(msg.contains("io_current_in=1/0/0/1/1/0/0 io_current_out=2/1/0/1/1/1/1"),"{msg}");
    assert!(msg.contains("io_group2_in=1/0/0/1/1/1/1 io_group2_out=1/0/0/1/1/0/0"),"{msg}");
    assert!(io_summary(&[&a],&a,io).contains("io_before=absent io_after=absent io_tail=1/3/0/1/2/1/5"));
    assert!(a.io.diff(io).is_none());
    let mut other=ScanIo::default();
    other.transfer(3,3,0,0);
    assert!(other.quiet());
    other.transfer(3,4,1,0);
    assert!(!other.quiet());
    other.transfer(3,0,3,2);
    assert_eq!(other.counts(),"0/0/0/0/0/0/2/2/1/0/1");
    println!("PASS scan I/O windows, missed arrival, target changes, cache hits, gaps and tail");
}
