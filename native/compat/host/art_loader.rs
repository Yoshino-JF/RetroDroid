use crate::{mem::Memory,bundle::Runtime};
use std::{cell::Cell,path::Path,time::Instant,marker::PhantomData,rc::Rc};
#[path="art_warm.rs"] mod warm;
extern "C" {
    fn art_gl_begin(width:i32,height:i32,op:i32,wide:bool)->bool;
    fn art_gl_error()->*const std::ffi::c_char;
    fn art_gl_string(tag:u32)->*const std::ffi::c_char;
    fn art_gl_call(name:*const u8,len:usize,memory:*mut u8,args:*const u32)->u32;
    fn art_gl_reset();
    fn art_gl_end()->bool;
    fn art_scene_pass()->bool;
    fn art_audio_log(msg:*const u8,n:usize);
    fn art_pcm_open(id:u32,hz:i32,mask:i32,format:i32);
    fn art_pcm_control(id:u32,event:i32);
    fn art_pcm_write(id:u32,bytes:*const u8,count:usize)->u32;
    fn art_pcm_suspend();
    fn art_pcm_reset();
}
pub(crate) fn audio_log(s:&str){unsafe{art_audio_log(s.as_ptr(),s.len());}}
pub(crate) fn audio_open(id:u32,hz:i32,mask:i32,format:i32){
    unsafe{art_pcm_open(id,hz,mask,format);}
}
pub(crate) fn audio_control(id:u32,event:i32){
    unsafe{art_pcm_control(id,event);}
}
pub(crate) fn audio_write(id:u32,pcm:&[u8])->u64{
    unsafe{art_pcm_write(id,pcm.as_ptr(),pcm.len()) as u64}
}
pub(crate) fn gl_string(tag:u32)->String {
    let p=unsafe { art_gl_string(tag) };
    if p.is_null() {return String::new();}
    let mut s=unsafe {std::ffi::CStr::from_ptr(p)}.to_string_lossy().into_owned();
    if tag==0x1f03 {
        // Match the desktop adapter: legacy parsers expect a trailing separator.
        const ATC:&str="GL_AMD_compressed_ATC_texture";
        if !s.split_ascii_whitespace().any(|t| t==ATC){
            s.insert_str(0,"GL_AMD_compressed_ATC_texture ");
        } else if s.ends_with(ATC) {s.push(' ');}
    }
    s
}
pub(crate) fn gl(mem:&mut Memory, id:u32, args:&[u32]) -> u32 {
    let Some(&name)=crate::hle::gl::GL_FUNCS.get(id as usize) else {return u32::MAX;};
    let name=match name {
        "glGenFramebuffersOES"=>"glGenFramebuffers",
        "glBindFramebufferOES"=>"glBindFramebuffer",
        "glCheckFramebufferStatusOES"=>"glCheckFramebufferStatus",
        "glFramebufferTexture2DOES"=>"glFramebufferTexture2D",
        "glGenerateMipmapOES"=>"glGenerateMipmap",
        _=>name
    };
    let mut words=[0u32;12];
    if args.len()>words.len(){return u32::MAX;}
    words[..args.len()].copy_from_slice(args);
    let memory=mem.slice_mut(0,crate::mem::GUEST_SIZE).as_mut_ptr();
    unsafe {art_gl_call(name.as_ptr(),name.len(),memory,words.as_ptr())}
}
thread_local! {static ACTIVE:Cell<bool>=const{Cell::new(false)};}
// One guest per renderer thread. Never transfer its EGL or audio state.
pub(crate) struct Session(PhantomData<Rc<()>>);
impl Session {
    pub fn open(rt:&Runtime, images:&[&[u8]], cache:Option<&Path>)->Result<Self,String>{
        if ACTIVE.with(|v|v.replace(true)){return Err("host already active".into());}
        if let Some(root)=cache {warm::open(root,images,rt.warm_ranges());}
        Ok(Self(PhantomData))
    }
    pub fn pause(&mut self){
        unsafe{art_pcm_suspend();}
        warm::checkpoint();
    }
    // The caller owns the current EGL context and presents after success.
    pub fn render<T>(&mut self,rt:&mut Runtime,size:(i32,i32),op:i32,wide:bool,
                     dispatch:impl FnOnce(&mut Runtime)->Result<T,String>)->Result<T,String>{
        if !unsafe{art_gl_begin(size.0,size.1,op,wide)}{
            if op==16 {self.pause();}
            return Err("GLES begin failed".into());
        }
        let start=Instant::now();
        if op==13 {rt.begin_frame();warm::begin();}
        let result=dispatch(rt);
        let ok=unsafe{art_gl_end()};
        if op==13 && ok && result.is_ok() {
            // Service audio before spending any remaining frame budget on JIT.
            rt.service_audio()?;
            warm::finish(start,unsafe{art_scene_pass()});
        }
        if op==16 {self.pause();}
        let value=result?;
        if !ok {return Err(unsafe{std::ffi::CStr::from_ptr(art_gl_error())}.to_string_lossy().into_owned());}
        Ok(value)
    }
}
impl Drop for Session {
    fn drop(&mut self){
        warm::close();
        unsafe{art_pcm_reset();art_gl_reset();}
        ACTIVE.with(|v|v.set(false));
    }
}
