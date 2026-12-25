// Private ARM32 context inside Bionic's opaque 256-byte jmp_buf. Keep the
// existing r4..r11, SP, LR, d8..d15 and FPSCR offsets. No host pointers.
const JUMP_TAG: u32 = 0x4a4d_5031;
const JUMP_USED: u64 = 128;

fn jump_span(b: u32) -> bool {
    b >= crate::mem::THUNK_BASE && u64::from(b) + JUMP_USED <= crate::mem::GUEST_SIZE as u64
}

fn setjmp(emu: &mut Emu) -> Flow {
    let b = emu.arg(0);
    if !jump_span(b) { return Flow::Fault("setjmp: invalid guest buffer".into()); }
    for i in 0..8 {
        emu.mem.w32(b + 4*i, emu.cpu.r[4+i as usize]);
        emu.mem.w64(b + 40 + 8*i, emu.cpu.d_bits(8+i as u8));
    }
    emu.mem.w32(b + 32, emu.cpu.r[13]);
    emu.mem.w32(b + 36, emu.cpu.r[14]);
    emu.mem.w32(b + 104, emu.cpu.fpscr);
    emu.mem.w32(b + 108, JUMP_TAG);
    emu.mem.w32(b + 112, emu.hle.threads.cur_tid());
    let depth = emu.hle.callback_depth;
    emu.mem.w32(b + 116, depth);
    emu.mem.w64(b + 120, emu.hle.callback_frames.id(depth));
    emu.ret(0);
    Flow::Ret
}

fn longjmp(emu: &mut Emu) -> Flow {
    let (b, value) = (emu.arg(0), emu.arg(1));
    if !jump_span(b) || emu.mem.r32(b+108) != JUMP_TAG {
        return Flow::Fault("longjmp: invalid guest buffer".into());
    }
    if emu.mem.r32(b+112) != emu.hle.threads.cur_tid() {
        return Flow::Fault("longjmp: wrong guest thread".into());
    }
    let depth = emu.mem.r32(b+116);
    if depth > emu.hle.callback_depth || emu.mem.r64(b+120) != emu.hle.callback_frames.id(depth) {
        return Flow::Fault("longjmp: expired guest callback".into());
    }
    let sp = emu.mem.r32(b+32);
    let lr = emu.mem.r32(b+36);
    if sp < crate::mem::THUNK_BASE || sp as usize > crate::mem::GUEST_SIZE || sp & 3 != 0
        || lr < crate::mem::THUNK_BASE || lr as usize >= crate::mem::GUEST_SIZE || lr & 3 == 2 {
        return Flow::Fault("longjmp: invalid saved stack or return address".into());
    }
    for i in 0..8 {
        emu.cpu.r[4+i as usize] = emu.mem.r32(b+4*i);
        emu.cpu.set_d_bits(8+i as u8, emu.mem.r64(b+40+8*i));
    }
    emu.cpu.r[13] = sp;
    emu.cpu.r[14] = lr;
    emu.cpu.fpscr = emu.mem.r32(b+104);
    emu.cpu.clear_exclusive();
    emu.cpu.extra_cpsr &= !0x0600_fc00; // no pending IT block across a call
    emu.cpu.thumb = lr & 1 != 0;
    emu.cpu.pc = lr & !1;
    emu.ret(if value == 0 { 1 } else { value });
    if depth < emu.hle.callback_depth {
        emu.hle.callback_frames.jump_to = Some(depth);
    }
    Flow::Jump
}
