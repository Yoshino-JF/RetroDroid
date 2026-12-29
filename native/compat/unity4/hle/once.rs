// Bionic ARM32 pthread_once. All guest threads run on one host thread. The
// scheduler never switches inside a thunk, so the state transitions are atomic
// with respect to the guest. This is not a parallel-host implementation.
const ONCE_RUNNING: u32 = 1;
const ONCE_DONE: u32 = 2;

struct OnceFrame {
    control: u32,
    return_lr: u32,
    return_sp: u32,
}

fn pthread_once(e: &mut Emu) -> Flow {
    let (control, init) = (e.arg(0), e.arg(1));
    if !attr_valid(control,4) { return thread_result(e,22); }
    let cur = e.hle.threads.cur;
    match e.mem.r32(control) {
        ONCE_DONE => thread_result(e,0),
        ONCE_RUNNING => {
            // Retry the import when the owner returns or leaves the thread.
            e.hle.threads.list[cur].state = TState::WaitOnce(control);
            Flow::Block
        }
        0 => {
            if init < THUNK_BASE || init >= GUEST_SIZE as u32 || init & 3 == 2 {
                return thread_result(e,22);
            }
            // call_nested cannot suspend. Use the normal guest execution path
            // so an initializer may yield, take a mutex, or initialize another object.
            let finish = e.hle.thunk_fn("$dt.once_return",once_return);
            let frame = OnceFrame { control, return_lr:e.cpu.r[14], return_sp:e.cpu.r[13] };
            e.hle.threads.list[cur].once_frames.push(frame);
            e.mem.w32(control,ONCE_RUNNING);
            e.setup_call(init,&[],finish);
            Flow::Jump
        }
        _ => thread_result(e,22),
    }
}

fn once_return(e: &mut Emu) -> Flow {
    let cur = e.hle.threads.cur;
    let Some(frame) = e.hle.threads.list[cur].once_frames.pop() else {
        return Flow::Fault("unexpected pthread_once return".into());
    };
    if e.mem.r32(frame.control) != ONCE_RUNNING {
        return Flow::Fault("pthread_once control changed during initialization".into());
    }
    e.cpu.r[13] = frame.return_sp;
    e.cpu.r[14] = frame.return_lr;
    e.mem.w32(frame.control,ONCE_DONE);
    thread_result(e,0)
}

fn abandon_once(e: &mut Emu) {
    let cur = e.hle.threads.cur;
    for frame in e.hle.threads.list[cur].once_frames.drain(..) {
        // An initializer that exits without returning cannot publish success.
        if e.mem.r32(frame.control) == ONCE_RUNNING {
            e.mem.w32(frame.control,0);
        }
    }
}
