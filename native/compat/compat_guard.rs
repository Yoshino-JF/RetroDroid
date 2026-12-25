// ARM C++ ABI guards for function-local statics. A guest initializer runs
// outside the thunk and can yield, so ownership must survive scheduling.
fn guard_address(emu: &Emu) -> Option<u32> {
    let addr = emu.arg(0);
    (addr >= THUNK_BASE && addr <= GUEST_SIZE as u32 - 4 && addr % 4 == 0).then_some(addr)
}

pub(crate) fn cxa_guard_acquire(emu: &mut Emu) -> Flow {
    let Some(addr) = guard_address(emu) else { return Flow::Fault("invalid C++ static guard".into()); };
    if emu.mem.r32(addr) & 1 != 0 {
        #[cfg(compat_probe)] crate::probe::hle_event("guard_done");
        emu.ret(0);
        return Flow::Ret;
    }
    let threads = &mut emu.hle.threads;
    let tid = threads.cur_tid();
    match threads.guards.get(&addr) {
        Some(&owner) if owner == tid => Flow::Fault("recursive C++ static initialization".into()),
        Some(_) => {
            threads.list[threads.cur].state = TState::WaitGuard(addr);
            #[cfg(compat_probe)] crate::probe::hle_event("guard_wait");
            Flow::Block
        }
        None => {
            threads.guards.insert(addr, tid);
            #[cfg(compat_probe)] crate::probe::hle_event("guard_init");
            emu.ret(1);
            Flow::Ret
        }
    }
}

fn finish_guard(emu: &mut Emu, completed: bool) -> Flow {
    let Some(addr) = guard_address(emu) else { return Flow::Fault("invalid C++ static guard".into()); };
    let threads = &mut emu.hle.threads;
    if threads.guards.get(&addr).copied() != Some(threads.cur_tid()) {
        return Flow::Fault("C++ static guard completed by a non-owner".into());
    }
    if completed { emu.mem.w32(addr, emu.mem.r32(addr) | 1); }
    threads.guards.remove(&addr);
    #[cfg(compat_probe)]
    crate::probe::hle_event(if completed {"guard_release"} else {"guard_abort"});
    Flow::Ret
}

pub(crate) fn cxa_guard_release(emu: &mut Emu) -> Flow { finish_guard(emu, true) }
pub(crate) fn cxa_guard_abort(emu: &mut Emu) -> Flow { finish_guard(emu, false) }
