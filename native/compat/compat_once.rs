// Process-private ARM32 Bionic pthread_once, with ordinary guest scheduling
// for the initializer. Nested calls to different controls return in order.
const ONCE_INITIAL: u32 = 0;
const ONCE_RUNNING: u32 = 1;
const ONCE_COMPLETE: u32 = 2;
const ONCE_MAX_DEPTH: usize = 32;

struct OnceFrame {
    control: u32,
    caller_sp: u32,
    caller_lr: u32,
}

fn pthread_once(emu: &mut Emu) -> Flow {
    let (control, init) = (emu.arg(0), emu.arg(1));
    if control < THUNK_BASE || control > GUEST_SIZE as u32 - 4 || control % 4 != 0 {
        return Flow::Fault("invalid pthread_once control".into());
    }
    let threads = &mut emu.hle.threads;
    let tid = threads.cur_tid();
    match emu.mem.r32(control) {
        ONCE_COMPLETE => {
            #[cfg(compat_probe)] crate::probe::hle_event("once_done");
            emu.ret(0);
            Flow::Ret
        }
        ONCE_RUNNING => match threads.once_owners.get(&control) {
            Some(&owner) if owner == tid => Flow::Fault("recursive pthread_once".into()),
            Some(_) => {
                threads.list[threads.cur].state = TState::WaitOnce(control);
                #[cfg(compat_probe)] crate::probe::hle_event("once_wait");
                Flow::Block
            }
            None => Flow::Fault("pthread_once control has no owner".into()),
        },
        ONCE_INITIAL => {
            let pc = init & !1;
            if pc < THUNK_BASE || (THUNK_END..0x20000).contains(&pc)
                || pc >= GUEST_SIZE as u32 || init & 3 == 2
            {
                return Flow::Fault("invalid pthread_once initializer".into());
            }
            let pending = &mut threads.list[threads.cur].once_frames;
            if pending.len() >= ONCE_MAX_DEPTH {
                return Flow::Fault("pthread_once nesting limit".into());
            }
            pending.push(OnceFrame {control, caller_sp:emu.cpu.r[13], caller_lr:emu.cpu.r[14]});
            threads.once_owners.insert(control, tid);
            emu.mem.w32(control, ONCE_RUNNING);
            #[cfg(compat_probe)] crate::probe::hle_event("once_init");
            let continuation=emu.hle.thunk_fn("pthread_once::return",finish_once);
            emu.setup_call(init,&[],continuation);
            Flow::Jump
        }
        _ => Flow::Fault("invalid pthread_once state".into()),
    }
}

fn finish_once(emu: &mut Emu) -> Flow {
    let threads = &mut emu.hle.threads;
    let Some(frame) = threads.list[threads.cur].once_frames.pop() else {
        return Flow::Fault("pthread_once return without initializer".into());
    };
    if threads.once_owners.get(&frame.control).copied() != Some(threads.cur_tid())
        || emu.mem.r32(frame.control) != ONCE_RUNNING
    {
        return Flow::Fault("pthread_once control changed during initialization".into());
    }
    emu.mem.w32(frame.control, ONCE_COMPLETE);
    threads.once_owners.remove(&frame.control);
    emu.cpu.r[13] = frame.caller_sp;
    emu.cpu.r[14] = frame.caller_lr;
    emu.ret(0);
    Flow::Ret
}

fn abandon_once(emu: &mut Emu) {
    let threads = &mut emu.hle.threads;
    let tid = threads.cur_tid();
    for frame in threads.list[threads.cur].once_frames.drain(..) {
        if threads.once_owners.get(&frame.control).copied() == Some(tid) {
            threads.once_owners.remove(&frame.control);
            emu.mem.w32(frame.control, ONCE_INITIAL);
            #[cfg(compat_probe)] crate::probe::hle_event("once_abort");
        }
    }
}
