//! Local exclusive monitor for the cooperative ARM interpreter. A real
//! guest thread switch clears the monitor. A basic block boundary does not.
use super::{Cpu, Memory, inst::{Inst, Sz}};

// Mirror the desktop bridge's conditional store. Comparing the observed
// bytes detects changed data, not intervening writes that restored it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Reservation {
    addr: u32,
    bytes: u32,
    value: u64,
}

pub(super) fn arm(w: u32) -> Inst {
    let rn = ((w >> 16) & 15) as u8;
    let field = ((w >> 12) & 15) as u8;
    let low = (w & 15) as u8;
    let load = w & (1 << 20) != 0;
    let rt = if load {field} else {low};
    let kind = (w >> 21) & 3;
    if rn == 15 || rt == 15 || (load && low != 15)
        || (!load && (field == 15 || field == rn || field == rt)) {
        return Inst::Invalid(w);
    }
    if kind == 1 {
        if rt % 2 != 0 || rt >= 14 || (!load && field == rt+1) {
            return Inst::Invalid(w);
        }
        return if load { Inst::Ldrexd { rt, rt2:rt+1, rn } }
               else { Inst::Strexd { rd:field, rt, rt2:rt+1, rn } };
    }
    let sz = match kind { 2 => Sz::B, 3 => Sz::H, _ => Sz::W };
    if load { Inst::Ldrex { sz, rt, rn, off:0 } }
    else { Inst::Strex { sz, rd:field, rt, rn, off:0 } }
}

// Check T32-only constraints after decoding, without changing the handling
// of LDRD/STRD and table branches that share the same decoder.
pub(super) fn thumb(inst: Inst, w: u32) -> Inst {
    let (rn, rt, pair, status, fixed) = match inst {
        Inst::Ldrex { rn,rt,sz:Sz::W,.. } => (rn,rt,None,None,0xf00),
        Inst::Strex { rn,rt,rd,sz:Sz::W,.. } => (rn,rt,None,Some(rd),0),
        Inst::Ldrex { rn,rt,.. } => (rn,rt,None,None,0xf0f),
        Inst::Strex { rn,rt,rd,.. } => (rn,rt,None,Some(rd),0xf00),
        Inst::Ldrexd { rn,rt,rt2 } => (rn,rt,Some(rt2),None,15),
        Inst::Strexd { rn,rt,rt2,rd } => (rn,rt,Some(rt2),Some(rd),0),
        _ => return inst,
    };
    let reserved = |r| r == 13 || r == 15;
    if w & fixed != fixed || rn == 15 || reserved(rt)
        || pair.is_some_and(|r| reserved(r) || r == rt)
        || status.is_some_and(|r| reserved(r) || r == rn || r == rt || Some(r) == pair) {
        Inst::Invalid(w)
    } else { inst }
}

pub(super) fn execute(cpu: &mut Cpu, mem: &mut Memory, inst: Inst) -> Result<(), &'static str> {
    let (rn, off, sz, rt, high, status) = match inst {
        Inst::Ldrex { rn, off, sz, rt } => (rn, off, sz, rt, None, None),
        Inst::Strex { rn, off, sz, rt, rd } => (rn, off, sz, rt, None, Some(rd)),
        Inst::Ldrexd { rn, rt, rt2 } => (rn, 0, Sz::W, rt, Some(rt2), None),
        Inst::Strexd { rn, rt, rt2, rd } => (rn, 0, Sz::W, rt, Some(rt2), Some(rd)),
        _ => unreachable!(),
    };
    let addr = cpu.r[rn as usize].wrapping_add(off);
    let bytes = match sz { Sz::B => 1, Sz::H => 2, _ if high.is_some() => 8, _ => 4 };
    let previous = cpu.excl.take();
    if addr % bytes != 0 || !super::guest_data_span(addr,bytes) {
        return Err("unaligned or out-of-range exclusive access");
    }
    if let Some(rd) = status {
        let matches = previous.is_some_and(|old| {
            old.addr == addr && old.bytes == bytes
                && mem.exclusive_matches(addr, &old.value.to_le_bytes()[..bytes as usize])
        });
        if matches {
            Cpu::store(mem,sz,addr,cpu.r[rt as usize]);
            if let Some(r) = high { mem.w32(addr+4,cpu.r[r as usize]); }
        }
        cpu.r[rd as usize] = u32::from(!matches);
    } else {
        let lo = Cpu::load(mem,sz,addr);
        cpu.r[rt as usize] = lo;
        let hi = if let Some(r) = high {
            let upper = Cpu::load(mem,Sz::W,addr+4);
            cpu.r[r as usize] = upper;
            upper
        } else { 0 };
        cpu.excl = Some(Reservation {addr, bytes, value: lo as u64 | ((hi as u64) << 32)});
    }
    Ok(())
}
