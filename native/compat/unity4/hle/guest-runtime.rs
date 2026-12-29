// Process-local ARM32 data. Never read or export the host's environment.
pub(super) const DT_PID: u32 = 1234;
include!("guest-inflate.rs");

// There is exactly one guest process and no fork/clone process support.
// Its pthread workers are not waitable children. Never pass a PID through
// to the host, and never touch the status word if no child was reaped.
fn dt_waitpid(e:&mut Emu)->Flow {
    let options=e.arg(2);
    let err=if options & !(1|2|8)!=0 {22} else {10}; // EINVAL / ECHILD
    set_errno(e,err);
    if e.hle.dt_ctor.is_some() {
        eprintln!("FRAME waitpid self={} options={options} errno={err}",e.arg(0)==DT_PID);
    }
    e.ret(u32::MAX);
    Flow::Ret
}

// Bionic ARM32 jmp_buf has 64 words. The core uses bytes 0..108 for
// nonvolatile registers, SP/LR and FPSCR. Keep guest-only metadata after it.
fn dt_jump_save(e:&mut Emu,save_mask:bool)->Flow {
    let b=e.arg(0);
    if b%4!=0 || !(4096..=crate::mem::GUEST_SIZE as u32-124).contains(&b) {
        return Flow::Fault("invalid guest jump buffer".into());
    }
    e.mem.w32(b+108,0x44544a31);
    e.mem.w32(b+112,e.hle.threads.cur_tid());
    e.mem.w32(b+116,u32::from(save_mask));
    e.mem.w32(b+120,e.hle.threads.list[e.hle.threads.cur].dt_mask);
    setjmp(e)
}

fn dt_jump_restore(e:&mut Emu)->Flow {
    let b=e.arg(0);
    if b%4!=0 || !(4096..=crate::mem::GUEST_SIZE as u32-124).contains(&b) ||
        e.mem.r32(b+108)!=0x44544a31 || e.mem.r32(b+112)!=e.hle.threads.cur_tid() {
        return Flow::Fault("invalid or foreign guest jump buffer".into());
    }
    if e.mem.r32(b+116)!=0 {
        let threads=&mut e.hle.threads;
        threads.list[threads.cur].dt_mask=e.mem.r32(b+120);
    }
    e.cpu.clear_exclusive();
    longjmp(e)
}
const ENV_SLOTS: usize = 128;
const ENV_STRING_LIMIT: usize = 32 * 1024;

#[derive(Default)]
pub struct GuestEnvironment {
    locale: u32,
    locale_utf8: bool,
    streams: HashMap<u32,DtStream>,
    z_peak: usize,
    z_failure: Option<(u32,i32,u32)>,
    z_pending: HashMap<u32,DtZCallback>,
    pub(super) actions: HashMap<u32,[u32;4]>,
    names: HashMap<u32,[u8;16]>,
    table: u32,
    entries: Vec<(Vec<u8>,u32)>,
}

// Bionic ILP32 struct sigaction. Guest dispositions only, no host registration.
fn dt_sigaction(e:&mut Emu) -> Flow {
    let (sig,new,old)=(e.arg(0),e.arg(1),e.arg(2));
    if e.hle.dt_ctor.is_some(){ eprintln!("MONO sigaction signal={sig} new={new:#x} old={old:#x}"); }
    // The legacy mask has 32 bits, but a disposition may target RT signals.
    if !(1..=64).contains(&sig) || (new!=0 && matches!(sig,9|19)) {
        return dt_error(e,22);
    }
    for p in [old,new] {
        if p!=0 && !(4096..=crate::mem::GUEST_SIZE as u32-16).contains(&p) {
            return dt_error(e,14);
        }
    }
    let prior=e.hle.dt_env.actions.get(&sig).copied().unwrap_or_default();
    if new!=0 {
        let mut a=std::array::from_fn(|j|e.mem.r32(new+4*j as u32));
        a[1] &= !((1<<8)|(1<<18));
        if e.hle.dt_ctor.is_some() && matches!(sig,24|30) {
            eprintln!("MONO action sig={sig} handler={:#x} mask={:#x} flags={:#x}",a[0],a[1],a[2]);
        }
        e.hle.dt_env.actions.insert(sig,a);
    }
    if old!=0 {
        for (j,x) in prior.into_iter().enumerate(){ e.mem.w32(old+4*j as u32,x); }
    }
    e.ret(0);
    Flow::Ret
}

fn dt_init_runtime(st: &mut State, mem: &mut Memory) {
    st.dt_env.locale=st.static_alloc(10,4);
    st.dt_env.locale_utf8=true;
    mem.write_bytes(st.dt_env.locale,b"C.UTF-8\0C\0");
    let page_size = st.static_alloc(4,4);
    mem.w32(page_size, PAGE);
    st.data_syms.insert("__page_size",page_size);
    // The imported object is char **environ, so its symbol points to a cell.
    let cell = st.static_alloc(4,4);
    let table = st.static_alloc(4*(ENV_SLOTS as u32+1),4);
    mem.w32(cell,table);
    mem.w32(table,0);
    st.dt_env.table = table;
    st.data_syms.insert("environ",cell);
}

fn dt_null_error(e:&mut Emu,code:u32)->Flow {
    set_errno(e,code);
    e.ret(0);
    Flow::Ret
}

fn dt_error(e: &mut Emu, code: u32) -> Flow {
    set_errno(e,code);
    e.ret(u32::MAX);
    Flow::Ret
}

fn dt_arg(mem: &Memory, p: u32) -> Result<&[u8],u32> {
    if p < 4096 || p as usize >= crate::mem::GUEST_SIZE { return Err(14); }
    let bytes = mem.slice(p,ENV_STRING_LIMIT+1);
    let n = bytes.iter().position(|&x| x==0).ok_or(7u32)?;
    Ok(&bytes[..n])
}

enum EnvOp { Get, Set, Unset }
fn dt_environment(e: &mut Emu, op: EnvOp) -> Flow {
    let key = match dt_arg(&e.mem,e.arg(0)) {
        Ok(k) if !k.is_empty() && !k.contains(&b'=') => k,
        _ if matches!(op,EnvOp::Get) => { e.ret(0); return Flow::Ret; }
        _ => return dt_error(e,ERRNO_EINVAL),
    };
    let slot = e.hle.dt_env.entries.iter().position(|(k,_)| k==key);
    match op {
        EnvOp::Get => {
            let ptr = slot.map_or(0,|i| e.hle.dt_env.entries[i].1 + key.len() as u32 + 1);
            e.ret(ptr);
            return Flow::Ret;
        }
        EnvOp::Set => {
            if slot.is_some() && e.arg(2)==0 { e.ret(0); return Flow::Ret; }
            if slot.is_none() && e.hle.dt_env.entries.len()>=ENV_SLOTS { return dt_error(e,12); }
            let value = match dt_arg(&e.mem,e.arg(1)) {
                Ok(v) => v,
                Err(code) => return dt_error(e,code),
            };
            if key.len()+value.len()+1>ENV_STRING_LIMIT { return dt_error(e,7); }
            // setenv copies both strings, including when the caller passes a
            // pointer into the entry that is about to be replaced.
            let key = key.to_vec();
            let entry = [key.as_slice(), b"=", value].concat();
            let p = e.hle.heap.malloc(&mut e.mem,entry.len() as u32+1);
            if p==0 { return dt_error(e,12); }
            e.mem.write_cstr(p,&entry);
            if let Some(i)=slot {
                let old = std::mem::replace(&mut e.hle.dt_env.entries[i].1,p);
                e.hle.heap.free(&mut e.mem,old);
            } else {
                e.hle.dt_env.entries.push((key,p));
            }
        }
        EnvOp::Unset => {
            if let Some(i)=slot {
                let (_,p)=e.hle.dt_env.entries.remove(i);
                e.hle.heap.free(&mut e.mem,p);
            }
        }
    }
    let env=&e.hle.dt_env;
    for (index,(_,p)) in env.entries.iter().enumerate() {
        e.mem.w32(env.table+4*index as u32,*p);
    }
    e.mem.w32(env.table+4*env.entries.len() as u32,0);
    e.ret(0);
    Flow::Ret
}

// A microsecond is the guest's quantization unit, not the host timer's accuracy.
fn dt_timespec(seconds: f64) -> Option<(u32,u32)> {
    if !seconds.is_finite() { return None; }
    let micros = (seconds*1_000_000.0).floor() as i64;
    let secs = i32::try_from(micros.div_euclid(1_000_000)).ok()?;
    Some((secs as u32, micros.rem_euclid(1_000_000) as u32 * 1000))
}

fn dt_clock(e: &mut Emu, resolution: bool) -> Flow {
    let (id,p) = (e.arg(0),e.arg(1));
    if !matches!(id,0|1) { return dt_error(e,ERRNO_EINVAL); }
    if resolution && p==0 { e.ret(0); return Flow::Ret; }
    if p<4096 || p as usize>crate::mem::GUEST_SIZE-8 { return dt_error(e,14); }
    let (sec,nsec) = if resolution { (0,1000) } else {
        let seconds = if id==0 { e.plat.wall_time() } else { e.plat.now_ms()/1000.0 };
        let Some(pair)=dt_timespec(seconds) else { return dt_error(e,75); };
        pair
    };
    e.mem.w32(p,sec);
    e.mem.w32(p+4,nsec);
    e.ret(0);
    Flow::Ret
}

fn dt_classify(e: &mut Emu, predicate: fn(&u8)->bool) -> Flow {
    let v=e.arg(0);
    e.ret(u32::from(v<128 && predicate(&(v as u8))));
    Flow::Ret
}

fn dt_memmem(e: &mut Emu) -> Flow {
    let (base,n,pattern,m) = (e.arg(0),e.arg(1),e.arg(2),e.arg(3));
    let valid = |p:u32,len:u32| p>=PAGE &&
        p.checked_add(len).is_some_and(|end| end as usize <= crate::mem::GUEST_SIZE);
    let result = if m==0 { base } else if n<m { 0 } else {
        if !valid(base,n) || !valid(pattern,m) {
            return Flow::Fault("memmem outside guest memory".into());
        }
        let needle = e.mem.slice(pattern,m as usize);
        e.mem.slice(base,n as usize).windows(m as usize)
            .position(|window| window==needle).map_or(0,|i|base+i as u32)
    };
    e.ret(result);
    Flow::Ret
}

fn dt_vasprintf(e:&mut Emu) -> Flow {
    let dst=e.arg(0);
    if !(4096..=crate::mem::GUEST_SIZE as u32-4).contains(&dst) {return dt_error(e,14);}
    let mut args=super::VaArgs::from_va_list(e.arg(2));
    let s=super::fmt::format(e,e.arg(1),&mut args);
    if s.len()>i32::MAX as usize {return dt_error(e,75);}
    let p=e.hle.heap.malloc(&mut e.mem,s.len() as u32+1);
    if p==0 {return dt_error(e,12);}
    e.mem.write_cstr(p,&s);
    e.mem.w32(dst,p);
    e.ret(s.len() as u32);
    Flow::Ret
}

fn dt_sigmask(e:&mut Emu,pthread:bool) -> Flow {
    let (how,set,out)=(e.arg(0),e.arg(1),e.arg(2));
    let err=if [set,out].iter().any(|&p|p!=0 && !(4096..=crate::mem::GUEST_SIZE as u32-4).contains(&p)) {14}
        else if set!=0 && how>2 {22} else {0};
    if err!=0 && !pthread {return dt_error(e,err);}
    if err==0 {
        let threads=&mut e.hle.threads;
        let mask=&mut threads.list[threads.cur].dt_mask;
        let prev=*mask;
        if set!=0 {
            let bits=e.mem.r32(set) & !((1<<8)|(1<<18));
            *mask=match how {0=>prev|bits,1=>prev & !bits,_=>bits};
        }
        if out!=0 {e.mem.w32(out,prev);}
    }
    e.ret(err);
    Flow::Ret
}

// Android 5.0 bionic/locale.cpp: process-local C and C.UTF-8 profiles.
fn dt_setlocale(e:&mut Emu)->Flow {
    if e.arg(0)>12 {set_errno(e,22);e.ret(0);return Flow::Ret;}
    let p=e.arg(1);
    if p!=0 {
        if !(4096..=crate::mem::GUEST_SIZE as u32-16).contains(&p) {
            return Flow::Fault("invalid locale pointer".into());
        }
        let name=e.mem.slice(p,16).split(|&b|b==0).next().unwrap();
        e.hle.dt_env.locale_utf8=match name {
            b""|b"C"|b"POSIX"=>false,
            b"C.UTF-8"|b"en_US.UTF-8"=>true,
            _=>{set_errno(e,2);e.ret(0);return Flow::Ret;}
        };
    }
    e.ret(e.hle.dt_env.locale+if e.hle.dt_env.locale_utf8 {0} else {8});
    Flow::Ret
}

// Bionic ARM32 struct utsname: six 65-byte fields. Never leak the host name.
fn dt_uname(e:&mut Emu)->Flow {
    let p=e.arg(0);
    if !(4096..=crate::mem::GUEST_SIZE as u32-390).contains(&p) {return dt_error(e,14);}
    let mut bytes=[0u8;390];
    for (i,value) in ["Linux","dtlab","3.10.0","RetroDroid guest","armv7l","(none)"].iter().enumerate() {
        bytes[i*65..i*65+value.len()].copy_from_slice(value.as_bytes());
    }
    e.mem.write_bytes(p,&bytes);
    e.ret(0);
    Flow::Ret
}

fn dt_register_runtime(r: &mut HashMap<&'static str,HleFn>) {
    r.insert("uname",dt_uname);
    r.insert("tkill",super::thread::gc_tkill);
    r.insert("sigsuspend",super::thread::gc_suspend);
    r.insert("inflateInit_",|e|dt_zinit(e,false));
    r.insert("inflateInit2_",|e|dt_zinit(e,true));
    r.insert("inflate",dt_inflate);
    r.insert("crc32",dt_crc32);
    r.insert("inflateEnd",dt_zend);
    r.insert("inflateReset",dt_zreset);
    r.insert("prctl",|e|{
        let (op,p)=(e.arg(0),e.arg(1));
        if !matches!(op,15|16) {return dt_error(e,22);}
        if !(4096..=crate::mem::GUEST_SIZE as u32-16).contains(&p){return dt_error(e,14);}
        let tid=e.hle.threads.cur_tid();
        if op==15 {
            let mut name=[0u8;16];
            for i in 0..15 {
                name[i]=e.mem.r8(p+i as u32);
                if name[i]==0 {break;}
            }
            if e.hle.dt_ctor.is_some(){eprintln!("MONO thread {tid} {:?}",String::from_utf8_lossy(&name).trim_end_matches('\0'));}
            e.hle.dt_env.names.insert(tid,name);
        } else {
            let name=e.hle.dt_env.names.get(&tid).copied().unwrap_or_default();
            e.mem.write_bytes(p,&name);
        }
        e.ret(0); Flow::Ret
    });
    // Guest file descriptor range 0..511. Sockets are outside this lab.
    r.insert("getdtablesize",|e|{e.ret(512); Flow::Ret});
    r.insert("strndup",|e|{
        let (src,cap)=(e.arg(0),e.arg(1));
        if !(4096..crate::mem::GUEST_SIZE as u32).contains(&src) {return dt_null_error(e,14);}
        let bytes=e.mem.slice(src,cap.min(crate::mem::GUEST_SIZE as u32-src) as usize);
        let n=bytes.iter().position(|b|*b==0).unwrap_or(bytes.len());
        if n==bytes.len() && n<cap as usize {return dt_null_error(e,14);}
        let p=e.hle.heap.malloc(&mut e.mem,n as u32+1);
        if p==0 {return dt_null_error(e,12);}
        e.mem.copy_within(p,src,n);
        e.mem.w8(p+n as u32,0);
        e.ret(p);
        Flow::Ret
    });
    r.insert("bsd_signal",|e|{
        let (sig,handler)=(e.arg(0),e.arg(1));
        if !(1..=64).contains(&sig) || matches!(sig,9|19) {return dt_error(e,22);}
        let prev=e.hle.dt_env.actions.insert(sig,[handler,0,0x10000000,0]);
        e.ret(prev.unwrap_or_default()[0]);
        Flow::Ret
    });
    r.insert("sigprocmask",|e|dt_sigmask(e,false));
    r.insert("pthread_sigmask",|e|dt_sigmask(e,true));
    r.insert("vasprintf",dt_vasprintf);
    r.insert("memmem",dt_memmem);
    r.insert("getenv",|e| dt_environment(e,EnvOp::Get));
    r.insert("setenv",|e| dt_environment(e,EnvOp::Set));
    r.insert("unsetenv",|e| dt_environment(e,EnvOp::Unset));
    r.insert("clock_gettime",|e| dt_clock(e,false));
    r.insert("clock_getres",|e| dt_clock(e,true));
    r.insert("gettid",|e| { e.ret(DT_PID+e.hle.threads.cur_tid()-1); Flow::Ret });
    r.insert("__get_h_errno",|e| { e.ret(super::thread::errno_addr(e)+4); Flow::Ret });
    r.insert("isalpha",|e| dt_classify(e,u8::is_ascii_alphabetic));
    r.insert("isalnum",|e| dt_classify(e,u8::is_ascii_alphanumeric));
    r.insert("isxdigit",|e| dt_classify(e,u8::is_ascii_hexdigit));
    // The C locale includes vertical tab, unlike Rust's is_ascii_whitespace.
    r.insert("isspace",|e| dt_classify(e, |v| matches!(*v,9..=13|32)));
    r.insert("tolower",|e| {
        let v=e.arg(0);
        e.ret(if v<128 { (v as u8).to_ascii_lowercase() as u32 } else { v });
        Flow::Ret
    });
}

#[cfg(compat_test)]
pub fn dt_clock_cases() {
    assert_eq!(dt_timespec(1.125),Some((1,125_000_000)));
    assert_eq!(dt_timespec(-0.25),Some((u32::MAX,750_000_000)));
    assert_eq!(dt_timespec(2_147_483_648.0),None);
    assert_eq!(dt_timespec(f64::NAN),None);
}
