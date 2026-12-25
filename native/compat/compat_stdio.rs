// Included in the staged stdio module for access to the virtual FILE table.
#[cfg(compat_probe)]
fn trace_root_request(emu:&Emu,path:&str,source:&str,flags:u32) {
    let vfs=&emu.hle.vfs;
    let abs=normalize(&vfs.cwd,path);
    let (root,expected)=if abs.trim_end_matches('/')==vfs.roots.app.trim_end_matches('/') {
        ("app",&vfs.roots.app)
    }else if abs.trim_end_matches('/')==vfs.roots.data.trim_end_matches('/') {
        ("data",&vfs.roots.data)
    }else{return};
    let form=if path.is_empty() {"empty"}else if path==expected {"slash"}
        else if path==expected.trim_end_matches('/') {"exact"}else{"normalized"};
    let stage=crate::mem::Milestone::now().stage;
    let write=flags&3!=0;
    let directory=flags&0o40000!=0;
    let other=flags&!(0o40000|3)!=0;
    static COUNT:std::sync::atomic::AtomicU32=std::sync::atomic::AtomicU32::new(0);
    if COUNT.fetch_add(1,std::sync::atomic::Ordering::Relaxed)<8 {
        crate::probe::emit(&format!("Guest root request root={root} source={source} form={form} write={write} directory={directory} other_flags={other} stage={stage}"));
    }
}

// Opening the same virtual file creates another cursor, not another copy
// of the file. Paths stay on descriptors so retarget updates every link.
#[derive(Default)]
struct FileContents {
    bytes: Vec<u8>,
    dirty: bool,
}

#[derive(Clone, Default)]
struct SharedContents(std::sync::Arc<std::sync::Mutex<FileContents>>);

#[derive(Default, Clone, Copy)]
struct FileMode {
    read: bool,
    write: bool,
    create: bool,
    exclusive: bool,
    trunc: bool,
    append: bool,
    at_end: bool,
    directory_only: bool,
}

impl SharedContents {
    fn lock(&self) -> std::sync::MutexGuard<'_, FileContents> {
        self.0.lock().expect("virtual file lock poisoned")
    }

    fn len(&self) -> u64 { self.lock().bytes.len() as u64 }
}

impl Vfs {
    // Only live directory entries participate. Unlinked or replaced files
    // stay alive through their handles, even when the same key is recreated.
    fn open_contents(&self, key: &str) -> Option<SharedContents> {
        self.fds.values().find_map(|f| match &f.backing {
            Backing::Mem { path, contents, persist: true } if path == key => Some(contents.clone()),
            _ => None,
        })
    }
    // File descriptors from 512 onwards are dispatched to the socket layer.
    fn available_fd(&self)->Option<i32> {
        (3..512).find(|fd|!self.fds.contains_key(fd))
    }
}
impl Emu {
    fn open_backing(&mut self,data_root:bool,key:String,mode:FileMode)->Result<Backing,i32> {
        let FileMode {write,create,trunc,append,directory_only,exclusive,..}=mode;
        let changing=write || create || trunc || append;
        if data_root && changing {return Err(-30)}
        if (data_root && key.is_empty()) || (!data_root && key=="app/") {
            #[cfg(compat_probe)]
            if !data_root {crate::probe::save_root_file(changing);}
            if changing {return Err(-21)}
            #[cfg(compat_probe)]
            crate::probe::hle_event(if data_root {"dir_data"}else{"dir_app"});
            return Ok(Backing::Directory{mode:if data_root {0o040555}else{0o040700}})
        }
        if data_root {
            let size=self.data_size(&key).ok_or(-2)?;
            if directory_only {return Err(-20)}
            return Ok(Backing::Data{path:key,size})
        }
        if !crate::storage::valid_save_key(&key) {return Err(-22)}
        #[cfg(compat_probe)]
        crate::probe::save_open(&key,write,create);
        if let Some(contents) = self.hle.vfs.open_contents(&key) {
            if directory_only { return Err(-20); }
            if create && exclusive { return Err(-17); }
            if trunc {
                let mut file = contents.lock();
                file.bytes.clear();
                file.dirty = true;
            }
            return Ok(Backing::Mem { path:key, contents, persist:true });
        }
        let saved=self.plat.save_load(&key);
        if directory_only {return Err(if saved.is_some() {-20}else{-2})}
        if create && exclusive && saved.is_some() {return Err(-17)}
        if saved.is_none() && !create {return Err(-2)}
        let dirty=trunc || saved.is_none();
        let data=if trunc {Vec::new()}else{saved.unwrap_or_default()};
        let contents=SharedContents(std::sync::Arc::new(std::sync::Mutex::new(FileContents{bytes:data,dirty})));
        Ok(Backing::Mem{path:key,contents,persist:true})
    }

    fn visible_size(&mut self, path:&str, data_root:bool, key:String) -> Result<u64,i32> {
        if path.is_empty() { return Err(-2); }
        match self.open_backing(data_root,key,FileMode {read:true,..Default::default()})? {
            Backing::Data {size,..} => Ok(size),
            Backing::Mem {contents,..} => Ok(contents.len()),
            _ => Err(-21),
        }
    }

    pub fn vfs_flush(&mut self, fd:i32) {
        let Some(OpenFile {backing:Backing::Mem {path,contents,persist:true},..}) =
            self.hle.vfs.fds.get(&fd) else {return};
        let snapshot = {
            let mut file = contents.lock();
            if !file.dirty {return}
            file.dirty = false;
            file.bytes.clone()
        };
        // Platform callbacks never run under the contents lock.
        self.plat.save_store(path,&snapshot);
    }
    // A position query must not discard pushback or clear the EOF indicator.
    fn stream_position(&self,fd:i32)->Option<u32> {
        let f=self.hle.vfs.fds.get(&fd)?;
        #[cfg(compat_probe)]
        if f.eof || f.unget.is_some() {
            static FIRST:std::sync::Once=std::sync::Once::new();
            FIRST.call_once(||crate::probe::emit("VFS position preserving pending input or EOF"));
        }
        let pos=f.pos.checked_sub(u64::from(f.unget.is_some()))?;
        u32::try_from(pos).ok()
    }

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
    let Some(fd)=vfs.available_fd() else{
        super::libc::set_errno(emu,24);
        emu.ret(0);
        return Flow::Ret
    };
    vfs.fds.insert(fd, OpenFile {
        backing: Backing::Mem {
            path: String::new(), contents:SharedContents::default(), persist: false,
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
        let used = vfs.open_contents(&key).is_some();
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
    if old < 0 {
        super::libc::set_errno(emu, 9);
        emu.ret(0);
    } else if emu.arg(0) == 0 {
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
