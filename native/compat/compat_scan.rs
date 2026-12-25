// One conversion engine for sscanf and fscanf. Only commit bytes accepted by
// the format. In particular, fetching the last chunk does not imply feof.
struct ScanInput {
    fd: Option<i32>,
    bytes: Vec<u8>,
    at: usize,
    ended: bool,
    error: i32,
}

impl ScanInput {
    fn more(&mut self, emu: &mut Emu) -> bool {
        let Some(fd) = self.fd else { return false };
        if self.error != 0 { return false; }
        let f = &emu.hle.vfs.fds[&fd];
        if !f.readable { self.error = 9; return false; }
        if self.bytes.is_empty() {
            if let Some(c) = f.unget { self.bytes.push(c); return true; }
        }
        let pos = f.pos + self.bytes.len() as u64 - u64::from(f.unget.is_some());
        let size = file_len(f);
        if matches!(f.backing, Backing::Directory { .. }) { self.error = 21; return false; }
        if pos >= size { return false; }
        // Bound temporary storage even for untrusted width and unterminated input.
        const LIMIT: usize = 1024 * 1024;
        let len = self.bytes.len();
        if len >= LIMIT { self.error = 75; return false; }
        let chunk = len.clamp(256, 16384).min(LIMIT - len);
        let n = (size - pos).min(chunk as u64) as usize;
        match &f.backing {
            Backing::Mem { contents, .. } => {
                let file = contents.lock();
                self.bytes.extend_from_slice(&file.bytes[pos as usize..pos as usize+n]);
            }
            Backing::Data { path, .. } => {
                let key = path.clone();
                let got = emu.read_asset_parts(&key, size, pos, n, |_, _, part| {
                    self.bytes.extend_from_slice(part);
                });
                if got < n { self.error = 5; }
            }
            _ => return false,
        }
        self.bytes.len() > len
    }

    fn peek(&mut self, emu: &mut Emu) -> Option<u8> {
        if self.at == self.bytes.len() && !self.more(emu) {
            self.ended = true;
            return None;
        }
        Some(self.bytes[self.at])
    }

    fn number(&mut self, emu: &mut Emu, width: usize, conv: u8) -> (u64, usize, bool) {
        let base = match conv {
            b'd' | b'u' => 10, b'i' => 0, b'o' => 8, b'x' | b'X' | b'p' => 16, _ => 1,
        };
        loop {
            let s = &self.bytes[self.at..self.at.saturating_add(width).min(self.bytes.len())];
            let (value, n, range) = if base == 1 {
                let (v, n, range) = super::libc::float_prefix::parse(s);
                (v.to_bits(), n, range)
            } else {
                let (v, n, _) = super::libc::parse_int(s, base, conv != b'u');
                (v as u64, n, false)
            };
            // A chunk can split a sign, 0x, exponent, infinity or NaN payload.
            // Never reapply earlier assignments when extending a partial number.
            let tail = &s[n..];
            let pending = tail.len() <= 8 || (base == 1 && tail.starts_with(b"(")
                && tail[1..].iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_'));
            if s.len() == width || !pending { return (value, n, range); }
            let all = n == s.len();
            if !self.more(emu) {
                if all { self.ended = true; }
                return (value, n, range);
            }
        }
    }

    fn run(&mut self, emu: &mut Emu, fmt: &[u8], va: &mut VaArgs) -> i32 {
        let ws = |c: u8| matches!(c, 9..=13 | 32);
        let mut i = 0;
        let mut count = 0;
        let mut converted = false;
        // Validate the entire destination (including a string terminator)
        // before a masked guest write. Do not consume the failing field.
        macro_rules! destination {
            ($size:expr, $start:expr) => {{
                let p = va.u32(&emu.mem);
                if p < crate::mem::THUNK_BASE || u64::from(p) + ($size as u64) > crate::mem::GUEST_SIZE as u64 {
                    self.at = $start;
                    self.error = 14;
                    self.ended = true;
                    super::libc::set_errno(emu, 14);
                    return if count == 0 { -1 } else { count };
                }
                p
            }};
        }
        while let Some(&c) = fmt.get(i) {
            i += 1;
            if ws(c) {
                while self.peek(emu).is_some_and(ws) { self.at += 1; }
                continue;
            }
            if c != b'%' || fmt.get(i) == Some(&b'%') {
                if c == b'%' { i += 1; }
                match self.peek(emu) {
                    Some(v) if v == c => self.at += 1,
                    Some(_) => break,
                    None => return if converted { count } else { -1 },
                }
                continue;
            }
            let skip = fmt.get(i) == Some(&b'*');
            if skip { i += 1; }
            let mut width = 0usize;
            while let Some(&d @ b'0'..=b'9') = fmt.get(i) {
                width = width.saturating_mul(10).saturating_add((d-b'0') as usize);
                i += 1;
            }
            let mut len = 0;
            while let Some(&m) = fmt.get(i) {
                match m {
                    b'h' => len -= 1, b'l' => len += 1, b'j' | b'q' | b'L' => len = 2,
                    b'z' | b't' => len = 0, _ => break,
                }
                i += 1;
            }
            let Some(&conv) = fmt.get(i) else { break };
            i += 1;
            let size = match len { -2 => 1, -1 => 2, 2 => 8, _ => 4 };
            if conv == b'n' {
                if !skip {
                    let p = destination!(size, self.at);
                    scan_store(emu, p, len, self.at as u64);
                }
                converted = true;
                continue;
            }
            if width == 0 { width = if conv == b'c' { 1 } else { usize::MAX }; }
            if !matches!(conv, b'c' | b'[') {
                while self.peek(emu).is_some_and(ws) { self.at += 1; }
            }
            if self.peek(emu).is_none() { return if converted { count } else { -1 }; }
            match conv {
                b'd'|b'i'|b'o'|b'u'|b'x'|b'X'|b'p'|b'f'|b'F'|b'e'|b'E'|b'g'|b'G'|b'a'|b'A' => {
                    let (v, n, range) = self.number(emu, width, conv);
                    if n == 0 { break; }
                    if range { super::libc::set_errno(emu, 34); }
                    if !skip {
                        if matches!(conv, b'f'|b'F'|b'e'|b'E'|b'g'|b'G'|b'a'|b'A') {
                            let p = destination!(if len >= 1 { 8 } else { 4 }, self.at);
                            if len >= 1 { emu.mem.w64(p, v); }
                            else { emu.mem.w32(p, (f64::from_bits(v) as f32).to_bits()); }
                        } else {
                            let p = destination!(size, self.at);
                            scan_store(emu, p, len, v);
                        }
                    }
                    self.at += n;
                }
                b's' | b'c' | b'[' => {
                    let mut set = [false; 256];
                    let inverse = conv == b'[' && fmt.get(i) == Some(&b'^');
                    if conv == b'[' {
                        if inverse { i += 1; }
                        if fmt.get(i) == Some(&b']') { set[b']' as usize] = true; i += 1; }
                        while i < fmt.len() && fmt[i] != b']' {
                            if i+2 < fmt.len() && fmt[i+1] == b'-' && fmt[i+2] != b']' {
                                for b in fmt[i]..=fmt[i+2] { set[b as usize] = true; }
                                i += 3;
                            } else { set[fmt[i] as usize] = true; i += 1; }
                        }
                        if i == fmt.len() { break; }
                        i += 1;
                    }
                    let start = self.at;
                    while self.at - start < width {
                        let Some(b) = self.peek(emu) else { break };
                        if (conv == b's' && ws(b)) || (conv == b'[' && set[b as usize] == inverse) { break; }
                        self.at += 1;
                    }
                    if self.at == start { break; }
                    if conv == b'c' && self.at-start < width { return if converted { count } else { -1 }; }
                    if !skip {
                        let needed = self.at-start + usize::from(conv != b'c');
                        let dst = destination!(needed, start);
                        let bytes = &self.bytes[start..self.at];
                        if conv == b'c' { emu.mem.write_bytes(dst, bytes); }
                        else { emu.mem.write_cstr(dst, bytes); }
                    }
                }
                _ => break,
            }
            converted = true;
            if !skip { count += 1; }
        }
        count
    }
}

fn scan_store(emu: &mut Emu, dst: u32, len: i32, v: u64) {
    match len {
        -2 => emu.mem.w8(dst, v as u8),
        -1 => emu.mem.w16(dst, v as u16),
        2 => emu.mem.w64(dst, v),
        _ => emu.mem.w32(dst, v as u32),
    }
}

pub(super) fn scan_string(emu: &mut Emu, bytes: Vec<u8>, fmt: &[u8], va: &mut VaArgs) -> i32 {
    ScanInput { fd: None, bytes, at: 0, ended: false, error: 0 }.run(emu, fmt, va)
}

fn fscanf(emu: &mut Emu) -> Flow {
    let fp = emu.arg(0);
    let Some(fd) = stream_fd(emu, fp) else { emu.ret(u32::MAX); return Flow::Ret };
    let fmt = emu.mem.cstr_bytes(emu.arg(1)).to_vec();
    let mut va = VaArgs::from_call(emu, 2);
    let mut scan = ScanInput { fd: Some(fd), bytes: Vec::new(), at: 0, ended: false, error: 0 };
    let result = scan.run(emu, &fmt, &mut va);
    let f = emu.hle.vfs.fds.get_mut(&fd).unwrap();
    if scan.at != 0 { f.pos += scan.at as u64 - u64::from(f.unget.take().is_some()); }
    if scan.ended && scan.error == 0 { f.eof = true; }
    let error = if scan.ended { scan.error } else { 0 };
    finish_stdio(emu, fp, fd, -i64::from(error));
    emu.ret(result as u32);
    Flow::Ret
}
