#[cfg(compat_gles)]
struct Pbuffer { raw:*mut std::ffi::c_void, width:usize, height:usize }
#[cfg(compat_gles)]
extern "C" {
    fn compat_open(width:i32,height:i32)->*mut std::ffi::c_void;
    fn compat_drop(ctx:*mut std::ffi::c_void);
    fn compat_pixels(ctx:*mut std::ffi::c_void,out:*mut u8,len:usize)->i32;
    fn preview_gl(ctx:*mut std::ffi::c_void,name:*const u8,n:usize,mem:*mut u8,args:*const u32)->u32;
}
#[cfg(compat_gles)]
impl Pbuffer {
    fn new(w:u32,h:u32)->Self{
        let raw=unsafe{compat_open(w as i32,h as i32)};
        assert!(!raw.is_null(),"offscreen EGL initialization failed");
        Self{raw,width:w as usize,height:h as usize}
    }
    fn call(&mut self,mem:&mut Memory,name:&str,args:&[u32])->u32{
        let mut words=[0u32;12];
        words[..args.len()].copy_from_slice(args);
        let base=mem.slice_mut(0,crate::mem::GUEST_SIZE).as_mut_ptr();
        unsafe{preview_gl(self.raw,name.as_ptr(),name.len(),base,words.as_ptr())}
    }
    fn pixels(&self)->Vec<u8>{
        let mut data=vec![0;self.width*self.height*4];
        assert_eq!(unsafe{compat_pixels(self.raw,data.as_mut_ptr(),data.len())},1);
        let pixel=|x:usize,y:usize|&data[(y*self.width+x)*4..][..4];
        let center=pixel(self.width/2,self.height/2);
        let lower=pixel(self.width*9/10,self.height/14);
        let upper=pixel(self.width/10,self.height*13/14);
        assert!(center[0]>170 && center[1]>210 && center[2]>220,"center {center:?}");
        assert!(lower[0]<60 && lower[1]>205 && lower[2]>160,"lower {lower:?}");
        assert!(upper[0]>225 && upper[1]<155 && upper[2]<80,"upper {upper:?}");
        assert!(data.chunks_exact(4).all(|c|c[3]==255));
        data
    }
}
#[cfg(compat_gles)]
impl Drop for Pbuffer {
    fn drop(&mut self){unsafe{compat_drop(self.raw)}}
}

fn activity_cases() {
    use crate::{activity::{Activity,Event},bundle::Linked,storage::{Mounted,Pack}};
    use std::{fs,path::PathBuf,time::{SystemTime,UNIX_EPOCH}};
    let stamp=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let root=PathBuf::from(format!("activity-{stamp}"));
    fs::create_dir(&root).unwrap();
    let shader=include_bytes!("test.frag");
    let index=root.join("ranges.tsv");
    let payload=root.join("sample.bin");
    fs::write(&index,format!("test.frag\t{}\t0\t{}\t0\n",shader.len(),shader.len())).unwrap();
    fs::write(&payload,shader).unwrap();
    let roots=Roots::new("org.synthetic.surface","/sdcard/synthetic/").unwrap();
    #[cfg(compat_gles)]
    let mut reference:Option<Vec<u8>>=None;
    let mut retired=None;
    for (mode,jit) in [("arm",false),("arm",true),("thumb",false),("thumb",true)] {
        let lib=fs::read(format!("surface-{mode}.so")).unwrap();
        let seen=Rc::new(Seen::default());
        let user=format!("{mode}-{jit}");
        let assets=||->crate::storage::Assets {
            if jit {crate::storage::amz::Amz::open("roundtrip.amz".as_ref()).unwrap().into()}
            else {Pack::open(&index,&payload).unwrap().into()}
        };
        let mount=||Mounted::open(&roots,assets(),&root,&user,
            Box::new(Host(seen.clone()))).unwrap();
        let runtime=Linked::link(&[&lib]).unwrap().attach(roots.clone(),Box::new(mount()),jit).unwrap();
        let events=std::cell::RefCell::new(Vec::new());
        let mut activity=Activity::create(runtime,&["libsurface.so"],|rt,event|{
            let args=match event {
                Event::Create=>[1,0,0], Event::Resume=>[2,0,0],
                Event::Pause=>[3,0,0], Event::Destroy=>[4,0,0],
                Event::SurfaceCreated(_)=>[5,0,0],
                Event::SurfaceChanged(_,w,h)=>{
                    #[cfg(compat_gles)] {
                        seen.surface.borrow_mut().take();
                        *seen.surface.borrow_mut()=Some(Pbuffer::new(w,h));
                    }
                    [6,w as i32,h as i32]
                },
                Event::SurfaceDestroyed(_)=>[7,0,0],
                Event::Frame(_)=>[8,0,0],
            };
            events.borrow_mut().push(args[0]);
            let result=rt.call_static_ints("demo/Surface","event","(III)I",&args)?;
            if result!=Some(0){return Err(format!("surface.c line {result:?}"));}
            #[cfg(compat_gles)]
            match event {
                Event::SurfaceDestroyed(_)=>{seen.surface.borrow_mut().take();}
                Event::Frame(_)=>{
                    let current=seen.surface.borrow();
                    let gl=current.as_ref().unwrap();
                    let pixels=gl.pixels();
                    if gl.width==320 {
                        if let Some(expected)=&reference {assert!(pixels==*expected,"frame mismatch {user}");}
                        else {fs::write(root.join("first.rgba"),&pixels).unwrap();reference=Some(pixels);}
                    }
                }
                _=>{}
            }
            Ok(())
        }).unwrap();
        let a=activity.surface_created().unwrap();
        assert!(activity.surface_created().is_err());
        assert!(!activity.frame(a).unwrap());
        assert!(activity.surface_changed(a,0,180).is_err());
        assert!(activity.surface_changed(a,320,180).unwrap());
        assert!(!activity.frame(a).unwrap());
        activity.resume().unwrap();
        activity.resume().unwrap();
        if let Some(dead)=retired {assert!(!activity.frame(dead).unwrap());}
        assert!(activity.frame(a).unwrap());
        activity.pause().unwrap();
        activity.pause().unwrap();
        assert!(!activity.frame(a).unwrap());
        activity.resume().unwrap();
        assert!(activity.frame(a).unwrap());
        assert!(activity.surface_destroyed(a).unwrap());
        assert!(!activity.frame(a).unwrap());
        let b=activity.surface_created().unwrap();
        assert!(!activity.surface_destroyed(a).unwrap());
        assert!(!activity.surface_changed(a,1,1).unwrap());
        assert!(!activity.frame(b).unwrap());
        assert!(activity.surface_changed(b,160,90).unwrap());
        assert!(activity.frame(b).unwrap());
        assert!(activity.surface_changed(b,320,180).unwrap());
        assert!(activity.surface_changed(b,320,180).unwrap());
        assert!(activity.frame(b).unwrap());
        activity.destroy().unwrap();
        activity.destroy().unwrap();
        assert!(activity.resume().is_err());
        assert!(activity.frame(b).is_err());
        retired=Some(b);
        drop(activity);
        assert_eq!(*events.borrow(),[1,5,6,2,8,3,2,8,7,5,6,8,6,8,3,7,4]);
        let mut restored=mount();
        assert_eq!(restored.restored(),3);
        assert_eq!(restored.save_load("app/events").unwrap(),b"ppd");
        println!("PASS activity {mode} jit={jit} frames=4 pause/resize/recreate stale-event rejection checkpoints=3 GLES={}",cfg!(compat_gles));
    }
    #[cfg(compat_gles)]
    println!("PASS GLES 12 identical 320x180 RGBA frames + 4 resized 160x90 frames. Capture {}",root.join("first.rgba").display());

    // Resume before a surface, and a save failure that must halt the activity.
    let lib=fs::read("surface-thumb.so").unwrap();
    let mut mounted=Mounted::open(&roots,Pack::open(&index,&payload).unwrap(),&root,"quota",
        Box::new(Host(Rc::new(Seen::default())))).unwrap();
    mounted.save_store("app/large",&vec![1;1<<20]);
    let rt=Linked::link(&[&lib]).unwrap().attach(roots,Box::new(mounted),false).unwrap();
    let mut failed=Activity::create(rt,&["libsurface.so"],|_,_|Ok(())).unwrap();
    failed.resume().unwrap();
    let id=failed.surface_created().unwrap();
    assert!(!failed.frame(id).unwrap());
    assert!(failed.pause().unwrap_err().contains("save too large"));
    assert!(failed.resume().is_err() && failed.frame(id).is_err());
    println!("PASS activity stops after checkpoint failure");
}
