// Keep the records in place until all comparisons have succeeded. The two
// halves of the workspace hold indices only, never guest pointers or records.
const SORT_WORK_BYTES: usize = 64 * 1024 * 1024;

struct SortTable {
    base: u32,
    stride: u32,
    compare: u32,
}

impl SortTable {
    // qsort has already checked the entire span before constructing indices.
    fn addr(&self, i: u32) -> u32 { self.base + i * self.stride }

    fn order(&self, emu: &mut Emu, ids: &mut [u32], tmp: &mut [u32]) -> Result<(), crate::CallbackExit> {
        let n = ids.len();
        if n < 2 { return Ok(()); }
        let mid = n / 2;
        self.order(emu, &mut ids[..mid], &mut tmp[..mid])?;
        self.order(emu, &mut ids[mid..], &mut tmp[mid..])?;
        let (mut i, mut j) = (0, mid);
        for slot in tmp.iter_mut() {
            let left = if i == mid { false } else if j == n { true } else {
                let args = [self.addr(ids[i]), self.addr(ids[j])];
                let value = emu.checked_callback(self.compare, &args)?.0;
                (value as i32) <= 0
            };
            *slot = if left { i += 1; ids[i-1] } else { j += 1; ids[j-1] };
        }
        ids.copy_from_slice(tmp);
        Ok(())
    }

    fn apply(&self, mem: &mut Memory, ids: &mut [u32]) {
        // ids[dst] is the source slot. Walk each cycle once per chunk, then
        // mark completed entries as fixed points. Even very wide records need
        // only a small scratch buffer. No guest heap allocation is involved.
        let mut scratch = [0u8; 4096];
        for start in 0..ids.len() as u32 {
            if ids[start as usize] == start { continue; }
            let mut offset = 0;
            while offset < self.stride {
                let len = (self.stride-offset).min(scratch.len() as u32) as usize;
                let last = offset + len as u32 == self.stride;
                scratch[..len].copy_from_slice(mem.slice(self.addr(start)+offset, len));
                let mut dst = start;
                loop {
                    let src = ids[dst as usize];
                    if last { ids[dst as usize] = dst; }
                    if src == start {
                        mem.write_bytes(self.addr(dst)+offset, &scratch[..len]);
                        break;
                    }
                    mem.copy_within(self.addr(dst)+offset, self.addr(src)+offset, len);
                    dst = src;
                }
                offset += len as u32;
            }
        }
    }
}

fn qsort(emu: &mut Emu) -> Flow {
    let (base, n, stride, compare) = (emu.arg(0), emu.arg(1), emu.arg(2), emu.arg(3));
    if n < 2 || stride == 0 { return Flow::Ret; }
    let end = u64::from(base) + u64::from(n) * u64::from(stride);
    if base < crate::mem::THUNK_BASE || end > crate::mem::GUEST_SIZE as u64 {
        return Flow::Fault("qsort: invalid guest array span".into());
    }
    if compare < crate::mem::THUNK_BASE || (compare & !1) >= crate::mem::GUEST_SIZE as u32
        || (crate::mem::THUNK_END..0x20000).contains(&(compare & !1)) {
        return Flow::Fault("qsort: invalid comparator address".into());
    }
    let n = n as usize;
    if n > (SORT_WORK_BYTES - emu.hle.sort_bytes) / 8 {
        return Flow::Fault("qsort: index workspace limit".into());
    }
    let mut work = Vec::<u32>::new();
    if work.try_reserve_exact(n * 2).is_err() {
        return Flow::Fault("qsort: index allocation failed".into());
    }
    work.extend(0..n as u32);
    work.resize(n * 2, 0);
    let (ids, tmp) = work.split_at_mut(n);
    let table = SortTable { base, stride, compare };
    emu.hle.sort_bytes += n * 8;
    let result = table.order(emu, ids, tmp);
    emu.hle.sort_bytes -= n * 8;
    match result {
        Err(crate::CallbackExit::Jump) => return Flow::Jump,
        Err(crate::CallbackExit::Fault(reason)) => return Flow::Fault(format!("qsort: {reason}")),
        Ok(()) => {}
    }
    table.apply(&mut emu.mem, ids);
    Flow::Ret
}
