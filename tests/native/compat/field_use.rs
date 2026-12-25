// Track the newest large heap delivery until the next large read, a
// write/exposure, or a change of lifetime. This is access evidence only.
// The temporary watch is separate from the event history.
const LARGE:u32=4096;
pub(crate) const LOAD:u32=1;
const DEEP:u32=2;
pub(crate) const COPY_SOURCE:u32=4;
const WHOLE_COPY:u32=8;
pub(crate) const BORROW:u32=16;
pub(crate) const RELEASE:u32=32;
pub(crate) const OVERWRITE:u32=64;
const NEXT:u32=128;
const TAIL:u32=256;
const STOP:u32=RELEASE|OVERWRITE|NEXT;
pub(crate) const RAW:u32=1<<9;
const HLE_RAW:u32=1<<10;
const FREAD:u32=1<<11;
const READ:u32=1<<12;
const MMAP:u32=1<<13;
const READ_ROUTES:u32=FREAD|READ|MMAP;
const FREE:u32=1<<14;
const MUNMAP:u32=1<<15;
const REALLOC:u32=1<<16;
pub(crate) const IN_PLACE:u32=1<<17;
const FIRST_CALL:u32=1<<18;
const SHORT_LIVED:u32=1<<19;
const STRING_SCAN:u32=1<<20;
const FULL_RETURN:u32=1<<21;
const BYTE_ITEMS:u32=1<<22;
const AFTER_SHIFT:u32=23;
const AFTER_MASK:u32=31<<AFTER_SHIFT;
const SECOND_CALL:u32=1<<28;
const THIRD_CALL:u32=1<<29;
const LATER_CALL:u32=1<<30;
const SMALL_STACK:u32=1<<31;
// RELEASE and OVERWRITE are mutually exclusive terminal events. Reuse
// release detail bits only for OVERWRITE on short stack observations.
const STACK_FULL_WRITE:u32=FIRST_CALL;
const STACK_EXPOSED:u32=SECOND_CALL;
// These bits describe only a follow-up to a partial stack write. The
// original LOAD, RAW and STOP observations are frozen at that first write.
const RESIDUAL_HIT:u32=THIRD_CALL;
const RESIDUAL_GONE:u32=LATER_CALL;
const RESIDUAL_CANCEL:u32=RESIDUAL_HIT|RESIDUAL_GONE;
const RESIDUAL_LIMIT:usize=u64::BITS as usize;
const AFTER:[&str;32]=["none","free","close","position","read","alloc","memory","graphics","thread","clock","error","other","map","unmap",
    "open","log","new","delete","aeabi_mem","aeabi_div","str","format","cxa","stat","stream","dl","math","sleep","env","write","jni","random"];
const DIVISIONS:[&str;6]=["same_zero_divisor","same_zero_quotient","same_nonzero_quotient",
    "other_zero_divisor","other_zero_quotient","other_nonzero_quotient"];
const NO_DIVISION:u8=0;
fn next_kind(name:&str)->u32 {
    let k=match name {
        "free"=>1,"fclose"|"close"=>2,"fseek"|"ftell"|"lseek"|"rewind"|"ftello"|"fseeko"|"fgetpos"|"fsetpos"=>3,
        "fread"|"read"|"fgetc"|"getc"=>4,"malloc"|"realloc"|"calloc"=>5,
        "memcpy"|"memmove"|"memset"|"memcmp"|"strlen"=>6,
        n if n.starts_with("gl")=>7,n if n.starts_with("pthread_")=>8,
        "clock_gettime"|"gettimeofday"=>9,"ferror"|"feof"|"__errno"=>10,
        "mmap"=>12,"munmap"=>13,"fopen"|"open"=>14,
        n if n.starts_with("__android_log")=>15,
        n if n.starts_with("_Zn")=>16,
        n if n.starts_with("_Zd")=>17,
        n if n.starts_with("__aeabi_mem")=>18,
        n if n.starts_with("__aeabi_") && n.contains("div")=>19,
        n if n.starts_with("str") || n.starts_with("wcs")=>20,
        n if n.contains("printf") || n.contains("scanf")=>21,
        n if n.starts_with("__cxa")=>22,
        "stat"|"lstat"|"fstat"|"access"=>23,"clearerr"|"fileno"|"fflush"|"ungetc"=>24,
        "dlopen"|"dlclose"|"dlsym"|"dlerror"=>25,
        "pow"|"powf"|"sqrt"|"sqrtf"|"log"|"logf"|"floor"|"floorf"|"ceil"|"ceilf"|"log2"|"log2f"|"ldexp"|"ldexpf"=>26,
        "sleep"|"usleep"|"nanosleep"=>27,"getenv"|"sysconf"=>28,"write"|"fwrite"=>29,
        n if n.starts_with("JNI") || n.starts_with("jni")=>30,
        "rand"|"srand"|"lrand48"|"srand48"=>31,_=>11,
    };
    k<<AFTER_SHIFT
}

// Dispatch metadata applies only during this HLE call. Do not retain the
// name, arguments or return address. Nested calls restore the outer context.
#[derive(Clone,Copy,Default)]
struct Dispatch {route:u32,instructions:u64,index:u64,tid:u32}
impl Dispatch {
    fn enter(name:&str,instructions:u64,index:u64,tid:u32)->Self {
        let route=match name {
            "fread"=>FREAD,"read"=>READ,"mmap"=>MMAP,
            "free"=>FREE,"munmap"=>MUNMAP,"realloc"=>REALLOC,_=>0,
        };
        Self{route,instructions,index,tid}
    }
    fn release(self,w:Watch)->u32 {
        let mut flags=self.route & (FREE|MUNMAP|REALLOC);
        if self.index!=0 && w.entry!=0 {
            flags|=match self.index.checked_sub(w.entry) {
                Some(1)=>FIRST_CALL,Some(2)=>SECOND_CALL,Some(3)=>THIRD_CALL,Some(4..)=>LATER_CALL,_=>0,
            };
            if self.instructions.checked_sub(w.started).is_some_and(|d|d<=256) {flags|=SHORT_LIVED}
        }
        flags
    }
}

#[cfg(compat_probe)]
pub(crate) struct Scope(Dispatch);
#[cfg(compat_probe)]
impl Drop for Scope {
    fn drop(&mut self){DISPATCH.with(|d|d.set(self.0))}
}
#[cfg(compat_probe)]
pub(crate) fn enter(name:&str,instructions:u64,tid:u32)->Scope {
    let index=SERIAL.with(|s|{let n=s.get()+1;s.set(n);n});
    if WATCH.with(|c|{let w=c.get();w.sequence!=0 && w.entry+1==index}) {
        touch(0,usize::MAX,next_kind(name));
    }
    Scope(DISPATCH.with(|d|d.replace(Dispatch::enter(name,instructions,index,tid))))
}

#[cfg(compat_probe)]
pub(crate) fn division_result(denominator_zero:bool,quotient_zero:bool) {
    let dispatch=DISPATCH.with(|d|d.get());
    WATCH.with(|cell| {
        let mut w=cell.get();
        if w.sequence==0 || w.entry==0 || w.entry+1!=dispatch.index || w.origin==0
            || w.flags&SMALL_STACK!=0 {return}
        let value=if denominator_zero {1} else if quotient_zero {2} else {3};
        w.division=value+if dispatch.tid==w.origin {0} else {3};
        AUDIT.with(|a|if let Some(history)=a.borrow_mut().as_mut(){history.update_watch(w)});
        cell.set(w);
    });
}

#[cfg(compat_probe)]
pub(crate) fn fread_result(size:u32,items:u32,returned:u32) {
    let w=WATCH.with(|c|c.get());
    if w.sequence==0 || w.entry!=DISPATCH.with(|d|d.get().index) {return}
    let full=returned==items && size.checked_mul(items)==Some((w.hi-w.lo) as u32);
    touch(0,usize::MAX,(if full {FULL_RETURN}else{0})|(if size==1 {BYTE_ITEMS}else{0}));
}

#[derive(Clone,Copy,Default)]
struct Watch {
    lo:usize,hi:usize,sequence:u64,flags:u32,started:u64,entry:u64,
    remaining:u64,origin:u32,division:u8,
}
#[derive(Debug,PartialEq)]
enum Step { Unchanged, Active, Done }
impl Watch {
    fn classify(self,start:usize,len:usize,kind:u32)->u32 {
        if self.sequence==0 || len==0 || start>=self.hi {return 0}
        let end=start.saturating_add(len);
        if end<=self.lo {return 0}
        let mut bits=kind;
        if kind&OVERWRITE!=0 {
            bits=OVERWRITE;
            if self.flags&SMALL_STACK!=0 {
                if kind&STACK_EXPOSED!=0 {bits|=STACK_EXPOSED;}
                else if start<=self.lo && end>=self.hi {bits|=STACK_FULL_WRITE;}
            }
        }
        if kind==LOAD && end.min(self.hi)>self.lo+64 {bits|=DEEP}
        if kind==LOAD && end>self.hi.saturating_sub(64) {bits|=TAIL}
        if kind==COPY_SOURCE && start<=self.lo && end>=self.hi {bits|=WHOLE_COPY}
        bits & !self.flags
    }

    // Only called for ranges of 1..=64 bytes. A bit denotes an address
    // not yet touched by a recorded write, not the identity of its value.
    fn overlap(&self,start:usize,len:usize)->u64 {
        let lo=start.max(self.lo);
        let hi=start.saturating_add(len).min(self.hi);
        if hi<=lo {return 0}
        (u64::MAX>>(RESIDUAL_LIMIT-(hi-lo)))<<(lo-self.lo)
    }

    fn advance(&mut self,start:usize,len:usize,kind:u32)->Step {
        if self.remaining!=0 {
            // Never use the old single-hit flag suppression to classify
            // subsequent writes. Different stores can cover different bytes.
            if kind==NEXT {
                self.flags|=RESIDUAL_CANCEL;
                return Step::Done
            }
            if kind!=LOAD && kind&(OVERWRITE|RELEASE)==0 {return Step::Unchanged}
            let mask=self.overlap(start,len);
            if mask==0 {return Step::Unchanged}
            if kind&(RELEASE|STACK_EXPOSED)!=0 {
                self.flags|=RESIDUAL_CANCEL;
            } else if self.remaining&mask==0 {
                return Step::Unchanged
            } else if kind==LOAD {
                self.flags|=RESIDUAL_HIT;
            } else {
                self.remaining&=!mask;
                if self.remaining!=0 {return Step::Active}
                self.flags|=RESIDUAL_GONE;
            }
            return Step::Done
        }
        let new=self.classify(start,len,kind);
        if new==0 {return Step::Unchanged}
        self.flags|=new;
        if new==OVERWRITE && self.flags&(SMALL_STACK|LOAD)==SMALL_STACK && self.hi-self.lo<=RESIDUAL_LIMIT {
            self.remaining=self.overlap(self.lo,self.hi-self.lo)&!self.overlap(start,len);
            return Step::Active
        }
        if new&STOP==0 {Step::Active}else{Step::Done}
    }
}

#[cfg(compat_probe)]
thread_local! {
    static WATCH:std::cell::Cell<Watch>=Default::default();
    static SERIAL:std::cell::Cell<u64>=const {std::cell::Cell::new(0)};
    static DISPATCH:std::cell::Cell<Dispatch>=Default::default();
}
#[cfg(compat_probe)]
#[inline]
pub(crate) fn data_load(address:u32,len:u32) {
    // Match Memory's masked guest addresses. Only instruction handlers call
    // this function. Fetch, HLE scans and diagnostic rereads remain raw.
    let start=(address & crate::mem::GUEST_MASK) as usize;
    let first=(len as usize).min(crate::mem::GUEST_SIZE-start);
    touch(start,first,LOAD);
    if first<len as usize {touch(0,len as usize-first,LOAD);}
}
#[cfg(compat_probe)]
#[inline]
pub(crate) fn raw(start:usize,len:usize,string:bool) {
    // A raw read can also be a decoder fetch or a diagnostic reread.
    if !WATCH.with(|c|{let w=c.get();start<w.hi && start.saturating_add(len)>w.lo}) {return}
    let extra=if DISPATCH.with(|d|d.get().index!=0) {HLE_RAW}else{0};
    touch(start,len,RAW|extra|if string {STRING_SCAN}else{0});
}
#[cfg(compat_probe)]
#[inline]
pub(crate) fn touch_write(start:usize,len:usize,exposed:bool) {
    touch(start,len,if exposed {OVERWRITE|STACK_EXPOSED}else{OVERWRITE});
}
#[cfg(compat_probe)]
#[inline]
pub(crate) fn touch(start:usize,len:usize,kind:u32) {
    WATCH.with(|cell|{
        let mut watch=cell.get();
        let old=watch.flags;
        let step=watch.advance(start,len,kind);
        if step==Step::Unchanged {return}
        if watch.flags&RELEASE!=0 {watch.flags|=DISPATCH.with(|d|d.get().release(watch));}
        if old!=watch.flags {
            AUDIT.with(|a|if let Some(w)=a.borrow_mut().as_mut(){w.update_watch(watch)});
        }
        cell.set(if step==Step::Done {Watch::default()}else{watch});
    });
}
#[derive(Default)]
struct Transition {
    count:usize,identical:usize,same_size:usize,empty_gap:usize,
    small:usize,loads:usize,raw:usize,
}
impl Window {
    // Look at consecutive large deliveries within one file and period.
    // Retain no file offsets in output. A transition is not a semantic pair.
    fn sequence(&self,slot:u8,start:u64,end:u64)->String {
        let mut prev=None;
        let (mut small,mut armed,mut loaded,mut raw,mut pending)=(0,0,0,0,0);
        // Summarize existing flags at reporting time. A later load can be
        // invisible for different reasons, even when the data was valid.
        let (mut next_read,mut overwritten,mut released,mut open)=(0,0,0,0);
        let (mut whole,mut exposed)=(0,0);
        let (mut hit,mut gone,mut cancelled,mut skipped,mut pending_mask)=(0,0,0,0,0);
        let (mut min_gap,mut max_gap)=(usize::MAX,0);
        let (mut transitions,mut switches,mut equal,mut same_len,mut adjacent,mut overlap)=(0,0,0,0,0,0);
        let mut routes=BTreeMap::<(usize,usize),Transition>::new();
        let (mut prev_loads,mut prev_raw)=(0,0);
        // Gaps between heap deliveries exclude both edges. Keep the first
        // and last runs separate so a trailing read cannot look like a header.
        let mut leading=None;
        let (mut edge_count,mut edge_bytes,mut edge_loads,mut edge_raw)=(0usize,0u64,0usize,0usize);
        for &e in self.recent.iter().take(end as usize).skip(start as usize) {
            let Event::Logical{slot:s,n,pos,dest,flags,..}=e else{continue};
            if s!=slot || n==0 {continue}
            if n<LARGE {
                pending+=1;
                edge_count+=1;
                edge_bytes+=u64::from(n);
                if matches!(dest,Destination::Stack) {
                    small+=1;
                    if flags&SMALL_STACK!=0 {
                        armed+=1;
                        loaded+=usize::from(flags&LOAD!=0);
                        raw+=usize::from(flags&RAW!=0);
                        edge_loads+=usize::from(flags&LOAD!=0);
                        edge_raw+=usize::from(flags&RAW!=0);
                        if flags&LOAD==0 {
                            match flags&STOP {
                                NEXT=>next_read+=1,
                                OVERWRITE=>{
                                    overwritten+=1;
                                    whole+=usize::from(flags&STACK_FULL_WRITE!=0);
                                    exposed+=usize::from(flags&STACK_EXPOSED!=0);
                                    if flags&(STACK_FULL_WRITE|STACK_EXPOSED)==0 {
                                        if n as usize>RESIDUAL_LIMIT {skipped+=1}
                                        else {match flags&RESIDUAL_CANCEL {
                                            RESIDUAL_HIT=>hit+=1,
                                            RESIDUAL_GONE=>gone+=1,
                                            RESIDUAL_CANCEL=>cancelled+=1,
                                            _=>pending_mask+=1,
                                        }}
                                    }
                                }
                                RELEASE=>released+=1,
                                _=>open+=1,
                            }
                        }
                    }
                }
                continue
            }
            if !matches!(dest,Destination::Heap(..)) {prev=None;pending=0;continue}
            leading.get_or_insert((edge_count,edge_bytes,edge_loads,edge_raw));
            (edge_count,edge_bytes,edge_loads,edge_raw)=(0,0,0,0);
            let next=((flags&AFTER_MASK)>>AFTER_SHIFT) as usize;
            let stop=pos.saturating_add(u64::from(n));
            if let Some((lo,hi,last))=prev {
                transitions+=1;
                switches+=usize::from(last!=next);
                let route=routes.entry((last,next)).or_default();
                route.count+=1;
                route.identical+=usize::from(lo==pos && hi==stop);
                route.same_size+=usize::from(hi-lo==u64::from(n));
                route.empty_gap+=usize::from(pending==0);
                route.small+=pending;
                route.loads+=loaded-prev_loads;
                route.raw+=raw-prev_raw;
                equal+=usize::from(lo==pos && hi==stop);
                same_len+=usize::from(hi-lo==u64::from(n));
                adjacent+=usize::from(hi==pos || stop==lo);
                overlap+=usize::from(lo<stop && pos<hi);
                min_gap=min_gap.min(pending);
                max_gap=max_gap.max(pending);
            }
            pending=0;
            (prev_loads,prev_raw)=(loaded,raw);
            prev=Some((pos,stop,next));
        }
        if transitions==0 {min_gap=0}
        let mut msg=format!(" transitions={transitions} switches={switches} identical={equal} equal_len={same_len} adjacent={adjacent} overlap={overlap} min_small={min_gap} max_small={max_gap} stack_small={small} watched={armed} loaded_small={loaded} raw_small={raw}");
        let mut sorted:Vec<_>=routes.into_iter().collect();
        sorted.sort_by_key(|(_,r)|std::cmp::Reverse(r.count));
        for ((a,b),r) in sorted.into_iter().take(4) {
            msg.push_str(&format!(" {}_to_{}={} same_range={} same_size={} no_small={} small={} small_loads={} small_raw={}",
                AFTER[a],AFTER[b],r.count,r.identical,r.same_size,r.empty_gap,r.small,r.loads,r.raw));
        }
        if armed>loaded {
            msg.push_str(&format!(" small_no_load_next={next_read} overwritten={overwritten} released={released} open={open}"));
            if overwritten>0 {
                let partial=overwritten-whole-exposed;
                msg.push_str(&format!(" stack_full_write={whole} stack_partial_write={partial} stack_exposed={exposed}"));
                if partial!=0 {
                    msg.push_str(&format!(" residual_hit={hit} residual_gone={gone} residual_cancel={cancelled} residual_skip={skipped} residual_open={pending_mask}"));
                }
            }
        }
        if let Some((n,b,l,r))=leading {
            msg.push_str(&format!(" leading_small={n}/{b}/{l}/{r} trailing_small={edge_count}/{edge_bytes}/{edge_loads}/{edge_raw}"));
        }
        msg
    }

    // Summarize both sides of the allocation boundary for the same slot.
    fn handoffs(&self,after:u64)->Vec<String> {
        if self.total!=self.recent.len() as u64 || after>self.total {return vec![]}
        let mut slots=BTreeMap::new();
        for (i,&e) in self.recent.iter().enumerate() {
            let Event::Logical{slot,n,dest:Destination::Heap(..),flags,division,..}=e else{continue};
            if slot==0 || n<LARGE {continue}
            let pair=slots.entry(slot).or_insert_with(||[UseCounts::default(),UseCounts::default()]);
            let counts=&mut pair[usize::from(i as u64>=after)];
            counts.account(n,flags);
            if division!=NO_DIVISION {counts.divisions[division as usize-1]+=1;}
        }
        let mut out=Vec::new();
        let mut active:Vec<_>=slots.iter().filter(|(_,v)|v[1].count!=0).collect();
        active.sort_by_key(|(_,v)|std::cmp::Reverse(v[1].bytes));
        for (slot,pair) in active.into_iter().take(4) {
            for (period,v) in ["prior","window"].iter().zip(pair) {
                if v.count==0 {continue}
                let mut msg=format!("Guest handoff {period} slot={slot}{} release_second={} release_third={} release_later={} full_items={} byte_items={}",
                    v.summary(),v.second,v.third,v.later,v.full_items,v.byte_items);
                for (key,count) in AFTER.iter().zip(v.after) {
                    if count>0 {msg.push_str(&format!(" next_{key}={count}"))}
                }
                for (key,count) in DIVISIONS.iter().zip(v.divisions) {
                    if count>0 {msg.push_str(&format!(" next_div_{key}={count}"))}
                }
                let (lo,hi)=if *period=="prior" {(0,after)}else{(after,self.total)};
                msg.push_str(&self.sequence(*slot,lo,hi));
                out.push(msg);
            }
        }
        out
    }

    fn update_watch(&mut self,w:Watch) {
        let Some(i)=self.total.checked_sub(w.sequence).filter(|&i|i<self.recent.len() as u64) else{return};
        let at=self.recent.len()-1-i as usize;
        if let Event::Logical{flags,division,..}=&mut self.recent[at] {*flags=w.flags;*division=w.division}
    }
}

#[derive(Default)]
struct UseCounts {
    count:u64,bytes:u64,load:u64,deep:u64,tail:u64,copy:u64,full:u64,borrow:u64,
    released:u64,written:u64,next:u64,unseen:u64,
    raw:u64,raw_only:u64,hle_raw:u64,strings:u64,
    fread:u64,read:u64,mmap:u64,free:u64,munmap:u64,realloc:u64,in_place:u64,first:u64,short:u64,
    full_items:u64,byte_items:u64,after:[u64;AFTER.len()],second:u64,third:u64,later:u64,
    divisions:[u64;DIVISIONS.len()],
}
impl UseCounts {
    fn account(&mut self,n:u32,f:u32) {
        if n<LARGE {return}
        let has=|bit|u64::from(f&bit!=0);
        self.count+=1;
        self.bytes+=u64::from(n);
        self.load+=has(LOAD);
        self.deep+=has(DEEP);
        self.tail+=has(TAIL);
        self.copy+=has(COPY_SOURCE);
        self.full+=has(WHOLE_COPY);
        self.borrow+=has(BORROW);
        self.released+=has(RELEASE);
        self.written+=has(OVERWRITE);
        self.next+=has(NEXT);
        self.raw+=has(RAW);
        self.raw_only+=has(RAW)*(1-has(LOAD|COPY_SOURCE|BORROW));
        self.hle_raw+=has(HLE_RAW);
        self.strings+=has(STRING_SCAN);
        self.unseen+=1-has(LOAD|COPY_SOURCE|BORROW|RAW);
        self.fread+=has(FREAD);
        self.read+=has(READ);
        self.mmap+=has(MMAP);
        self.free+=has(FREE);
        self.munmap+=has(MUNMAP);
        self.realloc+=has(REALLOC);
        self.in_place+=has(IN_PLACE);
        self.first+=has(FIRST_CALL);
        self.short+=has(SHORT_LIVED);
        self.second+=has(SECOND_CALL);
        self.third+=has(THIRD_CALL);
        self.later+=has(LATER_CALL);
        self.full_items+=has(FULL_RETURN);
        self.byte_items+=has(BYTE_ITEMS);
        self.after[((f&AFTER_MASK)>>AFTER_SHIFT) as usize]+=1;
    }
    fn summary(&self)->String {
        format!(" large={} large_bytes={} loaded={} deep={} tail={} copied={} full_copy={} borrowed={} stop_free_or_resize={} stop_write={} stop_next={} unobserved={}",
            self.count,self.bytes,self.load,self.deep,self.tail,self.copy,self.full,self.borrow,self.released,self.written,self.next,self.unseen)
        +&format!(" raw={} raw_only={} hle_raw={} strlen={} fread={} read={} mmap={} free={} munmap={} realloc={} in_place={} release_next_call={} release_le256={}",
            self.raw,self.raw_only,self.hle_raw,self.strings,self.fread,self.read,self.mmap,self.free,self.munmap,self.realloc,self.in_place,self.first,self.short)
    }
}

#[cfg(compat_test)]
fn residual_cases() {
    let base=Watch{lo:100,hi:164,sequence:1,flags:SMALL_STACK,..Default::default()};
    let mut w=base;
    assert_eq!(w.advance(99,2,OVERWRITE),Step::Active);
    assert_eq!(w.remaining,u64::MAX-1);
    assert_eq!(w.advance(100,1,LOAD),Step::Unchanged);
    assert_eq!(w.advance(100,1,OVERWRITE),Step::Unchanged);
    assert_eq!(w.advance(101,62,OVERWRITE),Step::Active);
    assert_eq!(w.remaining,1u64<<63);
    assert_eq!(w.advance(163,1,RAW),Step::Unchanged);
    assert_eq!(w.advance(163,1,COPY_SOURCE),Step::Unchanged);
    assert_eq!(w.advance(164,1,LOAD),Step::Unchanged);
    assert_eq!(w.advance(162,2,LOAD),Step::Done);
    assert_eq!(w.flags,SMALL_STACK|OVERWRITE|RESIDUAL_HIT);
    let mut hole=base;
    assert_eq!(hole.advance(120,4,OVERWRITE),Step::Active);
    assert_eq!(hole.advance(120,4,LOAD),Step::Unchanged);
    assert_eq!(hole.advance(0,124,OVERWRITE),Step::Active);
    assert_eq!(hole.advance(124,usize::MAX,OVERWRITE),Step::Done);
    assert_eq!(hole.flags,SMALL_STACK|OVERWRITE|RESIDUAL_GONE);
    for kind in [NEXT,RELEASE,OVERWRITE|STACK_EXPOSED] {
        let mut w=base;
        assert_eq!(w.advance(163,1,OVERWRITE),Step::Active);
        assert_eq!(w.advance(164,1,OVERWRITE|STACK_EXPOSED),Step::Unchanged);
        assert_eq!(w.advance(0,usize::MAX,kind),Step::Done);
        assert_eq!(w.flags,SMALL_STACK|OVERWRITE|RESIDUAL_CANCEL);
    }
    let mut big=Watch{hi:165,..base};
    assert_eq!(big.advance(100,1,OVERWRITE),Step::Done);
    assert_eq!(big.remaining,0);
    for (flags,kind,len) in [(SMALL_STACK|LOAD,OVERWRITE,1),(SMALL_STACK,OVERWRITE,64),
                            (SMALL_STACK,OVERWRITE|STACK_EXPOSED,1),(0,OVERWRITE,1)] {
        let mut w=Watch{flags,..base};
        assert_eq!(w.advance(100,len,kind),Step::Done);
        assert_eq!(w.remaining,0);
    }
    let mut sample=Window::default();
    for (n,detail) in [(64,RESIDUAL_HIT),(4,RESIDUAL_GONE),(4,RESIDUAL_CANCEL),(65,0),(2,0)] {
        sample.push(Event::Logical{slot:1,pos:0,n,dest:Destination::Stack,flags:SMALL_STACK|OVERWRITE|detail,division:NO_DIVISION});
    }
    let row=sample.sequence(1,0,sample.total);
    assert!(row.contains("stack_small=5 watched=5 loaded_small=0 raw_small=0"),"{row}");
    assert!(row.contains("stack_partial_write=5 stack_exposed=0 residual_hit=1 residual_gone=1 residual_cancel=1 residual_skip=1 residual_open=1"),"{row}");
    println!("PASS stack residual address masks, holes, 64/65 limit, cancellation and preserved first observations");
}

#[cfg(compat_test)]
fn watch_cases() {
    residual_cases();
    let mut w=Window::default();
    w.push(Event::Logical{slot:1,pos:0,n:LARGE,dest:Destination::Heap(1,0),flags:0,division:NO_DIVISION});
    let mut v=Watch{lo:100,hi:4196,sequence:w.total,flags:0,started:44,entry:5,..Default::default()};
    assert_eq!(Dispatch::enter("munmap",300,6,1).release(v),MUNMAP|FIRST_CALL|SHORT_LIVED);
    assert_eq!(Dispatch::enter("free",301,7,1).release(v),FREE|SECOND_CALL);
    assert_eq!(Dispatch::enter("realloc",43,4,1).release(v),REALLOC);
    assert_eq!(Dispatch::enter("mmap",44,5,1).route & READ_ROUTES,MMAP);
    let mut counts=UseCounts::default();
    counts.account(LARGE,RAW|HLE_RAW|STRING_SCAN|READ|RELEASE|IN_PLACE|REALLOC);
    assert_eq!((counts.raw_only,counts.unseen,counts.read,counts.in_place),(1,0,1,1));
    assert_eq!(v.classify(96,4,LOAD),0);
    assert_eq!(v.classify(4196,1,LOAD),0);
    assert_eq!(v.classify(98,4,LOAD),LOAD);
    let tiny=Watch{lo:100,hi:104,sequence:1,..Default::default()};
    let stack=Watch{flags:SMALL_STACK,..tiny};
    assert_eq!(stack.classify(99,1,OVERWRITE),0);
    assert_eq!(stack.classify(104,1,OVERWRITE|STACK_EXPOSED),0);
    assert_eq!(stack.classify(99,5,OVERWRITE),OVERWRITE|STACK_FULL_WRITE);
    assert_eq!(stack.classify(100,4,OVERWRITE|STACK_EXPOSED),OVERWRITE|STACK_EXPOSED);
    assert_eq!(stack.classify(101,4,OVERWRITE),OVERWRITE);
    assert_eq!(tiny.classify(100,4,OVERWRITE|STACK_EXPOSED),OVERWRITE);
    assert_eq!(tiny.classify(100,128,LOAD),LOAD|TAIL);
    v.flags|=v.classify(4194,2,LOAD);
    assert_eq!(v.flags,LOAD|DEEP|TAIL);
    assert_eq!(v.classify(4100,4,LOAD),0);
    assert_eq!(v.classify(101,4095,COPY_SOURCE),COPY_SOURCE);
    v.flags|=v.classify(100,4096,COPY_SOURCE);
    assert_eq!(v.flags&(COPY_SOURCE|WHOLE_COPY),COPY_SOURCE|WHOLE_COPY);
    v.flags|=v.classify(0,8192,RELEASE);
    assert_eq!(v.flags&STOP,RELEASE);
    w.push(Event::Call("unrelated"));
    w.update_watch(v);
    let handoffs=w.handoffs(0);
    assert!(handoffs[0].contains("next_none=1"));
    assert_eq!(next_kind("fclose")>>AFTER_SHIFT,2);
    let mut seq=Window::default();
    let big=|pos,route|Event::Logical{slot:1,n:LARGE,pos,dest:Destination::Heap(1,0),flags:next_kind(route),division:NO_DIVISION};
    seq.push(big(0,"free"));
    seq.push(Event::Logical{slot:2,n:2,pos:0,dest:Destination::Stack,flags:0,division:NO_DIVISION});
    seq.push(Event::Logical{slot:1,n:2,pos:0,dest:Destination::Stack,flags:SMALL_STACK|LOAD|RAW,division:NO_DIVISION});
    seq.push(big(0,"malloc"));
    seq.push(big(u64::from(LARGE),"free"));
    let s=seq.sequence(1,0,seq.total);
    assert!(s.contains("transitions=2 switches=2 identical=1 equal_len=2 adjacent=1 overlap=1 min_small=0 max_small=1 stack_small=1 watched=1 loaded_small=1 raw_small=1"),"{s}");
    assert!(s.contains("free_to_alloc=1") && s.contains("alloc_to_free=1"));
    assert!(s.contains("free_to_alloc=1 same_range=1 same_size=1 no_small=0 small=1 small_loads=1 small_raw=1"));
    assert!(s.contains("alloc_to_free=1 same_range=0 same_size=1 no_small=1 small=0 small_loads=0 small_raw=0"));
    assert!(seq.sequence(1,3,seq.total).contains("transitions=1 switches=1 identical=0"));
    assert!(s.ends_with("leading_small=0/0/0/0 trailing_small=0/0/0/0"));
    seq.push(Event::Logical{slot:1,n:3,pos:0,dest:Destination::Stack,flags:SMALL_STACK|RAW,division:NO_DIVISION});
    seq.push(Event::Logical{slot:2,n:7,pos:0,dest:Destination::Stack,flags:SMALL_STACK|LOAD,division:NO_DIVISION});
    assert!(seq.sequence(1,1,seq.total).ends_with("leading_small=1/2/1/1 trailing_small=1/3/0/1"));
    assert!(!seq.sequence(1,5,seq.total).contains("leading_small="));
    for flags in [NEXT,OVERWRITE,RELEASE,LOAD|NEXT] {
        seq.push(Event::Logical{slot:1,n:2,pos:0,dest:Destination::Stack,flags:SMALL_STACK|flags,division:NO_DIVISION});
    }
    let reasons=seq.sequence(1,0,seq.total);
    assert!(reasons.contains("watched=6 loaded_small=2 raw_small=2"),"{reasons}");
    assert!(reasons.contains("small_no_load_next=1 overwritten=1 released=1 open=1"),"{reasons}");
    assert!(!seq.sequence(2,0,seq.total).contains("small_no_load_next="));
    println!("PASS read sequence boundaries, interleaving, repeated and adjacent intervals");
    assert!(matches!(w.recent.front(),Some(Event::Logical{flags,..}) if *flags==v.flags));
    println!("PASS large read watch boundaries, whole copy, single-count flags, retirement");
}
