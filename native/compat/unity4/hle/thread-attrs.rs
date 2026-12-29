// ARM32 Bionic guest ABI. No guest address or thread id refers to a host stack.
use super::libc::PAGE;

const ATTR_BYTES: u32 = 24;
const STACK_MIN: u32 = 8192;

#[derive(Clone, Copy)]
struct GuestStack {
    base: u32,
    size: u32,
    detached: bool,
    policy: u32,
    priority: u32,
}

impl Thread {
    fn retired(&self) -> bool {
        self.state == TState::Done && (self.stack.detached || self.joined)
    }

    #[cfg(dt_budget_pacing)]
    pub(crate) fn mixer_stack(&self) -> u32 {self.stack.base}
}

// Only the diagnostic mixer is owned by this harness. Collect it using
// normal guest join semantics, without renumbering any live thread slot.
#[cfg(dt_budget_pacing)]
pub(crate) fn join_mixer(e:&mut Emu,tid:u32,slot:u32,allow_interior:bool)->Result<bool,String> {
    let threads=&e.hle.threads;
    let index=threads.list.iter().position(|t|t.tid==tid).ok_or("mixer record lost")?;
    let tail=index+1==threads.list.len();
    let t=&threads.list[index];
    if threads.cur!=0 || index==0 || (!tail && !allow_interior) ||
        t.state!=TState::Done || t.joined || !t.tls.is_empty() {
        return Err("mixer not available for isolated join".into());
    }
    e.mem.w32(slot,u32::MAX);
    let saved=e.cpu.clone();
    e.cpu.r[..2].copy_from_slice(&[tid,slot]);
    let result=thread_join(e);
    let rc=e.cpu.r[0];
    e.cpu=saved;
    if !matches!(result,Flow::Ret) || rc!=0 || e.mem.r32(slot)!=0 ||
        !e.hle.threads.list.get(index).is_some_and(|t|t.tid==tid && t.retired() && t.joined) {
        return Err(format!("guest mixer join failed tid={tid} rc={rc}"));
    }
    // Unity may have created workers during loading. Preserve their slot
    // numbers; allocate_stack already excludes retired records.
    if tail {e.hle.threads.list.pop();}
    Ok(tail)
}

fn attr_valid(p: u32, n: u32) -> bool {
    p >= PAGE && p % 4 == 0 && p <= GUEST_SIZE as u32 - n
}

fn thread_result(e: &mut Emu, code: u32) -> Flow {
    // pthread functions return their error directly, without modifying errno.
    e.ret(code);
    Flow::Ret
}

fn attr_write(e: &mut Emu, p: u32, stack: GuestStack) -> Flow {
    if !attr_valid(p, ATTR_BYTES) { return thread_result(e,22); }
    e.mem.w32(p,stack.detached as u32);
    e.mem.w32(p+4,stack.base);
    e.mem.w32(p+8,stack.size);
    // The flat guest map has no page protection, so report no protected guard.
    e.mem.w32(p+12,0);
    e.mem.w32(p+16,stack.policy);
    e.mem.w32(p+20,stack.priority);
    thread_result(e,0)
}

fn attr_init(e: &mut Emu) -> Flow {
    let p = e.arg(0);
    attr_write(e,p,GuestStack {base:0,size:DEFAULT_STACK,detached:false,policy:0,priority:0})
}

// Bionic 5.0 copies the requested values to the thread's attr snapshot.
// On ARM32 a failed RT promotion does not fail the pthread_create call.
fn attr_sched(e:&mut Emu, priority:bool, write:bool)->Flow {
    let (p,arg)=(e.arg(0),e.arg(1));
    if !attr_valid(p,ATTR_BYTES) || e.mem.r32(p)>1 || ((!write || priority) && !attr_valid(arg,4)) {
        return thread_result(e,22);
    }
    let field=p+if priority {20} else {16};
    if write {
        let value=if priority {e.mem.r32(arg)} else {arg};
        e.mem.w32(field,value);
    } else {
        let value=e.mem.r32(field);
        e.mem.w32(arg,value);
    }
    thread_result(e,0)
}

fn attr_destroy(e: &mut Emu) -> Flow {
    let p = e.arg(0);
    if !attr_valid(p, ATTR_BYTES) { return thread_result(e,22); }
    for i in 0..6 { e.mem.w32(p+4*i,u32::MAX); }
    thread_result(e,0)
}

fn attr_set(e: &mut Emu, detach: bool) -> Flow {
    let (p,value) = (e.arg(0),e.arg(1));
    if !attr_valid(p,ATTR_BYTES) || e.mem.r32(p) > 1 { return thread_result(e,22); }
    if detach {
        if value > 1 { return thread_result(e,22); }
        e.mem.w32(p,value);
    } else {
        if value < STACK_MIN { return thread_result(e,22); }
        e.mem.w32(p+8,value);
    }
    thread_result(e,0)
}

fn attr_get(e: &mut Emu, detach: bool) -> Flow {
    let (p,out) = (e.arg(0),e.arg(1));
    if !attr_valid(p,ATTR_BYTES) || !attr_valid(out,4) || e.mem.r32(p)>1 {
        return thread_result(e,22);
    }
    if detach {
        let flags = e.mem.r32(p);
        e.mem.w32(out,flags);
    } else {
        let n = e.arg(2);
        if !attr_valid(n,4) { return thread_result(e,22); }
        let (base,size) = (e.mem.r32(p+4),e.mem.r32(p+8));
        e.mem.w32(out,base);
        e.mem.w32(n,size);
    }
    thread_result(e,0)
}

fn thread_getattr(e: &mut Emu) -> Flow {
    let (tid,p) = (e.arg(0),e.arg(1));
    let Some(stack) = e.hle.threads.list.iter()
        .find(|t| t.tid == tid && !t.retired()).map(|t| t.stack)
        else { return thread_result(e,3) };
    attr_write(e,p,stack)
}

fn thread_equal(e: &mut Emu) -> Flow {
    let equal = e.arg(0) == e.arg(1);
    thread_result(e,equal as u32)
}

fn thread_detach(e: &mut Emu) -> Flow {
    let tid = e.arg(0);
    let Some(t) = e.hle.threads.list.iter_mut().find(|t| t.tid == tid && !t.retired())
        else { return thread_result(e,3) };
    if t.stack.detached || t.joiner.is_some() { return thread_result(e,22); }
    t.stack.detached = true;
    thread_result(e,0)
}

fn thread_join(e: &mut Emu) -> Flow {
    let (tid,out) = (e.arg(0),e.arg(1));
    if out != 0 && !attr_valid(out,4) { return thread_result(e,22); }
    let threads = &mut e.hle.threads;
    let caller = threads.cur_tid();
    if tid == caller { return thread_result(e,35); } // EDEADLK
    let Some(t) = threads.list.iter_mut().find(|t| t.tid == tid && !t.retired())
        else { return thread_result(e,3) };
    if t.stack.detached || t.joiner.is_some_and(|id| id != caller) {
        return thread_result(e,22);
    }
    if t.state == TState::Done {
        if out != 0 { e.mem.w32(out,t.retval); }
        t.joined = true;
        return thread_result(e,0);
    }
    // Keep PC at the import thunk: the same caller retries after target exit.
    t.joiner = Some(caller);
    threads.list[threads.cur].state = TState::WaitJoin(tid);
    Flow::Block
}

fn allocate_stack(e: &Emu, attr: u32) -> Result<GuestStack,u32> {
    let (requested,detached) = if attr == 0 {
        (DEFAULT_STACK,false)
    } else {
        if !attr_valid(attr,ATTR_BYTES) { return Err(22); }
        let flags = e.mem.r32(attr);
        if flags > 1 || e.mem.r32(attr+4) != 0 { return Err(22); } // no caller-owned stack
        (e.mem.r32(attr+8),flags == 1)
    };
    if requested < STACK_MIN { return Err(22); }
    let size = requested.checked_add(PAGE-1).ok_or(11u32)? & !(PAGE-1);
    // First fit among live stacks. Keep a gap between allocations. A joinable
    // thread still owns its stack until its result has been collected.
    let mut occupied: Vec<_> = e.hle.threads.list.iter().skip(1)
        .filter(|t| !t.retired()).map(|t| t.stack).collect();
    occupied.sort_unstable_by_key(|s| s.base);
    let mut base = STACK_BASE;
    for s in occupied {
        if size <= s.base.saturating_sub(base+PAGE) { break; }
        base = s.base + s.size + PAGE;
    }
    if size > (STACK_END - MAIN_STACK).saturating_sub(base+PAGE) { return Err(11); }
    let (policy,priority)=if attr==0 {(0,0)} else {(e.mem.r32(attr+16),e.mem.r32(attr+20))};
    if policy!=0 {
        eprintln!("THREAD requested policy={policy} priority={priority} effective=cooperative");
    }
    Ok(GuestStack {base,size,detached,policy,priority})
}
