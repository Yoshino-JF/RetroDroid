// Bionic ILP32 z_stream. Only virtual guest buffers cross this boundary.
use miniz_oxide::{inflate::stream::{inflate,InflateState},DataFormat,MZFlush,MZStatus,MZError};

struct DtStream {
    state:Box<InflateState>,
    raw:bool,
    token:u32,
    free:u32,
    opaque:u32,
}
struct DtZCallback { z:u32, lr:u32, sp:u32, init:Option<(bool,u32,u32)> }

// Simultaneous raw ZIP streams exceed 64 during the first level load.
// Reserve no pool up front. Bound live decoder storage separately from
// guest memory, including streams waiting for a guest allocator callback.
const DT_DECODER_BYTES:usize=std::mem::size_of::<InflateState>();
const DT_STREAM_LIMIT:usize=(32<<20)/DT_DECODER_BYTES;

pub(crate) fn dt_report_streams(e:&Emu,index:u32) {
    let env=&e.hle.dt_env;
    if index%30==0 || env.streams.len()>=64 {
        eprintln!("FRAME streams index={index} live={} peak={} peakBytes={}",
            env.streams.len(),env.z_peak,env.z_peak*DT_DECODER_BYTES);
    }
}

fn zret(e:&mut Emu,rc:i32)->Flow {
    // A malformed stream must report a real zlib error. Bound only the
    // diagnostic loop if the guest repeatedly retries the same failure.
    if e.hle.dt_ctor.is_some() {
        let z=e.arg(0);
        if matches!(rc,-4..=-2) && zvalid(z,56) {
            let token=e.mem.r32(z+28);
            let env=&mut e.hle.dt_env;
            let count=match env.z_failure {
                Some((p,r,n)) if p==z && r==rc=>n+1,
                _=>1,
            };
            env.z_failure=Some((z,rc,count));
            if count==1 {
                let owner=env.streams.iter().find(|(_,s)|s.token==token).map(|(&p,_)|p);
                let expected=env.streams.get(&z).map(|s|s.token);
                eprintln!("UNITY zfail rc={rc} z={z:#x} token={token:#x} expected={expected:x?} owner={owner:x?} active={} in={:#x}/{} out={:#x}/{} lr={:#x}",
                    env.streams.len(),e.mem.r32(z),e.mem.r32(z+4),e.mem.r32(z+12),e.mem.r32(z+16),e.cpu.r[14]);
            }
            if count>=32 {return Flow::Fault(format!("repeated zlib failure rc={rc} z={z:#x} count={count}"));}
        } else {e.hle.dt_env.z_failure=None;}
    }
    e.ret(rc as u32);
    Flow::Ret
}
fn dt_crc32(e:&mut Emu)->Flow {
    let (crc,p,n)=(e.arg(0),e.arg(1),e.arg(2));
    if p==0 {return zret(e,0);}
    if !zvalid(p,n) || n>16<<20 {return Flow::Fault("invalid CRC buffer".into());}
    let mut v=!crc;
    for &byte in e.mem.slice(p,n as usize) {
        v^=byte as u32;
        for _ in 0..8 {v=(v>>1) ^ (0xedb88320 & 0u32.wrapping_sub(v&1));}
    }
    zret(e,!v as i32)
}
fn zvalid(p:u32,n:u32)->bool {
    p>=4096 && (p as u64+n as u64)<=crate::mem::GUEST_SIZE as u64
}
fn zstate(raw:bool)->Box<InflateState>{
    InflateState::new_boxed(if raw {DataFormat::Raw} else {DataFormat::Zlib})
}
fn zclear(e:&mut Emu,z:u32,raw:bool){
    for off in [8,20,24] {e.mem.w32(z+off,0);}
    e.mem.w32(z+44,2);
    e.mem.w32(z+48,u32::from(!raw));
}
fn zbind(e:&mut Emu,z:u32,token:u32,raw:bool,free:u32,opaque:u32)->Flow {
    if !zvalid(token,16) {return zret(e,-4);}
    zclear(e,z,raw);
    e.mem.w32(z+28,token);
    e.hle.dt_env.streams.insert(z,DtStream{state:zstate(raw),raw,token,free,opaque});
    let env=&mut e.hle.dt_env;
    if env.streams.len()>env.z_peak {
        env.z_peak=env.streams.len();
        if e.hle.dt_ctor.is_some() && (env.z_peak.is_power_of_two() || env.z_peak==65) {
            eprintln!("UNITY streams peak={} limit={DT_STREAM_LIMIT} bytesEach={DT_DECODER_BYTES}",env.z_peak);
        }
    }
    if e.hle.dt_ctor.is_some(){eprintln!("UNITY inflate init raw={raw} callback={}",free!=0);}
    zret(e,0)
}
fn zcallback(e:&mut Emu,z:u32,func:u32,args:&[u32],init:Option<(bool,u32,u32)>)->Flow {
    let tid=e.hle.threads.cur_tid();
    if e.hle.dt_env.z_pending.contains_key(&tid) {
        return Flow::Fault("recursive zlib allocator".into());
    }
    e.hle.dt_env.z_pending.insert(tid,DtZCallback{z,lr:e.cpu.r[14],sp:e.cpu.r[13],init});
    let ret=e.hle.thunk_fn("$dt.zreturn",zreturn);
    e.setup_call(func,args,ret);
    Flow::Jump
}
fn zreturn(e:&mut Emu)->Flow {
    let Some(c)=e.hle.dt_env.z_pending.remove(&e.hle.threads.cur_tid()) else {
        return Flow::Fault("unexpected zlib callback".into());
    };
    e.cpu.r[14]=c.lr;
    e.cpu.r[13]=c.sp;
    if let Some((raw,free,opaque))=c.init {
        return zbind(e,c.z,e.cpu.r[0],raw,free,opaque);
    }
    zret(e,0)
}
fn dt_zinit(e:&mut Emu,with_bits:bool)->Flow {
    let z=e.arg(0);
    let i=if with_bits {2} else {1};
    let ver=e.arg(i);
    if !zvalid(ver,1) || e.mem.r8(ver)!=b'1' || e.arg(i+1)!=56 {return zret(e,-6);}
    if !zvalid(z,56) || e.hle.dt_env.streams.contains_key(&z) {return zret(e,-2);}
    let env=&e.hle.dt_env;
    let pending=env.z_pending.values().filter(|c|c.init.is_some()).count();
    if env.streams.len()+pending>=DT_STREAM_LIMIT {return zret(e,-4);}
    let bits=if with_bits {e.arg(1) as i32} else {15};
    if !matches!(bits,15|-15) {return zret(e,-2);}
    let (alloc,free,opaque)=(e.mem.r32(z+32),e.mem.r32(z+36),e.mem.r32(z+40));
    if alloc==0 && free==0 {
        let p=e.hle.heap.malloc(&mut e.mem,16);
        return zbind(e,z,p,bits<0,0,0);
    }
    if [alloc,free].iter().any(|&p|p<crate::mem::THUNK_BASE || !zvalid(p,1) || p&3==2) {
        return zret(e,-2);
    }
    zcallback(e,z,alloc,&[opaque,1,16],Some((bits<0,free,opaque)))
}
fn dt_zreset(e:&mut Emu)->Flow {
    let z=e.arg(0);
    let Some(s)=e.hle.dt_env.streams.get_mut(&z) else {return zret(e,-2);};
    if e.mem.r32(z+28)!=s.token {return zret(e,-2);}
    let raw=s.raw;
    s.state=zstate(raw);
    zclear(e,z,raw);
    zret(e,0)
}
fn dt_zend(e:&mut Emu)->Flow {
    let z=e.arg(0);
    if !e.hle.dt_env.streams.get(&z).is_some_and(|s|s.token==e.mem.r32(z+28)) {return zret(e,-2);}
    let s=e.hle.dt_env.streams.remove(&z).unwrap();
    e.mem.w32(z+28,0);
    if s.free!=0 {return zcallback(e,z,s.free,&[s.opaque,s.token],None);}
    e.hle.heap.free(&mut e.mem,s.token);
    zret(e,0)
}
fn dt_inflate(e:&mut Emu)->Flow {
    let (z,flush)=(e.arg(0),e.arg(1));
    if e.hle.dt_ctor.is_some() && zvalid(z,56) && e.mem.r32(z+8)==0 {
        eprintln!("UNITY inflate first flush={flush} availIn={} availOut={}",e.mem.r32(z+4),e.mem.r32(z+16));
    }
    let Some(s)=e.hle.dt_env.streams.get_mut(&z) else {return zret(e,-2);};
    if s.token!=e.mem.r32(z+28) {return zret(e,-2);}
    // libpng uses Z_PARTIAL_FLUSH (1). For inflate, both partial and
    // sync flush expose all available decompressed output without finishing.
    let mode=match flush {0=>MZFlush::None,1|2=>MZFlush::Sync,4=>MZFlush::Finish,_=>return zret(e,-2)};
    let (src,n,dst,m)=(e.mem.r32(z),e.mem.r32(z+4),e.mem.r32(z+12),e.mem.r32(z+16));
    if (n>0 && !zvalid(src,n)) || !zvalid(dst,m) {return zret(e,-2);}
    if m==0 {return zret(e,-5);}
    if m>8<<20 {return Flow::Fault("inflate output exceeds probe bound".into());}
    let input=if n==0 {&[][..]} else {e.mem.slice(src,n as usize)};
    let mut data=vec![0;m as usize];
    let result=inflate(&mut s.state,input,&mut data,mode);
    let (used,written)=(result.bytes_consumed as u32,result.bytes_written as u32);
    let bytes=&data[..written as usize];
    e.mem.write_bytes(dst,bytes);
    for (off,val) in [(0,src+used),(4,n-used),(8,e.mem.r32(z+8).wrapping_add(used)),
        (12,dst+written),(16,m-written),(20,e.mem.r32(z+20).wrapping_add(written))] {e.mem.w32(z+off,val);}
    if !s.raw {
        let sum=e.mem.r32(z+48);
        let (mut a,mut b)=(sum&65535,sum>>16);
        for &byte in bytes {a=(a+byte as u32)%65521;b=(b+a)%65521;}
        e.mem.w32(z+48,a|(b<<16));
    }
    let rc=match result.status {
        Ok(MZStatus::StreamEnd)=>1,Ok(MZStatus::Ok)=>0,Ok(MZStatus::NeedDict)=>2,
        Err(MZError::Buf)=>-5,Err(MZError::Data)=>-3,_=>-2,
    };
    if e.hle.dt_ctor.is_some() && rc!=0 {
        eprintln!("UNITY inflate rc={rc} in={} out={} adler={:08x}",e.mem.r32(z+8),e.mem.r32(z+20),e.mem.r32(z+48));
    }
    zret(e,rc)
}
