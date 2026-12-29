// Unnamed, process-private Bionic semaphores in the cooperative guest scheduler.
// A handoff reserves one permit for one waiter before another thread can take it.
const DT_SEM_MAX: u32 = 0x3fff_ffff;

fn sem_result(e: &mut Emu, err: u32) -> Flow {
    if err != 0 { super::libc::set_errno(e, err); }
    e.ret(if err == 0 { 0 } else { u32::MAX });
    Flow::Ret
}

fn sem_valid(p: u32, size: u32) -> bool {
    p >= 4096 && p % 4 == 0 && p <= GUEST_SIZE as u32 - size
}

fn sem_init(e: &mut Emu) -> Flow {
    let (addr, shared, count) = (e.arg(0), e.arg(1), e.arg(2));
    if shared != 0 { return sem_result(e, 38); } // ENOSYS
    if !sem_valid(addr,4) || count > DT_SEM_MAX { return sem_result(e,22); }
    if e.hle.threads.semaphores.contains_key(&addr) { return sem_result(e,16); }
    e.hle.threads.semaphores.insert(addr,count);
    sem_result(e,0)
}

fn sem_destroy(e: &mut Emu) -> Flow {
    let addr = e.arg(0);
    if e.hle.threads.list.iter().any(|t| matches!(t.state,TState::WaitSem(a,_) if a==addr)
        || t.gc.interrupted_wait(addr)) {
        return sem_result(e,16); // EBUSY
    }
    if e.hle.threads.semaphores.remove(&addr).is_none() { return sem_result(e,22); }
    sem_result(e,0)
}

fn sem_getvalue(e: &mut Emu) -> Flow {
    let (addr,out) = (e.arg(0),e.arg(1));
    let Some(&n) = e.hle.threads.semaphores.get(&addr) else {return sem_result(e,22)};
    if !sem_valid(out,4) {return sem_result(e,14);}
    e.mem.w32(out,n);
    sem_result(e,0)
}

fn sem_post(e: &mut Emu) -> Flow {
    let addr = e.arg(0);
    let now = e.plat.now_ms();
    let t = &mut e.hle.threads;
    let Some(n) = t.semaphores.get_mut(&addr) else {return sem_result(e,22)};
    for waiter in &mut t.list {
        // An interrupted SA_RESTART wait remains eligible while Mono collects.
        if waiter.gc.interrupted_wait(addr) {
            waiter.gc.frames[0].state=TState::Ready;
            return sem_result(e,0);
        }
        if let TState::WaitSem(a,deadline) = waiter.state {
            if a == addr && !deadline.is_some_and(|end| now >= end) {
                waiter.state = TState::Ready;
                return sem_result(e,0);
            }
        }
    }
    if *n == DT_SEM_MAX { return sem_result(e,75); } // EOVERFLOW
    *n += 1;
    sem_result(e,0)
}

enum SemMode { Wait, Try, Timed }
fn sem_take(e: &mut Emu, mode: SemMode) -> Flow {
    let addr = e.arg(0);
    let Some(n) = e.hle.threads.semaphores.get_mut(&addr) else {return sem_result(e,22)};
    if *n > 0 {
        *n -= 1;
        return sem_result(e,0);
    }
    let deadline = match mode {
        SemMode::Try => return sem_result(e,11), // EAGAIN
        SemMode::Wait => None,
        SemMode::Timed => {
            let ts = e.arg(1);
            if !sem_valid(ts,8) {return sem_result(e,14);}
            let secs = e.mem.r32(ts) as i32;
            let nanos = e.mem.r32(ts+4);
            if nanos >= 1_000_000_000 {return sem_result(e,22);}
            // Convert the absolute 32-bit realtime deadline once, at entry.
            let delta = (secs as f64 - e.plat.wall_time()) * 1000.0 + nanos as f64 / 1e6;
            if delta <= 0.0 {return sem_result(e,110);}
            Some(e.plat.now_ms()+delta)
        }
    };
    let threads = &mut e.hle.threads;
    threads.list[threads.cur].state = TState::WaitSem(addr, deadline);
    // Continue at the caller on post. A scheduler timeout overrides r0 and errno.
    e.ret(0);
    let lr = e.cpu.r[14];
    e.cpu.thumb = lr & 1 != 0;
    e.cpu.pc = lr & !1;
    Flow::Block
}
