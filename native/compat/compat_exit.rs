// Guest finalizers follow AArch32 RTABI argument order and C++ DSO matching.
// They run through the cooperative guest scheduler, never as host callbacks.
const MAX_FINALIZERS: usize = 4096;
const MAX_FINALIZE_DEPTH: usize = 32;

struct Finalizer {
    pc: u32,
    argument: Option<u32>,
    dso: u32,
}

struct FinalizeFrame {
    dso: u32,
    caller_sp: u32,
    caller_lr: u32,
    calls_left: usize,
}

fn register_finalizer(emu: &mut Emu, pc: u32, argument: Option<u32>, dso: u32) -> Flow {
    let address = pc & !1;
    let entries = &mut emu.hle.threads.finalizers;
    let valid = address >= THUNK_BASE && !(THUNK_END..0x20000).contains(&address)
        && address < GUEST_SIZE as u32 && pc & 3 != 2;
    if !valid || entries.len() >= MAX_FINALIZERS || entries.try_reserve(1).is_err() {
        emu.ret(u32::MAX);
    } else {
        entries.push(Finalizer {pc,argument,dso});
        emu.ret(0);
    }
    Flow::Ret
}

pub(crate) fn aeabi_atexit(emu: &mut Emu) -> Flow {
    #[cfg(compat_probe)] crate::probe::hle_event("__aeabi_atexit");
    let (object,pc,dso) = (emu.arg(0),emu.arg(1),emu.arg(2));
    register_finalizer(emu,pc,Some(object),dso)
}

pub(crate) fn cxa_atexit(emu: &mut Emu) -> Flow {
    #[cfg(compat_probe)] crate::probe::hle_event("__cxa_atexit");
    let (pc,object,dso) = (emu.arg(0),emu.arg(1),emu.arg(2));
    register_finalizer(emu,pc,Some(object),dso)
}

pub(crate) fn plain_atexit(emu: &mut Emu) -> Flow {
    #[cfg(compat_probe)] crate::probe::hle_event("atexit");
    let pc = emu.arg(0);
    register_finalizer(emu,pc,None,0)
}

pub(crate) fn cxa_finalize(emu: &mut Emu) -> Flow {
    #[cfg(compat_probe)] crate::probe::hle_event("__cxa_finalize");
    let dso = emu.arg(0);
    let threads = &mut emu.hle.threads;
    let pending = &mut threads.list[threads.cur].finalize_frames;
    if pending.len() >= MAX_FINALIZE_DEPTH {
        return Flow::Fault("C++ finalizer nesting limit".into());
    }
    pending.push(FinalizeFrame {dso,caller_sp:emu.cpu.r[13],caller_lr:emu.cpu.r[14],calls_left:MAX_FINALIZERS});
    next_finalizer(emu)
}

fn next_finalizer(emu: &mut Emu) -> Flow {
    let threads = &mut emu.hle.threads;
    let pending = &mut threads.list[threads.cur].finalize_frames;
    let Some(frame) = pending.last_mut() else {
        return Flow::Fault("C++ finalizer return without caller".into());
    };
    emu.cpu.r[13] = frame.caller_sp;
    let Some(index) = threads.finalizers.iter().rposition(|entry|frame.dso==0 || entry.dso==frame.dso) else {
        emu.cpu.r[14] = frame.caller_lr;
        pending.pop();
        return Flow::Ret;
    };
    if frame.calls_left == 0 {
        return Flow::Fault("C++ finalizer callback budget exhausted".into());
    }
    frame.calls_left -= 1;
    // Consume before dispatch so recursive or interleaved finalize cannot replay it.
    let entry = threads.finalizers.remove(index);
    let continuation = emu.hle.thunk_fn("cxa_finalize::return",next_finalizer);
    #[cfg(compat_probe)] crate::probe::hle_event("finalizer_run");
    emu.setup_call(entry.pc,entry.argument.as_slice(),continuation);
    Flow::Jump
}

fn abandon_finalize(emu: &mut Emu) {
    let threads = &mut emu.hle.threads;
    threads.list[threads.cur].finalize_frames.clear();
}
