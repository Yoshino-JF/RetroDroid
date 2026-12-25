//! ARMv7 little-endian Advanced SIMD subset used by compiler-generated fills
//! and copies. Only the encodings below may enter the interpreter.
use super::{Cpu, inst::Inst};
use crate::mem::{GUEST_SIZE, Memory, THUNK_BASE};

#[derive(Clone, Copy, Debug)]
pub enum Op {
    Move32 { first: u8, quad: bool, lane: u32 },
    Transfer { first: u8, count: u8, load: bool, rn: u8, rm: u8 },
}

// T32 moves the high bit of imm8 and uses a different transfer prefix.
// Do not claim F91x/F93x (signed scalar loads) or the F98x lane forms.
pub(super) fn thumb(word: u32) -> Option<Inst> {
    let normalized = if word & 0xef00_0000 == 0xef00_0000 {
        0xf200_0000 | ((word >> 4) & 0x0100_0000) | (word & 0x00ff_ffff)
    } else if word & 0xff90_0000 == 0xf900_0000 {
        0xf400_0000 | (word & 0x00ff_ffff)
    } else {
        return None;
    };
    Some(decode(normalized).map(Inst::Neon).unwrap_or(Inst::Invalid(word)))
}

pub(super) fn decode(w: u32) -> Option<Op> {
    let first = (((w >> 18) & 16) | ((w >> 12) & 15)) as u8;
    // VMOV.I32, cmode = 0000, 0010, 0100 or 0110 and op = 0.
    if w & 0xfeb8_09b0 == 0xf280_0010 {
        let quad = w & 0x40 != 0;
        if quad && first % 2 != 0 { return None; }
        let byte = ((w >> 17) & 128) | ((w >> 12) & 112) | (w & 15);
        let lane = byte << (((w >> 9) & 3) * 8);
        return Some(Op::Move32 { first, quad, lane });
    }
    // Single structure, consecutive D registers, unspecified alignment.
    // VLD2/3/4 and VST2/3/4 have distinct register interleaving.
    if w & 0xff90_0030 != 0xf400_0000 { return None; }
    let count = match (w >> 8) & 15 {
        7 => 1, 10 => 2, 6 => 3, 2 => 4, _ => return None,
    };
    let rn = ((w >> 16) & 15) as u8;
    if rn == 15 || first + count > 32 { return None; }
    Some(Op::Transfer { first, count, load: w & (1 << 21) != 0, rn, rm: (w & 15) as u8 })
}

impl Op {
    pub(super) fn execute(self, cpu: &mut Cpu, mem: &mut Memory) -> Result<(), &'static str> {
        match self {
            Self::Move32 { first, quad, lane } => {
                let pair = u64::from(lane) * 0x1_0000_0001;
                cpu.set_d_bits(first, pair);
                if quad { cpu.set_d_bits(first + 1, pair); }
            }
            Self::Transfer { first, count, load, rn, rm } => {
                let base = cpu.r[rn as usize];
                let bytes = u32::from(count) * 8;
                // Check the entire transfer before touching guest memory,
                // vector registers or the writeback register.
                if base < THUNK_BASE || u64::from(base) + u64::from(bytes) > GUEST_SIZE as u64 {
                    return Err("NEON transfer outside guest data range");
                }
                let step = match rm { 15 => None, 13 => Some(bytes), r => Some(cpu.r[r as usize]) };
                #[cfg(compat_probe)]
                if load { crate::probe::field_window::data_load(base, bytes); }
                for i in 0..count {
                    let addr = base + 8 * u32::from(i);
                    if load { cpu.set_d_bits(first + i, mem.r64(addr)); }
                    else { mem.w64(addr, cpu.d_bits(first + i)); }
                }
                if let Some(n) = step { cpu.r[rn as usize] = base.wrapping_add(n); }
            }
        }
        Ok(())
    }
}
