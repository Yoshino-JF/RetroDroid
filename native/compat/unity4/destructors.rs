// All addresses here are guest addresses. Never register callbacks on the
// host C runtime. The bundle outlives all its libraries and their exit lists.
struct Destructor {
    func: u32,
    arg: u32,
    dso: u32,
}

fn register_destructor(e: &mut Emu, func: u32, arg: u32, dso: u32) -> Flow {
    if func & 3 == 2 || !(code(&e.lib,func) || e.modules.extra.iter().any(|m| code(m,func))) {
        return Flow::Fault(format!("invalid destructor target {func:#x}"));
    }
    if e.modules.destructors.len() >= 65_536 {
        e.ret(u32::MAX);
    } else {
        e.modules.destructors.push(Destructor {func,arg,dso});
        e.ret(0);
    }
    Flow::Ret
}

fn finalize(e: &mut Emu) -> Flow {
    let tid = e.hle.threads.cur_tid();
    let frame = (e.arg(0),e.cpu.r[14],e.cpu.r[13]);
    e.modules.finalizing.entry(tid).or_default().push(frame);
    next_destructor(e)
}

fn next_destructor(e: &mut Emu) -> Flow {
    let tid = e.hle.threads.cur_tid();
    let Some(&(dso,lr,sp)) = e.modules.finalizing.get(&tid).and_then(|v| v.last()) else {
        return Flow::Fault("unexpected destructor return".into());
    };
    e.cpu.r[13] = sp;
    if let Some(i) = e.modules.destructors.iter().rposition(|d| dso==0 || d.dso==dso) {
        // Remove before calling. Recursive finalization must not see this entry,
        // and any new registration takes priority on the next iteration.
        let d = e.modules.destructors.remove(i);
        let ret = e.hle.thunk_fn("$dt.dtor_next",next_destructor);
        e.setup_call(d.func,&[d.arg],ret);
        return Flow::Jump;
    }
    let stack = e.modules.finalizing.get_mut(&tid).unwrap();
    stack.pop();
    if stack.is_empty() { e.modules.finalizing.remove(&tid); }
    e.cpu.r[14] = lr;
    Flow::Ret
}
