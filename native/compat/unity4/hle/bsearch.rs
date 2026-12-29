// Keep the comparator on the regular ARM scheduler. Bounds are [lo, hi).
struct Search {
    key:u32, base:u32, size:u32, cmp:u32, lo:u32, hi:u32, lr:u32, sp:u32,
}

fn dt_search(e:&mut Emu) -> Flow {
    let (key,base,n,size,cmp)=(e.arg(0),e.arg(1),e.arg(2),e.arg(3),e.arg(4));
    if n==0 { return thread_result(e,0); }
    if size==0 || base<4096 || base as u64+n as u64*size as u64>GUEST_SIZE as u64 ||
        !(THUNK_BASE..GUEST_SIZE as u32).contains(&cmp) || cmp&3==2 {
        return Flow::Fault("invalid bsearch input".into());
    }
    let cur=e.hle.threads.cur;
    if e.hle.threads.list[cur].search.len()>=64 {return Flow::Fault("nested bsearch limit".into());}
    let frame=Search{key,base,size,cmp,lo:0,hi:n,lr:e.cpu.r[14],sp:e.cpu.r[13]};
    search_next(e,frame)
}

fn search_next(e:&mut Emu, f:Search) -> Flow {
    let item=f.base+(f.lo+(f.hi-f.lo)/2)*f.size;
    let finish=e.hle.thunk_fn("$dt.search_return",search_return);
    e.setup_call(f.cmp,&[f.key,item],finish);
    let cur=e.hle.threads.cur;
    e.hle.threads.list[cur].search.push(f);
    Flow::Jump
}

fn search_return(e:&mut Emu) -> Flow {
    let cur=e.hle.threads.cur;
    let Some(mut f)=e.hle.threads.list[cur].search.pop() else {
        return Flow::Fault("unexpected bsearch return".into());
    };
    let mid=f.lo+(f.hi-f.lo)/2;
    e.cpu.r[14]=f.lr;
    e.cpu.r[13]=f.sp;
    match e.cpu.r[0] as i32 {
        0=>return thread_result(e,f.base+mid*f.size),
        n if n<0=>f.hi=mid,
        _=>f.lo=mid+1,
    }
    if f.lo==f.hi {return thread_result(e,0);}
    search_next(e,f)
}
