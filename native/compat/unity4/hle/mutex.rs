// Process-private Bionic ARM32 locks. Keep ownership in the scheduler, as
// cond_wait and resume transfer it without running any guest instructions.
const MUTEX_NORMAL: u32 = 0;
const MUTEX_RECURSIVE: u32 = 1;
const MUTEX_ERRORCHECK: u32 = 2;
const MUTEX_INVALID: u32 = u32::MAX;

fn mutexattr_init(e: &mut Emu) -> Flow {
    let p = e.arg(0);
    if !attr_valid(p,4) { return thread_result(e,22); }
    e.mem.w32(p,MUTEX_NORMAL);
    thread_result(e,0)
}

fn mutexattr_change(e: &mut Emu, destroy: bool) -> Flow {
    let p = e.arg(0);
    if !attr_valid(p,4) || e.mem.r32(p) > MUTEX_ERRORCHECK {
        return thread_result(e,22);
    }
    let kind = if destroy { MUTEX_INVALID } else { e.arg(1) };
    if !destroy && kind > MUTEX_ERRORCHECK { return thread_result(e,22); }
    e.mem.w32(p,kind);
    thread_result(e,0)
}

fn mutex_busy(e: &Emu, m: u32) -> bool {
    let threads = &e.hle.threads;
    threads.mutexes.contains_key(&m) || threads.list.iter().any(|t| {
        matches!(t.state, TState::WaitMutex(a) | TState::WaitCond(_,a,_) |
                 TState::Relock(a) if a == m) || t.gc.interrupted_mutex(m)
    })
}

fn mutex_init(e: &mut Emu) -> Flow {
    let (m,p) = (e.arg(0),e.arg(1));
    if !attr_valid(m,4) || (p != 0 && !attr_valid(p,4)) { return thread_result(e,22); }
    let kind = if p == 0 { MUTEX_NORMAL } else { e.mem.r32(p) };
    if kind > MUTEX_ERRORCHECK { return thread_result(e,22); }
    if mutex_busy(e,m) { return thread_result(e,16); }
    e.mem.w32(m,kind << 14);
    thread_result(e,0)
}

fn mutex_kind(e: &Emu, m: u32) -> Option<u32> {
    if !attr_valid(m,4) { return None; }
    match e.mem.r32(m) {
        0 => Some(MUTEX_NORMAL),
        0x4000 => Some(MUTEX_RECURSIVE),
        0x8000 => Some(MUTEX_ERRORCHECK),
        _ => None,
    }
}

fn mutex_destroy(e: &mut Emu) -> Flow {
    let m = e.arg(0);
    if mutex_kind(e,m).is_none() { return thread_result(e,22); }
    if mutex_busy(e,m) { return thread_result(e,16); }
    e.mem.w32(m,MUTEX_INVALID);
    thread_result(e,0)
}

fn acquire_mutex(e: &mut Emu, m: u32, blocking: bool) -> u32 {
    let Some(kind) = mutex_kind(e,m) else { return 22; };
    let tid = e.hle.threads.cur_tid();
    match e.hle.threads.mutexes.get_mut(&m) {
        None => {
            e.hle.threads.mutexes.insert(m,(tid,1));
            0
        }
        Some((owner,depth)) if *owner == tid => match kind {
            MUTEX_RECURSIVE => {
                let Some(next) = depth.checked_add(1) else { return 11; };
                *depth = next;
                0
            }
            MUTEX_ERRORCHECK if blocking => 35, // EDEADLK
            _ => 16, // EBUSY, also parks a normal blocking self-lock
        },
        Some(_) => 16,
    }
}

fn mutex_lock(e: &mut Emu) -> Flow {
    let m = e.arg(0);
    let status = acquire_mutex(e,m,true);
    if status != 16 { return thread_result(e,status); }
    let threads = &mut e.hle.threads;
    threads.list[threads.cur].state = TState::WaitMutex(m);
    Flow::Block
}

fn mutex_trylock(e: &mut Emu) -> Flow {
    let m = e.arg(0);
    let status = acquire_mutex(e,m,false);
    thread_result(e,status)
}

fn mutex_unlock(e: &mut Emu) -> Flow {
    let m = e.arg(0);
    if mutex_kind(e,m).is_none() { return thread_result(e,22); }
    let tid = e.hle.threads.cur_tid();
    let Some((owner,depth)) = e.hle.threads.mutexes.get_mut(&m)
        else { return thread_result(e,1); };
    if *owner != tid { return thread_result(e,1); }
    *depth -= 1;
    if *depth == 0 {
        e.hle.threads.mutexes.remove(&m);
        e.hle.threads.probe_unlocks=e.hle.threads.probe_unlocks.saturating_add(1);
    }
    thread_result(e,0)
}
