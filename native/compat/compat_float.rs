// C-locale token boundaries for strtod, atof and formatted input. The caller
// owns errno and the optional guest end pointer. No host locale or C strings.
pub fn parse(input: &[u8]) -> (f64, usize, bool) {
    let mut i = 0;
    while matches!(input.get(i), Some(9..=13 | 32)) { i += 1; }
    let negative = input.get(i) == Some(&b'-');
    if matches!(input.get(i), Some(b'+' | b'-')) { i += 1; }
    let s = &input[i..];
    let prefix = |p: &[u8]| s.get(..p.len()).is_some_and(|x| x.eq_ignore_ascii_case(p));
    let (v, n, range) = if prefix(b"inf") {
        (f64::INFINITY, if prefix(b"infinity") { 8 } else { 3 }, false)
    } else if prefix(b"nan") {
        let mut n = 3;
        if s.get(3) == Some(&b'(') {
            let mut j = 4;
            while s.get(j).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_') { j += 1; }
            if s.get(j) == Some(&b')') { n = j + 1; }
        }
        (f64::NAN, n, false)
    } else if prefix(b"0x") {
        // An incomplete 0x prefix still has a valid decimal zero.
        hex(s).unwrap_or((0.0, 1, false))
    } else {
        let mut n = 0;
        let mut point = false;
        let mut digits = false;
        let mut nonzero = false;
        while let Some(&c) = s.get(n) {
            match c {
                b'.' if !point => point = true,
                b'0'..=b'9' => { digits = true; nonzero |= c != b'0'; }
                _ => break,
            }
            n += 1;
        }
        if !digits { return (0.0, 0, false); }
        n = exponent(s, n, b'e').0;
        // Only ASCII digits, decimal point and a complete exponent reach here.
        let Some(v) = std::str::from_utf8(&s[..n]).ok().and_then(|s| s.parse::<f64>().ok()) else {
            return (0.0, 0, false);
        };
        (v, n, v.is_infinite() || (nonzero && v < f64::MIN_POSITIVE))
    };
    (if negative { -v } else { v }, i + n, range)
}

fn exponent(s: &[u8], start: usize, marker: u8) -> (usize, i64) {
    if !s.get(start).is_some_and(|c| c.eq_ignore_ascii_case(&marker)) { return (start, 0); }
    let mut i = start + 1;
    let negative = s.get(i) == Some(&b'-');
    if matches!(s.get(i), Some(b'+' | b'-')) { i += 1; }
    let first = i;
    let mut value = 0i64;
    while let Some(&c @ b'0'..=b'9') = s.get(i) {
        // Larger than any compensating significand in the ARM32 address space.
        value = (10 * value + i64::from(c - b'0')).min(1 << 40);
        i += 1;
    }
    if i == first { return (start, 0); }
    (i, if negative { -value } else { value })
}

fn hex(s: &[u8]) -> Option<(f64, usize, bool)> {
    let mut i = 2;
    let mut point = false;
    let mut digits = false;
    let mut mantissa = 0u64;
    let mut scale = 0i64;
    let mut sticky = false;
    while let Some(&c) = s.get(i) {
        if c == b'.' && !point {
            point = true;
            i += 1;
            continue;
        }
        let Some(d) = (c as char).to_digit(16) else { break };
        digits = true;
        if point { scale -= 4; }
        // Preserve at least 57 significant bits and whether the tail is nonzero.
        if mantissa < 1 << 56 {
            mantissa = (mantissa << 4) | u64::from(d);
        } else {
            scale += 4;
            sticky |= d != 0;
        }
        i += 1;
    }
    if !digits { return None; }
    let (n, power) = exponent(s, i, b'p');
    if mantissa == 0 { return Some((0.0, n, false)); }
    scale += power;
    let top = 63 - i64::from(mantissa.leading_zeros());
    let exp = top + scale;
    if exp > 1023 { return Some((f64::INFINITY, n, true)); }
    if exp < -1075 { return Some((0.0, n, true)); }

    // Round once to nearest-even, including the transition to subnormals.
    let shift = (top - 52).max(-1074 - scale);
    let mut inexact = sticky;
    let significand = if shift > 0 {
        let half = 1u64 << (shift - 1);
        let tail = mantissa & (2 * half - 1);
        let kept = mantissa >> shift;
        inexact |= tail != 0;
        kept + u64::from(tail > half || (tail == half && (sticky || kept & 1 != 0)))
    } else {
        mantissa << -shift
    };
    // Addition lets a carry advance the biased exponent, even to infinity.
    let bits = (((exp + 1022).max(0) as u64) << 52) + significand;
    let value = f64::from_bits(bits);
    Some((value, n, value.is_infinite() || (inexact && value < f64::MIN_POSITIVE)))
}
