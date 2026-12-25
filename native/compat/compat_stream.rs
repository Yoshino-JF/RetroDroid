// stdio uses 32-bit size_t and counts complete items. Keep raw fd errors
// separate: a failed write(fd, ...) is not a stdio operation on its FILE.
enum Output<'a> {
    Guest(u32, u32),
    Formatted(&'a [u8]),
}

impl Emu {
    pub fn vfs_write(&mut self, fd: i32, buf: u32, len: u32) -> i64 {
        self.write_output(fd, Output::Guest(buf, len))
    }

    fn write_output(&mut self, fd: i32, source: Output<'_>) -> i64 {
        let Some(f) = self.hle.vfs.fds.get_mut(&fd) else { return -9 };
        if !f.writable { return -9; }
        let bytes = match source {
            Output::Guest(_, 0) => return 0,
            Output::Guest(addr, len) => {
                if addr == 0 || u64::from(addr) + u64::from(len) > crate::mem::GUEST_SIZE as u64 {
                    return -14;
                }
                self.mem.slice(addr, len as usize)
            }
            Output::Formatted(bytes) => bytes,
        };
        let len = bytes.len() as i64;
        if len == 0 { return 0; }
        match &mut f.backing {
            Backing::Console(n) => {
                let stream = if *n == 2 { "stderr" } else { "stdout" };
                let text = String::from_utf8_lossy(bytes);
                if !text.trim_end().is_empty() {
                    self.log(&format!("[{stream}] {}", text.trim_end()));
                }
            }
            Backing::Mem { contents, persist, .. } => {
                let mut file = contents.lock();
                let data = &mut file.bytes;
                let start = if f.append { data.len() as u64 } else { f.pos };
                let Some(end) = start.checked_add(len as u64) else { return -27 };
                // Persistent files retain the existing profile limit. A
                // sparse anonymous write must fit the guest memory budget.
                let limit = if *persist { 1024 * 1024 } else { crate::mem::GUEST_SIZE as u64 };
                if end > limit { return -27; }
                let end = end as usize;
                if end > data.len() {
                    if data.try_reserve(end - data.len()).is_err() { return -12; }
                    data.resize(end, 0);
                }
                data[start as usize..end].copy_from_slice(bytes);
                f.pos = end as u64;
                file.dirty = true;
            }
            Backing::Data { .. } | Backing::Directory { .. } => return -9,
        }
        len
    }
}

fn stream_fd(emu: &mut Emu, fp: u32) -> Option<i32> {
    let vfs = &emu.hle.vfs;
    let fd = vfs.streams.get(&fp).copied().filter(|k| vfs.fds.contains_key(k));
    if fd.is_none() { super::libc::set_errno(emu, 9); }
    fd
}

fn fclose(emu: &mut Emu) -> Flow {
    let fp = emu.arg(0);
    let status = match emu.hle.vfs.streams.remove(&fp) {
        Some(fd) => {
            let status = emu.vfs_close(fd);
            let vfs = &mut emu.hle.vfs;
            if !(vfs.sf_base..vfs.sf_base + FILE_SIZE * 3).contains(&fp) {
                vfs.free_files.push(fp);
            }
            status
        }
        None => -9,
    };
    set_errno_ret(emu, i64::from(status));
    Flow::Ret
}

fn fflush(emu: &mut Emu) -> Flow {
    let fp = emu.arg(0);
    if fp == 0 {
        // Publish dirty stream data to the isolated VFS. The runtime still
        // owns the separate profile checkpoint and its error handling.
        let mut fds: Vec<_> = emu.hle.vfs.streams.values().copied().filter(|&fd| fd >= 0).collect();
        fds.sort_unstable();
        fds.dedup();
        for fd in fds { emu.vfs_flush(fd); }
    } else if let Some(fd) = stream_fd(emu, fp) {
        emu.vfs_flush(fd);
    } else {
        emu.ret(u32::MAX);
        return Flow::Ret;
    }
    emu.ret(0);
    Flow::Ret
}

fn finish_stdio(emu: &mut Emu, fp: u32, fd: i32, result: i64) {
    if result < 0 {
        if let Some(f) = emu.hle.vfs.fds.get_mut(&fd) { f.err = true; }
        super::libc::set_errno(emu, (-result) as u32);
    }
    sync_flags(emu, fp, fd);
}

fn transfer_items(emu: &mut Emu, write: bool) -> Flow {
    let (buf, size, count, fp) = (emu.arg(0), emu.arg(1), emu.arg(2), emu.arg(3));
    if size == 0 || count == 0 {
        emu.ret(0);
        return Flow::Ret;
    }
    let Some(fd) = stream_fd(emu, fp) else {
        emu.ret(0);
        return Flow::Ret;
    };
    let result = match size.checked_mul(count) {
        None => -75, // EOVERFLOW
        Some(total) if write => emu.vfs_write(fd, buf, total),
        Some(total) => emu.vfs_read(fd, buf, total),
    };
    finish_stdio(emu, fp, fd, result);
    emu.ret(if result > 0 { result as u32 / size } else { 0 });
    #[cfg(compat_probe)]
    if !write { crate::probe::field_window::fread_result(size, count, emu.cpu.r[0]); }
    Flow::Ret
}

fn fread(emu: &mut Emu) -> Flow { transfer_items(emu, false) }
fn fwrite(emu: &mut Emu) -> Flow { transfer_items(emu, true) }

fn formatted_stream(emu: &mut Emu, mut va: VaArgs) -> Flow {
    let fp = emu.arg(0);
    let Some(s) = super::fmt::stream_format(emu, emu.arg(1), &mut va) else {
        if let Some(fd) = stream_fd(emu, fp) { finish_stdio(emu, fp, fd, -75); }
        emu.ret(u32::MAX);
        return Flow::Ret;
    };
    let r = write_stream(emu, fp, &s);
    emu.ret(r as u32);
    Flow::Ret
}

fn fprintf(emu: &mut Emu) -> Flow { formatted_stream(emu, VaArgs::from_call(emu, 2)) }
fn vfprintf(emu: &mut Emu) -> Flow { formatted_stream(emu, VaArgs::from_va_list(emu.arg(2))) }

fn write_stream(emu: &mut Emu, fp: u32, bytes: &[u8]) -> i64 {
    let Some(fd) = stream_fd(emu, fp) else {
        return -1;
    };
    let result = emu.write_output(fd, Output::Formatted(bytes));
    finish_stdio(emu, fp, fd, result);
    if result < 0 { -1 } else { result }
}
