include!("scan_callers.rs");
include!("index_refs.rs");
// One entry per live watched allocation. Track calls to memory primitives
// separately from guest instructions (e.g. STM emits multiple word writes).
#[derive(Default)]
struct PayloadWrites {
    born:Milestone,
    #[cfg(compat_probe)]
    last_nonzero_reads:Option<u64>,
    #[cfg(compat_probe)]
    before_read:u64,
    first_index:Option<Milestone>,
    base_samples:u64,
    base_surface:u64,
    base_same_reads:u64,
    end:usize,
    total:u64,
    before:Option<u64>,
    nonzero:u64,
    exposed:bool,
    fills:u64,
    transfers:u64,
    cpu_parts:u64,
    cpu_ops:u64,
    last_op:u64,
    first_site:Option<u32>,
    different_site:bool,
    cpu_kind:Option<&'static str>,
    sequential_end:Option<usize>,
    last_frame:u16,
}

#[derive(Default)]
struct Payloads {
    refs:References,
    live:std::collections::BTreeMap<usize,PayloadWrites>,
    scan:Option<Scan>,
    exits:std::collections::BTreeMap<(u64,u32,u32,u32),ExitCounts>,
    exits_limited:bool,
    callers:Callers,
    op:u64,
    site:u32,
    kind:&'static str,
}

// Keep no register values. A return-like edge after an observed full scan
// is evidence about control flow only, not a function signature.
struct Scan {
    key:(u64,u32,u32),
    ordinal:u64,
    offset:u32,
    stride:u32,
    block:u64,
}
#[derive(Default)]
struct ExitCounts {
    total:u64,zero:u64,minus_one:u64,negative_other:u64,
    first_target:u32,different_target:bool,
}

impl Payloads {
    fn sample(&mut self,read:Option<(usize,IndexedField)>,block:u64) {
        let Some((_,field))=read else{return};
        let previous=self.scan.take();
        let (Some((serial,offset,size)),Some((site,ordinal)))=(field.position,field.visit) else{return};
        let key=(serial,size,site);
        if offset==0 {
            self.scan=Some(Scan{key,ordinal,offset,stride:0,block});
        }else if let Some(last)=previous {
            if key!=last.key || block-last.block>=16 {return}
            let Some(stride)=offset.checked_sub(last.offset) else{return};
            if stride<4 || (last.stride!=0 && last.stride!=stride) {return}
            self.scan=Some(Scan{key,ordinal,offset,stride,block});
        }
    }
}

impl Payloads {
    fn allocate(&mut self,p:usize,cap:usize,watch:bool) {
        self.live.remove(&p);
        if watch && cap>0 && self.live.len()<65536 {
            self.live.insert(p,PayloadWrites{born:Milestone::now(),end:p+cap,sequential_end:Some(p),..Default::default()});
        }
    }

    fn read(&mut self,p:usize) {
        if let Some((&start,v))=self.live.range_mut(..=p).next_back() {
            if p+4<=v.end {
                v.before.get_or_insert(v.total);
                let first=v.first_index.get_or_insert_with(Milestone::now);
                if start==p {
                    let now=Milestone::now();
                    v.base_samples+=1;
                    if now.stage=="surface" {v.base_surface+=1;}
                    if now.reads==first.reads {v.base_same_reads+=1;}
                }
            }
        }
    }

    fn write(&mut self,start:usize,data:&[u8],kind:u16,source:u16,frame:u16) {
        let end=start+data.len();
        for (&p,v) in self.live.range_mut(..end).rev() {
            if v.end<=start {break}
            let lo=p.max(start);
            let hi=v.end.min(end);
            if kind==EXPOSED {v.exposed=true;continue}
            v.total+=1;
            v.last_frame=frame;
            let nonzero=data[lo-start..hi-start].iter().any(|&b|b!=0);
            if nonzero {v.nonzero+=1}
            #[cfg(compat_probe)]
            {
                let reads=Milestone::now().io.totals().0;
                if reads==v.born.io.totals().0 {v.before_read+=1}
                if nonzero {v.last_nonzero_reads=Some(reads)}
            }
            if kind==FILL {v.fills+=1}
            if kind==COPY || kind==BYTES {v.transfers+=1}
            if kind!=STORE || source<4 || self.op==0 {continue}
            v.cpu_parts+=1;
            if v.sequential_end==Some(lo) {v.sequential_end=Some(hi)} else {v.sequential_end=None}
            if v.last_op==self.op {continue}
            v.last_op=self.op;
            v.cpu_ops+=1;
            if *v.first_site.get_or_insert(self.site)!=self.site {v.different_site=true}
            if *v.cpu_kind.get_or_insert(self.kind)!=self.kind {v.cpu_kind=Some("mixed")}
        }
    }
}

impl Memory {
    #[inline]
    pub(crate) fn scan_edge(&mut self,b:&crate::cpu::inst::Block,target:u32,result:u32) {
        let Some(w)=self.writes.as_mut().filter(|w|w.include_init && !w.limited) else{return};
        let p=&mut w.payloads;
        if p.callers.active {
            if let Some(&(idx,skipped,..))=w.history.back() {
                p.callers.observe(w.block,b,CallerStep{idx,skipped,edge:w.edge,target,result:result_kind(result),action:"unknown"});
            }
        }
        p.sample(w.read_regions.indexed,w.block);
        let Some(scan)=&p.scan else{return};
        if matches!(w.edge,"branch"|"fallthrough") && w.block-scan.block<15 {return}
        let scan=p.scan.take().unwrap();
        let (serial,size,site)=scan.key;
        if !matches!(w.edge,"stack-pc"|"bx-lr") || scan.stride==0 ||
            scan.offset.checked_add(scan.stride)!=Some(size) {return}
        let key=(serial,size,site,scan.stride);
        if p.exits.len()>=32768 && !p.exits.contains_key(&key) {p.exits_limited=true;return}
        let v=p.exits.entry(key).or_default();
        if let Some(last)=b.insts.last() {
            let restored=matches!(last.inst,crate::cpu::inst::Inst::Ldm{list,..} if list&1!=0);
            p.callers.start(ScanExit{key,ordinal:scan.ordinal,target,exit_site:last.pc|u32::from(!b.arm),
                io:Milestone::now().io,
                restored,result:result_kind(result),frame:w.current,path:Vec::new(),stop:"open",
                outer:Vec::new(),outer_stop:"open",outer_copy:None,returned:None});
        }
        if v.total==0 {v.first_target=target}
        v.different_target|=v.first_target!=target;
        v.total+=1;
        match result {
            0=>v.zero+=1,
            u32::MAX=>v.minus_one+=1,
            x if (x as i32)<0=>v.negative_other+=1,
            _=>()
        }
    }

    pub(crate) fn scan_summary(&self,_heap:&crate::hle::heap::Heap,field:IndexedField,run:&IndexRun,addr:u32,width:u32)->String {
        let Some(w)=&self.writes else{return String::new()};
        if w.payloads.exits_limited || w.visits.limited {return " scan_exits=limited".into()}
        let (Some((id,_,size)),Some((site,ordinal)))=(field.position,field.visit) else{return String::new()};
        if !matches!(run.coverage,"whole"|"full-stride") || run.samples<2 {return String::new()}
        let key=(id,size,site,size/run.samples as u32);
        let Some(v)=w.payloads.exits.get(&key) else{return " scan_exits=0".into()};
        // addr is the field being diagnosed, not the scanned table.
        #[cfg(compat_probe)]
        if let Some((_,owner))=w.payloads.live.range(..=addr as usize).next_back()
            .filter(|(_,o)|addr as usize+width as usize<=o.end) {
            let now=Milestone::now();
            let measured=now.io.diff(owner.born.io).map(|d|(d.requests,d.bytes));
            let parent=_heap.payload_position(addr,width).map(|p|p.0);
            crate::probe::field_window::report(owner.born,now,_heap,parent,id,measured);
            if let Some((total,_))=measured {
                let since=|count:Option<u64>|count.and_then(|c|c.checked_sub(owner.born.io.totals().0))
                    .filter(|&n|n<=total).map_or_else(||"unknown".to_owned(),|n|n.to_string());
                let last=since(self.matching_store(addr,width).map(|v|v.completed_reads));
                let nonzero=since(owner.last_nonzero_reads);
                crate::probe::emit(&format!("Guest write timing requests={total} owner_writes={} before_first_delivery={} owner_nonzero={} last_nonzero_after={nonzero} field_store_after={last} exposed={}",
                    owner.total,owner.before_read,owner.nonzero,owner.exposed));
            }
            crate::probe::emit(&format!("Guest field allocation phase={} dir_reads={} at_fault={} cold_reads={} cold_at_fault={} gl={} gl_at_fault={}",
                owner.born.stage,owner.born.dir_reads,now.dir_reads,owner.born.reads,now.reads,owner.born.gl,now.gl));
        }
        let targets=if v.different_target {"multiple"}else{"one"};
        format!(" scan_exits={} r0_zero={} r0_minus_one={} r0_other_negative={} r0_positive={} exit_targets={targets}",
            v.total,v.zero,v.minus_one,v.negative_other,v.total-v.zero-v.minus_one-v.negative_other)
            +&w.payloads.callers.summary(key,ordinal,v.total)
            +&w.payloads.callers.copy_summary(key,ordinal,self.matching_store(addr,width)
                .and_then(|s|Some((s.incoming.as_ref()?.origin.trace?,s.block))))
    }

    #[inline]
    pub(crate) fn store_site(&mut self,site:u32,kind:&'static str) {
        if let Some(w)=&mut self.writes {
            w.payloads.op+=1;
            w.payloads.site=site;
            w.payloads.kind=kind;
        }
    }

    pub(crate) fn payload_history(&self,heap:&crate::hle::heap::Heap,field:IndexedField)->String {
        let unknown=" payload_history=unknown";
        let Some(w)=self.writes.as_ref().filter(|w|!w.limited && w.include_init) else{return unknown.into()};
        let Some((serial,_,size))=field.position else{return unknown.into()};
        let Some(p)=heap.same_payload(serial,size) else{return " payload_history=changed".into()};
        let Some(v)=w.payloads.live.get(&(p as usize)) else{return unknown.into()};
        let Some(before)=v.before else{return unknown.into()};
        if v.exposed {return " payload_history=exposed".into()}
        let sites=if v.different_site {"multiple"}else if v.first_site.is_some() {"one"}else{"none"};
        let sweep=if v.cpu_ops==0 {"none"}else if v.sequential_end==Some((p+size) as usize) {"requested"}
            else if v.sequential_end==Some(v.end) {"capacity"}else{"other"};
        format!(" payload_writes={} before_index={before} after_index={} nonzero_writes={} fills={} transfers={} cpu_parts={} cpu_ops={} cpu_kind={} cpu_sites={sites} cpu_sweep={sweep} payload_last_frame={}",
            v.total,v.total-before,v.nonzero,v.fills,v.transfers,v.cpu_parts,v.cpu_ops,v.cpu_kind.unwrap_or("none"),v.last_frame)
    }
}
