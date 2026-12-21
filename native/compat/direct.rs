//! Offline core for reviewed 32-bit ARM shared libraries. Not an APK sandbox.
//! The game adapter owns initialization order, JNI arguments and the Platform.
use crate::{bridge::Engine, mem::{LIB_BASE, STATIC_BASE}, platform::Platform, Emu};
use crate::hle::{Flow,HleFn};
use std::collections::HashMap;
#[path = "bionic.rs"]
mod bionic;

// ARM base procedure call standard. Operands use pairs of core registers.
// __aeabi_d2iz follows the NDK r29 ARM compiler-rt __fixdfsi implementation.
// It truncates the unsigned magnitude, applying the sign modulo 2^32.
// Exponents >= 32 (including infinity and NaN) select a signed endpoint.
fn d2iz(v:f64)->u32 {
    let negative=v.is_sign_negative();
    let magnitude=v.abs();
    if !magnitude.is_finite() || magnitude>=4294967296.0 {
        return if negative {i32::MIN as u32} else {i32::MAX as u32};
    }
    let n=magnitude as u32;
    if negative {n.wrapping_neg()} else {n}
}

pub(crate) fn register(r:&mut HashMap<&'static str,HleFn>){
    bionic::register(r);
    // ARM EABI scalar helpers, using the existing emulator register accessors.
    macro_rules! bin {
        ($name:literal, $arg:ident, $second:literal, $op:tt, $ret:ident) => {
            r.insert(concat!("__aeabi_",$name),|e|{
                e.$ret(e.$arg(0) $op e.$arg($second));Flow::Ret
            });
        };
    }
    macro_rules! compare {
        ($name:literal, $op:tt) => {
            r.insert(concat!("__aeabi_fcmp",$name),|e|{
                e.ret((e.arg_f32(0) $op e.arg_f32(1)) as u32);Flow::Ret
            });
            r.insert(concat!("__aeabi_dcmp",$name),|e|{
                e.ret((e.arg_f64(0) $op e.arg_f64(2)) as u32);Flow::Ret
            });
        };
    }
    compare!("eq",==); compare!("ge",>=); compare!("gt",>);
    compare!("le",<=); compare!("lt",<);
    bin!("fadd",arg_f32,1,+,ret_f32); bin!("fsub",arg_f32,1,-,ret_f32);
    bin!("fmul",arg_f32,1,*,ret_f32); bin!("fdiv",arg_f32,1,/,ret_f32);
    bin!("dadd",arg_f64,2,+,ret_f64); bin!("dsub",arg_f64,2,-,ret_f64);
    bin!("dmul",arg_f64,2,*,ret_f64); bin!("ddiv",arg_f64,2,/,ret_f64);
    r.insert("__aeabi_lmul",|e|{e.ret64(e.arg64(0).wrapping_mul(e.arg64(2)));Flow::Ret});
    r.insert("__aeabi_f2d",|e|{e.ret_f64(e.arg_f32(0) as f64);Flow::Ret});
    r.insert("__aeabi_d2f",|e|{e.ret_f32(e.arg_f64(0) as f32);Flow::Ret});
    r.insert("__aeabi_i2f",|e|{e.ret_f32(e.arg(0) as i32 as f32);Flow::Ret});
    r.insert("__aeabi_ui2f",|e|{e.ret_f32(e.arg(0) as f32);Flow::Ret});
    r.insert("__aeabi_ui2d",|e|{e.ret_f64(e.arg(0) as f64);Flow::Ret});
    r.insert("__aeabi_i2d",|e|{e.ret_f64(e.arg(0) as i32 as f64);Flow::Ret});
    r.insert("__aeabi_f2iz",|e|{
        let v=e.arg_f32(0).trunc() as f64;
        if !(i32::MIN as f64..=i32::MAX as f64).contains(&v){return Flow::Fault("f2iz range".into())}
        e.ret(v as i32 as u32);Flow::Ret
    });
    r.insert("__aeabi_d2uiz",|e|{
        let v=e.arg_f64(0).trunc();
        if !(0.0..=u32::MAX as f64).contains(&v){return Flow::Fault("d2uiz range".into())}
        e.ret(v as u32);Flow::Ret
    });
    r.insert("__aeabi_d2iz",|e|{
        e.ret(d2iz(e.arg_f64(0)));Flow::Ret
    });
    r.insert("__aeabi_d2lz",|e|{
        let v=e.arg_f64(0).trunc();
        let min=i64::MIN as f64;
        if !(min..-min).contains(&v){return Flow::Fault("d2lz range".into())}
        e.ret64(v as i64 as u64);Flow::Ret
    });
}

#[derive(Clone)]
pub struct Roots {
    pub(crate) app: String,
    pub(crate) data: String,
}
impl Default for Roots {
    fn default() -> Self {
        Self { app: "/data/data/invalid/".into(), data: "/invalid-data/".into() }
    }
}
impl Roots {
    pub(crate) fn check_host(&self,host:&dyn Platform)->Result<(),String>{
        if let Some((app,data))=host.storage_roots(){
            if app!=self.app || data!=self.data {return Err("mounted roots do not match runtime".into());}
        }
        Ok(())
    }
    pub fn new(package: &str, data: &str) -> Result<Self, String> {
        if !package.split('.').all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b==b'_'))
            || !data.starts_with('/') || !data.ends_with('/') || data.contains(['\\','\0'])
            || data.trim_matches('/').split('/').any(|c| matches!(c,""|"."|"..")) || data.contains("//") {
            return Err("invalid guest roots".into());
        }
        let app=format!("/data/data/{package}/");
        if app.starts_with(data) || data.starts_with(&app) {return Err("guest roots overlap".into())}
        Ok(Self {app, data:data.into()})
    }
}
pub(crate) fn check_segment(base:u32, va:u32, size:u32, bytes:usize)->Result<(),String>{
    if base<LIB_BASE || base & 4095 != 0 || bytes>size as usize ||
       u64::from(base)+u64::from(va)+u64::from(size)>u64::from(STATIC_BASE) {
        return Err(format!("PT_LOAD outside guest library window: {va:x}+{size:x}"));
    }
    Ok(())
}

pub struct Direct { pub emu: Emu }
pub(crate) fn check_elf(bytes: &[u8]) -> Result<(), String> {
    if bytes.len()<52 || &bytes[..7]!=b"\x7fELF\x01\x01\x01" || bytes[16..20]!=[3,0,40,0] {
        return Err("expected ARM32 little-endian ET_DYN".into());
    }
    Ok(())
}
impl Direct {
    // Never infer a game entry point or run constructors on load.
    pub fn load(bytes:&[u8], roots:Roots, host:Box<dyn Platform>, jit:bool)->Result<Self,String>{
        check_elf(bytes)?;
        roots.check_host(host.as_ref())?;
        let mut emu=Emu::new(bytes,host)?;
        if !emu.hle.missing.is_empty() {
            emu.hle.missing.sort();emu.hle.missing.dedup();
            return Err(format!("unregistered imports: {}",emu.hle.missing.join(", ")));
        }
        emu.hle.vfs.roots=roots;
        if jit {emu.native=Some(Engine::attach(&mut emu)?);}
        Ok(Self{emu})
    }
    pub fn begin_frame(&mut self){
        if let Some(cpu)=self.emu.native.as_mut(){cpu.begin_frame(self.emu.icount);}
    }
    pub fn checkpoint(&mut self)->Result<(),String>{ self.emu.checkpoint() }
}
