#[cfg(compat_gles)]
struct Pbuffer { raw:*mut std::ffi::c_void, width:usize, height:usize, query_error:u32 }
#[cfg(compat_gles)]
extern "C" {
    fn compat_open(width:i32,height:i32)->*mut std::ffi::c_void;
    fn compat_drop(ctx:*mut std::ffi::c_void);
    fn compat_shader_object(op:u32,id:u32,result:*mut u32)->u32;
    fn compat_shader_query(op:u32,id:u32,param:u32,key:*const u8,out:*mut u8,bytes:*mut u32)->u32;
    fn compat_shader_log(op:u32,id:u32,out:*mut u8,capacity:u32,bytes:*mut u32)->u32;
    fn compat_read_buffer(target:u32,dst:*mut u8,len:u32)->u32;
    fn compat_pack_alignment()->u32;
    fn compat_read_rgba(x:i32,y:i32,w:u32,h:u32,dst:*mut u8,n:u32)->u32;
    fn compat_pixels(ctx:*mut std::ffi::c_void,out:*mut u8,len:usize)->i32;
    fn preview_gl(ctx:*mut std::ffi::c_void,name:*const u8,n:usize,mem:*mut u8,args:*const u32)->u32;
}
#[cfg(compat_gles)]
impl Pbuffer {
    fn new(w:u32,h:u32)->Self{
        let raw=unsafe{compat_open(w as i32,h as i32)};
        assert!(!raw.is_null(),"offscreen EGL initialization failed");
        Self{raw,width:w as usize,height:h as usize,query_error:0}
    }
    fn shader_object(&mut self,op:u32,id:u32)->u32{
        let mut result=0;
        let error=unsafe{compat_shader_object(op,id,&mut result)};
        if self.query_error==0 {self.query_error=error}
        result
    }
    fn shader_query(&mut self,mem:&mut Memory,op:u32,a:&[u32])->u32{
        let location=matches!(op,68|69);
        let mut key=[0u8;4096];
        if location {
            assert!(valid_buffer(a[1],1));
            let s=mem.slice(a[1],4096);
            let n=s.iter().position(|&c|c==0).expect("unterminated shader name");
            key[..n].copy_from_slice(&s[..n]);
        }
        let mut data=[0u8;4104];
        let mut bytes=0;
        let error=unsafe{compat_shader_query(op,a[0],if location {0}else{a[1]},
            key.as_ptr(),data.as_mut_ptr(),&mut bytes)};
        if error!=0 {
            if self.query_error==0 {self.query_error=error}
            return if location {u32::MAX}else{0}
        }
        if op>=74 {
            active_variable(mem,a,&data[..bytes as usize]);
        }else{
            assert_eq!(bytes,4);
            let value=u32::from_le_bytes(data[..4].try_into().unwrap());
            if location {return value}
            assert!(valid_buffer(a[2],4) && a[2]%4==0);
            mem.w32(a[2],value);
        }
        0
    }
    fn shader_log(&mut self,mem:&mut Memory,op:u32,a:&[u32])->u32{
        let mut text=vec![0u8;65536];
        let mut bytes=0;
        let error=unsafe{compat_shader_log(op,a[0],text.as_mut_ptr(),text.len() as u32,&mut bytes)};
        if error!=0 {
            if self.query_error==0 {self.query_error=error}
        }else{
            shader_info_log(mem,a,&text[..bytes as usize]);
        }
        0
    }
    fn call(&mut self,mem:&mut Memory,name:&str,args:&[u32])->u32{
        match name {
            "glGetError" if self.query_error!=0=>return std::mem::take(&mut self.query_error),
            "glCreateShader"=>return self.shader_object(60,args[0]),
            "glCreateProgram"=>return self.shader_object(61,0),
            "glDeleteShader"=>return self.shader_object(70,args[0]),
            "glDeleteProgram"=>return self.shader_object(71,args[0]),
            "glShaderSource"=>if let Err(error)=shader_source_parts(mem,args,|_,_|{}){return error},
            "glGetShaderiv"=>return self.shader_query(mem,66,args),
            "glGetProgramiv"=>return self.shader_query(mem,67,args),
            "glGetAttribLocation"=>return self.shader_query(mem,68,args),
            "glGetUniformLocation"=>return self.shader_query(mem,69,args),
            "glGetShaderInfoLog"=>return self.shader_log(mem,72,args),
            "glGetProgramInfoLog"=>return self.shader_log(mem,73,args),
            "glGetActiveAttrib"=>return self.shader_query(mem,74,args),
            "glGetActiveUniform"=>return self.shader_query(mem,75,args),
            "glPixelStorei"=>assert!(matches!(args[0],0x0d05|0x0cf5),"ES2 pixel store"),
            "glBindBuffer"=>assert!(matches!(args[0],0x8892|0x8893),"ES2 buffer target"),
            "glReadPixels"=>return read_guest_pixels(mem,args,unsafe{compat_pack_alignment()},
                |x,y,w,h,data|unsafe{compat_read_rgba(x,y,w,h,data.as_mut_ptr(),data.len() as u32)}),
            _=>()
        }
        let mut words=[0u32;12];
        words[..args.len()].copy_from_slice(args);
        let base=mem.slice_mut(0,crate::mem::GUEST_SIZE).as_mut_ptr();
        unsafe{preview_gl(self.raw,name.as_ptr(),name.len(),base,words.as_ptr())}
    }
    fn read_buffer(&mut self,mem:&mut Memory,args:&[u32])->u32{
        match *args {
            [target]=>unsafe{compat_read_buffer(target,std::ptr::null_mut(),0)},
            [target,p,len] if p>=crate::mem::LIB_BASE && len>0 && len<=16<<20 &&
                p as u64+len as u64<=crate::mem::GUEST_SIZE as u64=>{
                let dst=mem.slice_mut(p,len as usize);
                unsafe{compat_read_buffer(target,dst.as_mut_ptr(),len)}
            }
            _=>u32::MAX
        }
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
                        let previous=usize::from(seen.surface.borrow().is_some());
                        assert_eq!(rt.discard_buffer_mappings(),previous);
                        seen.surface.borrow_mut().take();
                        *seen.surface.borrow_mut()=Some(Pbuffer::new(w,h));
                    }
                    [6,w as i32,h as i32]
                },
                Event::SurfaceDestroyed(_)=>[7,0,0],
                Event::RenderFocus(..)=>return Err("unexpected render focus in legacy fixture".into()),
                Event::Frame(_)=>[8,0,0],
            };
            events.borrow_mut().push(args[0]);
            let result=rt.call_static_ints("demo/Surface","event","(III)I",&args)?;
            if result!=Some(0){return Err(format!("surface.c line {result:?}"));}
            #[cfg(compat_gles)]
            match event {
                Event::SurfaceDestroyed(_)=>{
                    let previous=usize::from(seen.surface.borrow().is_some());
                    assert_eq!(rt.discard_buffer_mappings(),previous);
                    seen.surface.borrow_mut().take();
                }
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
    let rt=Linked::link(&[&lib]).unwrap().attach(roots.clone(),Box::new(mounted),false).unwrap();
    let mut failed=Activity::create(rt,&["libsurface.so"],|_,_|Ok(())).unwrap();
    failed.resume().unwrap();
    let id=failed.surface_created().unwrap();
    assert!(!failed.frame(id).unwrap());
    assert!(failed.pause().unwrap_err().contains("save too large"));
    assert!(failed.resume().is_err() && failed.frame(id).is_err());
    println!("PASS activity stops after checkpoint failure");
    drop(failed);

    let seen=Rc::new(Seen::default());
    let make=||Linked::link(&[&lib]).unwrap().attach(roots.clone(),Box::new(Host(seen.clone())),false).unwrap();
    let events=std::cell::RefCell::new(Vec::new());
    let mut a=Activity::create(make(),&["libsurface.so"],|_,e|{events.borrow_mut().push(e);Ok(())}).unwrap();
    a.resume().unwrap();
    let id=a.surface_created().unwrap();
    assert!(a.surface_changed(id,8,8).unwrap());
    seen.reject_checkpoint.set(true);
    for _ in 0..2 {
        assert_eq!(a.pause().unwrap_err(),"synthetic commit unavailable");
        assert!(a.frame(id).is_err() && a.resume().is_err() && a.surface_destroyed(id).is_err());
    }
    seen.reject_checkpoint.set(false);
    a.pause().unwrap();
    assert!(!a.frame(id).unwrap());
    a.resume().unwrap();
    assert!(a.frame(id).unwrap());
    a.pause().unwrap();
    seen.reject_checkpoint.set(true);
    for _ in 0..2 {
        assert_eq!(a.destroy().unwrap_err(),"synthetic commit unavailable");
        assert!(a.resume().is_err() && a.pause().is_err() && a.frame(id).is_err());
    }
    seen.reject_checkpoint.set(false);
    a.destroy().unwrap();
    a.destroy().unwrap();
    assert_eq!(seen.checkpoints.get(),7);
    assert_eq!(*events.borrow(),[Event::Create,Event::Resume,Event::SurfaceCreated(id),
        Event::SurfaceChanged(id,8,8),Event::Pause,Event::Resume,Event::Frame(id),Event::Pause,
        Event::SurfaceDestroyed(id),Event::Destroy]);
    drop(a);
    let mut fatal=Activity::create(make(),&["libsurface.so"],|_,e|{
        if e==Event::Pause {return Err("callback failed".into())}
        Ok(())
    }).unwrap();
    fatal.resume().unwrap();
    assert!(fatal.pause().unwrap_err().contains("callback failed"));
    assert!(fatal.pause().is_err() && fatal.resume().is_err() && fatal.destroy().is_err());
    assert_eq!(seen.checkpoints.get(),7);
    println!("PASS activity retry pause and destroy without replay, callback failure remains terminal");
    drop(fatal);

    let focus_events=std::cell::RefCell::new(Vec::new());
    let mut same_activity=Activity::create(make(),&["libsurface.so"],|_,event|{
        focus_events.borrow_mut().push(event);
        Ok(())
    }).unwrap();
    same_activity.resume().unwrap();
    let old=same_activity.surface_created().unwrap();
    assert!(same_activity.surface_changed(old,8,8).unwrap());
    assert!(same_activity.request_render_focus(old,true).unwrap());
    assert!(same_activity.surface_destroyed(old).unwrap());
    let replacement=same_activity.surface_created().unwrap();
    assert_ne!(old,replacement);
    assert!(!same_activity.request_render_focus(old,false).unwrap());
    assert!(!same_activity.frame(old).unwrap());
    assert!(!same_activity.frame(replacement).unwrap());
    assert!(same_activity.surface_changed(replacement,16,8).unwrap());
    assert!(same_activity.frame(replacement).unwrap());
    assert!(same_activity.frame(replacement).unwrap());
    same_activity.destroy().unwrap();
    drop(same_activity);
    assert_eq!(*focus_events.borrow(),[
        Event::Create,Event::Resume,Event::SurfaceCreated(old),Event::SurfaceChanged(old,8,8),
        Event::SurfaceDestroyed(old),Event::SurfaceCreated(replacement),
        Event::SurfaceChanged(replacement,16,8),Event::RenderFocus(replacement,true),
        Event::Frame(replacement),Event::Frame(replacement),Event::Pause,
        Event::SurfaceDestroyed(replacement),Event::Destroy,
    ]);
    println!("PASS pending focus survives a same-Activity Surface replacement exactly once");

    recreate_cases(make);
}

fn recreate_cases(make: impl Fn()->crate::bundle::Runtime) {
    use crate::activity::{Activity,CreateScope,Event};
    use std::cell::{Cell,RefCell};

    #[derive(Debug,Eq,PartialEq)]
    enum Step { Dispatch(Event), Media }
    use Step::{Dispatch,Media};

    let steps=RefCell::new(Vec::new());
    let completion=Cell::new(false);
    assert!(CreateScope::new(3,vec![0,0]).is_err() && CreateScope::new(3,vec![3]).is_err());
    let mut scope=CreateScope::new(3,vec![2]).unwrap();
    let mut activity=Activity::create(make(),&["libsurface.so"],|rt,event|{
        let dispatch_guest=|rt:&mut crate::bundle::Runtime,args:&[i32]| {
            let result=rt.call_static_ints("demo/Surface","recreationEvent","(III)I",args)?;
            if result!=Some(0) {return Err(format!("surface.c recreation fixture line {result:?}"));}
            Ok(())
        };
        if event==Event::Create && completion.replace(false) {
            dispatch_guest(rt,&[9,0,0])?;
        }
        if event==Event::Create {
            for slot in scope.calls() {dispatch_guest(rt,&[10+slot as i32,0,0])?;}
        }
        steps.borrow_mut().push(Dispatch(event));
        let args=match event {
            Event::Create=>[1,0,0], Event::Resume=>[2,0,0],
            Event::Pause=>[3,0,0], Event::Destroy=>[4,0,0],
            Event::SurfaceCreated(_)=>[5,0,0], Event::SurfaceDestroyed(_)=>[7,0,0],
            Event::SurfaceChanged(_,w,h)=>[6,w as i32,h as i32], Event::Frame(_)=>[8,0,0],
            Event::RenderFocus(_,focused)=>[if focused {14} else {13},0,0],
        };
        dispatch_guest(rt,&args)
    }).unwrap();
    activity.resume().unwrap();
    let old=activity.surface_created().unwrap();
    assert!(activity.surface_changed(old,8,8).unwrap());
    assert!(activity.frame(old).unwrap());
    activity.pause().unwrap();
    assert!(activity.request_render_focus(old,true).unwrap());
    assert!(activity.request_render_focus(old,false).unwrap());
    assert!(activity.request_render_focus(old,false).unwrap());
    assert!(!activity.frame(old).unwrap());
    activity.resume().unwrap();
    assert!(activity.frame(old).unwrap());
    assert!(activity.frame(old).unwrap());
    // The process carries an accepted request into the replacement frame.
    assert!(activity.request_render_focus(old,false).unwrap());

    activity.recreate(||{
        steps.borrow_mut().push(Media);
        assert!(!completion.replace(true));
        Ok(())
    }).unwrap();
    activity.resume().unwrap();
    let new=activity.surface_created().unwrap();
    assert_ne!(old,new);
    assert!(activity.surface_changed(new,16,8).unwrap());
    assert!(!activity.surface_changed(old,1,1).unwrap());
    assert!(!activity.surface_destroyed(old).unwrap());
    assert!(!activity.request_render_focus(old,true).unwrap());
    assert!(!activity.frame(old).unwrap());
    assert!(activity.frame(new).unwrap());
    assert!(activity.frame(new).unwrap());
    assert_eq!(*steps.borrow(),[
        Dispatch(Event::Create),Dispatch(Event::Resume),Dispatch(Event::SurfaceCreated(old)),
        Dispatch(Event::SurfaceChanged(old,8,8)),Dispatch(Event::Frame(old)),
        Dispatch(Event::Pause),Dispatch(Event::Resume),Dispatch(Event::RenderFocus(old,false)),
        Dispatch(Event::RenderFocus(old,true)),Dispatch(Event::Frame(old)),Dispatch(Event::Frame(old)),
        Dispatch(Event::Pause),Dispatch(Event::SurfaceDestroyed(old)),Dispatch(Event::Destroy),
        Media,Dispatch(Event::Create),Dispatch(Event::Resume),Dispatch(Event::SurfaceCreated(new)),
        Dispatch(Event::SurfaceChanged(new,16,8)),Dispatch(Event::RenderFocus(new,false)),
        Dispatch(Event::Frame(new)),Dispatch(Event::Frame(new)),
    ]);
    activity.destroy().unwrap();
    drop(activity);
    assert!(!completion.get());
    let mut fresh=CreateScope::new(3,vec![2]).unwrap();
    assert_eq!(fresh.calls().collect::<Vec<_>>(),[0,1,2]);
    assert_eq!(fresh.calls().collect::<Vec<_>>(),[0,1]);
    println!("PASS Activity::recreate guest JNI teardown, media completion, restart and stale Surface rejection");
    println!("PASS process-scoped Create skips only matching slots on replacement and resets for a fresh process plan");
    println!("PASS deferred process focus before frames, duplicate coalescing and retired-surface rejection");

    // Inject independent failures before, during and after the media interlude.
    for (blocked,expected_error) in [
        (Some(Event::Pause),"Pause: injected callback failure"),
        (None,"media completion failed"),
        (Some(Event::Create),"injected callback failure"),
    ]{
        let steps=RefCell::new(Vec::new());
        let mut activity=Activity::create(make(),&["libsurface.so"],|_,event|{
            let mut events=steps.borrow_mut();
            let initial_create=events.is_empty();
            events.push(Dispatch(event));
            if !initial_create && Some(event)==blocked {return Err("injected callback failure".into());}
            Ok(())
        }).unwrap();
        activity.resume().unwrap();
        let old=activity.surface_created().unwrap();
        assert!(activity.surface_changed(old,8,8).unwrap());
        assert_eq!(activity.recreate(||{
            steps.borrow_mut().push(Media);
            if blocked.is_none() {Err("media completion failed".into())} else {Ok(())}
        }).unwrap_err(),expected_error);

        assert!(activity.resume().is_err());
        assert!(activity.surface_created().is_err());
        assert!(activity.frame(old).is_err());
        assert!(activity.destroy().is_err());
        assert!(activity.recreate(||panic!("failed Activity reached another interlude")).is_err());
        let mut expected=vec![Dispatch(Event::Create),Dispatch(Event::Resume),
            Dispatch(Event::SurfaceCreated(old)),Dispatch(Event::SurfaceChanged(old,8,8)),
            Dispatch(Event::Pause)];
        if blocked!=Some(Event::Pause) {
            expected.extend([Dispatch(Event::SurfaceDestroyed(old)),Dispatch(Event::Destroy),Media]);
        }
        if blocked==Some(Event::Create){expected.push(Dispatch(Event::Create));}
        assert_eq!(*steps.borrow(),expected);
    }
    println!("PASS Activity::recreate propagates teardown, failed media and replacement callback errors");
}
