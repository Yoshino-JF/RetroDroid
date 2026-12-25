// One mapping per GL buffer, even if it is rebound to a different target.
// Query the context rather than shadowing all bindings in a second table.
fn bound_name(emu: &mut Emu, target: u32) -> Result<u32, u32> {
    let query = match target {
        0x8892 => 0x8894,
        0x8893 => 0x8895,
        _ => return Err(0x0500),
    };
    let p = emu.hle.heap.malloc(&mut emu.mem, 4);
    if p == 0 { return Err(0x0505); }
    emu.mem.w32(p, 0);
    let mut args = [0; 12];
    args[0] = query;
    args[1] = p;
    emu.plat.gl(&mut emu.mem, gl_id("glGetIntegerv").unwrap(), &args);
    let id = emu.mem.r32(p);
    emu.hle.heap.free(&mut emu.mem, p);
    if id == 0 { Err(0x0502) } else { Ok(id) }
}

fn gl_map_buffer(emu: &mut Emu) -> Flow {
    let target = emu.arg(0);
    if emu.arg(1) != 0x88b9 { return bridge_error(emu, 0x0500); } // WRITE_ONLY_OES
    let id = match bound_name(emu, target) {
        Ok(id) => id,
        Err(error) => return bridge_error(emu, error),
    };
    if emu.hle.gl.mapped.contains_key(&id) { return bridge_error(emu, 0x0502); }
    let size = emu.plat.gl(&mut emu.mem, 0xffff_0001, &[target]);
    if size > 16 << 20 { return bridge_error(emu, 0x0505); }
    let p = emu.hle.heap.malloc(&mut emu.mem, size.max(4));
    if p == 0 { return bridge_error(emu, 0x0505); }
    // Preserve bytes the guest leaves untouched.
    if size != 0 && emu.plat.gl(&mut emu.mem, 0xffff_0002, &[target, p, size]) == u32::MAX {
        emu.hle.heap.free(&mut emu.mem, p);
        return bridge_error(emu, 0x0505);
    }
    emu.hle.gl.mapped.insert(id, (p, size));
    emu.ret(p);
    Flow::Ret
}

fn gl_unmap_buffer(emu: &mut Emu) -> Flow {
    let target = emu.arg(0);
    let id = match bound_name(emu, target) {
        Ok(id) => id,
        Err(error) => return bridge_error(emu, error),
    };
    let Some((p, size)) = emu.hle.gl.mapped.remove(&id) else {
        return bridge_error(emu, 0x0502);
    };
    if size != 0 {
        let op = gl_id("glBufferSubData").unwrap();
        emu.plat.gl(&mut emu.mem, op, &[target, 0, size, p]);
    }
    emu.hle.heap.free(&mut emu.mem, p);
    emu.ret(1);
    Flow::Ret
}

fn discard_mapping(emu: &mut Emu, id: u32) {
    if let Some((p, _)) = emu.hle.gl.mapped.remove(&id) {
        emu.hle.heap.free(&mut emu.mem, p);
    }
}

fn gl_buffer_store(emu: &mut Emu) -> Flow {
    if emu.hle.gl.mapped.is_empty() { return gl_call(emu); }
    let target = emu.arg(0);
    let id = match bound_name(emu, target) {
        Ok(id) => id,
        Err(error) => return bridge_error(emu, error),
    };
    if !emu.hle.gl.mapped.contains_key(&id) { return gl_call(emu); }
    if Some(func_id(emu)) == gl_id("glBufferSubData") {
        return bridge_error(emu, 0x0502);
    }
    // BufferData replaces the store. Let the driver consume the source first.
    let result = gl_call(emu);
    discard_mapping(emu, id);
    result
}

fn gl_delete_buffers(emu: &mut Emu) -> Flow {
    let (count, addr) = (emu.arg(0) as i32, emu.arg(1));
    if emu.hle.gl.mapped.is_empty() || count <= 0 { return gl_call(emu); }
    if count > 4096 || addr < crate::mem::LIB_BASE || addr % 4 != 0 ||
        u64::from(addr) + 4 * count as u64 > crate::mem::GUEST_SIZE as u64 {
        return Flow::Fault("invalid mapped buffer deletion array".into());
    }
    // The list itself may alias a mapping. Snapshot before releasing any spans.
    let names: Vec<_> = (0..count as u32).map(|i| emu.mem.r32(addr + 4*i)).collect();
    let result = gl_call(emu);
    for id in names { discard_mapping(emu, id); }
    result
}

pub(crate) fn discard_buffer_mappings(emu: &mut Emu) -> usize {
    let count = emu.hle.gl.mapped.len();
    for (_, (p, _)) in emu.hle.gl.mapped.drain() {
        let freed = emu.hle.heap.free(&mut emu.mem, p);
        #[cfg(compat_test)]
        assert!(freed, "context lost a live mapping allocation");
        #[cfg(not(compat_test))]
        let _ = freed;
    }
    count
}
