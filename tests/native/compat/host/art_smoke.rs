use crate::{bundle::Linked, direct::Roots, mem::Memory, platform::{Platform, JValue}};
use std::ffi::c_void;

extern "C" {
    fn art_bytes(ctx: *mut c_void, dst: *mut u8, cap: u32) -> i32;
}

// Only a synchronous, fixed callback. No Java object handles enter guest memory.
struct Host(*mut c_void);
impl Platform for Host {
    fn log(&mut self, _: &str) {}
    fn now_ms(&mut self) -> f64 { 0.0 }
    fn wall_time(&mut self) -> f64 { 0.0 }
    fn file_size(&mut self, _: &str) -> Option<u64> { None }
    fn file_read(&mut self, _: &str, _: u64, _: &mut [u8]) -> usize { 0 }
    fn save_load(&mut self, _: &str) -> Option<Vec<u8>> { None }
    fn save_store(&mut self, _: &str, _: &[u8]) {}
    fn save_delete(&mut self, _: &str) {}
    #[cfg(art_loader)]
    fn gl(&mut self,mem:&mut Memory,id:u32,args:&[u32])->u32{crate::art_loader::gl(mem,id,args)}
    #[cfg(not(art_loader))]
    fn gl(&mut self, _: &mut Memory, _: u32, _: &[u32]) -> u32 { 0 }
    fn java_call(&mut self, class: &str, name: &str, sig: &str, args: &[JValue]) -> JValue {
        if (class, name, sig) != ("lab/fixture/Payload", "bytes", "()[B") || !args.is_empty() {
            return JValue::Object(0);
        }
        let mut buf = [0u8; 64];
        let n = unsafe { art_bytes(self.0, buf.as_mut_ptr(), buf.len() as u32) };
        match buf.get(..n as usize) {
            Some(bytes) => JValue::Bytes(bytes.to_vec()),
            None => JValue::Object(0),
        }
    }
}

fn run(ctx: *mut c_void, seed: i32, thumb: bool, frame: bool) -> Result<i32, String> {
    let image: &[u8] = if thumb { include_bytes!("guest-thumb.so") } else { include_bytes!("guest-arm.so") };
    let roots = Roots::new("lab.fixture", "/sdcard/synthetic/")?;
    let mut rt = Linked::link(&[image])?.attach(roots, Box::new(Host(ctx)), cfg!(art_jit))?;
    #[cfg(art_loader)]
    let mut session=crate::art_loader::Session::open(&rt,&[image],None)?;
    rt.start(&["libartguest.so"])?;
    let probe=|rt:&mut crate::bundle::Runtime|rt.call_static_ints("lab/fixture/Payload", "probe", "(I)I", &[seed]);
    #[cfg(art_loader)]
    let value=if frame {session.render(&mut rt,(640,480),13,false,probe)?} else {probe(&mut rt)?};
    #[cfg(not(art_loader))]
    let value=if frame {return Err("No desktop EGL fixture".into());} else {probe(&mut rt)?};
    rt.shutdown()?;
    value.ok_or_else(|| "native method missing".into())
}

#[no_mangle]
pub unsafe extern "C" fn art_run(ctx: *mut c_void, seed: i32, thumb: u8, frame: u8, err: *mut u8, cap: usize) -> i32 {
    match run(ctx, seed, thumb != 0, frame != 0) {
        Ok(value) => value,
        Err(message) => {
            let len = message.len().min(cap.saturating_sub(1));
            std::ptr::copy_nonoverlapping(message.as_ptr(), err, len);
            0
        }
    }
}
