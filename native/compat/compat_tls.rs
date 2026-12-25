// Guest pthread keys are process-wide. Values and in-progress exit cleanup
// belong to one cooperative guest thread, including across a yield.
const DESTRUCTOR_PASSES: u8 = 4;

struct Cleanup {
    retval: u32,
    passes: u8,
    pending: Vec<u32>,
}

fn key_create(emu: &mut Emu) -> Flow {
    let (out, destroy) = (emu.arg(0), emu.arg(1));
    if out < THUNK_BASE || u64::from(out) + 4 > GUEST_SIZE as u64 {
        emu.ret(22);
        return Flow::Ret;
    }
    let threads = &mut emu.hle.threads;
    let key = threads.next_key;
    // Never recycle a number that may remain in an in-flight cleanup list.
    if key == 0 || threads.keys.try_reserve(1).is_err() {
        emu.ret(11);
        return Flow::Ret;
    }
    threads.next_key = key.wrapping_add(1);
    threads.keys.insert(key, destroy);
    emu.mem.w32(out, key);
    emu.ret(0);
    Flow::Ret
}

fn key_delete(emu: &mut Emu) -> Flow {
    let key = emu.arg(0);
    let threads = &mut emu.hle.threads;
    if threads.keys.remove(&key).is_none() {
        emu.ret(22);
        return Flow::Ret;
    }
    for t in &mut threads.list { t.tls.remove(&key); }
    emu.ret(0);
    Flow::Ret
}

fn getspecific(emu: &mut Emu) -> Flow {
    let threads = &emu.hle.threads;
    let value = threads.list[threads.cur].tls.get(&emu.arg(0)).copied().unwrap_or(0);
    emu.ret(value);
    Flow::Ret
}

fn setspecific(emu: &mut Emu) -> Flow {
    let (key, value) = (emu.arg(0), emu.arg(1));
    let threads = &mut emu.hle.threads;
    if !threads.keys.contains_key(&key) {
        emu.ret(22);
        return Flow::Ret;
    }
    let values = &mut threads.list[threads.cur].tls;
    if value == 0 {
        values.remove(&key);
    } else {
        if !values.contains_key(&key) && values.try_reserve(1).is_err() {
            emu.ret(12);
            return Flow::Ret;
        }
        values.insert(key, value);
    }
    emu.ret(0);
    Flow::Ret
}

fn pthread_equal(emu: &mut Emu) -> Flow {
    emu.ret(u32::from(emu.arg(0) == emu.arg(1)));
    Flow::Ret
}

// Both ordinary worker returns and pthread_exit arrive here. The destructor
// executes through the normal dispatcher, so its own waits, faults and slice
// boundaries work just like any other guest function. Its return value must
// never replace the value that pthread_join will receive.
pub fn exit_current(emu: &mut Emu, rv: u32) -> Flow {
    if emu.hle.threads.cur == 0 { return Flow::Fault("pthread_exit on main thread".into()); }
    if emu.hle.callback_depth != 0 {
        return Flow::Fault("thread exit inside synchronous callback".into());
    }
    abandon_once(emu);
    abandon_finalize(emu);
    let threads = &mut emu.hle.threads;
    let t = &mut threads.list[threads.cur];
    let mut cleanup = t.cleanup.take().unwrap_or(Cleanup {
        retval: rv, passes: 0, pending: Vec::new(),
    });
    loop {
        if cleanup.pending.is_empty() {
            if cleanup.passes == DESTRUCTOR_PASSES { break; }
            cleanup.passes += 1;
            cleanup.pending.extend(t.tls.keys().copied().filter(|k| {
                threads.keys.get(k).is_some_and(|&d| d != 0)
            }));
            if cleanup.pending.is_empty() { break; }
            cleanup.pending.sort_unstable_by(|a,b| b.cmp(a));
        }
        // An earlier destructor, or a different runnable thread, may have
        // deleted this key or replaced its value after the snapshot.
        let key = cleanup.pending.pop().unwrap();
        let Some(&destroy) = threads.keys.get(&key) else { continue };
        let Some(value) = t.tls.remove(&key) else { continue };
        let pc = destroy & !1;
        if pc < THUNK_BASE || (THUNK_END..0x20000).contains(&pc)
            || pc as usize >= GUEST_SIZE || destroy & 3 == 2 {
            return Flow::Fault("invalid guest TLS destructor".into());
        }
        t.cleanup = Some(cleanup);
        #[cfg(compat_probe)]
        crate::probe::hle_event("tls_destructor");
        emu.setup_call(destroy, &[value], THREAD_EXIT_MAGIC);
        return Flow::Jump;
    }
    t.tls.clear();
    finish_exit(emu, cleanup.retval);
    Flow::Block
}
