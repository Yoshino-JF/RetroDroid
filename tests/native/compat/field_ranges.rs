// Offsets are relative to one guest file or allocation. Only aggregates
// leave this module. Do not keep raw guest pointers, payloads, or names.
use crate::hle::heap::Heap;
use std::collections::BTreeSet;

#[derive(Clone,Copy)]
pub(super) enum Destination {
    Heap(u64,u32),
    Stack,
    Unresolved,
    Other,
}
fn destination(heap:&Heap,addr:u32,n:u32)->Destination {
    use crate::mem::{HEAP_BASE,HEAP_END,STACK_BASE,STACK_END};
    if n==0 {return Destination::Other}
    if let Some((serial,offset,_))=heap.payload_position(addr,n) {
        Destination::Heap(serial,offset)
    }else if (HEAP_BASE..HEAP_END).contains(&addr) {Destination::Unresolved}
    else if addr>=STACK_BASE && addr.checked_add(n).is_some_and(|end|end<=STACK_END) {Destination::Stack}
    else {Destination::Other}
}

// Half-open intervals within just one file or allocation. Do not merge
// equal offsets belonging to different identities.
fn coverage(mut spans:Vec<(u64,u64)>)->u64 {
    spans.sort_unstable();
    let mut end=0;
    let mut total=0;
    for (lo,hi) in spans {
        total+=hi.saturating_sub(lo.max(end));
        end=end.max(hi);
    }
    total
}

#[derive(Default)]
struct FileRanges {
    usage:UseCounts,
    prior:Vec<(u64,u64)>,
    reads:Vec<(u64,u64,Destination)>,
    bytes:u64,
}
impl FileRanges {
    fn summary(&self,slot:u8,sizes:&BTreeMap<u64,Option<u32>>,parent:Option<u64>,table:u64)->String {
        let spans:Vec<_>=self.reads.iter().map(|&(l,r,_)|(l,r)).collect();
        let unique=coverage(spans.clone());
        let prior=coverage(self.prior.clone());
        let together=coverage(self.prior.iter().copied().chain(spans).collect());
        let mut exact=BTreeSet::new();
        let mut targets=BTreeMap::<u64,Vec<(u64,u64)>>::new();
        let (mut duplicate,mut max_read,mut stack,mut other,mut unresolved)=(0,0,0,0,0);
        let (mut live,mut ended,mut shrunk,mut parent_bytes,mut table_bytes)=(0,0,0,0,0);
        for &(lo,hi,dest) in &self.reads {
            let n=hi-lo;
            if !exact.insert((lo,hi)) {duplicate+=n}
            max_read=max_read.max(n);
            match dest {
                Destination::Other=>other+=n,
                Destination::Stack=>stack+=n,
                Destination::Unresolved=>unresolved+=n,
                Destination::Heap(id,offset)=>{
                    let start=u64::from(offset);
                    targets.entry(id).or_default().push((start,start+n));
                    if Some(id)==parent {parent_bytes+=n}
                    if id==table {table_bytes+=n}
                    match sizes[&id] {
                        None=>ended+=n,
                        Some(limit) if start+n>u64::from(limit)=>shrunk+=n,
                        Some(_)=>live+=n,
                    }
                }
            }
        }
        let heap_unique:u64=targets.values().cloned().map(coverage).sum();
        format!(" slot{slot} calls={} bytes={} unique={unique} repeated={} exact_repeat={duplicate} prior_overlap={} max_read={max_read} heap_ids={} heap_unique={heap_unique} live={live} retired={ended} shrunk={shrunk} parent={parent_bytes} table={table_bytes} stack={stack} unresolved={unresolved} other={other}",
            self.reads.len(),self.bytes,self.bytes-unique,prior+unique-together,targets.len())
    }
}

impl Window {
    fn ranges(&self,after:u64,heap:&Heap,parent:Option<u64>,table:u64,measured:Option<(u64,u64)>)->String {
        // Computing overlap with all earlier reads needs the complete prefix.
        let limited="Guest ranges limited";
        if self.total!=self.recent.len() as u64 || after>self.total {return limited.into()}
        let mut files=BTreeMap::<u8,FileRanges>::new();
        let mut sizes=BTreeMap::new();
        let (mut calls,mut bytes)=(0u64,0u64);
        for (i,&event) in self.recent.iter().enumerate() {
            let Event::Logical{slot,n,pos,dest,flags,..}=event else{continue};
            if slot==0 {return limited.into()}
            let Some(end)=pos.checked_add(u64::from(n)) else{return limited.into()};
            let f=files.entry(slot).or_default();
            if (i as u64)<after {
                if n>0 {f.prior.push((pos,end))}
                continue
            }
            calls+=1;
            if n==0 {continue}
            bytes+=u64::from(n);
            f.reads.push((pos,end,dest));
            f.bytes+=u64::from(n);
            if let Destination::Heap(id,_)=dest {
                sizes.entry(id).or_insert(None);
                f.usage.account(n,flags);
            }
        }
        if measured!=Some((calls,bytes)) || !heap.current_sizes(&mut sizes) {return limited.into()}
        let mut order:Vec<_>=files.iter().filter(|(_,f)|f.bytes!=0).collect();
        order.sort_by_key(|(_,f)|std::cmp::Reverse(f.bytes));
        let mut msg=format!("Guest ranges calls={calls} bytes={bytes} files={} shown={}",order.len(),order.len().min(4));
        for (&slot,f) in order.into_iter().take(4) {
            msg.push_str(&f.summary(slot,&sizes,parent,table));
            msg.push_str(&f.usage.summary());
        }
        msg
    }
}

#[cfg(compat_test)]
fn range_cases() {
    use crate::mem::{HEAP_BASE,HEAP_END,STACK_BASE,Memory};
    let mut mem=Memory::new();
    let mut heap=Heap::new(HEAP_BASE,HEAP_END);
    let mut w=Window::default();
    let p=heap.malloc(&mut mem,13);
    let id=heap.indexed_position(p).unwrap().0;
    assert_eq!(heap.payload_position(p+12,1),Some((id,12,13)));
    assert_eq!(heap.payload_position(p+12,2),None);
    assert_eq!(heap.payload_position(p,0),None);
    let read=|slot,pos,n,addr,heap:&Heap|Event::Logical{slot,pos,n,dest:destination(heap,addr,n),flags:0,division:NO_DIVISION};
    w.push(read(1,0,8,p,&heap));
    w.push(read(2,8,5,p,&heap));
    let start=w.total;
    w.push(read(1,4,6,p,&heap));
    w.push(read(1,4,6,p,&heap));
    w.push(read(1,8,4,p+6,&heap));
    assert!(heap.free(&mut mem,p));
    let q=heap.malloc(&mut mem,13);
    assert_eq!(q,p);
    let id2=heap.indexed_position(q).unwrap().0;
    w.push(read(1,12,1,q+12,&heap));
    w.push(read(1,3,2,q,&heap));
    w.push(read(2,0,4,STACK_BASE,&heap));
    w.push(read(2,4,2,q+12,&heap));
    w.push(read(2,4,0,q,&heap));
    assert_eq!(heap.realloc(&mut mem,q,8),q);
    let msg=w.ranges(start,&heap,Some(id2),id,Some((8,25)));
    assert!(msg.contains("slot1 calls=5 bytes=19 unique=10 repeated=9 exact_repeat=6 prior_overlap=5 max_read=6"),"{msg}");
    assert!(msg.contains("heap_ids=2 heap_unique=13 live=2 retired=16 shrunk=1 parent=3 table=16"),"{msg}");
    assert!(msg.contains("slot2 calls=2 bytes=6 unique=6 repeated=0 exact_repeat=0 prior_overlap=0"),"{msg}");
    assert!(msg.contains("stack=4 unresolved=2"),"{msg}");
    assert!(w.ranges(start,&heap,None,id,Some((8,24))).ends_with("limited"));
    w.push(read(2,u64::MAX,1,q,&heap));
    assert!(w.ranges(start,&heap,None,id,Some((9,26))).ends_with("limited"));
    println!("PASS logical ranges overlap, cache history, allocation reuse, shrink, short tail and bounds");
}
