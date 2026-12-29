// Reproduce the 1.8.2 FMODAudioDevice output loop at guest frame boundaries.
// Device audio is separately opted in. Desktop capture never opens a device.
const FMOD_DEVICE:&str="org/fmod/FMODAudioDevice";
#[cfg(not(any(dt_queue_capture,dt_device_audio)))]
type PcmSink=std::fs::File;
#[cfg(dt_device_audio)]
mod speaker { include!("device-pcm.rs"); }
#[cfg(dt_device_audio)]
use speaker::PcmSink;
#[cfg(dt_queue_capture)]
mod capture { include!("pcm-capture.rs"); }
#[cfg(dt_queue_capture)]
use capture::PcmSink;
pub(crate) struct AudioProbe {
    device:u32, rate:u32, block:u32, origin:f64, samples:u64,
    pcm:PcmSink, signal:bool,
    #[cfg(dt_budget_pacing)]
    host_origin:std::time::Instant,
}
impl AudioProbe {
    pub(crate) fn has_signal(&self)->bool {self.signal}
    #[cfg(dt_queue_capture)]
    pub(crate) fn finish_capture(&mut self)->Result<(),String>{
        self.pcm.finish(self.samples).map_err(|e|format!("PCM queue: {e}"))
    }
}
impl Runtime {
    fn fmod_entry(&self, device:u32, name:&str, sig:&str)->Result<u32,String> {
        let j=&self.emu.hle.jni;
        let dex=self.emu.hle.dt_ctor.as_ref().and_then(|a|a.dex.as_ref()).ok_or("missing FMOD index")?;
        if self.phase!=Phase::Ready || !matches!(j.get(device),Some(hle::jni::JObj::Other(c)) if c==FMOD_DEVICE)
            || !dex.contains(&format!("M\t{FMOD_DEVICE}\t{name}\t{sig}\tinstance")) {
            return Err(format!("missing FMOD instance method {name}"));
        }
        let key=(FMOD_DEVICE.to_owned(),name.to_owned(),sig.to_owned());
        let pc=*self.emu.modules.methods.get(&key).ok_or("missing registered FMOD method")?;
        if !code(image(&self.emu,self.index("libunity.so")?),pc) {return Err("FMOD outside Unity".into());}
        Ok(pc)
    }
    fn fmod_call(&mut self, device:u32, name:&str, sig:&str, arg:Option<u32>)->Result<u32,String> {
        let pc=self.fmod_entry(device,name,sig)?;
        let mut args=vec![self.emu.hle.jni.env,device];
        args.extend(arg);
        self.emu.call(pc,&args).map_err(|err|format!("FMOD {name} {err}"))
    }
    pub(crate) fn start_audio_probe(&mut self)->Result<AudioProbe,String> {
        #[cfg(dt_session_capture)]
        let path={
            use std::sync::atomic::{AtomicU32,Ordering};
            static NEXT:AtomicU32=AtomicU32::new(0);
            let dir=std::env::var_os("DT_LAB_SESSION_PCM").ok_or("missing session capture directory")?;
            std::path::PathBuf::from(dir).join(format!("session-{}.pcm",NEXT.fetch_add(1,Ordering::Relaxed)))
        };
        #[cfg(not(any(dt_session_capture,dt_device_audio)))]
        let path="dt-output.pcm";
        #[cfg(not(dt_device_audio))]
        let pcm=std::fs::OpenOptions::new().write(true).create_new(true)
            .open(path).map_err(|err|format!("FMOD temporary sink {err}"))?;
        #[cfg(dt_device_audio)]
        let pcm=PcmSink::open()?;
        #[cfg(dt_queue_capture)]
        let pcm=PcmSink::start(pcm).map_err(|err|format!("PCM reader start: {err}"))?;
        let device=self.emu.hle.jni.new_obj(hle::jni::JObj::Other(FMOD_DEVICE.into()));
        let init=self.fmod_call(device,"fmodInitJni","()I",None)?;
        eprintln!("AUDIO init={init}");
        if init!=1 {return Err(format!("FMOD init failed {init}"));}
        Ok(AudioProbe{pcm,signal:false,device,rate:0,block:0,origin:0.,samples:0,
            #[cfg(dt_budget_pacing)]
            host_origin:std::time::Instant::now(),
        })
    }
    pub(crate) fn pump_audio(&mut self,s:&mut AudioProbe,index:u32)->Result<(),String> {
        #[cfg(dt_budget_pacing)]
        if self.emu.hle.dt_ctor.as_ref().unwrap().mix_worker.is_some() {
            return self.collect_mix(s,index);
        }
        let rate=self.fmod_call(s.device,"fmodGetInfo","(I)I",Some(0))?;
        if rate==0 && s.rate==0 {eprintln!("AUDIO pending index={index} rate={rate}");return Ok(());}
        if s.rate==0 {
            let block=self.fmod_call(s.device,"fmodGetInfo","(I)I",Some(1))?;
            let buffers=self.fmod_call(s.device,"fmodGetInfo","(I)I",Some(2))?;
            eprintln!("AUDIO ready index={index} rate={rate} block={block} buffers={buffers}");
            #[cfg(any(dt_queue_capture,dt_device_audio))]
            if (rate,block,buffers)!=(24000,512,4) {return Err("unsupported PCM queue format".into());}
            if !(8000..=192000).contains(&rate) || !(32..=8192).contains(&block) || !(1..=64).contains(&buffers) {
                return Err("invalid FMOD configuration".into());
            }
            let e=&mut self.emu;
            let obj=e.hle.jni.new_obj(hle::jni::JObj::Other("java/nio/DirectByteBuffer".into()));
            let base=e.hle.heap.malloc(&mut e.mem,block*4+32);
            if base==0 {return Err("FMOD allocation failed".into());}
            e.mem.slice_mut(base,(block*4+32) as usize).fill(0xa5);
            e.hle.dt_ctor.as_mut().unwrap().audio_direct=Some((obj,base+16,block*4));
            s.rate=rate;s.block=block;s.origin=e.plat.now_ms();
        }
        if rate!=s.rate {return Err("unstable FMOD rate".into());}
        let (obj,ptr,bytes)=self.emu.hle.dt_ctor.as_ref().unwrap().audio_direct.unwrap();
        // Offline only. Cold asset loading can consume ~8 s of virtual time
        // in one nativeRender. Drain whole DSP blocks up to the frame clock.
        let due=((self.emu.plat.now_ms()-s.origin)*rate as f64/1000.) as u64;
        eprintln!("AUDIO clock index={index} ms={:.6} due={due}",self.emu.plat.now_ms());
        if due>rate as u64*600 {return Err("FMOD capture exceeds ten minutes".into());}
        if due>s.samples+rate as u64*12 {return Err("FMOD clock gap".into());}
        while s.samples<=due {
            let ready=self.fmod_call(s.device,"fmodGetInfo","(I)I",Some(3))?;
            if ready!=1 {return Err(format!("FMOD inactive {ready}"));}
            self.emu.mem.slice_mut(ptr,bytes as usize).fill(0);
            let rc=self.fmod_call(s.device,"fmodProcess","(Ljava/nio/ByteBuffer;)I",Some(obj))?;
            if rc!=0 {return Err(format!("FMOD process failed {rc}"));}
            let mem=&self.emu.mem;
            if mem.slice(ptr-16,16)!=[0xa5;16] || mem.slice(ptr+bytes,16)!=[0xa5;16] {return Err("FMOD buffer guard".into());}
            let pcm=mem.slice(ptr,bytes as usize);
            let peak=pcm.chunks_exact(2).map(|v|i16::from_le_bytes([v[0],v[1]]).unsigned_abs()).max().unwrap();
            #[cfg(not(any(dt_queue_capture,dt_device_audio)))]
            use std::io::Write;
            s.pcm.write_all(pcm).map_err(|err|format!("FMOD PCM write {err}"))?;
            s.signal|=peak>0;
            s.samples+=s.block as u64;
            #[cfg(dt_budget_pacing)]
            eprintln!("PCMOUT source=pump samples={} guestMs={:.6} hostUs={}",
                      s.samples,self.emu.plat.now_ms(),s.host_origin.elapsed().as_micros());
            eprintln!("AUDIO mix index={index} rc={rc} peak={peak} samples={} due={due}",s.samples);
        }
        #[cfg(dt_device_audio)]
        if index==1 {self.begin_mix_worker(s,None)?;}
        #[cfg(all(dt_budget_pacing,not(dt_device_audio)))]
        if (index==300 && std::env::var("DT_LAB_MIX_WORKER").as_deref()==Ok("1")) ||
           (index==1 && match std::env::var("DT_LAB_MIX_STARTUP").as_deref() {
               Ok("1"|"play"|"paced-move")=>true,
               Ok("session")=>cfg!(dt_session_capture),
               _=>false,
           }) {
            self.begin_mix_worker(s,None)?;
        }
        Ok(())
    }
}
