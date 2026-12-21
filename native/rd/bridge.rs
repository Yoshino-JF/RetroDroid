//! Offline bootstrap lab. The upstream scheduler, loader and import dispatcher are shared.
use crate::{Emu,hle,mem::{Memory,LIB_BASE,GUEST_SIZE,THUNK_BASE,THUNK_END},platform::{Platform,JValue}};
use std::{ffi::c_void,ptr::NonNull,time::Instant};
#[repr(C)]
struct Regs { r:[u32;16],s:[u32;64],cpsr:u32,fpscr:u32 }
extern "C" {
    fn rd_create_live(mem:*mut u8,size:u32,lo:u32,hi:u32)->*mut c_void;
    fn rd_destroy(cpu:*mut c_void);
    fn rd_run(cpu:*mut c_void,s:*mut Regs,ticks:u32)->i32;
    fn rd_ticks(cpu:*const c_void)->u64;
    #[cfg(any(rd_compare_probe,rd_short_compare))]
    fn rd_bind_compare(cpu:*mut c_void,slot:u32,kind:u32)->i32;
    #[cfg(rd_compare_probe)]
    fn rd_compare_count(cpu:*const c_void)->u64;
}
pub struct Engine { raw:NonNull<c_void>, calls:u32, slices:u32, entries:u32, pub preview:bool, frame_start:u64 }
impl Drop for Engine {
    fn drop(&mut self){
        #[cfg(all(rd_compare_probe,target_os="windows"))]
        eprintln!("COMPARE fast={}",self.compare_count());
        unsafe{rd_destroy(self.raw.as_ptr());}
    }
}
impl Engine {
    pub fn attach(emu:&mut Emu)->Result<Self,String>{
        Self::attach_from(emu,LIB_BASE)
    }
    pub fn attach_from(emu:&mut Emu,begin:u32)->Result<Self,String>{
        let end=(LIB_BASE+emu.lib.size+3)&!3;
        let memory=emu.mem.slice_mut(0,GUEST_SIZE).as_mut_ptr();
        let raw=NonNull::new(unsafe{rd_create_live(memory,GUEST_SIZE as u32,begin,end)})
            .ok_or("rd_create_live")?;
        let engine=Self{raw,calls:0,slices:0,entries:0,preview:false,frame_start:0};
        #[cfg(any(rd_compare_probe,rd_short_compare))]
        for i in 0..emu.hle.thunks.len() as u32 {
            let kind=match emu.hle.thunk_name(i){
                "strcmp"=>1,"strncmp"=>2,"strcasecmp"=>3,"strncasecmp"=>4,_=>continue,
            };
            if unsafe{rd_bind_compare(raw.as_ptr(),THUNK_BASE+4*i,kind)}!=1 {
                return Err("invalid compare import".into());
            }
        }
        Ok(engine)
    }
    #[cfg(rd_compare_probe)]
    pub fn compare_count(&self)->u64{unsafe{rd_compare_count(self.raw.as_ptr())}}
    pub fn begin_frame(&mut self,ticks:u64){
        self.entries=0;
        self.frame_start=ticks;
    }
    // Exercise the actual backend (x64 desktop or arm64 probe) before running guest code.
    #[cfg(rd_divide_probe)]
    pub fn check_quotient(&self,entry:u32,signed:bool)->Result<(),String>{
        let edge=[0,1,2,3,17,0x7fffffff,0x80000000,0x80000001,0xfffffffd,0xffffffff];
        for a in edge {for b in edge {for thumb in [0u32,1] {
            let answer=if b==0 {0} else if signed {(a as i32).wrapping_div(b as i32) as u32} else {a/b};
            let mut s=Regs{r:[0x5a5a5a5a;16],s:[0;64],cpsr:0xa0000010,fpscr:0};
            s.r[0]=a;s.r[1]=b;s.r[14]=crate::mem::RETURN_MAGIC|thumb;s.r[15]=entry;
            let saved=s.r;
            let rc=unsafe{rd_run(self.raw.as_ptr(),&mut s,32)};
            if rc!=5 || s.r[0]!=answer || s.r[1..15]!=saved[1..15] ||
               s.r[15]!=crate::mem::RETURN_MAGIC || s.cpsr!=(0xa0000010|(thumb<<5)){
                return Err(format!("division check signed={signed} a={a:x} b={b:x} thumb={thumb} rc={rc} result={:x} flags={:x}",s.r[0],s.cpsr))
            }
        }}}
        Ok(())
    }
}
pub fn step(emu:&mut Emu,budget:u64)->Result<(),String>{
    let engine=emu.native.as_mut().unwrap();
    let (max_ops,max_entries)=if engine.preview{(1_000_000_000,5_000_000)}else{(100_000_000,200_000)};
    if emu.icount.saturating_sub(engine.frame_start)>max_ops || engine.entries>=max_entries{return Err("execution limit".into())}
    engine.entries+=1;
    let c=&mut emu.cpu;
    let mut s=Regs{r:c.r,s:c.s,cpsr:c.cpsr()|c.extra_cpsr,fpscr:c.fpscr};
    s.r[15]=c.pc;
    let raw=engine.raw.as_ptr();
    let rc=unsafe{rd_run(raw,&mut s,budget.min(4096) as u32)};
    let used=unsafe{rd_ticks(raw)};
    match rc {
        1 if used>0=>engine.slices+=1,
        5=>if (THUNK_BASE..THUNK_END).contains(&s.r[15]){engine.calls+=1},
        _=>return Err(format!("CPU exit {rc} from {:08x} after {} ticks",c.pc,used))
    }
    emu.icount+=used.max(1);
    c.r=s.r;c.pc=c.r[15];c.s=s.s;c.fpscr=s.fpscr;
    c.set_nzcv(s.cpsr);c.q=s.cpsr&(1<<27)!=0;c.thumb=s.cpsr&32!=0;
    c.extra_cpsr=s.cpsr&0x060ffc00;
    Ok(())
}
struct Lab;
impl Platform for Lab {
    fn log(&mut self,_:&str){}
    fn now_ms(&mut self)->f64{0.}
    fn wall_time(&mut self)->f64{1700000000.}
    fn file_size(&mut self,_:&str)->Option<u64>{None}
    fn file_read(&mut self,_:&str,_:u64,_:&mut[u8])->usize{0}
    fn save_load(&mut self,_:&str)->Option<Vec<u8>>{None}
    fn save_store(&mut self,_:&str,_:&[u8]){}
    fn save_delete(&mut self,_:&str){}
    fn gl(&mut self,_:&mut Memory,_:u32,_:&[u32])->u32{0}
    fn java_call(&mut self,_:&str,_:&str,_:&str,_:&[JValue])->JValue{JValue::Int(0)}
}
#[derive(PartialEq,Debug)]
struct Outcome { inits:usize, crc:u32, adler:u32 }
fn boot(bytes:&[u8],jit:bool)->Result<(Outcome,String),String>{
    let mut e=Emu::new(bytes,Box::new(Lab))?;
    let t=Instant::now();
    if jit {e.native=Some(Engine::attach(&mut e)?);}
    let inits=e.lib.init_array.len();
    e.run_init_array().map_err(|s|format!("init_array {s}"))?;
    let env=e.hle.jni.env;
    let cls=e.hle.jni.new_obj(hle::jni::JObj::Class("Game".into()));
    let a=["US","GL_00","samsung_GT-I9000","2.3.3"].map(|v|e.hle.jni.new_string(v));
    let mut call=|name:&str,args:&[u32]|{
        let export=format!("Java_com_gameloft_android_GAND_GloftBPHP_ML_{name}");
        e.call_export(&export,args).map_err(|s|format!("{name} {s}"))
    };
    call("Game_nativeGetInfo",&[env,cls,a[0],a[1],a[2],a[3]])?;
    // Renderer/media startup requires a GL host and the data archive.
    // Exercise the loaded library on deterministic data with independent expected results.
    let p=e.hle.static_alloc(65536,16);
    for i in 0..65536u32{e.mem.w8(p+i,(i*37+i/251) as u8);}
    let hashes=|e:&mut Emu|->Result<(u32,u32),String>{
        Ok((e.call_export("crc32",&[0,p,65536])?,e.call_export("adler32",&[1,p,65536])?))
    };
    let (crc,adler)=hashes(&mut e)?;
    if (crc,adler)!=(0x9f7fead0,0xe756833d){return Err(format!("checksum {crc:x} {adler:x}"))}
    let cold=t.elapsed().as_micros();
    let warm=Instant::now();
    for _ in 0..8 {
        if hashes(&mut e)?!=(crc,adler){return Err("warm mismatch".into())}
    }
    let mut info=format!("cold {} us, warm {} us, {} ticks",cold,warm.elapsed().as_micros()/8,e.icount);
    if let Some(cpu)=&e.native{
        info+=&format!(", {} imports, {} slices",cpu.calls,cpu.slices);
        if cpu.calls==0 || cpu.slices==0{return Err("no import calls or resumptions".into())}
    }
    Ok((Outcome{inits,crc,adler},info))
}
fn check(bytes:&[u8])->Result<String,String>{
    let (a,old)=boot(bytes,false).map_err(|e|format!("interpreter: {e}"))?;
    let (b,new)=boot(bytes,true).map_err(|e|format!("Dynarmic: {e}"))?;
    if a!=b || a.inits==0 {return Err(format!("unexpected results {a:?} {b:?}"))}
    Ok(format!("PASS\ninit_array={}\nCRC32={:08x} Adler32={:08x}\nRust: {}\nJIT: {}",a.inits,a.crc,a.adler,old,new))
}
#[no_mangle]
pub unsafe extern "C" fn rd_bootstrap(ptr:*const u8,len:usize,out:*mut u8,cap:usize)->i32{
    if ptr.is_null() || len!=7931887 || out.is_null() || cap<2{return -1}
    let (rc,report)=match check(std::slice::from_raw_parts(ptr,len)){
        Ok(s)=>(0,s),Err(s)=>(1,format!("FAIL\n{s}"))
    };
    let n=report.len().min(cap-1);
    std::ptr::copy_nonoverlapping(report.as_ptr(),out,n);
    *out.add(n)=0;
    rc
}
