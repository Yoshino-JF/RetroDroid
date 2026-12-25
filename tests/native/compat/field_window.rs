// Bounded trace of completed host actions. The allocation snapshot holds
// only the monotonic event count. Guest pointers and resource names are
// never part of the ring or its output.
use std::collections::{BTreeMap,VecDeque};

const LIMIT:usize=16384;
include!("field_ranges.rs");
include!("field_use.rs");

#[derive(Clone,Copy)]
pub(super) enum Event {
    Call(&'static str),
    Read {slot:u8,head:bool,n:u32,short:bool},
    Logical {slot:u8,n:u32,pos:u64,dest:Destination,flags:u32,division:u8},
    NewBuffer(u32),
    Bind(u32),
    Upload {id:u32,alloc:bool,n:u32,data:bool},
    Texture {n:u32},
    Error(u32),
}
#[derive(Default)]
struct Window {
    slots:BTreeMap<String,u8>,
    recent:VecDeque<Event>,
    total:u64,
}
impl Window {
    fn slot(&mut self,key:&str)->u8 {
        if let Some(&slot)=self.slots.get(key) {return slot}
        if self.slots.len()>=128 || key.len()>255 {return 0}
        let slot=self.slots.len() as u8+1;
        self.slots.insert(key.to_owned(),slot);
        slot
    }
    fn push(&mut self,event:Event) {
        if self.recent.len()==LIMIT {self.recent.pop_front();}
        self.recent.push_back(event);
        self.total+=1;
    }
    fn summary(&self,label:&str,after:u64,through:u64,expected_gl:u64,expected_reads:u64)->String {
        let base=self.total-self.recent.len() as u64;
        if after<base || through>self.total || after>through {
            return format!("Guest field {label} limited")
        }
        let mut counts=BTreeMap::new();
        let mut archives=BTreeMap::<u8,(u64,u64,u64)>::new();
        let mut logical=BTreeMap::<u8,(u64,u64)>::new();
        let mut buffers=BTreeMap::<u32,(bool,bool,bool)>::new();
        let (mut reads,mut bytes,mut uploaded,mut tex)=(0u64,0u64,0u64,0u64);
        for &event in self.recent.range((after-base) as usize..(through-base) as usize) {
            let mut add=|label:&'static str|*counts.entry(label).or_insert(0u64)+=1;
            match event {
                Event::Call(label)=>add(label),
                Event::Logical{slot,n,..}=>{
                    let r=logical.entry(slot).or_default();
                    r.0+=1;r.1+=u64::from(n);
                }
                Event::Read{slot,head,n,short}=>{
                    let r=archives.entry(slot).or_default();
                    r.0+=1;r.1+=u64::from(head);r.2+=u64::from(n);
                    reads+=1;bytes+=u64::from(n);
                    if short {add("short")}
                }
                Event::NewBuffer(id)=>{
                    if id==0 {add("buffer_zero")}
                    else if buffers.insert(id,(false,false,false)).is_some() {add("buffer_reused")}
                }
                Event::Bind(id)=>{
                    if id!=0 {add("buffer_bind")}
                    if let Some(b)=buffers.get_mut(&id) {b.0=true}
                }
                Event::Upload{id,alloc,n,data}=>{
                    if alloc {add("storage")}else{add("subdata")}
                    if !data {add("null_buffer")}
                    if data {uploaded+=u64::from(n)}
                    if let Some(b)=buffers.get_mut(&id) {b.1|=alloc;b.2|=data && n!=0}
                    else {add("storage_outside")}
                }
                Event::Texture{n}=>{
                    if n==0 {add("empty_texture")}else{add("texture_data")}
                    tex+=u64::from(n);
                }
                Event::Error(code)=>add(match code {0=>"error_clear",0x0502=>"error_invalid_op",_=>"error_other"}),
            }
        }
        let gl=counts.get("gl").copied().unwrap_or(0);
        let complete=reads==expected_reads && gl==expected_gl && !archives.contains_key(&0) && !logical.contains_key(&0);
        let mut msg=format!("Guest field {label} complete={complete} reads={reads} bytes={bytes} files={} buffers={} bound={} allocated={} populated={} upload_bytes={uploaded} texture_bytes={tex}",
            archives.len(),buffers.len(),buffers.values().filter(|v|v.0).count(),
            buffers.values().filter(|v|v.1).count(),buffers.values().filter(|v|v.2).count());
        for (k,v) in counts {msg.push_str(&format!(" {k}={v}"))}
        for (slot,(blocks,heads,amount)) in archives.iter().take(16) {
            msg.push_str(&format!(" file{slot}={blocks}/{heads}/{amount}"));
        }
        for (slot,(calls,amount)) in logical.iter().take(16) {
            msg.push_str(&format!(" logical{slot}={calls}/{amount}"));
        }
        if archives.len()>16 || logical.len()>16 {msg.push_str(" files_truncated=true")}
        msg
    }
}

#[cfg(compat_probe)]
thread_local! {
    static AUDIT:std::cell::RefCell<Option<Window>>=const {std::cell::RefCell::new(None)};
}
#[cfg(compat_probe)]
pub(super) fn reset(on:bool) {
    WATCH.with(|c|c.set(Watch::default()));
    AUDIT.with(|a|*a.borrow_mut()=on.then(Window::default));
}
#[cfg(compat_probe)]
pub(super) fn record(event:Event) {
    AUDIT.with(|a|if let Some(w)=a.borrow_mut().as_mut(){
        w.push(event);
        crate::mem::mark_probe(|m|m.event_count=w.total);
    })
}
#[cfg(compat_probe)]
pub(crate) fn cold(key:&str,n:u32,head:bool,short:bool) {
    AUDIT.with(|a|if let Some(w)=a.borrow_mut().as_mut(){
        let slot=w.slot(key);
        w.push(Event::Read{slot,head,n,short});
        crate::mem::mark_probe(|m|m.event_count=w.total);
    })
}
#[cfg(compat_probe)]
pub(crate) fn logical(key:&str,pos:u64,n:u32,heap:&Heap,addr:u32) {
    super::observe_asset_range(key,pos,n,false);
    // A short stack delivery is observed only to the next logical read.
    // It must never displace a live large-read watch.
    let current=WATCH.with(|c|c.get());
    if n>=LARGE || current.flags&SMALL_STACK!=0 {touch(0,usize::MAX,NEXT)}
    AUDIT.with(|a|if let Some(w)=a.borrow_mut().as_mut(){
        let slot=w.slot(key);
        let dest=destination(heap,addr,n);
        let dispatch=DISPATCH.with(|d|d.get());
        let short=n>0 && n<LARGE && matches!(dest,Destination::Stack)
            && (current.sequence==0 || current.flags&SMALL_STACK!=0);
        let flags=(dispatch.route & READ_ROUTES) | if short {SMALL_STACK}else{0};
        w.push(Event::Logical{slot,n,pos,dest,flags,division:NO_DIVISION});
        if short || (n>=LARGE && matches!(dest,Destination::Heap(..))) {
            WATCH.with(|c|c.set(Watch{lo:addr as usize,hi:(addr+n) as usize,sequence:w.total,flags,
                started:dispatch.instructions,entry:dispatch.index,remaining:0,origin:dispatch.tid,division:NO_DIVISION}));
        }
        crate::mem::mark_probe(|m|m.event_count=w.total);
    })
}
#[cfg(compat_probe)]
pub(crate) fn report(start:crate::mem::Milestone,end:crate::mem::Milestone,heap:&Heap,parent:Option<u64>,table:u64,measured:Option<(u64,u64)>) {
    AUDIT.with(|a|if let Some(w)=a.borrow().as_ref(){
        super::emit(&w.summary("prior",0,start.event_count,start.gl,start.reads));
        super::emit(&w.summary("window",start.event_count,end.event_count,end.gl-start.gl,end.reads-start.reads));
        let ranges=w.ranges(start.event_count,heap,parent,table,measured);
        super::emit(&ranges);
        if ranges.starts_with("Guest ranges calls=") {
            for msg in w.handoffs(start.event_count) {super::emit(&msg)}
        }
    })
}

#[cfg(compat_test)]
pub(super) fn cases() {
    use Event::*;
    let mut w=Window::default();
    assert_eq!(w.slot("a"),1);
    assert_eq!(w.slot("b"),2);
    assert_eq!(w.slot("a"),1);
    assert_eq!(w.slot(&"x".repeat(256)),0);
    w.push(Call("before"));
    w.push(Read{slot:1,head:true,n:3,short:false});
    let start=w.total;
    for event in [Read{slot:2,head:false,n:7,short:false},Read{slot:2,head:true,n:4,short:true},
        Call("gl"),NewBuffer(17),Bind(17),Upload{id:17,alloc:true,n:40,data:false},
        Upload{id:17,alloc:false,n:8,data:true},Texture{n:16},Error(0x0502),Error(0)] {
        w.push(event);
    }
    w.push(Logical{slot:2,n:6,pos:0,dest:Destination::Other,flags:0,division:NO_DIVISION});
    assert!(w.summary("prior",0,start,0,1).contains("file1=1/1/3"));
    let s=w.summary("window",start,w.total,1,2);
    assert!(s.contains("logical2=1/6"));
    assert!(s.contains("complete=true reads=2 bytes=11 files=1 buffers=1 bound=1 allocated=1 populated=1 upload_bytes=8 texture_bytes=16"),"{s}");
    assert!(s.contains("file2=2/1/11") && s.contains("error_invalid_op=1") && s.contains("short=1") && !s.contains("before"));
    assert!(w.summary("window",start,w.total,1,3).contains("complete=false"));
    for _ in 0..LIMIT {w.push(Call("gl"))}
    assert_eq!(w.summary("window",start,w.total,1,2),"Guest field window limited");
    assert!(w.summary("window",w.total-LIMIT as u64,w.total,LIMIT as u64,0).contains("complete=true"));
    println!("PASS field window boundaries, upload pairing, anonymous reads and eviction");
    range_cases();
    watch_cases();
}
