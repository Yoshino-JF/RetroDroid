//! Persist guest block descriptors, never process-specific machine code.
//! The ARM64 backend re-emits only from the currently verified guest.
use std::{cell::RefCell, collections::{HashSet,hash_map::DefaultHasher},
    fs, hash::{Hash,Hasher}, io::{Read,Write}, ops::Range, path::{Path,PathBuf},
    time::{Instant,Duration}};

const MAGIC:&[u8;8]=b"RDWARM02";
const MAX:usize=16384;
const BYTES:usize=24+MAX*8;
type Ranges=Vec<Range<u32>>;

fn digest(value:impl Hash)->u64 {
    let mut h=DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}
fn valid(key:u64,ranges:&Ranges)->bool {
    // A32 location hash = PC, Thumb, IT and FPSCR. No stepping or big-endian mode.
    let pc=key as u32;
    let mode=(key>>32) as u32;
    let thumb=mode&1!=0;
    let size=if thumb {2} else {4};
    mode & !0x07f7ff01 == 0 && (thumb || mode&0xff00==0) && pc%size==0 &&
        ranges.iter().any(|r|r.contains(&pc) && r.end-pc>=size)
}
fn encode(id:u64,keys:&[u64])->Vec<u8> {
    let mut buf=Vec::with_capacity(24+8*keys.len());
    buf.extend_from_slice(MAGIC);
    buf.extend_from_slice(&id.to_le_bytes());
    for k in keys {buf.extend_from_slice(&k.to_le_bytes());}
    buf.extend_from_slice(&digest(&buf).to_le_bytes());
    buf
}
fn decode(buf:&[u8],id:u64,ranges:&Ranges)->Option<Vec<u64>> {
    if !(32..=BYTES).contains(&buf.len()) || buf.len()%8!=0 || &buf[..8]!=MAGIC ||
        buf[8..16]!=id.to_le_bytes(){return None;}
    let (body,check)=buf.split_at(buf.len()-8);
    if digest(body)!=u64::from_le_bytes(check.try_into().ok()?) {return None;}
    let mut seen=HashSet::new();
    let mut ids=Vec::new();
    for chunk in body[16..].chunks_exact(8){
        let k=u64::from_le_bytes(chunk.try_into().ok()?);
        if !valid(k,ranges) || !seen.insert(k){return None;}
        ids.push(k);
    }
    Some(ids)
}
fn read(path:&Path,id:u64,ranges:&Ranges)->Option<Vec<u64>> {
    let mut buf=Vec::new();
    fs::File::open(path).ok()?.take((BYTES+1) as u64).read_to_end(&mut buf).ok()?;
    decode(&buf,id,ranges)
}
fn write(path:&Path,id:u64,keys:&[u64])->std::io::Result<()> {
    let tmp=path.with_extension("tmp");
    let mut f=fs::File::create(&tmp)?;
    f.write_all(&encode(id,keys))?;
    drop(f);
    fs::rename(tmp,path)
}

#[cfg(not(test))]
use super::audio_log;
#[cfg(test)]
fn audio_log(_: &str){}
#[cfg(not(test))]
extern "C" { fn rd_prime_block(key:u64)->i32; }
#[cfg(test)]
unsafe fn rd_prime_block(_:u64)->i32{1}

struct Warm {
    path:PathBuf, id:u64, ranges:Ranges,
    keys:Vec<u64>, seen:HashSet<u64>, loaded:usize, saved:usize,
    cursor:usize, compiled:usize, cost:u128,
    frame:u64, next_write:u64, collecting:bool, misses:Vec<u64>, writable:bool,
}
impl Warm {
    fn new(path:PathBuf,id:u64,ranges:Ranges)->Self {
        let keys=read(&path,id,&ranges).unwrap_or_default();
        let loaded=keys.len();
        audio_log(&format!("JIT profile loaded={loaded}"));
        Self{path,id,ranges,seen:keys.iter().copied().collect(),keys,loaded,saved:loaded,
             cursor:0,compiled:0,cost:0,frame:0,next_write:0,collecting:false,
             misses:Vec::new(),writable:true}
    }
    fn flush(&mut self){
        if !self.writable || self.keys.len()==self.saved{return;}
        if write(&self.path,self.id,&self.keys).is_err(){
            self.writable=false;
            audio_log("JIT profile write unavailable");
            return;
        }
        self.saved=self.keys.len();
        self.next_write=self.frame+90;
        audio_log(&format!("JIT profile saved={} frame={}",self.saved,self.frame));
    }
    fn finish(&mut self,elapsed:Duration,scene:bool) {
        self.collecting=false;
        self.frame+=1;
        // Prefer blocks compiled together in large bursts. Discard rare
        // one-off calls, and never replay new entries during this session.
        let count=self.misses.len();
        if scene && count>=8 {
            for &key in &self.misses {
                if self.keys.len()>=MAX {break;}
                if valid(key,&self.ranges) && self.seen.insert(key){self.keys.push(key);}
            }
        }
        self.misses.clear();
        if self.frame>=self.next_write && self.keys.len()-self.saved>=64 {
            self.flush();
        }
        if self.cursor==self.loaded {return;}
        // Cooperatively compile on the CPU owner thread. No guest execution
        // or callbacks into game code. One block is the smallest unit.
        let budget=Duration::from_micros(4500).min(Duration::from_micros(15000).saturating_sub(elapsed));
        if budget.is_zero(){return;}
        let start=Instant::now();
        let stop=self.loaded.min(self.cursor+128);
        while self.cursor<stop && start.elapsed()<budget {
            let id=self.keys[self.cursor];
            match unsafe{rd_prime_block(id)} {
                1=>self.compiled+=1,
                0=>{},
                _=>{self.cursor=self.loaded;audio_log("JIT prewarm stopped");return;}
            }
            self.cursor+=1;
        }
        self.cost+=start.elapsed().as_micros();
        if self.cursor==self.loaded || self.frame%120==0 {
            audio_log(&format!("JIT prewarm frame={} checked={}/{} compiled={} us={}",
                self.frame,self.cursor,self.loaded,self.compiled,self.cost));
        }
    }
}
thread_local! {static CACHE:RefCell<Option<Warm>>=const{RefCell::new(None)};}
pub fn open(root:&Path,images:&[&[u8]],ranges:Ranges){
    // Independent of saves. The caller supplies trusted images in link order.
    let id=digest((MAGIC,images,&ranges));
    let cache=Warm::new(root.join("jit-warm-v1.bin"),id,ranges);
    CACHE.with(|s|s.replace(Some(cache)));
}
pub fn close(){
    CACHE.with(|s|if let Some(mut cache)=s.take(){cache.flush()});
}
pub fn checkpoint(){
    CACHE.with(|s|if let Some(cache)=s.borrow_mut().as_mut(){cache.flush()});
}
pub fn begin(){
    CACHE.with(|s|if let Some(cache)=s.borrow_mut().as_mut(){
        cache.misses.clear();cache.collecting=true;
    });
}
#[no_mangle]
pub extern "C" fn rd_block_seen(key:u64){
    CACHE.with(|s|if let Some(cache)=s.borrow_mut().as_mut(){
        if cache.collecting && cache.misses.len()<MAX {cache.misses.push(key);}
    });
}
pub fn finish(start:Instant,scene:bool){
    CACHE.with(|s|if let Some(cache)=s.borrow_mut().as_mut(){cache.finish(start.elapsed(),scene)});
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ranges()->Ranges{vec![0x100000..0x120000]}
    #[test]
    fn profile_is_bound_to_ordered_modules_and_ranges(){
        let dir=std::env::temp_dir().join(format!("rd-modules-{}",std::process::id()));
        fs::create_dir(&dir).unwrap();
        let images:&[&[u8]]=&[b"first",b"second",b"third"];
        open(&dir,images,ranges());
        begin();
        for i in 0..12 {rd_block_seen(0x100000+i*4);}
        finish(Instant::now(),true);
        checkpoint();
        close();
        let loaded=|modules:&[&[u8]],spans:Ranges|{
            open(&dir,modules,spans);
            let count=CACHE.with(|s|s.borrow().as_ref().unwrap().loaded);
            close();
            count
        };
        assert_eq!(loaded(images,ranges()),12);
        assert_eq!(loaded(&images[..2],ranges()),0);
        assert_eq!(loaded(&[b"second",b"first",b"third"],ranges()),0);
        assert_eq!(loaded(&[b"first",b"second",b"other"],ranges()),0);
        assert_eq!(loaded(images,vec![0x100000..0x110000]),0);
        fs::remove_file(dir.join("jit-warm-v1.bin")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn rejects_invalid_and_stale(){
        let keys=[0x100000,0x100100002];
        let mut buf=encode(9,&keys);
        assert_eq!(decode(&buf,9,&ranges()).unwrap(),keys);
        assert!(decode(&buf,8,&ranges()).is_none());
        for i in 0..buf.len(){assert!(decode(&buf[..i],9,&ranges()).is_none());}
        buf[18]^=2;
        assert!(decode(&buf,9,&ranges()).is_none());
        for k in [0,0x100002,0x120000,0x200100000,0x400100000,0x10000100000,0x100101001] {
            assert!(decode(&encode(9,&[k]),9,&ranges()).is_none());
        }
        assert!(decode(&encode(9,&[keys[0],keys[0]]),9,&ranges()).is_none());
        assert!(decode(&vec![0;BYTES+8],9,&ranges()).is_none());
    }
    #[test]
    fn bounded_snapshot_ignores_partial_write(){
        let dir=std::env::temp_dir().join(format!("rd-warm-limit-{}",std::process::id()));
        fs::create_dir(&dir).unwrap();
        let p=dir.join("blocks.bin");
        let mut a=Warm::new(p.clone(),3,ranges());
        let keys:Vec<u64>=(0..MAX as u64).map(|i|0x100000+4*i).collect();
        a.misses=keys.clone();
        a.finish(Duration::ZERO,true);
        assert_eq!(fs::metadata(&p).unwrap().len(),BYTES as u64);
        let tmp=p.with_extension("tmp");
        fs::write(&tmp,b"partial").unwrap();
        assert_eq!(read(&p,3,&ranges()).unwrap(),keys);
        assert!(read(&p,3,&vec![0x100000..0x100004]).is_none());
        fs::write(&p,vec![0;BYTES+1]).unwrap();
        assert_eq!(Warm::new(p.clone(),3,ranges()).loaded,0);
        fs::remove_file(tmp).unwrap();fs::remove_file(p).unwrap();fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn persist_reopen_budget_and_fallback(){
        let dir=std::env::temp_dir().join(format!("rd-warm-{}",std::process::id()));
        fs::create_dir(&dir).unwrap();
        let p=dir.join("warm.bin");
        let mut a=Warm::new(p.clone(),1,ranges());
        a.misses=(0..MAX as u64).map(|x|0x100000+x*4).collect();
        a.finish(Duration::ZERO,false);
        assert_eq!(a.keys.len(),0);
        a.misses=(0..260).map(|x|0x100000+x*4).collect();
        a.finish(Duration::ZERO,true);
        assert_eq!((a.saved,a.compiled),(260,0));
        let mut b=Warm::new(p.clone(),1,ranges());
        b.finish(Duration::from_millis(32),true);assert_eq!(b.cursor,0);
        b.finish(Duration::ZERO,false);assert!(b.cursor>0 && b.cursor<=128);
        assert_eq!(Warm::new(p.clone(),2,ranges()).loaded,0);
        fs::remove_file(p).unwrap();fs::remove_dir(&dir).unwrap();
        b.keys.push(0x101000);b.flush();assert!(!b.writable);
    }
}
