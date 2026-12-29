// Private diagnostic binding. The normal link path remains strict. Only a
// strong STT_FUNC with no peer, built-in function or data definition may wait.
// Never pass guest names to the host loader.
fn deferred_import(e: &mut Emu) -> Flow {
    let idx = (e.cpu.pc - crate::mem::THUNK_BASE) / 4;
    let name = e.hle.thunk_name(idx);
    let lr = e.cpu.r[14] & !1;
    let caller = e.modules.names.iter().enumerate().find_map(|(i,lib)| {
        let img = image(e,i);
        code(img,lr).then(|| format!("{lib}+0x{:x}",lr-img.base))
    }).unwrap_or_else(||e.symbolize(lr));
    let reason = format!("unimplemented ARM32 function {name} caller={caller} tid={}\n{}",
                         e.hle.threads.cur_tid(),e.backtrace());
    // A nested guest call can otherwise log its fault and let its outer HLE
    // handler return normally. Preserve the first failure for the entire run.
    e.hle.dt_blocker.get_or_insert(reason.clone());
    Flow::Fault(reason)
}

impl Linked {
    pub(crate) fn diagnostic(inputs: &[&[u8]]) -> Result<Self,String> {
        Self::link_policy(inputs,true)
    }

    pub(crate) fn pending(&self) -> &std::collections::BTreeSet<String> {
        &self.deferred
    }
}
