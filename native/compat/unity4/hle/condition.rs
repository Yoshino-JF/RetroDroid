// ARM32 process-private conditions, default CLOCK_REALTIME only.
fn cond_lifecycle(e: &mut Emu, destroy: bool) -> Flow {
    let c = e.arg(0);
    if !attr_valid(c,4) { return thread_result(e,22); }
    if destroy {
        if e.mem.r32(c) != 0 { return thread_result(e,22); }
    } else {
        let p = e.arg(1);
        if p != 0 {
            if !attr_valid(p,4) { return thread_result(e,22); }
            if e.mem.r32(p) != 0 { return thread_result(e,95); } // ENOTSUP
        }
    }
    if e.hle.threads.list.iter().any(|t| matches!(t.state,TState::WaitCond(a,_,_) if a==c)) {
        return thread_result(e,16);
    }
    e.mem.w32(c,if destroy { u32::MAX } else { 0 });
    thread_result(e,0)
}

fn cond_wait(e: &mut Emu, timed: bool) -> Flow {
    let (c,m) = (e.arg(0),e.arg(1));
    if !attr_valid(c,4) || e.mem.r32(c) != 0 || mutex_kind(e,m).is_none() {
        return thread_result(e,22);
    }
    let tid = e.hle.threads.cur_tid();
    match e.hle.threads.mutexes.get(&m) {
        Some(&(id,1)) if id == tid => {}
        Some(&(id,_)) if id == tid => return thread_result(e,22),
        _ => return thread_result(e,1),
    }
    let deadline = if timed {
        let p = e.arg(2);
        if !attr_valid(p,8) { return thread_result(e,22); }
        let secs = e.mem.r32(p) as i32;
        let ns = e.mem.r32(p+4);
        if ns >= 1_000_000_000 { return thread_result(e,22); }
        let delta = (secs as f64 - e.plat.wall_time())*1000.0 + ns as f64 / 1e6;
        Some(e.plat.now_ms()+delta)
    } else { None };
    let threads = &mut e.hle.threads;
    // Even an expired wait must drop and reacquire its mutex. A notification
    // changes WaitCond to Relock before selection, preserving its success code.
    threads.list[threads.cur].state = TState::WaitCond(c,m,deadline);
    threads.mutexes.remove(&m);
    e.ret(0);
    let lr = e.cpu.r[14];
    e.cpu.thumb = lr & 1 != 0;
    e.cpu.pc = lr & !1;
    Flow::Block
}

fn cond_notify(e: &mut Emu, all: bool) -> Flow {
    let c = e.arg(0);
    if !attr_valid(c,4) || e.mem.r32(c) != 0 { return thread_result(e,22); }
    let now = e.plat.now_ms();
    for t in &mut e.hle.threads.list {
        if let TState::WaitCond(a,m,deadline) = t.state {
            if a == c && !deadline.is_some_and(|end| now >= end) {
                t.state = TState::Relock(m);
                if !all { break; }
            }
        }
    }
    thread_result(e,0)
}
