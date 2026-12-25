// Probe-only metadata. IDs and positions are private to the allocation
// observation window. A matching word alone does not establish ownership.
// Guest workers are cooperative on one host thread. These are cumulative
// host call counts, independent of verbose logging or the guest clock.
#[derive(Default,Clone,Copy)]
pub(crate) struct Milestone {
    pub(crate) io:ScanIo,
    pub(crate) frame_start:ScanIo,
    pub(crate) stage:&'static str,
    pub(crate) sizes:u64,
    pub(crate) misses:u64,
    pub(crate) reads:u64,
    pub(crate) gl:u64,
    pub(crate) creates:u64,
    #[cfg(compat_probe)]
    pub(crate) dir_reads:u64,
    #[cfg(compat_probe)]
    pub(crate) event_count:u64,
}
thread_local! {
    static TIMELINE:std::cell::Cell<Milestone>=std::cell::Cell::new(Milestone::default());
}
pub(crate) fn mark_probe(update:impl FnOnce(&mut Milestone)) {
    TIMELINE.with(|t|{let mut v=t.get();update(&mut v);t.set(v)});
}
impl Milestone {
    pub(crate) fn now()->Self {TIMELINE.with(|t|t.get())}
    fn describe(self,key:&str)->String {
        let Self{stage,sizes,misses,reads,gl,creates,..}=self;
        let stage=if stage.is_empty() {"unknown"}else{stage};
        format!(" {key}_phase={stage} {key}_sizes={sizes} {key}_misses={misses} {key}_reads={reads} {key}_gl={gl} {key}_creates={creates}")
    }
}

pub(crate) struct IndexBase {
    pub(crate) role:&'static str,
    pub(crate) kind:&'static str,
    pub(crate) area:&'static str,
    pub(crate) load:Option<(u64,usize,u8)>,
    pub(crate) adjacent:(bool,bool),
}
impl Default for IndexBase {
    fn default()->Self {Self{role:"unknown",kind:"unknown",area:"unknown",load:None,adjacent:(false,false)}}
}

#[derive(PartialEq,Eq,PartialOrd,Ord,Clone,Copy)]
enum Slot {
    Live(u64,u32,u32),
    Image(u32),
    Static(u32),
}
impl Slot {
    fn locate(heap:&crate::hle::heap::Heap,p:u32)->Option<Self> {
        if (LIB_BASE..=STATIC_BASE-4).contains(&p) {return Some(Self::Image(p))}
        if (STATIC_BASE..=STATIC_END-4).contains(&p) {return Some(Self::Static(p))}
        let (serial,off,size)=heap.indexed_position(p)?;
        Some(Self::Live(serial,off,size))
    }
    fn resolve(self,heap:&crate::hle::heap::Heap)->Option<u32> {
        match self {
            Self::Live(id,off,size)=>heap.same_payload(id,size)?.checked_add(off),
            Self::Static(p)|Self::Image(p)=>Some(p),
        }
    }
}
#[derive(Default)]
struct References {
    pending:Vec<(usize,u8,u32,u32,u64,Option<u64>)>,
    // The counter starts at the actual load, before any later write
    // in the same block. A new slot lifetime gets a new baseline.
    writes:std::collections::BTreeMap<usize,u64>,
    recent:std::collections::VecDeque<((u64,usize,u8),u64,Slot)>,
    slots:std::collections::BTreeMap<Slot,(u64,u64,u64,u64)>,
    counts:std::collections::BTreeMap<(u64,Slot),u64>,
    owner_baselines:std::collections::BTreeMap<(u64,Slot),u64>,
    limited:bool,
}
impl References {
    fn written(&mut self,start:usize,len:usize) {
        if self.writes.is_empty() || len==0 || self.limited {return}
        let end=start.saturating_add(len);
        for (_,n) in self.writes.range_mut(start.saturating_sub(3)..end) {*n+=1}
    }
    fn commit(&mut self,heap:&crate::hle::heap::Heap,block:u64) {
        for (index,rt,addr,target,baseline,owner_total) in self.pending.drain(..) {
            let Some((id,0,_))=heap.indexed_position(target) else{continue};
            let Some(slot)=Slot::locate(heap,addr) else{continue};
            if self.counts.len()>=65536 && !self.counts.contains_key(&(id,slot)) {
                self.limited=true;
                continue
            }
            *self.counts.entry((id,slot)).or_default()+=1;
            if let Some(n)=owner_total {self.owner_baselines.entry((id,slot)).or_insert(n);}
            let v=self.slots.entry(slot).or_insert((id,0,0,baseline));
            if v.0!=id {v.0=id;v.1+=1}
            v.2+=1;
            if self.recent.len()==8192 {self.recent.pop_front();}
            self.recent.push_back(((block,index,rt),id,slot));
        }
    }
}

impl Memory {
    #[inline]
    pub(crate) fn note_reference(&mut self,index:usize,rt:u8,addr:u32,value:u32,equal:u8) {
        let Some(w)=self.writes.as_mut().filter(|w|w.include_init && !w.limited) else{return};
        if w.indexed_word.is_some_and(|v|v.0==index) {w.read_regions.equal=equal}
        if index>=32 || value&7!=0 || !(HEAP_BASE..HEAP_END).contains(&value)
            || !(LIB_BASE..HEAP_END).contains(&addr) {return}
        if w.payloads.live.contains_key(&(value as usize)) {
            let refs=&mut w.payloads.refs;
            if refs.limited {return}
            if refs.writes.len()>=65536 && !refs.writes.contains_key(&(addr as usize)) {
                refs.limited=true;
                return
            }
            let baseline=*refs.writes.entry(addr as usize).or_default();
            let owner_total=w.payloads.live.range(..=addr as usize).next_back()
                .filter(|(_,v)|addr as usize+4<=v.end).map(|(_,v)|v.total);
            refs.pending.push((index,rt,addr,value,baseline,owner_total));
        }
    }
    pub(crate) fn reference_summary(&self,heap:&crate::hle::heap::Heap,field:IndexedField,base:&IndexBase,samples:usize)->String {
        let mut msg=format!(" index_origin={} index_producer={}",base.role,base.kind);
        if base.area!="unknown" {msg.push_str(&format!(" index_area={}",base.area))}
        let Some(w)=self.writes.as_ref().filter(|w|w.include_init && !w.limited) else{return msg};
        let Some((id,_,size))=field.position else{return msg};
        let Some(p)=heap.same_payload(id,size) else{return msg+" ref_state=changed"};
        let refs=&w.payloads.refs;
        if refs.limited {return msg+" ref_state=limited"}
        let mut slots=0;
        let mut loads=0;
        for ((serial,_),n) in &refs.counts {
            if *serial==id {slots+=1;loads+=n}
        }
        msg.push_str(&format!(" ref_slots={slots} ref_loads={loads}"));
        if let Some(v)=w.payloads.live.get(&(p as usize)).filter(|v|v.first_site.is_some()) {
            let mut peers=0;
            let mut nonzero=0;
            for (&other,o) in &w.payloads.live {
                if other!=p as usize && o.end-other==v.end-p as usize && o.first_site==v.first_site {
                    peers+=1;
                    if !o.exposed && o.nonzero!=0 {nonzero+=1}
                }
            }
            msg.push_str(&format!(" writer_peers={peers} writer_peers_nonzero={nonzero}"));
        }
        let Some(load)=base.load else{return msg+" ref_state=unconfirmed"};
        let Some(&(_,_,slot))=refs.recent.iter().rev().find(|&&(k,s,_)|k==load && s==id)
            else{return msg+" ref_state=unconfirmed"};
        let (_,switches,total,baseline)=refs.slots[&slot];
        let area=match slot {Slot::Image(_)=>"image",Slot::Static(_)=>"static",Slot::Live(..)=>"heap"};
        if base.area=="unknown" {msg.push_str(&format!(" index_area={area}"))}
        let matched=refs.counts[&(id,slot)];
        msg.push_str(&format!(" ref_matched={matched} ref_total={total} ref_switches={switches}"));
        let Some(addr)=slot.resolve(heap) else{return msg+" ref_state=slot-changed"};
        let word=self.r32(addr);
        let state=if word==p {"same"}else if word==0 {"zero"}
            else if matches!(heap.indexed_position(word),Some((_,0,_))) {"different-live"}else{"other"};
        msg.push_str(&format!(" ref_state={state}"));
        let touches=refs.writes[&(addr as usize)]-baseline;
        msg.push_str(&format!(" ref_touches={touches}"));
        let classify=|neighbor:Option<u32>,loaded:bool|{
            if !loaded {return "not-loaded"}
            let Some(neighbor)=neighbor else{return "unknown"};
            if let Slot::Live(id,_,size)=slot {
                if !matches!(heap.indexed_position(neighbor),Some((i,_,s)) if i==id && s==size) {return "outside"}
            }else{return "unknown"}
            match self.r32(neighbor) {
                0=>"zero",
                x if x==p=>"same-base",
                x if x==p+size=>"request-end",
                x if x>p && x<p+size=>"interior",
                x if x as usize==samples=>"sample-count",
                x if x as usize+1==samples=>"sample-mask",
                x if x==size=>"request-size",
                x if matches!(heap.indexed_position(x),Some((_,0,_)))=>"live-base",
                _=>"other",
            }
        };
        let left=classify(addr.checked_sub(4),base.adjacent.0);
        let right=classify(addr.checked_add(4),base.adjacent.1);
        msg.push_str(&format!(" ref_prev_at_fault={left} ref_next_at_fault={right}"));
        if let Some((activity,frame))=heap.field_epoch(addr,4) {
            msg.push_str(&format!(" ref_activity={activity} ref_frame={frame}"));
            let (state,kind)=w.facts(addr,4).summary("ref_");
            msg.push_str(&format!(" ref_history={state} ref_kind={kind}"));
        }
        if let Slot::Live(owner,offset,_)=slot {
            let mut parents=0;
            let mut parent_area="none";
            let mut loads=0;
            let mut others=std::collections::BTreeSet::new();
            for (&(target,source),&n) in &refs.counts {
                if target==owner {
                    parents+=1;
                    loads+=n;
                    let area=match source {Slot::Image(_)=>"image",Slot::Static(_)=>"static",Slot::Live(..)=>"heap"};
                    if parents==1 {parent_area=area}
                    else if parent_area!=area {parent_area="mixed"}
                }
                if matches!(source,Slot::Live(i,..) if i==owner) && source!=slot {others.insert(source);}
            }
            msg.push_str(&format!(" owner_ref_slots={parents} owner_ref_loads={loads} owner_other_slots={} owner_ref_area={parent_area}",others.len()));
            if let Some(v)=w.payloads.live.get(&((addr-offset) as usize)) {
                msg.push_str(&v.born.describe("owner"));
                msg.push_str(&format!(" owner_writes={} owner_last_frame={} owner_exposed={}",v.total,v.last_frame,v.exposed));
                if let Some(n)=refs.owner_baselines.get(&(id,slot)) {
                    msg.push_str(&format!(" owner_after_ref={}",v.total-n));
                }
            }
        }
        if let Some(v)=w.payloads.live.get(&(p as usize)) {
            msg.push_str(&v.born.describe("table"));
            if let Some(first)=v.first_index {msg.push_str(&first.describe("first_index"))}
            msg.push_str(&format!(" base_samples={} base_during_surface={} base_before_more_reads={}",v.base_samples,v.base_surface,v.base_same_reads));
        }
        msg
    }
}
