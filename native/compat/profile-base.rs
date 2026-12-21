//! A complete set of guest files per generation. Guest names are never host paths.
use std::{collections::BTreeMap, fs::{self, File}, io::{self, Write}, path::PathBuf};

const MAGIC: &[u8] = b"RDMC2105\x01";
const LIMIT: usize = 1024 * 1024;
type Files = BTreeMap<String,Vec<u8>>;

fn crc(data:&[u8])->u32 {
    let mut c = !0u32;
    for &v in data {
        c ^= v as u32;
        for _ in 0..8 { c = (c>>1) ^ (0xedb88320 & 0u32.wrapping_sub(c&1)); }
    }
    !c
}
fn encode(seq:u64, files:&Files)->io::Result<Vec<u8>> {
    let mut b = MAGIC.to_vec();
    b.extend(seq.to_le_bytes());
    for (name, data) in files {
        if name.is_empty() || name.len()>255 || b.len()+name.len()+data.len()+9>LIMIT {
            return Err(io::Error::other("save too large"));
        }
        b.push(name.len() as u8);
        b.extend((data.len() as u32).to_le_bytes());
        b.extend(name.as_bytes());
        b.extend(data);
    }
    b.extend(crc(&b).to_le_bytes());
    Ok(b)
}
fn parse(b:&[u8])->Option<(u64,Files)> {
    if b.len()>LIMIT || !b.starts_with(MAGIC) { return None; }
    let (body,check)=b.split_at(b.len()-4);
    if crc(body).to_le_bytes()!=check { return None; }
    let mut s = body.get(MAGIC.len()..)?;
    let seq = u64::from_le_bytes(s.split_off(..8)?.try_into().ok()?);
    let mut files = Files::new();
    while !s.is_empty() {
        let n = *s.split_off_first()? as usize;
        let len = u32::from_le_bytes(s.split_off(..4)?.try_into().ok()?) as usize;
        let key = std::str::from_utf8(s.split_off(..n)?).ok()?;
        if n==0 || files.len()>=128 || files.insert(key.to_string(),s.split_off(..len)?.to_vec()).is_some(){return None;}
    }
    Some((seq,files))
}

#[derive(Default)]
pub struct Profile {
    root: Option<PathBuf>, seq:u64, files:Files, dirty:bool,
    pub restored:u64, pub recovered:bool, pub writes:u32, pub loads:u32,
}
impl Profile {
    pub fn open(root:Option<PathBuf>)->io::Result<Self>{
        let mut p=Self::default();
        if let Some(dir)=root {
            fs::create_dir_all(&dir)?;
            for i in 0..4 {
                let path=dir.join(format!("slot{i}"));
                let meta=match fs::metadata(&path) {
                    Err(e) if e.kind()==io::ErrorKind::NotFound=>continue,
                    other=>other?,
                };
                if meta.len()<=LIMIT as u64 {
                    if let Some((seq,files))=parse(&fs::read(path)?) {
                        if seq>0 && seq%4==i {
                            if seq>p.seq { p.seq=seq; p.files=files; }
                            continue;
                        }
                    }
                }
                p.recovered=true;
            }
            if p.seq==0 && p.recovered { return Err(io::Error::other("no valid save slot")); }
            p.restored=p.seq;
            p.root=Some(dir);
        }
        Ok(p)
    }
    pub fn load(&mut self,k:&str)->Option<Vec<u8>>{
        let data=self.files.get(k)?;
        self.loads+=1;
        #[cfg(windows)]
        if self.root.is_some(){ eprintln!("LOAD {k} bytes={} crc={:08x}",data.len(),crc(data)); }
        Some(data.clone())
    }
    pub fn store(&mut self,k:&str,data:&[u8]){
        if self.files.get(k).map(Vec::as_slice)!=Some(data) {
            #[cfg(windows)]
            if self.root.is_some(){eprintln!("SAVE {k} bytes={} crc={:08x}",data.len(),crc(data));}
            self.files.insert(k.to_owned(),data.to_vec()); self.dirty=true;
        }
    }
    pub fn delete(&mut self,k:&str){ self.dirty |= self.files.remove(k).is_some(); }
    pub fn flush(&mut self)->io::Result<()>{
        if !self.dirty {return Ok(())}
        if let Some(dir)=&self.root {
            let seq=self.seq.checked_add(1).ok_or(io::Error::other("save sequence"))?;
            let bytes=encode(seq,&self.files)?;
            let tmp=dir.join("pending");
            let mut f=File::create(&tmp)?;
            f.write_all(&bytes)?;
            f.sync_all()?;
            drop(f);
            fs::rename(tmp,dir.join(format!("slot{}",seq%4)))?;
            self.seq=seq; self.writes+=1;
            #[cfg(unix)]
            File::open(dir)?.sync_all()?;
        }
        self.dirty=false;
        Ok(())
    }
}
