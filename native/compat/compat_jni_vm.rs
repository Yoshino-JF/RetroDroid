const JNI_OK: i32 = 0;
const JNI_ERR: i32 = -1;
const JNI_EDETACHED: i32 = -2;
const JNI_EVERSION: i32 = -3;

// ThrowNew followed only by ExceptionCheck/Clear needs no permanent handle.
// Once observed, the object must survive Clear so the caller can rethrow it.
pub(super) enum PendingException {
    New { class: u32, message: Option<String> },
    Raised(u32),
}

fn exception_dispatch(emu: &mut Emu, slot: u32, arg: u32, msg: u32) {
    let current = emu.hle.threads.cur;
    let pending = &mut emu.hle.threads.list[current].jni_pending;
    let result = match slot {
        13 => {
            if arg % 4 != 0 || !matches!(emu.hle.jni.get(arg),
                Some(JObj::Throwable(..) | JObj::Other(_))) {
                emu.ret(JNI_ERR as u32);
                return;
            }
            *pending = Some(PendingException::Raised(arg));
            JNI_OK as u32
        }
        14 => {
            if arg % 4 != 0 || !matches!(emu.hle.jni.get(arg), Some(JObj::Class(_))) {
                emu.ret(JNI_ERR as u32);
                return;
            }
            let message = if msg == 0 {
                None
            } else {
                if msg < crate::mem::LIB_BASE || msg as usize >= crate::mem::GUEST_SIZE {
                    emu.ret(JNI_ERR as u32);
                    return;
                }
                let bytes = emu.mem.slice(msg, 4097);
                let Some(end) = bytes.iter().position(|&b| b == 0) else {
                    emu.ret(JNI_ERR as u32);
                    return;
                };
                Some(String::from_utf8_lossy(&bytes[..end]).into_owned())
            };
            *pending = Some(PendingException::New { class: arg, message });
            JNI_OK as u32
        }
        15 => match pending.take() {
            None => 0,
            Some(exception) => {
                let handle = match exception {
                    PendingException::New { class, message } =>
                        emu.hle.jni.new_obj(JObj::Throwable(class, message)),
                    PendingException::Raised(handle) => handle,
                };
                *pending = Some(PendingException::Raised(handle));
                handle
            }
        },
        16 | 17 => {
            if let Some(ex) = pending.take() {
                if slot == 16 {
                    let name = match ex {
                        PendingException::New { class, .. } => match emu.hle.jni.get(class) {
                            Some(JObj::Class(c)) => Some(c.as_str()),
                            _ => None,
                        },
                        PendingException::Raised(h) => emu.hle.jni.known_class(h),
                    };
                    let name: String = name.unwrap_or("Throwable").chars().take(128).collect();
                    emu.log(&format!("[jni] pending exception {name:?}"));
                }
            }
            return;
        }
        228 => pending.is_some() as u32,
        _ => unreachable!(),
    };
    emu.ret(result);
}

fn vm_dispatch(emu: &mut Emu) -> Flow {
    let slot = (emu.cpu.pc - emu.hle.jni.vm_thunk_base) / 4;
    let current = emu.hle.threads.cur;
    if slot == 5 {
        // Managed native calls enter on the host-driven main thread.
        if current == 0 {
            emu.ret(JNI_ERR as u32);
        } else {
            emu.hle.threads.list[current].jni_attached = false;
            emu.hle.threads.list[current].jni_pending = None;
            emu.ret(JNI_OK as u32);
        }
        return Flow::Ret;
    }
    if !matches!(slot, 4 | 6 | 7) {
        emu.ret(0);
        return Flow::Ret;
    }
    let out = emu.arg(1);
    if out < crate::mem::THUNK_BASE
        || out % 4 != 0
        || u64::from(out) + 4 > crate::mem::GUEST_SIZE as u64
    {
        emu.ret(JNI_ERR as u32);
        return Flow::Ret;
    }

    let (env, status) = if slot == 6 {
        let thread = &emu.hle.threads.list[current];
        if !thread.jni_attached {
            (0, JNI_EDETACHED)
        } else if !crate::bundle::jni_version(emu.arg(2)) {
            (0, JNI_EVERSION)
        } else {
            (thread.jni_env, JNI_OK)
        }
    } else {
        // The scheduler bounds the number of guest threads by its stack arena.
        // Keep one stable slot per thread across detach and reattach.
        let env = emu.hle.threads.list[current].jni_env;
        let env = if env == 0 {
            let env = emu.hle.static_alloc(4, 4);
            emu.mem.w32(env, emu.hle.jni.env_table);
            emu.hle.threads.list[current].jni_env = env;
            env
        } else {
            env
        };
        emu.hle.threads.list[current].jni_attached = true;
        (env, JNI_OK)
    };
    emu.mem.w32(out, env);
    emu.ret(status as u32);
    Flow::Ret
}
