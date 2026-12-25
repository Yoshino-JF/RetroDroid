// Read-only assets have a declared length. A zero from the provider before
// that boundary means no progress, not a new file length.
impl Emu {
    fn read_asset(&mut self, key: &str, size: u64, pos: u64, dst: u32, expected: usize) -> usize {
        self.read_asset_parts(key, size, pos, expected, |mem, off, bytes| {
            mem.write_bytes(dst + off as u32, bytes);
        })
    }

    // File scans share the same cache and short-read handling as fread, but
    // their lookahead must never be visible in guest memory.
    fn read_asset_parts(&mut self, key: &str, size: u64, pos: u64, expected: usize,
                        mut put: impl FnMut(&mut Memory, usize, &[u8])) -> usize {
        let mut done = 0;
        while done < expected {
            let at = pos + done as u64;
            let index = at / CHUNK;
            let base = index * CHUNK;
            let start = (at - base) as usize;
            let len = (size - base).min(CHUNK) as usize;
            let count = (expected - done).min(len - start);
            let cache_key = (key.to_owned(), index);
            self.hle.vfs.tick += 1;
            let tick = self.hle.vfs.tick;
            if let Some((block, last)) = self.hle.vfs.chunks.get_mut(&cache_key) {
                #[cfg(any(compat_probe,compat_test))]
                crate::mem::mark_probe(|m|m.io.chunk(false));
                *last = tick;
                put(&mut self.mem, done, &block[start..start + count]);
                done += count;
                continue;
            }

            #[cfg(any(compat_probe,compat_test))]
            crate::mem::mark_probe(|m|m.io.chunk(true));
            let mut block = vec![0; len];
            let mut filled = 0;
            while filled < len {
                let n = self.plat.file_read(key, base + filled as u64, &mut block[filled..]);
                if n == 0 || n > len - filled { break; }
                self.hle.vfs.bytes_read += n as u64;
                filled += n;
            }

            // A failed read-ahead may still cover all bytes requested by
            // the caller. Only the overlap is delivered, never the zero tail.
            let actual = count.min(filled.saturating_sub(start));
            if actual != 0 {
                put(&mut self.mem, done, &block[start..start + actual]);
                done += actual;
            }
            if filled != len { break; }
            self.hle.vfs.chunk_bytes += len;
            self.hle.vfs.chunks.insert(cache_key, (block, tick));
            if self.hle.vfs.chunk_bytes > CACHE_BUDGET { self.evict_chunks(); }
        }
        done
    }
}
