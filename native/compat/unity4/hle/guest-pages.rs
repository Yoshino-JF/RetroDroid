// Emulator pages only. No change to host page permissions. Single host thread.
pub(super) const PAGE: u32 = 4096;
fn page_end(p: u32, size: u32) -> Option<u32> {
    if size == 0 || p % PAGE != 0 { return None; }
    p.checked_add(size.checked_add(PAGE-1)? & !(PAGE-1))
        .filter(|&end| end as usize <= crate::mem::GUEST_SIZE)
}

fn sync_code(emu: &mut Emu, start: u32, end: u32, execute: Option<bool>) {
    // Called at an HLE boundary, after rd_run has returned to the scheduler.
    if let Some(engine) = &mut emu.native {
        engine.sync_pages(start, end, execute);
    } else {
        emu.cache.invalidate();
    }
}

fn bad_page(emu: &mut Emu) -> Flow {
    emu.ret(u32::MAX);
    Flow::Ret
}

// Linux ARM private syscall, A32 SVC #0 with r7=__ARM_NR_cacheflush.
// Only handle at a CPU exit, so invalidation cannot race an executing block.
pub(crate) fn dt_cache_svc(emu:&mut Emu) -> bool {
    let pc=emu.cpu.pc;
    if emu.cpu.thumb || emu.cpu.r[7]!=0xf0002 || pc%4!=0 ||
        pc>crate::mem::GUEST_SIZE as u32-4 || emu.mem.r32(pc)!=0xef000000 {
        return false;
    }
    dt_flush(emu);
    emu.cpu.pc=pc+4;
    true
}

fn dt_flush(emu: &mut Emu) -> Flow {
    let (start,end)=(emu.arg(0),emu.arg(1));
    if end < start || end as usize > crate::mem::GUEST_SIZE || emu.arg(2)!=0 {
        return bad_page(emu);
    }
    if end > start { sync_code(emu, start, end, None); }
    emu.ret(0);
    Flow::Ret
}

fn dt_protect(emu: &mut Emu) -> Flow {
    let (start,prot)=(emu.arg(0),emu.arg(2));
    let Some(end)=page_end(start,emu.arg(1)) else {return bad_page(emu)};
    if prot & !7 != 0 { return bad_page(emu); }
    if let Some((_,_,private))=emu.hle.dt_maps.iter()
        .find(|&&(lo,hi,_)| lo <= start && end <= hi) {
        let exec=prot & 4 != 0;
        if exec && !private {return bad_page(emu);}
        for page in start/PAGE..end/PAGE {
            if exec { emu.hle.dt_exec.insert(page); } else { emu.hle.dt_exec.remove(&page); }
        }
        sync_code(emu, start, end, Some(exec));
    } else {
        // Existing image window, including the in-module control fixture.
        let last=emu.modules.extra.last().unwrap_or(&emu.lib);
        if start < crate::mem::LIB_BASE || end > (last.base+last.size+PAGE-1)&!(PAGE-1) {
            return bad_page(emu);
        }
        sync_code(emu, start, end, None);
    }
    emu.ret(0);
    Flow::Ret
}

fn dt_track(emu: &mut Emu, p:u32, len:u32, prot:u32, flags:u32) {
    let end=p+len;
    let private=flags & 0x23 == 0x22;
    emu.hle.dt_maps.push((p,end,private));
    if private && prot & 4 != 0 {
        emu.hle.dt_exec.extend(p/PAGE..end/PAGE);
        sync_code(emu,p,end,Some(true));
    }
}

// Boehm decommits interior pages and later remaps them at the same guest
// address. Never allocate a different block for MAP_FIXED. Limit this lab
// to non-executable private anonymous pages inside an existing allocation.
fn dt_replace_guest_pages(e:&mut Emu,start:u32,size:u32,prot:u32,flags:u32,fd:i32,off:u32)->Flow {
    let Some(end)=page_end(start,size) else {return bad_page(e)};
    let owned=e.hle.dt_maps.iter().any(|&(lo,hi,private)|private && lo<=start && end<=hi);
    if e.hle.dt_ctor.is_some() {
        eprintln!("FRAME fixed map start={start:#x} bytes={size} prot={prot} flags={flags:#x} fd={fd} off={off} owned={owned}");
    }
    if !owned || flags & !0x4000 != 0x32 || !matches!(prot,0|3) || fd != -1 || off!=0 ||
        (start/PAGE..end/PAGE).any(|p|e.hle.dt_exec.contains(&p)) {
        return bad_page(e);
    }
    // As with dt_protect, the flat data backend does not trap R/W access.
    // Clear discarded bytes and revoke cached code, never alter host maps.
    e.mem.fill(start,0,(end-start) as usize);
    sync_code(e,start,end,Some(false));
    e.ret(start);
    Flow::Ret
}

fn dt_unmap(emu: &mut Emu) -> Flow {
    let p=emu.arg(0);
    let Some(end)=page_end(p,emu.arg(1)) else {return bad_page(emu)};
    let Some(index)=emu.hle.dt_maps.iter().position(|&(lo,hi,_)| lo==p && hi==end)
        else {return bad_page(emu)};
    emu.hle.dt_maps.swap_remove(index);
    for page in p/PAGE..end/PAGE {emu.hle.dt_exec.remove(&page);}
    sync_code(emu,p,end,Some(false));
    emu.hle.heap.free(&mut emu.mem,p);
    emu.ret(0);
    Flow::Ret
}
