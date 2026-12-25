//! ARM32 Bionic compatibility for the C locale, with a UTC guest clock.
//! All pointers and wchar_t units are guest u32 values, even on Windows.
use crate::{Emu, hle::{self, Flow, HleFn, VaArgs}, mem::GUEST_SIZE};
use std::collections::HashMap;

pub(super) fn register(r: &mut HashMap<&'static str, HleFn>) {
    macro_rules! class {
        ($name:literal, $test:ident) => {
            r.insert($name, |e| {
                let c = e.arg(0);
                e.ret((c < 128 && (c as u8).$test()) as u32);
                Flow::Ret
            });
        };
    }
    class!("iswalpha", is_ascii_alphabetic);
    class!("iswcntrl", is_ascii_control);
    class!("iswdigit", is_ascii_digit);
    class!("iswlower", is_ascii_lowercase);
    class!("iswpunct", is_ascii_punctuation);
    class!("iswupper", is_ascii_uppercase);
    class!("iswxdigit", is_ascii_hexdigit);
    r.insert("iswprint", |e| {
        e.ret((32..=126).contains(&e.arg(0)) as u32);
        Flow::Ret
    });
    r.insert("iswspace", |e| {
        e.ret(matches!(e.arg(0), 9..=13 | 32) as u32);
        Flow::Ret
    });
    r.insert("towlower", |e| {
        let c = e.arg(0);
        e.ret(if (65..=90).contains(&c) { c + 32 } else { c });
        Flow::Ret
    });
    r.insert("towupper", |e| {
        let c = e.arg(0);
        e.ret(if (97..=122).contains(&c) { c - 32 } else { c });
        Flow::Ret
    });
    r.insert("wmemcpy", wide_copy);
    r.insert("wmemmove", wide_copy);
    r.insert("wmemset", wide_fill);
    r.insert("wmemcmp", |e| wide_compare(e, Some(e.arg(2))));
    r.insert("wcscmp", |e| wide_compare(e, None));
    r.insert("wcsncpy", wide_string_copy);
    r.insert("wprintf", wide_print);
    r.insert("strcoll", hle::libc::strcmp);
    r.insert("strtol", |e| parse_long(e, true, false));
    r.insert("strtoul", |e| parse_long(e, false, false));
    r.insert("strtoll", |e| parse_long(e, true, true));
    r.insert("strtoull", |e| parse_long(e, false, true));
    r.insert("readlink", hle::stdio::readlink);
    r.insert("__gnu_Unwind_Find_exidx", find_exidx);
    r.insert("frexpf", |e| {
        let (fraction, power) = hle::math::frexp(e.arg_f32(0) as f64);
        e.mem.w32(e.arg(1), power as u32);
        e.ret_f32(fraction as f32);
        Flow::Ret
    });
    r.insert("difftime", |e| {
        e.ret_f64(e.arg(0) as i32 as f64 - e.arg(1) as i32 as f64);
        Flow::Ret
    });
    r.insert("localtime_r", |e| hle::libc::write_tm(e, e.arg(1)));
    r.insert("strftime", strftime);
    r.insert("basename", basename);
    r.insert("__srget", hle::stdio::fgetc);
    r.insert("freopen", hle::stdio::freopen);
    r.insert("tmpfile", hle::stdio::tmpfile);
    r.insert("tmpnam", hle::stdio::tmpnam);
    r.insert("uname", uname);
    r.insert("syslog", |e| {
        let mut args = VaArgs::from_call(e, 2);
        let msg = hle::fmt::format(e, e.arg(1), &mut args);
        e.log(&format!("[syslog {}] {}", e.arg(0), String::from_utf8_lossy(&msg)));
        Flow::Ret
    });
    r.insert("system", |e| {
        // This guest has no command interpreter. Never pass commands to the host.
        if e.arg(0) == 0 {
            e.ret(0);
        } else {
            hle::libc::set_errno(e, 1); // EPERM
            e.ret(u32::MAX);
        }
        Flow::Ret
    });
}

fn parse_long(e: &mut Emu, signed: bool, wide: bool) -> Flow {
    let (s, end, base) = (e.arg(0), e.arg(1), e.arg(2));
    if base != 0 && !(2..=36).contains(&base) {
        hle::libc::set_errno(e, 22);
        if end != 0 { e.mem.w32(end, s); }
        if wide { e.ret64(0); } else { e.ret(0); }
        return Flow::Ret;
    }
    let bytes = e.mem.cstr_bytes(s);
    let neg = bytes.iter().find(|&&c| !matches!(c, 9..=13 | 32)) == Some(&b'-');
    // Upstream returns a wrapping i64 and tracks unsigned magnitude overflow.
    let (v, n, overflow) = hle::libc::parse_int(bytes, base, signed);
    if end != 0 { e.mem.w32(end, s + n as u32); }
    // Check the magnitude before applying unsigned negation at guest width.
    let magnitude = if neg { (v as u64).wrapping_neg() } else { v as u64 };
    let max = if wide { u64::MAX } else { u32::MAX as u64 };
    let limit = if signed { (max >> 1) + u64::from(neg) } else { max };
    let result = if overflow || magnitude > limit {
        hle::libc::set_errno(e, 34);
        if signed && neg { limit.wrapping_neg() } else { limit }
    } else { v as u64 };
    if wide { e.ret64(result); } else { e.ret(result as u32); }
    Flow::Ret
}

fn find_exidx(e: &mut Emu) -> Flow {
    let (pc, out) = (e.arg(0) & !1, e.arg(1));
    if out == 0 || out as u64 + 4 > GUEST_SIZE as u64 {
        return Flow::Fault("invalid exidx count pointer".into());
    }
    let (addr, count) = std::iter::once(&e.lib).chain(e.modules.extra.iter())
        .find(|lib| lib.mapped.iter().any(|range| range.contains(&pc))).and_then(|lib| lib.exidx)
        .unwrap_or((0, 0));
    e.mem.w32(out, count);
    e.ret(addr);
    Flow::Ret
}

fn fits(p: u32, count: u32) -> bool {
    count == 0 || (p != 0 && p as u64 + 4 * count as u64 <= GUEST_SIZE as u64)
}

fn wide_copy(e: &mut Emu) -> Flow {
    let (dst, src, count) = (e.arg(0), e.arg(1), e.arg(2));
    if !fits(dst, count) || !fits(src, count) {
        return Flow::Fault("invalid wide copy range".into());
    }
    if count != 0 {
        e.mem.copy_within(dst, src, count as usize * 4);
    }
    e.ret(dst);
    Flow::Ret
}

fn wide_fill(e: &mut Emu) -> Flow {
    let (dst, value, count) = (e.arg(0), e.arg(1), e.arg(2));
    if !fits(dst, count) {
        return Flow::Fault("invalid wide fill range".into());
    }
    for i in 0..count {
        e.mem.w32(dst + 4 * i, value);
    }
    e.ret(dst);
    Flow::Ret
}

fn wide_compare(e: &mut Emu, limit: Option<u32>) -> Flow {
    let (a, b) = (e.arg(0), e.arg(1));
    let count = limit.unwrap_or(u32::MAX);
    let capacity = (GUEST_SIZE as u32).saturating_sub(a.max(b)) / 4;
    if count > 0 && (a == 0 || b == 0 || (limit.is_some() && count > capacity)) {
        return Flow::Fault("invalid wide comparison range".into());
    }
    for i in 0..count.min(capacity) {
        let (x, y) = (e.mem.r32(a + 4 * i), e.mem.r32(b + 4 * i));
        if x != y || (limit.is_none() && x == 0) {
            e.ret(x.cmp(&y) as i32 as u32);
            return Flow::Ret;
        }
    }
    if limit.is_none() {
        return Flow::Fault("unterminated wide comparison".into());
    }
    e.ret(0);
    Flow::Ret
}

fn wide_string_copy(e: &mut Emu) -> Flow {
    let (dst, src, count) = (e.arg(0), e.arg(1), e.arg(2));
    if !fits(dst, count) {
        return Flow::Fault("invalid wcsncpy destination".into());
    }
    let mut n = 0;
    while n < count {
        if !fits(src, n + 1) {
            return Flow::Fault("unterminated wcsncpy source".into());
        }
        if e.mem.r32(src + 4 * n) == 0 { break; }
        n += 1;
    }
    if n != 0 { e.mem.copy_within(dst, src, 4 * n as usize); }
    if n < count { e.mem.fill(dst + n * 4, 0, 4 * (count - n) as usize); }
    e.ret(dst);
    Flow::Ret
}

fn wide_print(e: &mut Emu) -> Flow {
    let mut args = VaArgs::from_call(e, 1);
    let Some(units) = hle::fmt::format_wide(e, e.arg(0), &mut args) else {
        hle::libc::set_errno(e, 75);
        e.ret(u32::MAX);
        return Flow::Ret;
    };
    let s: String = units.iter().map(|&c| char::from_u32(c).unwrap_or(char::REPLACEMENT_CHARACTER)).collect();
    e.log(&format!("[stdout] {s}"));
    e.ret(units.len() as u32);
    Flow::Ret
}

fn basename(e: &mut Emu) -> Flow {
    let p = e.arg(0);
    let input = if p == 0 { &[][..] } else { e.mem.cstr_bytes(p) };
    let end = input.iter().rposition(|&c| c != b'/');
    let name = match end {
        Some(i) => input[..=i].rsplit(|&c| c == b'/').next().unwrap(),
        None if input.is_empty() => b".",
        None => b"/",
    };
    if name.len() >= 4096 {
        hle::libc::set_errno(e, 36);
        e.ret(0);
    } else {
        let value = name.to_vec();
        let buf = e.hle.vfs.basename_buf;
        e.mem.write_cstr(buf, &value);
        e.ret(buf);
    }
    Flow::Ret
}

fn uname(e: &mut Emu) -> Flow {
    let p = e.arg(0);
    if p == 0 || p as u64 + 390 > GUEST_SIZE as u64 {
        hle::libc::set_errno(e, 14);
        e.ret(u32::MAX);
        return Flow::Ret;
    }
    e.mem.fill(p, 0, 390);
    for (i, value) in ["Linux", "localhost", "3.0.0", "#1 RetroDroid", "armv7l", "localdomain"].iter().enumerate() {
        e.mem.write_cstr(p + 65 * i as u32, value.as_bytes());
    }
    e.ret(0);
    Flow::Ret
}

// C locale and UTC. Preserve literal bytes, including UTF-8. Unsupported
// directives and insufficient capacity return 0 without partially writing.
fn strftime(e: &mut Emu) -> Flow {
    let (dst, cap, fmt, tm) = (e.arg(0), e.arg(1) as usize, e.arg(2), e.arg(3));
    if dst == 0 || dst as usize >= GUEST_SIZE || cap == 0 || fmt == 0 || tm == 0 || tm as u64 + 36 > GUEST_SIZE as u64 {
        e.ret(0);
        return Flow::Ret;
    }
    let read = |i: u32| e.mem.r32(tm + 4 * i) as i32 as i64;
    let (s, m, h, day, mon, year, wd, yd) =
        (read(0), read(1), read(2), read(3), read(4)+1, read(5)+1900, read(6), read(7));
    let days = ["Sunday","Monday","Tuesday","Wednesday","Thursday","Friday","Saturday"];
    let months = ["January","February","March","April","May","June","July","August",
                  "September","October","November","December"];
    let mut output = Vec::new();
    let mut it = e.mem.cstr_bytes(fmt).iter().copied();
    let hour12 = (h - 1).rem_euclid(12) + 1;
    let ampm = if h < 12 { "AM" } else { "PM" };
    let yy = year.rem_euclid(100);
    let mut render = || -> Option<()> {
        while let Some(c) = it.next() {
            if c != b'%' {
                output.push(c);
            } else {
                let mut code = it.next()?;
                if matches!(code, b'E' | b'O') { code = it.next()?; }
                let field = match code {
                    b'%' => "%".into(), b'n' => "\n".into(), b't' => "\t".into(),
                    b'a' => days.get(wd as usize)?[..3].into(),
                    b'A' => days.get(wd as usize)?.to_string(),
                    b'b' | b'h' => months.get((mon-1) as usize)?[..3].into(),
                    b'B' => months.get((mon-1) as usize)?.to_string(),
                    b'c' => format!("{} {} {day:2} {h:02}:{m:02}:{s:02} {year:04}",
                        &days.get(wd as usize)?[..3], &months.get((mon-1) as usize)?[..3]),
                    b'C' => format!("{:02}", year.div_euclid(100)),
                    b'd' => format!("{day:02}"), b'e' => format!("{day:2}"),
                    b'D' | b'x' => format!("{mon:02}/{day:02}/{yy:02}"),
                    b'F' => format!("{year:04}-{mon:02}-{day:02}"),
                    b'H' => format!("{h:02}"), b'I' => format!("{hour12:02}"),
                    b'j' => format!("{:03}", yd+1), b'm' => format!("{mon:02}"),
                    b'M' => format!("{m:02}"), b'p' => ampm.into(),
                    b'r' => format!("{hour12:02}:{m:02}:{s:02} {ampm}"),
                    b'R' => format!("{h:02}:{m:02}"), b'S' => format!("{s:02}"),
                    b'T' | b'X' => format!("{h:02}:{m:02}:{s:02}"),
                    b'u' => format!("{}", (wd+6).rem_euclid(7)+1),
                    b'U' => format!("{:02}", (yd+7-wd)/7),
                    b'w' => format!("{wd}"),
                    b'W' => format!("{:02}", (yd+7-(wd+6).rem_euclid(7))/7),
                    b'y' => format!("{yy:02}"), b'Y' => format!("{year:04}"),
                    b'z' => "+0000".into(), b'Z' => "UTC".into(),
                    _ => return None,
                };
                output.extend_from_slice(field.as_bytes());
            }
            if output.len() >= cap || dst as usize + output.len() >= GUEST_SIZE {
                return None;
            }
        }
        Some(())
    };
    if render().is_some() {
        e.mem.write_cstr(dst, &output);
        e.ret(output.len() as u32);
    } else {
        e.ret(0);
    }
    Flow::Ret
}
