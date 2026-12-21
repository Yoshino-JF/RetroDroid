//! Read-only AMZ. Only the index is read at mount. Verify a selected member
//! before returning bytes. Keep a bounded set of raw DEFLATE restart points.
use miniz_oxide::{inflate::stream::{inflate, InflateState}, DataFormat, MZFlush, MZStatus};
use std::{
    collections::BTreeMap, fs::File,
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom}, path::Path, time::SystemTime,
};

const CHUNK: usize = 64 * 1024;
const STEP: u64 = 4 << 20;
const LIMIT: usize = 64;
fn check(ok: bool, why: &'static str) -> io::Result<()> {
    if ok { Ok(()) } else { Err(io::Error::new(io::ErrorKind::InvalidData, why)) }
}
fn number(s: &mut &[u8]) -> io::Result<u64> {
    let mut b = [0; 4];
    s.read_exact(&mut b)?;
    Ok(u32::from_be_bytes(b) as u64)
}
fn name(s: &mut &[u8]) -> io::Result<String> {
    let mut b = [0; 2];
    s.read_exact(&mut b)?;
    let n = u16::from_be_bytes(b) as usize;
    check(n <= 4100 && n <= s.len(), "AMZ name length")?;
    let (raw, tail) = s.split_at(n);
    *s = tail;
    String::from_utf8(raw.to_vec()).map_err(|_| io::ErrorKind::InvalidData.into())
}
fn at<const N: usize>(file: &mut File, pos: u64) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    file.seek(SeekFrom::Start(pos))?;
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}
fn le16(b: &[u8], i: usize) -> u64 { u16::from_le_bytes([b[i], b[i+1]]) as u64 }
fn le32(b: &[u8], i: usize) -> u64 { le16(b,i) | (le16(b,i+2) << 16) }

#[derive(Clone, Copy)]
struct Member { start: u64, packed: u64, stored: bool }
struct Entry { base: u64, end: u64, size: u64, crc: u32, verified: Option<Member> }

impl Entry {
    // Single member, no ZIP64, no comments or multi-disk ZIPs.
    fn member(&self, file: &mut File, key: &str) -> io::Result<Member> {
        let e = at::<22>(file, self.end-22)?;
        let cd = self.base + le32(&e,16);
        check(&e[..12] == b"PK\x05\x06\0\0\0\0\x01\0\x01\0" && le16(&e,20)==0 &&
            cd+le32(&e,12)==self.end-22 && le32(&e,12)>=46 && cd>=self.base+30, "ZIP directory")?;
        let c = at::<46>(file, cd)?;
        let h = at::<30>(file, self.base)?;
        let flags = le16(&c,8);
        let method = le16(&c,10);
        let len = key.len() as u64;
        let packed = le32(&c,20);
        let start = self.base+30+len+le16(&h,28);
        check(&c[..4]==b"PK\x01\x02" && &h[..4]==b"PK\x03\x04" && c[8..12]==h[6..10] &&
            le16(&c,34)==0 && le32(&c,42)==0 && flags & !0x80e == 0 &&
            (method==8 || (method==0 && packed==self.size)) &&
            le32(&c,16)==self.crc as u64 && le32(&c,24)==self.size &&
            le16(&c,28)==len && le16(&h,26)==len && start+packed<=cd &&
            cd+46+len+le16(&c,30)+le16(&c,32)==self.end-22, "ZIP member header")?;
        let mut bytes = vec![0;key.len()];
        for pos in [self.base+30,cd+46] {
            file.seek(SeekFrom::Start(pos))?;
            file.read_exact(&mut bytes)?;
            check(bytes==key.as_bytes(), "ZIP member name")?;
        }
        let gap = cd-start-packed;
        if flags & 8 == 0 {
            check(gap==0 && h[14..26]==c[16..28], "ZIP local sizes")?;
        } else {
            check(matches!(gap,12|16) && (h[14..26]==[0;12] || h[14..26]==c[16..28]), "ZIP descriptor bounds")?;
            if gap==16 { check(&at::<4>(file,cd-16)?==b"PK\x07\x08","ZIP descriptor signature")?; }
            check(at::<12>(file,cd-12)?==c[16..28],"ZIP descriptor")?;
        }
        Ok(Member { start, packed, stored: method==0 })
    }
}

const CRC: [u32;256] = {
    let mut t = [0;256];
    let mut i = 0;
    while i < 256 {
        let mut v = i as u32;
        let mut k = 8;
        while k>0 { v = (v>>1) ^ (0xedb88320 * (v&1)); k-=1; }
        t[i] = v;
        i+=1;
    }
    t
};
pub(crate) fn update_crc(mut value: u32, data: &[u8]) -> u32 {
    value = !value;
    for &v in data { value = (value >> 8) ^ CRC[((value as u8)^v) as usize]; }
    !value
}

#[derive(Clone)]
struct Point {
    id: u64, input: u64, output: u64, state: Box<InflateState>,
}
impl Point {
    fn new(id: u64) -> Self {
        Self {id, input:0, output:0, state:InflateState::new_boxed(DataFormat::Raw)}
    }
    fn decode(&mut self, reader: &mut impl BufRead, dst: &mut [u8]) -> io::Result<(usize,bool)> {
        let r = inflate(&mut self.state, reader.fill_buf()?, dst, MZFlush::None);
        reader.consume(r.bytes_consumed);
        self.input += r.bytes_consumed as u64;
        self.output += r.bytes_written as u64;
        let end = matches!(r.status, Ok(MZStatus::StreamEnd));
        check(r.status.is_ok() && (end || r.bytes_written+r.bytes_consumed>0), "invalid DEFLATE stream")?;
        Ok((r.bytes_written,end))
    }
}
pub struct Amz {
    file: File, length: u64, modified: SystemTime,
    entries: BTreeMap<String, Entry>,
    step: u64, points: Vec<Point>, cursor: Option<Point>,
    #[cfg(compat_test)] pub decoded: u64,
}
impl Amz {
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let meta = file.metadata()?;
        let length = meta.len();
        let start = 4+u32::from_be_bytes(at::<4>(&mut file,0)?) as u64;
        check(start>=12 && start<=length.min(16<<20),"AMZ header")?;
        let mut data = vec![0;start as usize-4];
        file.read_exact(&mut data)?;
        let mut s = &data[..];
        let _variant = number(&mut s)?;
        let count = number(&mut s)?;
        check((1..=65536).contains(&count),"AMZ count")?;
        let mut entries = BTreeMap::new();
        let mut end = start;
        let mut total = 0;
        for _ in 0..count {
            let base = start+number(&mut s)?;
            let size = number(&mut s)?;
            let reserved = number(&mut s)?;
            let crc = number(&mut s)? as u32;
            let key = name(&mut s)?;
            let packed = number(&mut s)?;
            let zip = name(&mut s)?;
            total += size;
            check(base==end && reserved==0 && packed>=98 && total<=4u64<<30 &&
                key.len()<=4096 && super::key_ok(&key) && zip==format!("{key}.zip"), "AMZ index entry")?;
            end += packed;
            check(entries.insert(key,Entry{base,end,size,crc,verified:None}).is_none(),"duplicate AMZ entry")?;
        }
        check(s.is_empty() && end==length,"AMZ index length")?;
        // A point is only kept for each complete interval strictly before EOF.
        // Across all members this uses <= LIMIT slots, independent of read order.
        let step=STEP.max(total.div_ceil(LIMIT as u64));
        Ok(Self {file,length,modified:meta.modified()?,entries,step,points:Vec::new(),cursor:None,
            #[cfg(compat_test)] decoded:0})
    }
    pub fn size(&self,key:&str)->Option<u64> { self.entries.get(key).map(|e|e.size) }
    fn unchanged(&self)->io::Result<()> {
        let m = self.file.metadata()?;
        check(m.len()==self.length && m.modified()?==self.modified,"AMZ changed while mounted")
    }
    #[cfg(compat_test)]
    pub fn stats(&self)->(usize,usize,usize) {
        (self.entries.len(),self.entries.values().filter(|e|e.verified.is_some()).count(),self.points.len())
    }

    fn verify(&mut self,key:&str)->io::Result<Member>{
        let e = self.entries.get(key).ok_or(io::ErrorKind::NotFound)?;
        if let Some(m)=e.verified {return Ok(m)}
        let m=e.member(&mut self.file,key)?;
        self.file.seek(SeekFrom::Start(m.start))?;
        let mut reader=BufReader::with_capacity(CHUNK,(&mut self.file).take(m.packed));
        let mut scratch=vec![0;CHUNK];
        let mut crc=0;
        let mut pending=Vec::new();
        if m.stored {
            loop {
                let n=reader.read(&mut scratch)?;
                if n==0 {break}
                crc=update_crc(crc,&scratch[..n]);
            }
        } else {
            let mut p=Point::new(m.start);
            let mut next=self.step;
            loop {
                let cap=(next-p.output).min(CHUNK as u64) as usize;
                let (n,end)=p.decode(&mut reader,&mut scratch[..cap])?;
                check(p.output<=e.size,"DEFLATE output overflow")?;
                crc=update_crc(crc,&scratch[..n]);
                if end {
                    check(p.input==m.packed && p.output==e.size,"DEFLATE size mismatch")?;
                    break;
                }
                if p.output==next {
                    if next<e.size {pending.push(p.clone());}
                    next+=self.step;
                }
            }
        }
        check(crc==e.crc,"AMZ CRC mismatch")?;
        self.unchanged()?;
        debug_assert!(self.points.len()+pending.len()<=LIMIT);
        self.points.extend(pending);
        #[cfg(compat_test)] {self.decoded+=e.size;}
        self.entries.get_mut(key).unwrap().verified=Some(m);
        Ok(m)
    }
    pub fn read(&mut self,key:&str,offset:u64,dst:&mut [u8])->io::Result<usize>{
        let size=self.size(key).ok_or(io::ErrorKind::NotFound)?;
        let n=size.saturating_sub(offset).min(dst.len() as u64) as usize;
        self.unchanged()?;
        if dst.is_empty() || (n==0 && size>0) {return Ok(0)}
        let m=self.verify(key)?;
        if n==0 {return Ok(0)}
        if m.stored {
            self.file.seek(SeekFrom::Start(m.start+offset))?;
            self.file.read_exact(&mut dst[..n])?;
        } else {
            let usable=|p:&Point|p.id==m.start && p.output<=offset;
            let restart=self.points.iter().rev().find(|p|usable(p));
            let mut p=match self.cursor.take() {
                Some(p) if usable(&p) && p.output>=restart.map_or(0,|r|r.output)=>p,
                _=>restart.cloned().unwrap_or_else(||Point::new(m.start)),
            };
            #[cfg(compat_test)]
            let begin=p.output;
            self.file.seek(SeekFrom::Start(m.start+p.input))?;
            let mut reader=BufReader::with_capacity(CHUNK,(&mut self.file).take(m.packed-p.input));
            let mut scratch=vec![0;CHUNK];
            let target=offset+n as u64;
            while p.output<target {
                let out=if p.output<offset {
                    &mut scratch[..(offset-p.output).min(CHUNK as u64) as usize]
                } else {&mut dst[(p.output-offset) as usize..n]};
                let (_,end)=p.decode(&mut reader,out)?;
                check(!end || p.output==size,"short DEFLATE read")?;
            }
            #[cfg(compat_test)] {self.decoded+=p.output-begin;}
            self.cursor=Some(p);
        }
        self.unchanged()?;
        Ok(n)
    }
}
