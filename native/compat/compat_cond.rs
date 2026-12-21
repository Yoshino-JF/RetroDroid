// Cooperative, process-private condition variables with static initialization.
// Waiting threads return to the caller only after resume() owns their mutex.
fn cond_wait(emu: &mut Emu) -> Flow {
    let (cond, mutex) = (emu.arg(0), emu.arg(1));
    let threads = &mut emu.hle.threads;
    let owner = threads.cur_tid();
    let status = match threads.mutexes.get(&mutex) {
        _ if cond == 0 || mutex == 0 => 22,
        Some(&(tid, 1)) if tid == owner => 0,
        Some(&(tid, _)) if tid == owner => 22, // unsupported recursive depth
        _ => 1, // EPERM
    };
    if status != 0 {
        emu.ret(status);
        return Flow::Ret;
    }
    threads.list[threads.cur].state = TState::WaitCond(cond, mutex);
    threads.mutexes.remove(&mutex);
    // Flow::Block normally retries the thunk. Park at the caller instead.
    emu.ret(0);
    let lr = emu.cpu.r[14];
    emu.cpu.thumb = lr & 1 != 0;
    emu.cpu.pc = lr & !1;
    Flow::Block
}

fn cond_notify(emu: &mut Emu, all: bool) -> Flow {
    let addr = emu.arg(0);
    if addr == 0 {
        emu.ret(22);
        return Flow::Ret;
    }
    for thread in &mut emu.hle.threads.list {
        if let TState::WaitCond(c, mutex) = thread.state {
            if c == addr {
                thread.state = TState::Relock(mutex);
                if !all { break; }
            }
        }
    }
    emu.ret(0);
    Flow::Ret
}
