//! Guest paths are index keys, never host paths. Host selects the index,
//! payload, and private profile parent; guest input cannot change them.
use crate::{direct::Roots, mem::Memory, platform::{JValue,Platform}};
use std::{
    collections::BTreeMap, fs::{self,File,OpenOptions},
    io::{self,Read,Seek,SeekFrom}, path::{Path,PathBuf},
};
#[path="profile.rs"]
mod profile;
#[cfg(any(compat_probe,compat_test))]
pub(crate) use profile::ProbeSaves;
#[path="amz.rs"]
pub mod amz;

pub enum Assets { Indexed(Pack), Archive(amz::Amz) }
impl From<Pack> for Assets {fn from(v:Pack)->Self {Self::Indexed(v)}}
impl From<amz::Amz> for Assets {fn from(v:amz::Amz)->Self {Self::Archive(v)}}
impl Assets {
    fn size(&self,key:&str)->Option<u64>{
        match self {Self::Indexed(p)=>p.size(key),Self::Archive(a)=>a.size(key)}
    }
    fn read(&mut self,key:&str,offset:u64,dst:&mut [u8])->io::Result<usize>{
        match self {Self::Indexed(p)=>p.read(key,offset,dst),Self::Archive(a)=>a.read(key,offset,dst)}
    }
}

fn key_ok(s:&str)->bool {
    !s.contains(['\\',':']) && !s.chars().any(char::is_control) &&
        s.split('/').all(|c| !matches!(c,""|"."|".."))
}
pub(crate) fn valid_save_key(s:&str)->bool {
    s.len()<=255 && key_ok(s) && ["app/","sdcard/","other/"].iter().any(|p|s.starts_with(p))
}

struct Span { start:u64, end:u64, offset:u64 }
struct Entry { size:u64, spans:Vec<Span> }

pub struct Pack {
    file:File,
    entries:BTreeMap<String,Entry>,
    bytes:u64,
}

impl Pack {
    pub fn open(index:&Path,payload:&Path)->Result<Self,String>{
        let file=File::open(payload).map_err(|e|e.to_string())?;
        let bytes=file.metadata().map_err(|e|e.to_string())?.len();
        let mut text=String::new();
        File::open(index).and_then(|f|f.take((16<<20)+1).read_to_string(&mut text))
            .map_err(|e|e.to_string())?;
        if text.len()>16<<20 {return Err("oversize asset index".into());}
        let mut entries=BTreeMap::<String,Entry>::new();
        let mut next=0;
        for (i,line) in text.lines().enumerate() {
            let bad=||format!("invalid resource index row {}",i+1);
            let mut fields=line.split('\t');
            let key=fields.next().ok_or_else(bad)?;
            if i>=262144 || key.len()>4096 || !key_ok(key) {return Err(bad());}
            let mut number=||fields.next().and_then(|v|v.parse::<u64>().ok()).ok_or_else(bad);
            let (size,start,len,offset)=(number()?,number()?,number()?,number()?);
            let end=start.checked_add(len).ok_or_else(bad)?;
            if fields.next().is_some() || offset!=next || end>size || (size>0 && len==0) {return Err(bad());}
            next=offset.checked_add(len).ok_or_else(bad)?;
            if next>bytes {return Err(bad());}
            let entry=entries.entry(key.into()).or_insert_with(||Entry{size,spans:Vec::new()});
            if entry.size!=size || (size==0 && !entry.spans.is_empty()) {return Err(bad());}
            entry.spans.push(Span{start,end,offset});
        }
        if entries.is_empty() || next!=bytes {return Err("resource payload size mismatch".into());}
        for (key,entry) in &mut entries {
            entry.spans.sort_unstable_by_key(|s|s.start);
            let mut cursor=0;
            for span in &entry.spans {
                if span.start!=cursor {return Err(format!("hole or overlap in {key}"));}
                cursor=span.end;
            }
            if cursor!=entry.size {return Err(format!("incomplete resource {key}"));}
        }
        Ok(Self{file,entries,bytes})
    }

    pub fn size(&self,key:&str)->Option<u64>{self.entries.get(key).map(|e|e.size)}
    pub fn read(&mut self,key:&str,offset:u64,dst:&mut [u8])->io::Result<usize>{
        let entry=self.entries.get(key).ok_or(io::ErrorKind::NotFound)?;
        let count=entry.size.saturating_sub(offset).min(dst.len() as u64) as usize;
        if count==0 {return Ok(0);}
        let first=entry.spans.partition_point(|s|s.end<=offset);
        let mut done=0;
        for span in &entry.spans[first..] {
            let pos=offset+done as u64;
            let n=(span.end-pos).min((count-done) as u64) as usize;
            self.file.seek(SeekFrom::Start(span.offset+(pos-span.start)))?;
            self.file.read_exact(&mut dst[done..done+n])?;
            done+=n;
            if done==count {break;}
        }
        Ok(done)
    }

    // Read boundary bytes through the same path as a running guest.
    pub fn probe(&mut self)->io::Result<(usize,u64,usize)>{
        let mut probes=0;
        let mut byte=[0];
        let keys:Vec<_>=self.entries.keys().cloned().collect();
        for key in keys {
            let size=self.entries[&key].size;
            if size>0 {
                for pos in [0,size-1] {
                    if self.read(&key,pos,&mut byte)?!=1 {return Err(io::ErrorKind::UnexpectedEof.into());}
                    probes+=1;
                }
            }
            if self.read(&key,size,&mut byte)?!=0 {return Err(io::ErrorKind::InvalidData.into());}
        }
        Ok((self.entries.len(),self.bytes,probes))
    }
}

// Byte-exact identities even on case-insensitive hosts. The parent is a
// private directory supplied by the host, never a path supplied by the guest.
fn component(id:&str)->io::Result<String>{
    if id.is_empty() || id.len()>120 || id.chars().any(char::is_control) {
        return Err(io::Error::other("invalid storage identity"));
    }
    Ok(id.bytes().map(|b|format!("{b:02x}")).collect())
}
fn directory(root:&Path,package:&str,user:&str)->io::Result<PathBuf>{
    let mut path=root.to_owned();
    for part in ["rdcompat-v1".into(),component(package)?,component(user)?] {
        path.push(part);
        match fs::create_dir(&path) {
            Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>{},
            result=>result?,
        }
        if !fs::symlink_metadata(&path)?.is_dir() {return Err(io::Error::other("unsafe profile directory"));}
    }
    for file in ["writer.lock","pending","slot0","slot1","slot2","slot3"] {
        match fs::symlink_metadata(path.join(file)) {
            Err(e) if e.kind()==io::ErrorKind::NotFound=>{},
            Ok(m) if m.is_file()=>{},
            _=>return Err(io::Error::other("invalid profile file")),
        }
    }
    Ok(path)
}

/// Host-resolved resources. Guest paths never select host files.
pub enum ResourceSource<'a> {
    Indexed { index: &'a Path, payload: &'a Path },
    Amz(&'a Path),
}
#[derive(Clone,Copy)]
pub enum SaveSlot { Player, Diagnostic, Benchmark }
impl SaveSlot {
    pub fn name(self)->&'static str {
        match self { Self::Player=>"player", Self::Diagnostic=>"diagnostic", Self::Benchmark=>"benchmark" }
    }
}
pub struct GameMount<'a> {
    pub package: &'a str,
    pub data_root: &'a str,
    pub resources: ResourceSource<'a>,
    pub slot: SaveSlot,
}
impl GameMount<'_> {
    pub fn open(self,parent:&Path,services:Box<dyn Platform>)->Result<(Roots,Mounted),String>{
        let roots=Roots::new(self.package,self.data_root)?;
        // Reject broken resources before creating or locking any profile.
        let assets=match self.resources {
            ResourceSource::Indexed{index,payload}=>Assets::Indexed(Pack::open(index,payload)?),
            ResourceSource::Amz(path)=>Assets::Archive(amz::Amz::open(path).map_err(|e|e.to_string())?),
        };
        let host=Mounted::open(&roots,assets,parent,self.slot.name(),services)?;
        Ok((roots,host))
    }
}

pub struct Mounted {
    roots:Roots,
    assets:Assets,
    saves:profile::Profile,
    _lock:File,
    services:Box<dyn Platform>,
    fault:Option<String>,
}

#[cfg(art_loader)]
pub(crate) use profile::Profile;

pub(crate) fn open_profile(roots:&Roots,parent:&Path,user:&str)->Result<(profile::Profile,File),String>{
    let package=roots.app.trim_start_matches("/data/data/").trim_end_matches('/');
    let path=directory(parent,package,user).map_err(|e|e.to_string())?;
    let lock=OpenOptions::new().create(true).truncate(false).read(true).write(true)
        .open(path.join("writer.lock")).map_err(|e|e.to_string())?;
    lock.try_lock().map_err(|e|format!("profile lock: {e}"))?;
    let saves=profile::Profile::open(Some(path)).map_err(|e|e.to_string())?;
    Ok((saves,lock))
}

impl Mounted {
    pub fn open(roots:&Roots,assets:impl Into<Assets>,parent:&Path,user:&str,services:Box<dyn Platform>)->Result<Self,String>{
        let (saves,lock)=open_profile(roots,parent,user)?;
        Ok(Self{roots:roots.clone(),assets:assets.into(),saves,_lock:lock,services,fault:None})
    }
    pub fn recovered(&self)->bool {self.saves.recovered}
    pub fn restored(&self)->u64 {self.saves.restored}
}

impl Platform for Mounted {
    fn storage_roots(&self)->Option<(&str,&str)>{Some((&self.roots.app,&self.roots.data))}
    fn file_size(&mut self,key:&str)->Option<u64>{self.assets.size(key)}
    fn file_read(&mut self,key:&str,off:u64,out:&mut[u8])->usize{
        match self.assets.read(key,off,out) {
            Ok(n)=>n,
            Err(e)=>{self.fault.get_or_insert_with(||format!("resource read {key}: {e}"));0}
        }
    }
    fn save_load(&mut self,key:&str)->Option<Vec<u8>>{
        if !valid_save_key(key) {return None;}
        self.saves.load(key)
    }
    fn save_store(&mut self,key:&str,data:&[u8]){
        if valid_save_key(key) {self.saves.store(key,data);}
        else {self.fault.get_or_insert_with(||"invalid save key".to_string());}
    }
    fn save_delete(&mut self,key:&str){
        if valid_save_key(key) {self.saves.delete(key);}
    }
    fn checkpoint(&mut self)->Result<(),String>{
        if let Some(err)=&self.fault {return Err(err.clone());}
        self.saves.flush().map_err(|e|e.to_string())
    }
    fn net(&mut self,op:u32,args:&[u32;6],memory:&mut Memory)->i32{self.services.net(op,args,memory)}
    fn log(&mut self,msg:&str){self.services.log(msg)}
    fn now_ms(&mut self)->f64{self.services.now_ms()}
    #[cfg(any(compat_probe,compat_test))]
    fn advance_idle(&mut self,deadline_ms:f64){self.services.advance_idle(deadline_ms)}
    fn wall_time(&mut self)->f64{self.services.wall_time()}
    fn gl(&mut self,mem:&mut Memory,id:u32,args:&[u32])->u32{self.services.gl(mem,id,args)}
    fn java_call(&mut self,class:&str,name:&str,sig:&str,args:&[JValue])->JValue{
        self.services.java_call(class,name,sig,args)
    }
    #[cfg(compat_probe)]
    fn java_invoke(&mut self,receiver:Option<u32>,class:&str,name:&str,sig:&str,args:&[JValue])->JValue{
        self.services.java_invoke(receiver,class,name,sig,args)
    }
}
