// Included in the staged stdio module for access to the virtual FILE table.
impl Emu {
    fn flush_named(&mut self, key:&str) {
        let ids:Vec<_>=self.hle.vfs.fds.iter().filter_map(|(&fd,f)| {
            matches!(&f.backing,Backing::Mem{path,persist:true,..} if path==key).then_some(fd)
        }).collect();
        for fd in ids {self.vfs_flush(fd);}
    }

    // An open handle survives rename/unlink, but its next flush must not
    // resurrect a deleted name or overwrite the replacement file.
    fn retarget(&mut self, key:&str, target:Option<(&str,&str)>) {
        let vfs=&mut self.hle.vfs;
        for (&fd,f) in &mut vfs.fds {
            if let Backing::Mem{path,persist,..}=&mut f.backing {
                if *persist && path==key {
                    if let Some((new,abs))=target {
                        *path=new.into();
                        vfs.paths.insert(fd,abs.into());
                    } else {
                        *persist=false;
                        vfs.paths.remove(&fd);
                    }
                }
            }
        }
    }

    pub fn checkpoint(&mut self) -> Result<(),String> {
        let mut fds:Vec<_>=self.hle.vfs.fds.keys().copied().collect();
        fds.sort_unstable();
        for fd in fds {self.vfs_flush(fd);}
        self.plat.checkpoint()
    }
}

// Only virtual process links. Do not probe host paths or expose host filenames.
pub(crate) fn readlink(emu: &mut Emu) -> Flow {
    let (path, dst, len) = (emu.arg(0), emu.arg(1), emu.arg(2));
    if path == 0 || dst == 0 || len == 0 {
        set_errno_ret(emu, if len == 0 { -22 } else { -14 });
        return Flow::Ret;
    }
    let path = normalize(&emu.hle.vfs.cwd, &emu.mem.cstr(path));
    let vfs = &emu.hle.vfs;
    let target = match path.as_str() {
        "/proc/self/exe" => Some("/system/bin/app_process"),
        other => other.strip_prefix("/proc/self/fd/")
            .and_then(|n| n.parse::<i32>().ok())
            .and_then(|fd| vfs.paths.get(&fd).map(String::as_str)),
    };
    if let Some(name) = target {
        let n = name.len().min(len as usize);
        if dst as u64 + n as u64 > crate::mem::GUEST_SIZE as u64 {
            set_errno_ret(emu, -14);
        } else {
            emu.mem.write_bytes(dst, &name.as_bytes()[..n]);
            emu.ret(n as u32);
        }
    } else {
        set_errno_ret(emu, -2);
    }
    Flow::Ret
}

// An anonymous temporary stream never goes through a persistent save callback.
pub(crate) fn tmpfile(emu: &mut Emu) -> Flow {
    let vfs = &mut emu.hle.vfs;
    let fd = vfs.next_fd;
    vfs.next_fd += 1;
    vfs.fds.insert(fd, OpenFile {
        backing: Backing::Mem {
            path: String::new(), data: Vec::new(), dirty: false, persist: false,
        },
        pos: 0, readable: true, writable: true, append: false,
        eof: false, err: false, unget: None, refs: 1,
    });
    attach_stream(emu, fd, true, None)
}

pub(crate) fn tmpnam(emu: &mut Emu) -> Flow {
    let buf = if emu.arg(0) == 0 { emu.hle.vfs.tmp_buf } else { emu.arg(0) };
    for _ in 0..1024 {
        let vfs = &mut emu.hle.vfs;
        vfs.tmp_serial = vfs.tmp_serial.wrapping_add(1);
        let path = format!("/tmp/r{:08x}", vfs.tmp_serial);
        let (data, key) = classify(&vfs.roots, &path);
        let used = vfs.fds.values().any(|f| matches!(&f.backing, Backing::Mem{path, ..} if path == &key));
        if used || emu.plat.save_load(&key).is_some() || (data && emu.data_size(&key).is_some()) {
            continue;
        }
        emu.mem.write_cstr(buf, path.as_bytes());
        emu.ret(buf);
        return Flow::Ret;
    }
    super::libc::set_errno(emu, 17);
    emu.ret(0);
    Flow::Ret
}

pub(crate) fn freopen(emu: &mut Emu) -> Flow {
    let fp = emu.arg(2);
    let Some(old) = emu.hle.vfs.streams.remove(&fp) else {
        super::libc::set_errno(emu, 9);
        emu.ret(0);
        return Flow::Ret;
    };
    emu.vfs_close(old);
    // Mode changes without a filename are unsupported.
    if emu.arg(0) == 0 {
        super::libc::set_errno(emu, 22);
        emu.ret(0);
    } else {
        open_stream(emu, Some(fp));
    }
    if emu.arg(0) == 0 && !(emu.hle.vfs.sf_base..emu.hle.vfs.sf_base + 3 * FILE_SIZE).contains(&fp) {
        emu.hle.vfs.free_files.push(fp);
    }
    Flow::Ret
}
