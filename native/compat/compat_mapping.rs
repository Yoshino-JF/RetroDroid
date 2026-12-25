// Snapshot mappings in the isolated 32-bit guest. The backing is always the
// guest heap, never a host mapping. Only complete mappings can be released.
const MAP_PAGE: u32 = 4096;

fn mapping_size(len: u32) -> Result<u32, i64> {
    if len == 0 { return Err(-22); }
    len.checked_add(MAP_PAGE - 1).map(|n| n & !(MAP_PAGE - 1)).ok_or(-12)
}

// Use the normal VFS data/cache path, but do not let the temporary read
// consume a pending ungetc byte or change the stream's position or flags.
fn mapping_read(emu: &mut Emu, fd: i32, ptr: u32, span: u32, offset: u32) -> Result<(), i64> {
    let f = emu.hle.vfs.fds.get_mut(&fd).ok_or(-9i64)?;
    let saved = (f.pos, f.eof, f.err, f.unget);
    f.pos = u64::from(offset);
    f.unget = None;
    let expected = file_len(f).saturating_sub(f.pos).min(u64::from(span)) as u32;
    let mut done = 0;
    let mut result = Ok(());
    while done < expected {
        // Bound the temporary VFS buffer independently of the mapped extent.
        let count = (expected - done).min(128 * 1024);
        let n = emu.vfs_read(fd, ptr + done, count);
        if n != i64::from(count) {
            result = Err(if n < 0 { n } else { -5 });
            break;
        }
        done += count;
    }
    // No guest callbacks or closes are dispatched by this synchronous read.
    let f = emu.hle.vfs.fds.get_mut(&fd).ok_or(-9i64)?;
    (f.pos, f.eof, f.err, f.unget) = saved;
    result
}

fn map_pages(emu: &mut Emu) -> Result<u32, i64> {
    let span = mapping_size(emu.arg(1))?;
    let (prot, flags, fd, offset) = (emu.arg(2), emu.arg(3), emu.arg(4) as i32, emu.arg(5));
    if offset % MAP_PAGE != 0 || !matches!(flags & 3, 1 | 2) { return Err(-22); }
    if flags & 0x10 != 0 { return Err(-95); } // MAP_FIXED cannot be honored.
    let anonymous = flags & 0x20 != 0;
    if !anonymous {
        let f = emu.hle.vfs.fds.get(&fd).ok_or(-9i64)?;
        if !f.readable { return Err(-13); }
        if matches!(f.backing, Backing::Console(_) | Backing::Directory {..}) { return Err(-19); }
        if flags & 1 != 0 && prot & 2 != 0 {
            // A private copy cannot supply shared file writeback.
            return Err(if f.writable { -95 } else { -13 });
        }
    }
    let p = emu.hle.heap.memalign(&mut emu.mem, MAP_PAGE, span);
    if p == 0 { return Err(-12); }
    emu.mem.fill(p, 0, span as usize);
    if !anonymous {
        if let Err(e) = mapping_read(emu, fd, p, span, offset) {
            emu.hle.heap.free(&mut emu.mem, p);
            return Err(e);
        }
    }
    emu.hle.heap.mapped_pages.insert(p, span);
    Ok(p)
}

pub(super) fn mmap(emu: &mut Emu) -> Flow {
    let r = map_pages(emu).map(i64::from).unwrap_or_else(|e| e);
    set_errno_ret(emu, r);
    Flow::Ret
}

pub(super) fn munmap(emu: &mut Emu) -> Flow {
    let (ptr, len) = (emu.arg(0), emu.arg(1));
    let valid = mapping_size(len).is_ok_and(|span|
        emu.hle.heap.mapped_pages.get(&ptr) == Some(&span));
    let released = valid && emu.hle.heap.free(&mut emu.mem, ptr);
    set_errno_ret(emu, if released { 0 } else { -22 });
    Flow::Ret
}
