// Offline interpreter only. Keep internal ranges and flags, never guest data.
const PAGE: usize = 4096;
const PAGE_LIMIT: usize = 8192;
// 0 is outside the selected allocations. Frame 127 is an unwritten
// sentinel (120 is the largest valid frame). Six bits hold accumulated
// flags, three the last source and seven the last frame number.
const WATCHED: u16 = 127<<9;
const NONZERO: u16 = 1;
const EXPOSED: u16 = 2;
const STORE: u16 = 4;
const FILL: u16 = 8;
const BYTES: u16 = 16;
const COPY: u16 = 32;
const WRITTEN: u16 = STORE | FILL | BYTES | COPY;
const KINDS: [(u16,&str);4]=[(STORE,"scalar"),(FILL,"fill"),(BYTES,"bytes"),(COPY,"copy")];
const SOURCES: [&str;8]=["external-scalar","fill","bytes","copy","arm-other","thumb-other","arm-store","thumb-store"];

const RECENT_LIMIT:usize=1024;
pub(crate) const BLOCK_LIMIT:usize=512;
include!("stack_slots.rs");
include!("payload_history.rs");
#[derive(Clone,Copy,Default)]
pub(crate) struct ReadRegions {
    pub(crate) areas:[u8;32],
    pub(crate) equal:u8,
    pub(crate) indexed:Option<(usize,IndexedField)>,
}
#[derive(Clone,Copy)]
pub(crate) struct IndexedField {
    pub(crate) state:&'static str,
    pub(crate) born:Option<(u32,u32)>,
    pub(crate) writes:Option<WriteFacts>,
    pub(crate) position:Option<(u64,u32,u32)>,
    pub(crate) visit:Option<(u32,u64)>,
}
pub(crate) type BlockHistory=std::collections::VecDeque<(usize,u128,&'static str,Option<StackRead>,u64,ReadRegions)>;
pub(crate) struct Origin {
    pub(crate) pair:Option<(usize,u8)>,
    pub(crate) pair_count:u16,
    pub(crate) copy:Option<CopyLink>,
    pub(crate) copy_status:&'static str,
    pub(crate) trace:Option<CopyLink>,
    pub(crate) trace_status:&'static str,
    pub(crate) trace_counts:[usize;5],
    pub(crate) via:&'static str,
    pub(crate) upstream:&'static str,
    pub(crate) chain:&'static str,
    pub(crate) stack_write:Option<&'static str>,
    pub(crate) saved_source:Option<&'static str>,
}
#[derive(Clone,Copy)]
pub(crate) struct CopyLink {
    pub(crate) instruction:(u64,usize,u8),
    pub(crate) relay:Option<(u64,&'static str,bool)>,
    pub(crate) saved:u64,
    pub(crate) restored:u64,
    pub(crate) nested:usize,
}
pub(crate) struct Incoming {
    pub(crate) origin:Origin,
    pub(crate) edge:&'static str,
}
pub(crate) struct ZeroPath {
    pub(crate) predicate:&'static str,
    pub(crate) skipped:&'static str,
    pub(crate) incoming:&'static str,
    pub(crate) guard:Option<ZeroGuard>,
}
pub(crate) struct OperandAlu {
    pub(crate) op:&'static str,
    pub(crate) pred:&'static str,
    pub(crate) edge:&'static str,
    pub(crate) path:BranchPath,
}
pub(crate) struct BranchPath {
    pub(crate) branch:&'static str,
    pub(crate) repeat:&'static str,
    pub(crate) incoming:&'static str,
    pub(crate) check:BranchCheck,
    pub(crate) inner:Option<BranchCheck>,
}
pub(crate) struct BranchCheck {
    pub(crate) test:&'static str,
    pub(crate) flags:&'static str,
    pub(crate) left:&'static str,
    pub(crate) right:&'static str,
    pub(crate) read:Option<(&'static str,&'static str)>,
    pub(crate) outcomes:&'static str,
    pub(crate) field:Option<IndexedField>,
    pub(crate) run:Option<IndexRun>,
}
pub(crate) struct IndexRun {
    pub(crate) base:IndexBase,
    pub(crate) samples:usize,
    pub(crate) zeros:usize,
    pub(crate) nonzero:usize,
    pub(crate) step:&'static str,
    pub(crate) coverage:&'static str,
    pub(crate) before:Option<u64>,
    pub(crate) follow:&'static str,
}
// Count sampled loads by allocation lifetime, request size and instruction
// site. The site is private and includes the execution mode. Never output
// it, or use allocation size alone as evidence for the same consumer.
#[derive(Default)]
struct Visits {
    sites:std::collections::BTreeMap<(u64,u32,u32),SiteCounts>,
    // Bounded history survives slice boundaries. The allocation serial
    // distinguishes reuse. Neither load contents nor host paths are stored.
    recent:std::collections::VecDeque<(u64,(u64,u32,u32),u32)>,
    dropped_through:Option<u64>,
    limited:bool,
    stores:std::collections::BTreeMap<(u64,u32,u32,u32),StoreCounts>,
    stores_limited:bool,
}

#[derive(Clone,Copy,Default)]
pub(crate) struct StoreCounts {
    pub(crate) count:u64,
    pub(crate) earlier_frames:u128,
}

#[derive(Default)]
struct SiteCounts {
    total:u64, first:u16, initialization:u64, zeros:u64, nonzero:u64,
    draws:u128, last_draw:u16, in_last:u64,
}

impl Visits {
    fn record(&mut self,position:(u64,u32,u32),site:u32,frame:u16,facts:WriteFacts,block:u64)->Option<(u32,u64)> {
        if self.limited {return None}
        let (serial,offset,size)=position;
        let key=(serial,size,site);
        if self.sites.len()>=32768 && !self.sites.contains_key(&key) {
            self.limited=true;
            return None
        }
        if self.recent.len()==8192 {self.dropped_through=self.recent.pop_front().map(|r|r.0)}
        self.recent.push_back((block,key,offset));
        let entry=self.sites.entry(key).or_insert_with(||SiteCounts{first:frame,..Default::default()});
        let before=entry.total;
        entry.total+=1;
        if frame==0 {entry.initialization+=1}
        else {
            entry.draws|=1u128<<frame;
            if entry.last_draw!=frame {entry.last_draw=frame;entry.in_last=0}
            entry.in_last+=1;
        }
        match facts.observed_nonzero() {
            Some(true)=>entry.nonzero+=1,
            Some(false)=>entry.zeros+=1,
            None=>(),
        }
        Some((site,before))
    }
}
pub(crate) struct ZeroGuard {
    pub(crate) test:&'static str,
    pub(crate) flags:&'static str,
    pub(crate) operand:&'static str,
    pub(crate) sibling:&'static str,
    pub(crate) upstream:Option<&'static str>,
    pub(crate) alu:Option<OperandAlu>,
    pub(crate) prior:Option<StoreCounts>,
}
#[derive(Clone,Copy,Default)]
struct Boundaries { slices:u64,hle:u64,calls:u64,returns:u64 }

struct HeapLoad {
    addr:u32,width:u32,site:u32,block:u64,
    boundaries:Boundaries,
    before:Option<(u64,u64)>,
    edge:&'static str,
}

struct WriteEvent {
    #[cfg(compat_probe)]
    completed_reads:u64,
    start:usize,
    end:usize,
    block:u64,
    boundaries:Boundaries,
    loads_before:u64,
    read_before:bool,
    source:Option<&'static str>,
    incoming:Option<Incoming>,
    zero:Option<ZeroPath>,
}

struct WriteTrace {
    frame: u32,
    include_next:bool,
    include_init:bool,
    current: u16,
    pages: Vec<Option<Box<[u16; PAGE]>>>,
    allocated: usize,
    limited: bool,
    block:u64,
    recent:std::collections::VecDeque<WriteEvent>,
    boundaries:Boundaries,
    loads:std::collections::VecDeque<HeapLoad>,
    load_count:u64,
    load_sites:std::collections::BTreeMap<u32,(u64,u64)>,
    pending:bool,
    edge:&'static str,
    history:BlockHistory,
    read_regions:ReadRegions,
    indexed_word:Option<(usize,u32,u32,Option<WriteFacts>)>,
    visits:Visits,
    payloads:Payloads,
    stack:StackSlots,
    stack_read:Option<StackRead>,
    multiple_stack_reads:bool,
}

impl WriteTrace {
    fn remember(&mut self,start:usize,len:usize) {
        if self.recent.len()==RECENT_LIMIT {self.recent.pop_front();}
        self.recent.push_back(WriteEvent {
            #[cfg(compat_probe)]
            completed_reads:Milestone::now().io.totals().0,
            boundaries:self.boundaries,loads_before:self.load_count,
            read_before:self.indexed_word.is_some(),
            start,end:start.saturating_add(len),block:self.block,source:None,incoming:None,zero:None,
        });
    }

    fn chunks(&mut self, start:usize, len:usize, create:bool, mut apply:impl FnMut(usize,&mut [u16])) {
        if self.limited || len==0 {return}
        let mut p=start.max(HEAP_BASE as usize);
        let end=start.saturating_add(len).min(HEAP_END as usize);
        while p<end {
            let idx=(p-HEAP_BASE as usize)/PAGE;
            let offset=p%PAGE;
            let n=(end-p).min(PAGE-offset);
            let slot=&mut self.pages[idx];
            if create && slot.is_none() {
                if self.allocated>=PAGE_LIMIT {self.limited=true;return}
                *slot=Some(Box::new([0;PAGE]));
                self.allocated+=1;
            }
            if let Some(page)=slot {
                apply(p,&mut page[offset..offset+n]);
            }
            p+=n;
        }
    }
}

impl Memory {
    pub(crate) fn watching(&self)->bool {self.writes.is_some()}
    #[cfg(compat_test)]
    pub(crate) fn stop_watching(&mut self){self.writes=None;}
    #[cfg(compat_test)]
    pub(crate) fn observed_returns(&self)->u64 {self.writes.as_ref().unwrap().boundaries.returns}

    pub(crate) fn watch_frame(&mut self,frame:u32) {
        let count=(HEAP_END-HEAP_BASE) as usize/PAGE;
        self.writes=Some(WriteTrace {
            frame,include_next:false,include_init:false,current:0,pages:(0..count).map(|_|None).collect(),allocated:0,limited:false,
            block:0,recent:std::collections::VecDeque::new(),pending:false,
            boundaries:Boundaries::default(),loads:std::collections::VecDeque::new(),
            load_count:0,load_sites:std::collections::BTreeMap::new(),
            edge:"unknown",
            history:BlockHistory::new(),read_regions:ReadRegions::default(),indexed_word:None,
            visits:Visits::default(),
            payloads:Payloads::default(),
            stack:StackSlots::default(),stack_read:None,multiple_stack_reads:false,
        });
    }

    pub(crate) fn watch_initialization(&mut self) {
        if let Some(w)=&mut self.writes {w.include_init=true}
    }

    pub(crate) fn watch_next_frame(&mut self) {
        if let Some(w)=&mut self.writes {w.include_next=(1..120).contains(&w.frame)}
    }

    #[inline]
    pub(crate) fn begin_write_block(&mut self) {
        if let Some(w)=&mut self.writes {
            w.block=w.block.wrapping_add(1);
            w.pending=false;
            w.stack_read=None;
            w.read_regions=ReadRegions::default();
            w.indexed_word=None;
            w.payloads.refs.pending.clear();
            w.multiple_stack_reads=false;
        }
    }

    // Zero denotes an unrecorded read. Keep the first indexed heap word's
    // address only until block completion, then retain its allocation class.
    #[inline]
    pub(crate) fn note_read_region(&mut self,index:usize,area:u8,word:Option<u32>,site:u32) {
        if let Some(w)=&mut self.writes {
            if let Some(slot)=w.read_regions.areas.get_mut(index) {
                *slot=area+1;
                if let Some(addr)=word.filter(|p|w.indexed_word.is_none() && (HEAP_BASE..HEAP_END).contains(p)) {
                    // Snapshot here, before any store later in this same block.
                    let facts=w.include_init.then(||w.facts(addr,4));
                    if w.include_init {w.payloads.read(addr as usize)}
                    w.indexed_word=Some((index,addr,site,facts));
                }
            }
        }
    }

    // An SP-relative instruction alone does not prove the words came from
    // the guest stack. Keep only the range check, not the SP or stack data.
    pub(crate) fn note_stack_read(&mut self,first:u32,list:u16,ia:bool,wb:bool) {
        if let Some(w)=&mut self.writes {
            w.multiple_stack_reads|=w.stack_read.is_some();
            w.stack_read=Some(w.stack.read(first,list,ia,wb));
        }
    }

    #[inline]
    pub(crate) fn write_edge(&mut self,edge:impl FnOnce()->&'static str) {
        if let Some(w)=&mut self.writes {
            if !w.limited {
                w.edge=edge();
                match w.edge {
                    "slice-entry"=>w.boundaries.slices+=1,
                    "hle-return"|"hle-jump"=>w.boundaries.hle+=1,
                    "branch-link"=>w.boundaries.calls+=1,
                    "bx-lr"|"stack-pc"=>w.boundaries.returns+=1,
                    _=>{}
                }
                if matches!(w.edge,"slice-entry"|"hle-return"|"hle-jump") {
                    w.payloads.scan=None;
                    w.payloads.callers.finish(w.edge);
                    w.history.clear();
                    w.stack.0.clear();
                }
            }
        }
    }

    #[inline]
    pub(crate) fn complete_block(&mut self,idx:usize,skipped:u128,heap:&crate::hle::heap::Heap) {
        if let Some(w)=&mut self.writes {
            let indexed=w.indexed_word.take();
            if w.allocated==0 || w.limited {return}
            if !w.payloads.refs.pending.is_empty() {w.payloads.refs.commit(heap,w.block);}
            w.read_regions.indexed=indexed.map(|(i,p,site,writes)|{
                let position=if w.include_init {heap.indexed_position(p)}else{None};
                let visit=match (position,writes) {
                    (Some(pos),Some(facts))=>w.visits.record(pos,site,w.current,facts,w.block),
                    _=>None,
                };
                (i,IndexedField{state:heap.field_state(p,4),born:heap.field_epoch(p,4),writes,position,visit})
            });
            if w.history.len()==BLOCK_LIMIT {w.history.pop_front();}
            let stack=if w.multiple_stack_reads {None}else{w.stack_read};
            w.history.push_back((idx,skipped,w.edge,stack,w.block,w.read_regions));
        }
    }

    // Invoked immediately after an ordinary CPU store. Run the backwards
    // classification only when this exact store touched a selected byte.
    #[inline]
    pub(crate) fn label_store(&mut self,site:u32,classify:impl FnOnce(&BlockHistory,&mut Option<ZeroPath>)->(&'static str,Option<Origin>)) {
        if let Some(w)=&mut self.writes {
            if w.pending {
                w.pending=false;
                if let Some(last)=w.recent.back_mut(){
                    let (source,entry)=classify(&w.history,&mut last.zero);
                    last.source=Some(source);
                    last.incoming=entry.map(|origin|Incoming{edge:w.edge,origin});
                    // Count only observed, conditionally produced zero words
                    // at the same store and indexed source. No destination
                    // identity or interpretation of the game is implied.
                    if w.include_init && last.end-last.start==4 && !w.visits.stores_limited {
                        let Some(g)=last.zero.as_mut().and_then(|z|z.guard.as_mut()) else{return};
                        let Some(f)=g.alu.as_ref().and_then(|a|a.path.inner.as_ref()).and_then(|c|c.field) else{return};
                        let (Some((id,_,size)),Some((load,_)))=(f.position,f.visit) else{return};
                        let key=(id,size,load,site);
                        if w.visits.stores.len()>=8192 && !w.visits.stores.contains_key(&key) {
                            w.visits.stores_limited=true;
                            return
                        }
                        let counts=w.visits.stores.entry(key).or_default();
                        g.prior=Some(*counts);
                        counts.count+=1;
                        counts.earlier_frames|=1u128<<w.current;
                    }
                }
            }
        }
    }

    // Count ordinary non-PC loads only. Snapshot at the parent read so the
    // terminal transfer itself cannot contribute a spurious return edge.
    #[inline]
    pub(crate) fn note_heap_load(&mut self,addr:u32,width:u32,site:u32,zero:bool) {
        let Some(w)=&mut self.writes else{return};
        if w.limited || w.allocated==0 || !(HEAP_BASE..HEAP_END).contains(&addr) {return}
        if w.loads.len()==8192 {w.loads.pop_front();}
        let counts=if w.load_sites.len()<32768 {
            Some(w.load_sites.entry(site).or_default())
        }else{w.load_sites.get_mut(&site)};
        let before=counts.map(|c|{
            let old=*c;
            c.0+=1;
            c.1+=u64::from(zero);
            old
        });
        w.loads.push_back(HeapLoad{addr,width,site,block:w.block,boundaries:w.boundaries,before,edge:w.edge});
        w.load_count+=1;
    }

    pub(crate) fn use_summary(&self,addr:u32,width:u32,site:u32)->String {
        let Some(w)=&self.writes else{return String::new()};
        let Some(last)=self.matching_store(addr,width) else{return String::new()};
        let first=w.load_count-w.loads.len() as u64;
        let Some((index,used))=w.loads.iter().enumerate().rev()
            .take_while(|(_,v)|v.block==w.block)
            .find(|(_,v)|v.addr==addr && v.site==site && v.width==width)
            else{return " use_blocks=unknown".into()};
        if first+(index as u64)<last.loads_before {return " use_blocks=unknown".into()}
        let previous=match last.loads_before.checked_sub(first) {
            Some(start)=>w.loads.range(start as usize..index)
                .filter(|v|v.addr==addr && v.width==width).count().to_string(),
            None=>"unknown".into(),
        };
        let (a,b)=(last.boundaries,used.boundaries);
        let mut msg=format!(" use_blocks={} use_slices={} use_hle={} use_calls={} use_returns={} previous_loads={previous} use_incoming={}",
            used.block-last.block,b.slices-a.slices,b.hle-a.hle,b.calls-a.calls,b.returns-a.returns,used.edge);
        if let Some((all,zero))=used.before {
            msg.push_str(&format!(" use_site_before={all} use_site_zero={zero}"));
        }
        msg
    }

    fn matching_store(&self,addr:u32,width:u32)->Option<&WriteEvent> {
        let w=self.writes.as_ref()?;
        if w.limited || width==0 || width>8 || addr<HEAP_BASE || addr>HEAP_END-width {return None}
        let start=addr as usize;
        let end=start+width as usize;
        let last=w.recent.iter().rev().find(|v|v.start<end && start<v.end)?;
        if last.start!=start || last.end!=end {return None}
        last.source?;
        Some(last)
    }

    pub(crate) fn last_store(&self,addr:u32,width:u32)->Option<(&'static str,&'static str)> {
        let last=self.matching_store(addr,width)?;
        Some((last.source?,if last.block==self.writes.as_ref()?.block {"current"}else{"prior"}))
    }

    pub(crate) fn incoming_store(&self,addr:u32,width:u32)->Option<&Incoming> {
        self.matching_store(addr,width)?.incoming.as_ref()
    }

    pub(crate) fn zero_path(&self,addr:u32,width:u32)->Option<&ZeroPath> {
        self.matching_store(addr,width)?.zero.as_ref()
    }

    pub(crate) fn write_epoch(&mut self,frame:u32) {
        if let Some(w)=&mut self.writes {
            mark_probe(|m|m.frame_start=m.io);
            if frame>120 {w.limited=true}
            else {w.current=frame as u16}
        }
    }

    // Cover capacity, including space a later in-place realloc may expose.
    // The heap index gates the final report on current request bounds.
    pub(crate) fn watch_block(&mut self,p:u32,cap:u32,frame:Option<u32>) {
        let Some(w)=&mut self.writes else{return};
        let selected=frame==Some(w.frame) || (w.include_next && frame==Some(w.frame+1))
            || (w.include_init && frame==Some(0));
        if w.include_init {w.payloads.allocate(p as usize,cap as usize,selected)}
        if !selected && w.allocated==0 {return}
        let mut reset=selected;
        w.chunks(p as usize,cap as usize,selected,|_,flags|{
            reset|=flags.iter().any(|v|*v!=0);
            flags.fill(if selected {WATCHED}else{0});
        });
        if reset {w.remember(p as usize,cap as usize);}
        w.pending=false;
    }

    #[inline]
    fn note_write(&mut self,start:usize,len:usize,kind:u16) {
        let Some(w)=&mut self.writes else{return};
        #[cfg(compat_probe)]
        if w.include_init {crate::probe::field_window::touch_write(start,len,kind==EXPOSED);}
        w.pending=false;
        w.stack.written(start,len,kind==EXPOSED);
        if w.allocated==0 || start>=HEAP_END as usize {return}
        if w.include_init {w.payloads.refs.written(start,len)}
        let buf=&self.buf;
        let source=match kind {
            STORE=>self.store_origin, FILL=>1, BYTES=>2, COPY=>3, _=>0,
        };
        let stamp=(w.current<<9)|(source<<6);
        let mut touched=false;
        w.chunks(start,len,false,|at,flags|{
            for (i,b) in flags.iter_mut().enumerate() {
                if *b==0 {continue}
                touched=true;
                *b=(*b&63)|kind|stamp;
                if kind!=EXPOSED && buf[at+i]!=0 {*b|=NONZERO}
            }
        });
        if touched {
            if w.include_init {w.payloads.write(start,&buf[start..start+len],kind,source,w.current)}
            w.remember(start,len);
            w.pending=kind==STORE && matches!(source,6|7);
        }
    }

    pub(crate) fn write_summary(&self,addr:u32,width:u32)->(&'static str,String) {
        self.writes.as_ref().map(|w|w.facts(addr,width)).unwrap_or(WriteFacts::Untracked).summary("")
    }

    pub(crate) fn visit_summary(&self,field:IndexedField,run:&IndexRun)->String {
        let Some(w)=&self.writes else{return String::new()};
        if w.visits.limited {return " visits=limited".into()}
        let (Some((id,_,size)),Some((site,_)),Some(before))=(field.position,field.visit,run.before)
            else{return " visits=unconfirmed".into()};
        let Some(SiteCounts{total,first,initialization,zeros,nonzero:positive,draws,last_draw,in_last})=w.visits.sites.get(&(id,size,site)) else{return " visits=unknown".into()};
        let (mut others,mut peers,mut nonzero)=(0,0,0);
        for (&(other,extent,location),counts) in &w.visits.sites {
            if extent!=size {continue}
            if other==id && location!=site {others+=1}
            if other!=id && location==site {
                peers+=1;
                if counts.nonzero>0 {nonzero+=1}
            }
        }
        format!(" site_before={before} site_first_frame={first} other_sites={others} site_peers={peers} peers_ever_nonzero={nonzero} site_total={total} site_frame0={initialization} site_zero_only={zeros} site_nonzero={positive} site_draws={} last_draw={last_draw} in_last={in_last}",draws.count_ones())
    }

    // At most one indexed read is sampled per block. It is committed at
    // block end, so use the store-time flag to order a same-block pair.
    pub(crate) fn visit_intervals(&self,addr:u32,width:u32,field:IndexedField,run:&IndexRun)->Option<String> {
        let store=self.matching_store(addr,width)?;
        let visits=&self.writes.as_ref()?.visits;
        if visits.limited || visits.dropped_through.is_some_and(|b|b>=store.block) {return None}
        let (id,_,size)=field.position?;
        let (site,n)=field.visit?;
        let key=(id,size,site);
        let total=visits.sites.get(&key)?.total;
        let end=n.checked_add(1)?;
        let inside=end.checked_sub(run.before?)?.checked_sub(run.samples as u64)?;
        let mut after=0u64;
        let mut aligned=run.coverage=="full-stride" || run.coverage=="whole";
        let stride=size.checked_div(run.samples as u32)?;
        for &(block,k,off) in &visits.recent {
            if k!=key || block<store.block || (block==store.block && store.read_before) {continue}
            aligned &= u64::from(off)==after*u64::from(stride);
            after+=1;
        }
        let until=total.checked_sub(after)?.checked_sub(end)?;
        let shape=if after==0 {"none"}else if aligned && after==run.samples as u64 {"same-span"}else{"other"};
        Some(format!(" site_interleaved={inside} site_until_store={until} site_after_store={after} after_shape={shape} next_scan={}",run.follow))
    }

    // Compare the unsampled bytes only at fault time, without reading
    // guest contents. Limit total inspection to one small live allocation.
    pub(crate) fn gap_history(&self,heap:&crate::hle::heap::Heap,field:IndexedField,run:&IndexRun)->&'static str {
        let Some(w)=&self.writes else{return "unknown"};
        let Some((serial,_,size))=field.position else{return "unknown"};
        if run.coverage!="full-stride" || run.samples<2 || size>65536 {return "unknown"}
        let stride=size/run.samples as u32;
        if stride<=4 || stride*run.samples as u32!=size {return "unknown"}
        let Some(p)=heap.same_payload(serial,size) else{return "changed"};
        let mut incomplete=false;
        for off in 0..size {
            if off%stride<4 {continue}
            match w.facts(p+off,1).observed_nonzero() {
                Some(true)=>return "nonzero",
                Some(false)=>(),
                None=>incomplete=true,
            }
        }
        if incomplete {"unknown"}else{"zero-only"}
    }

    #[cfg(compat_test)]
    pub(crate) fn write_state(&self,addr:u32,width:u32)->&'static str {
        self.write_summary(addr,width).0
    }
}

// No formatting or allocation in the read path. The same bit interpretation
// is used for the faulting field and the earlier indexed operand.
#[derive(Clone,Copy)]
pub(crate) enum WriteFacts {
    Untracked, Incomplete, Exposed,
    Known {all:u16,stamp:Option<u16>,varied:bool,partial:bool},
}

impl WriteTrace {
    fn facts(&self,addr:u32,width:u32)->WriteFacts {
        let none=WriteFacts::Untracked;
        if self.limited {return WriteFacts::Incomplete}
        if width==0 || width>8 || addr<HEAP_BASE || addr>HEAP_END-width {return none}
        let mut all=0;
        let mut touched=0;
        let mut stamp=None;
        let mut varied=false;
        for p in addr..addr+width {
            let idx=(p-HEAP_BASE) as usize;
            let Some(page)=&self.pages[idx/PAGE] else{return none};
            let b=page[idx%PAGE];
            if b==0 {return none}
            all|=b;
            if b&WRITTEN!=0 {
                touched+=1;
                if *stamp.get_or_insert(b>>6)!=b>>6 {varied=true}
            }
        }
        if all&EXPOSED!=0 {return WriteFacts::Exposed}
        WriteFacts::Known{all,stamp,varied,partial:touched!=width}
    }
}

impl WriteFacts {
    pub(crate) fn observed_nonzero(self)->Option<bool> {
        match self {
            Self::Known{all,stamp:Some(_),partial:false,..}=>Some(all&NONZERO!=0),
            Self::Known{all,..} if all&NONZERO!=0=>Some(true),
            _=>None,
        }
    }

    pub(crate) fn summary(self,prefix:&str)->(&'static str,String) {
        let (all,stamp,varied,partial)=match self {
            Self::Untracked=>return ("untracked","none".into()),
            Self::Incomplete=>return ("incomplete","unknown".into()),
            Self::Exposed=>return ("unknown","mutable-slice".into()),
            Self::Known{all,stamp,varied,partial}=>(all,stamp,varied,partial),
        };
        let state=if stamp.is_none() {"unseen"} else if partial {"partial"}
            else if all&NONZERO!=0 {"nonzero"} else {"zero-only"};
        let mut kind=KINDS.iter().filter(|(bit,_)|all&bit!=0)
            .map(|(_,name)|*name).collect::<Vec<_>>().join("+");
        if let Some(last)=stamp {
            if varied || partial {kind.push_str(&format!(" {prefix}last_write=varied"))}
            else {
                kind.push_str(&format!(" {prefix}last_write={} {prefix}last_frame={}",SOURCES[(last&7) as usize],last>>3));
            }
        }else{kind.push_str("none")}
        (state,kind)
    }
}
