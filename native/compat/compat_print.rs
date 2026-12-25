// abs(v) is finite. Keep the leading hex digit in the significand while
// rounding so a tie at precision zero can carry into that digit.
fn hex_float(v: f64, precision: Option<usize>, upper: bool, alternate: bool) -> String {
    let bits = v.to_bits();
    let biased = (bits >> 52) as i32;
    let fraction = bits & ((1u64 << 52) - 1);
    let (significand, exponent) = if biased != 0 {
        ((1 << 52) | fraction, biased - 1023)
    } else if fraction != 0 {
        let shift = fraction.leading_zeros() - 11;
        (fraction << shift, -1022 - shift as i32)
    } else {
        (0, 0)
    };
    let places = precision.unwrap_or(13).min(13);
    let shift = 4 * (13 - places);
    let mut rounded = significand >> shift;
    if shift != 0 {
        let half = 1u64 << (shift - 1);
        let tail = significand & (2 * half - 1);
        if tail > half || (tail == half && rounded & 1 != 0) { rounded += 1; }
    }
    let mut mantissa = format!("{rounded:0width$x}", width = places + 1);
    if precision.is_none() {
        while mantissa.len() > 1 && mantissa.ends_with('0') { mantissa.pop(); }
    }
    if mantissa.len() > 1 || alternate { mantissa.insert(1, '.'); }
    let mut s = format!("{mantissa}p{exponent:+}");
    if upper { s.make_ascii_uppercase(); }
    s
}

// The sign and the 0x prefix precede any zero padding. Only finite decimal
// forms with # need a decimal point inserted before a possible exponent.
fn float_parts(v: f64, conv: u8, prec: Option<usize>, alt: bool, plus: bool, space: bool)
    -> (String, String, usize)
{
    let mut prefix = if v.is_sign_negative() { "-" } else if plus { "+" } else if space { " " } else { "" }.to_owned();
    let v = v.abs();
    if !v.is_finite() { return (prefix, fmt_float(v, conv, None, false), 0); }
    if matches!(conv, b'a' | b'A') {
        prefix.push_str(if conv == b'A' { "0X" } else { "0x" });
        return (prefix, hex_float(v, prec, conv == b'A', alt), prec.unwrap_or(0).saturating_sub(13));
    }
    // Beyond 1100 digits binary64 has no further nonzero decimal digits.
    // Keep excess zeroes as a count, independent of guest-controlled precision.
    let mut s = fmt_float(v, conv, prec.map(|p| p.min(1100)), alt);
    if alt && !s.contains('.') {
        let at = s.find(['e','E']).unwrap_or(s.len());
        s.insert(at, '.');
    }
    let extra = if !alt && matches!(conv,b'g'|b'G') { 0 } else { prec.unwrap_or(0).saturating_sub(1100) };
    (prefix, s, extra)
}

// Keep the required length separate from the prefix the caller can receive.
// Padding is counted in constant time even for a size query with INT_MAX width.
const MAX_PRINT_UNITS: usize = 1 << 20;
struct Printed {
    units: Vec<u32>,
    required: usize,
    limit: usize,
}

impl Printed {
    fn new(limit: usize) -> Self {
        Self { units: Vec::new(), required: 0, limit: limit.min(MAX_PRINT_UNITS) }
    }

    fn take(&mut self, n: usize) -> usize {
        self.required = self.required.saturating_add(n);
        n.min(self.limit - self.units.len())
    }

    fn pad(&mut self, c: u8, n: usize) {
        let keep = self.take(n);
        self.units.resize(self.units.len() + keep, u32::from(c));
    }

    fn append(&mut self, s: &[u32]) {
        let keep = self.take(s.len());
        self.units.extend_from_slice(&s[..keep]);
    }

    fn bytes(&mut self, s: &[u8]) {
        let keep = self.take(s.len());
        self.units.extend(s[..keep].iter().copied().map(u32::from));
    }
}

fn narrow(emu: &Emu, addr: u32, va: &mut VaArgs, limit: usize) -> Printed {
    let fmt: Vec<_> = emu.mem.cstr_bytes(addr).iter().copied().map(u32::from).collect();
    format_units(emu, &fmt, va, false, limit)
}

fn wide(emu: &Emu, addr: u32, va: &mut VaArgs, limit: usize) -> Printed {
    let n = emu.mem.wstrlen(addr);
    let fmt: Vec<_> = (0..n).map(|i| emu.mem.r32(addr + 4 * i as u32)).collect();
    format_units(emu, &fmt, va, true, limit)
}

// Diagnostic logs are bounded. Real output streams must reject overflow
// before making a shorter write that a guest could mistake for success.
pub fn format(emu: &Emu, addr: u32, va: &mut VaArgs) -> Vec<u8> {
    narrow(emu, addr, va, MAX_PRINT_UNITS).units.into_iter().map(|v| v as u8).collect()
}

pub(super) fn stream_format(emu: &Emu, addr: u32, va: &mut VaArgs) -> Option<Vec<u8>> {
    let out = narrow(emu, addr, va, MAX_PRINT_UNITS);
    (out.required == out.units.len()).then(|| out.units.into_iter().map(|v| v as u8).collect())
}

pub fn format_wide(emu: &Emu, addr: u32, va: &mut VaArgs) -> Option<Vec<u32>> {
    let out = wide(emu, addr, va, MAX_PRINT_UNITS);
    (out.required == out.units.len()).then_some(out.units)
}

fn print_buffer(emu: &mut Emu, bounded: bool, list: bool, is_wide: bool) -> Flow {
    let dst = emu.arg(0);
    let arg = if bounded { 2 } else { 1 };
    let cap = if bounded { emu.arg(1) as usize } else { usize::MAX };
    let fmt = emu.arg(arg);
    let mut va = if list { VaArgs::from_va_list(emu.arg(arg+1)) } else { VaArgs::from_call(emu, arg+1) };
    let limit = cap.saturating_sub(1);
    let out = if is_wide { wide(emu, fmt, &mut va, limit) } else { narrow(emu, fmt, &mut va, limit) };
    let count = out.required.min(limit);
    let size = if is_wide { 4 } else { 1 };
    if out.required > i32::MAX as usize || count > MAX_PRINT_UNITS {
        super::libc::set_errno(emu, 75);
        emu.ret(u32::MAX);
    } else if cap != 0 && (dst < crate::mem::THUNK_BASE
        || u64::from(dst) + (count as u64 + 1) * size > crate::mem::GUEST_SIZE as u64) {
        super::libc::set_errno(emu, 14);
        emu.ret(u32::MAX);
    } else {
        if cap != 0 && is_wide {
            for (i, c) in out.units.into_iter().chain([0]).enumerate() {
                emu.mem.w32(dst + 4 * i as u32, c);
            }
        } else if cap != 0 {
            let s: Vec<_> = out.units.into_iter().map(|v| v as u8).collect();
            emu.mem.write_cstr(dst, &s);
        }
        emu.ret(if is_wide && out.required >= cap { u32::MAX } else { out.required as u32 });
    }
    Flow::Ret
}

pub fn snprintf(emu: &mut Emu) -> Flow { print_buffer(emu, true, false, false) }
pub fn vsnprintf(emu: &mut Emu) -> Flow { print_buffer(emu, true, true, false) }
pub fn sprintf(emu: &mut Emu) -> Flow { print_buffer(emu, false, false, false) }
pub fn vsprintf(emu: &mut Emu) -> Flow { print_buffer(emu, false, true, false) }
pub fn swprintf(emu: &mut Emu) -> Flow { print_buffer(emu, true, false, true) }
