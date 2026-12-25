// ARM32 Bionic mutex layout for process-private cooperative threads.
const MUTEX_NORMAL: u32 = 0;
const MUTEX_RECURSIVE: u32 = 1;
const MUTEX_ERRORCHECK: u32 = 2;
const MUTEX_MAX_DEPTH: u32 = 2048;

fn valid_mutex_word(addr: u32) -> bool {
    addr >= 0x1000 && addr <= crate::mem::GUEST_SIZE as u32 - 4 && addr % 4 == 0
}

fn mutex_status(emu: &mut Emu, status: u32) -> Flow {
    emu.ret(status);
    Flow::Ret
}

fn mutex_attr_init(emu: &mut Emu) -> Flow {
    let addr = emu.arg(0);
    if !valid_mutex_word(addr) { return mutex_status(emu, 22); }
    emu.mem.w32(addr, MUTEX_NORMAL);
    mutex_status(emu, 0)
}

fn mutex_attr_destroy(emu: &mut Emu) -> Flow {
    let addr = emu.arg(0);
    if !valid_mutex_word(addr) { return mutex_status(emu, 22); }
    emu.mem.w32(addr, u32::MAX);
    mutex_status(emu, 0)
}

fn read_mutex_attr(emu: &Emu, addr: u32) -> Option<u32> {
    if !valid_mutex_word(addr) { return None; }
    let kind = emu.mem.r32(addr);
    (kind <= MUTEX_ERRORCHECK).then_some(kind)
}

fn mutex_attr_gettype(emu: &mut Emu) -> Flow {
    let (addr, out) = (emu.arg(0), emu.arg(1));
    let Some(kind) = read_mutex_attr(emu, addr) else { return mutex_status(emu, 22); };
    if !valid_mutex_word(out) { return mutex_status(emu, 22); }
    emu.mem.w32(out, kind);
    mutex_status(emu, 0)
}

fn mutex_attr_settype(emu: &mut Emu) -> Flow {
    let (addr, kind) = (emu.arg(0), emu.arg(1));
    if kind > MUTEX_ERRORCHECK || read_mutex_attr(emu, addr).is_none() {
        return mutex_status(emu, 22);
    }
    emu.mem.w32(addr, kind);
    mutex_status(emu, 0)
}

fn mutex_init(emu: &mut Emu) -> Flow {
    let (addr, attr) = (emu.arg(0), emu.arg(1));
    if !valid_mutex_word(addr) { return mutex_status(emu, 22); }
    let kind = if attr == 0 { MUTEX_NORMAL } else {
        let Some(kind) = read_mutex_attr(emu, attr) else { return mutex_status(emu, 22); };
        kind
    };
    if emu.hle.threads.mutexes.contains_key(&addr) { return mutex_status(emu, 16); }
    emu.mem.w32(addr, kind << 14);
    mutex_status(emu, 0)
}

fn mutex_kind(emu: &Emu, addr: u32) -> Option<u32> {
    if !valid_mutex_word(addr) { return None; }
    let word = emu.mem.r32(addr);
    let kind = (word >> 14) & 3;
    (kind <= MUTEX_ERRORCHECK).then_some(kind)
}

fn mutex_destroy(emu: &mut Emu) -> Flow {
    let addr = emu.arg(0);
    if mutex_kind(emu, addr).is_none() { return mutex_status(emu, 22); }
    if emu.hle.threads.mutexes.contains_key(&addr) { return mutex_status(emu, 16); }
    emu.mem.w32(addr, 0xffff);
    mutex_status(emu, 0)
}

fn try_lock(emu: &mut Emu, addr: u32, blocking: bool) -> u32 {
    let Some(kind) = mutex_kind(emu, addr) else { return 22; };
    let tid = emu.hle.threads.cur_tid();
    match emu.hle.threads.mutexes.entry(addr) {
        std::collections::hash_map::Entry::Vacant(lock) => {
            lock.insert((tid, 1));
            0
        }
        std::collections::hash_map::Entry::Occupied(mut lock) => {
            let (owner, depth) = lock.get_mut();
            if *owner != tid { return 16; }
            match kind {
                MUTEX_RECURSIVE if *depth == MUTEX_MAX_DEPTH => 11, // EAGAIN
                MUTEX_RECURSIVE => {
                    *depth += 1;
                    0
                }
                MUTEX_ERRORCHECK if blocking => 35, // EDEADLK
                _ => 16, // EBUSY
            }
        }
    }
}

fn mutex_lock(emu: &mut Emu) -> Flow {
    let addr = emu.arg(0);
    let status = try_lock(emu, addr, true);
    if status != 16 { return mutex_status(emu, status); }
    let cur = emu.hle.threads.cur;
    emu.hle.threads.list[cur].state = TState::WaitMutex(addr);
    Flow::Block
}

fn mutex_trylock(emu: &mut Emu) -> Flow {
    let addr = emu.arg(0);
    let status = try_lock(emu, addr, false);
    mutex_status(emu, status)
}

fn mutex_unlock(emu: &mut Emu) -> Flow {
    let addr = emu.arg(0);
    let Some(kind) = mutex_kind(emu, addr) else { return mutex_status(emu, 22); };
    let tid = emu.hle.threads.cur_tid();
    let locks = &mut emu.hle.threads.mutexes;
    match locks.get_mut(&addr) {
        Some((owner, depth)) if *owner == tid => {
            *depth -= 1;
            if *depth == 0 { locks.remove(&addr); }
            mutex_status(emu, 0)
        }
        _ => mutex_status(emu, if kind == MUTEX_NORMAL { 0 } else { 1 }),
    }
}
