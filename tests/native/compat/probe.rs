//! wasm32-unknown-unknown only. There is no WASI or native backend.
use crate::{direct::Roots,mem::Memory,platform::{Platform,JValue}};
#[path="shader.rs"] mod shader;
#[path="dex.rs"] mod dex;
#[link(wasm_import_module="probe")]
extern "C" {
    fn report(p:*const u8,len:usize);
    fn elapsed_ms()->f64;
    fn present();
    fn movie()->u32;
    fn display(mode:u32);
    fn gpu(op:u32,name:u32,p:*mut u8,capacity:usize,b:u32,c:u32,d:u32)->usize;
    fn transfer(op:u32,target:u32,n:u32,param:u32,p:*mut u8)->u32;
    fn texture(op:u32,words:*const u32,p:*const u8,n:u32)->u32;
    fn input(slot:usize,p:*mut u8,len:usize)->usize;
    fn resource(key:*const u8,len:usize,off:u32,p:*mut u8,n:usize)->i32;
}
fn query(op:u32,name:u32)->Vec<u8>{
    let mut out=vec![0u8;65536];
    let n=unsafe{gpu(op,name,out.as_mut_ptr(),out.len(),0,0,0)};
    assert!(n>0 && n<=out.len(),"bad GPU reply");
    out.truncate(n);
    out
}
pub(crate) fn gl_string(name:u32)->String {
    let mut b=query(1,name);
    assert_eq!(b.pop(),Some(0));
    assert!(!b.contains(&0));
    String::from_utf8(b).expect("GLES string")
}
fn checked_range(addr:u32,n:usize)->bool{
    addr>=crate::mem::LIB_BASE && addr%4==0 && n>0 && n%4==0 &&
        (addr as usize).checked_add(n).is_some_and(|end|end<=crate::mem::GUEST_SIZE)
}
fn valid_buffer(addr:u32,n:u32)->bool{
    addr>=crate::mem::LIB_BASE && n<=16<<20 &&
        (addr as usize).checked_add(n as usize).is_some_and(|end|end<=crate::mem::GUEST_SIZE)
}
fn buffer_ptr(mem:&mut Memory,addr:u32,n:u32)->*mut u8{
    if n==0 {return std::ptr::null_mut()}
    assert!(valid_buffer(addr,n),"buffer exceeds guest memory");
    mem.slice_mut(addr,n as usize).as_mut_ptr()
}
pub(crate) fn emit(s:&str){unsafe{report(s.as_ptr(),s.len())}}
pub(crate) fn now_us()->u64{(unsafe{elapsed_ms()}*1000.) as u64}
macro_rules! eprintln { ($($x:tt)*)=>{emit(&format!($($x)*))} }
fn bytes(slot:usize)->Result<Vec<u8>,String>{
    let len=unsafe{input(slot,std::ptr::null_mut(),0)};
    if len==0 || len>64<<20 {return Err("bad input length".into())}
    let mut data=vec![0;len];
    if unsafe{input(slot,data.as_mut_ptr(),len)}!=len {return Err("short input".into())}
    Ok(data)
}
#[no_mangle]
pub extern "C" fn probe()->i32{
    std::panic::set_hook(Box::new(|e|eprintln!("panic {e}")));
    match isolated_probe(){Ok(())=>0,Err(e)=>{eprintln!("FAIL {e}");1}}
}
#[derive(Clone)]
struct Movie {
    request:String,
    completion:String,
    pending:std::rc::Rc<std::cell::Cell<bool>>,
}
#[derive(Clone)]
struct ActivityBinding {
    field:String,
    live:std::rc::Rc<std::cell::Cell<bool>>,
}
struct ProbeHost {
    binding:Option<ActivityBinding>,
    movie:Option<Movie>,
    activity:Option<(String,u32)>,
    telephony:u32,
    attributes:shader::Attributes,
    trace_graphics:bool,
    constants:std::collections::HashMap<String,i32>,
    dex_keys:Vec<String>,
    reads:u64, missing:u64, gl:u64, java:u64, logs:u32, objects:u32,
}
impl Platform for ProbeHost {
    fn now_ms(&mut self)->f64 {unsafe{elapsed_ms()}}
    fn wall_time(&mut self)->f64 {1700000000.+self.now_ms()/1000.}
    fn log(&mut self,msg:&str) {
        self.logs+=1;
        if msg.starts_with("[jni] get field ") && msg.len()<180 {eprintln!("{msg:?}");}
    }
    fn file_size(&mut self,key:&str)->Option<u64>{
        let n=u64::try_from(unsafe{resource(key.as_ptr(),key.len(),0,std::ptr::null_mut(),0)}).ok();
        if n.is_none(){self.missing+=1;}
        if self.missing+self.reads<40 || (n.is_none() && self.missing<=8) {eprintln!("size {key:?} {n:?}");}
        n
    }
    fn file_read(&mut self,key:&str,off:u64,out:&mut[u8])->usize{
        self.reads+=1;
        let n=u32::try_from(off).ok().and_then(|off|usize::try_from(unsafe{resource(key.as_ptr(),key.len(),off,out.as_mut_ptr(),out.len())}).ok()).unwrap_or(0);
        if self.reads<30 {eprintln!("read {key:?} {off} {n}");}
        n
    }
    fn save_load(&mut self,_:&str)->Option<Vec<u8>>{None}
    fn save_store(&mut self,_:&str,_:&[u8]){}
    fn save_delete(&mut self,_:&str){}
    fn gl(&mut self,mem:&mut Memory,id:u32,args:&[u32])->u32{
        self.gl+=1;
        let name=crate::hle::gl::GL_FUNCS.get(id as usize).copied();
        if self.attributes.call(mem,name.unwrap_or(""),args){return 0;}
        if let Some(value)=shader::dispatch(mem,name.unwrap_or(""),args,self.trace_graphics){return value}
        if let Some(func @ ("glTexImage2D"|"glTexSubImage2D"))=name {
            let sub=func=="glTexSubImage2D";
            let i=if sub {4}else{3};
            let (w,h,fmt,ty,addr)=(args[i],args[i+1],args[6],args[7],args[8]);
            if self.gl<=150 {eprintln!("{func} {w}x{h} fmt={fmt:#x} type={ty:#x} null={}",addr==0);}
            assert!(w<=4096 && h<=4096 && args[1]<=12,"texture bounds");
            let bpp=match (fmt,ty) {
                (0x1906|0x1909,0x1401)=>1,
                (0x190a,0x1401)|(0x1907,0x8363)|(0x1908,0x8033|0x8034)=>2,
                (0x1907,0x1401)=>3,(0x1908,0x1401)=>4,
                _=>panic!("unsupported pixel format {fmt:#x}/{ty:#x}"),
            };
            let align=u32::from_le_bytes(query(2,0x0cf5).try_into().unwrap());
            assert!(matches!(align,1|2|4|8));
            let row=w*bpp;
            let stride=row.div_ceil(align)*align;
            let size=if h==0 {0}else{stride*(h-1)+row};
            assert!(size<=16<<20,"texture transfer too large");
            let n=if !sub && addr==0 {0}else{size};
            let p=buffer_ptr(mem,addr,n);
            let error=unsafe{texture(if sub {55}else{54},args.as_ptr(),p,n)};
            assert_eq!(error,0,"driver error in {func}");
            return 0;
        }
        if id==0xffff_0001 {
            return unsafe{transfer(52,args[0],0,0,std::ptr::null_mut())};
        }
        if id==0xffff_0002 {
            let (target,addr,size)=(args[0],args[1],args[2]);
            assert!(size<=16<<20);
            let ptr=buffer_ptr(mem,addr,size);
            for off in (0..size).step_by(65536){
                let n=(size-off).min(65536);
                assert_eq!(unsafe{transfer(53,target,n,off,ptr.add(off as usize))},n);
            }
            return 0;
        }
        if let Some(func @ ("glBufferData"|"glBufferSubData"))=name {
            let target=args[0];
            let alloc=func=="glBufferData";
            let (n,addr,param)=if alloc {(args[1],args[2],args[3])}else{(args[2],args[3],args[1])};
            assert!(matches!(target,0x8892|0x8893) && n<=16<<20,"bad target or signed size");
            if !alloc {assert!(param<=(16<<20)-n,"bad signed subdata offset");}
            let ptr=if alloc && addr==0 {std::ptr::null_mut()} else {buffer_ptr(mem,addr,n)};
            if self.gl<=100 {eprintln!("{func} target={target:#x} bytes={n} null={} usageOrOffset={param:#x}",addr==0);}
            let actual=unsafe{transfer(if alloc {50}else{51},target,n,param,ptr)};
            assert!(if alloc {actual==n}else{actual>=param+n},"unexpected driver buffer size");
            return 0;
        }
        if name==Some("glGetError") {
            return u32::from_le_bytes(query(4,0).try_into().unwrap());
        }
        if let Some(func @ ("glGetIntegerv"|"glGetFloatv"))=name {
            let (pname,addr)=(args[0],args[1]);
            let float=func=="glGetFloatv";
            assert!(checked_range(addr,4),"bad GLint address");
            let data=query(if float {3}else{2},pname);
            assert!(checked_range(addr,data.len()),"GLint write exceeds guest memory");
            mem.slice_mut(addr,data.len()).copy_from_slice(&data);
            if self.gl<=40 {
                let first=if float {f32::from_bits(mem.r32(addr)).to_string()}else{(mem.r32(addr) as i32).to_string()};
                eprintln!("{func} {pname:#x} addr={addr:#x} count={} first={first}",data.len()/4);
            }
            return 0;
        }
        let generate=match name {
            Some("glGenBuffers")=>5,Some("glGenTextures")=>6,
            Some("glGenFramebuffers")=>7,Some("glGenRenderbuffers")=>8,_=>0
        };
        if generate!=0 {
            let (count,addr)=(args[0],args[1]);
            if count==0{return 0}
            assert!(count<=4096 && self.objects+count<=16384,"too many GL object names");
            let n=count as usize*4;
            assert!(checked_range(addr,n),"bad GLuint array");
            let data=query(generate,count);
            assert_eq!(data.len(),n);
            mem.slice_mut(addr,n).copy_from_slice(&data);
            self.objects+=count;
            eprintln!("GLES {name:?} count={count} first={}",mem.r32(addr));
            return 0;
        }
        if name==Some("glCheckFramebufferStatus"){
            let status=u32::from_le_bytes(query(49,args[0]).try_into().unwrap());
            eprintln!("framebuffer status {status:#x}");
            return status;
        }
        let op=match name.unwrap_or("") {
            "glBindFramebuffer"=>10,"glViewport"=>11,"glScissor"=>12,"glEnable"=>13,
            "glDisable"=>14,"glDepthFunc"=>15,"glDepthMask"=>16,"glCullFace"=>17,
            "glFrontFace"=>18,"glBlendFunc"=>19,"glColorMask"=>20,"glActiveTexture"=>21,
            "glPixelStorei"=>22,"glClear"=>23,"glClearColor"=>24,"glClearDepthf"=>25,
            "glClearStencil"=>26,"glDepthRangef"=>27,"glBlendEquation"=>28,
            "glBindBuffer"=>29,"glBindTexture"=>30,"glBindRenderbuffer"=>31,
            "glUseProgram"=>32,"glEnableVertexAttribArray"=>33,"glDisableVertexAttribArray"=>34,
            "glStencilMask"=>35,"glStencilFunc"=>36,"glStencilOp"=>37,"glPolygonOffset"=>38,
            "glLineWidth"=>39,"glTexParameteri"=>40,"glTexParameterf"=>41,
            "glSampleCoverage"=>42,"glHint"=>43,"glBlendColor"=>44,
            "glFlush"=>45,
            "glFramebufferTexture2D"=>{assert_eq!(args[4],0,"GLES2 framebuffer level");46},
            "glFramebufferRenderbuffer"=>47,"glRenderbufferStorage"=>48,
            _=>panic!("GL backend required: {id} {name:?}"),
        };
        let mut reply=[0u8;4];
        let n=unsafe{gpu(op,args[0],reply.as_mut_ptr(),4,args[1],args[2],args[3])};
        assert_eq!(n,4);
        assert_eq!(u32::from_le_bytes(reply),0,"driver error in {name:?}");
        if self.gl<=40 {eprintln!("GLES {name:?} ok");}
        0
    }
    fn java_call(&mut self,c:&str,n:&str,s:&str,args:&[JValue])->JValue{
        if let Some(m)=&self.movie {
            if s=="()V" && args.is_empty() && m.request==format!("{c}.{n}{s}") {
                assert!(!m.pending.get(),"duplicate video request");
                eprintln!("Movie requested {c}.{n}{s}");
                let frames=unsafe{movie()};
                assert!((1..=7200).contains(&frames),"video decode failed");
                m.pending.set(true);
                return JValue::Void;
            }
        }
        if n=="getSystemService" && s=="(Ljava/lang/String;)Ljava/lang/Object;" {
            if let [JValue::Str(Some(service))]=args {
                if service=="phone" && self.activity.as_ref().is_some_and(|(getter,_)|getter.split_once('.').map(|p|p.0)==Some(c)) {
                    eprintln!("Android service phone: offline virtual device");
                    return JValue::Object(self.telephony);
                }
                if service.len()<=32 && service.bytes().all(|b|b.is_ascii_alphabetic()||b==b'_'){
                    eprintln!("Android service requested: {service}");
                }
            }
        }
        if c=="android/telephony/TelephonyManager" && n=="getDeviceId" && s=="()Ljava/lang/String;" {
            eprintln!("No telephony device ID");
            return JValue::Str(None);
        }
        if let Some((getter,handle))=&self.activity{
            if getter==&format!("{c}.{n}{s}"){
                if let Some(binding)=&self.binding {
                    assert!(binding.live.get() && args.is_empty() && s=="()Landroid/app/Activity;",
                            "activity outside host lifetime or bad descriptor");
                    let vm=dex::Dex::open(bytes(65535).expect("missing callback DEX"),c,true).expect("DEX activity owner");
                    let result=vm.borrowed(n,&s.as_bytes()[2..],&binding.field,*handle).expect("DEX activity getter");
                    assert_eq!(result,*handle,"activity identity mismatch");
                    eprintln!("DEX executed {getter} borrowed=live identity=exact");
                    return JValue::Object(result)
                }
                eprintln!("JNI activity {c}.{n}");
                return JValue::Object(*handle)
            }
        }
        let key=format!("{c}.{n}{s}");
        if self.dex_keys.contains(&key) {
            assert!(args.is_empty() && s=="()[B","DEX callback descriptor");
            let raw=bytes(65535).expect("missing callback DEX");
            let mut vm=dex::Dex::open(raw,c,true).expect("DEX owner");
            let data=vm.call(n,b"[B").expect("DEX evaluation failed").expect("missing DEX object");
            // The old path is only a differential oracle. Never substitute its
            // output on unsupported bytecode or a mismatch.
            let slot=*self.constants.get(&key).expect("missing callback reference");
            assert!(slot>=18 && data==bytes(slot as usize).expect("bad callback reference"),"DEX byte mismatch");
            eprintln!("DEX executed {key} bytes={} parity=exact",data.len());
            return JValue::Bytes(data)
        }
        if let Some(value)=self.constants.get(&key){
            if s=="()V" && args.is_empty() && (0..=1).contains(value){
                unsafe{display(*value as u32)};
                return JValue::Void;
            }
            if s=="()[B" {
                let data=bytes(*value as usize).expect("missing raw resource");
                eprintln!("Java bytes {c}.{n}{s} bytes={}",data.len());
                return JValue::Bytes(data)
            }
            eprintln!("DEX constant {c}.{n}{s} = {value}");
            return JValue::Int(*value)
        }
        self.java+=1;
        if self.java<40 {eprintln!("unhandled Java {c:?} {n:?} {s:?}");}
        panic!("unimplemented Java callback")
    }
}
impl Drop for ProbeHost {
    fn drop(&mut self) {
        eprintln!("host reads={} missing={} gl={} unhandledJava={}",self.reads,self.missing,self.gl,self.java);
    }
}
fn isolated_probe()->Result<(),String>{
    let end=crate::mem::GUEST_SIZE as u32;
    assert!(valid_buffer(end-3,3) && !valid_buffer(end-3,4) && !valid_buffer(0,1));
    assert!(!valid_buffer(u32::MAX-2,4) && !valid_buffer(crate::mem::LIB_BASE,(16<<20)+1));
    assert!(checked_range(end-4,4) && !checked_range(end-4,8) && !checked_range(end-5,4));
    let plan=String::from_utf8(bytes(0)?).map_err(|e|e.to_string())?;
    let mut lines=plan.lines();
    let roots=Roots::new(lines.next().ok_or("package")?,lines.next().ok_or("data")?)?;
    let libs:Vec<_>=lines.next().ok_or("libraries")?.split_ascii_whitespace().collect();
    if !(1..=16).contains(&libs.len()){return Err("library count".into())}
    let mut inputs=Vec::new();
    for i in 0..libs.len(){
        inputs.push(bytes(i+1)?);
    }
    let mut linked=crate::bundle::Linked::link(&inputs.iter().map(Vec::as_slice).collect::<Vec<_>>())?;
    let table=String::from_utf8(bytes(17)?).map_err(|e|e.to_string())?;
    let (getter,constants)=table.split_once('\n').ok_or("missing Java table")?;
    let activity=getter.trim().split_once('.').map(|(class,_)|
        (getter.trim().to_owned(),linked.activity_object(class)));
    for line in linked.report(){eprintln!("{line}");}
    let constants=constants.lines().filter_map(|s|s.split_once(' ')).map(|(key,v)|{
        Ok((key.to_owned(),v.parse().map_err(|_|"bad DEX constant")?))
    }).collect::<Result<_,String>>()?;
    let telephony=linked.activity_object("android/telephony/TelephonyManager");
    let trace_graphics=lines.clone().next()==Some("@trace-graphics");
    if trace_graphics {lines.next();}
    let mut dex_keys=Vec::new();
    while let Some(key)=lines.clone().next().and_then(|l|l.strip_prefix("@dex ")){
        if dex_keys.len()>=16 || !key.ends_with("()[B"){return Err("bad DEX plan".into())}
        dex_keys.push(key.to_owned());
        lines.next();
    }
    let binding=if let Some(field)=lines.clone().next().and_then(|l|l.strip_prefix("@dex-reference ")){
        if activity.is_none() || dex_keys.is_empty() || field.is_empty() || field.len()>128 {
            return Err("bad DEX activity binding".into());
        }
        lines.next();
        Some(ActivityBinding{field:field.into(),live:Default::default()})
    }else{None};
    let movie=if let Some(spec)=lines.clone().next().and_then(|l|l.strip_prefix("@movie ")){
        lines.next();
        let (request,completion)=spec.split_once(' ').ok_or("bad movie binding")?;
        if !request.ends_with("()V")||!completion.ends_with(" ()V") ||
            !lines.clone().next().is_some_and(|l|l.starts_with("@lifecycle ")) {
            return Err("invalid video lifecycle".into());
        }
        Some(Movie{request:request.into(),completion:completion.into(),pending:Default::default()})
    }else{None};
    if binding.is_some() && !lines.clone().next().is_some_and(|l|l.starts_with("@lifecycle ")){
        return Err("DEX activity requires lifecycle".into());
    }
    let host=ProbeHost{binding:binding.clone(),movie:movie.clone(),constants,dex_keys,activity,telephony,trace_graphics,attributes:Default::default(),reads:0,missing:0,gl:0,java:0,logs:0,objects:0};
    let mut rt=linked.attach(roots,Box::new(host),false)?;
    eprintln!("starting {libs:?}");
    if let Some(spec)=lines.clone().next().and_then(|s|s.strip_prefix("@lifecycle ")) {
        let calls:Vec<_>=lines.skip(1).collect();
        schedule(rt,&libs,spec,&calls,movie,binding)?;
    }else{
        rt.start(&libs)?;
        eprintln!("PASS constructors and JNI_OnLoad");
        for line in lines {
            if line=="@present" {unsafe{present()};continue;}
            invoke(&mut rt,&[line])?;
        }
        rt.shutdown()?;
    }
    eprintln!("PASS guest probe returned");
    Ok(())
}

fn invoke(rt:&mut crate::bundle::Runtime,calls:&[&str])->Result<(),String>{
    for line in calls {
        let mut parts=line.split_ascii_whitespace();
        let lib=parts.next().ok_or("owner")?;
        let class=parts.next().ok_or("class")?;
        let method=parts.next().ok_or("method")?;
        let sig=parts.next().ok_or("signature")?;
        let args=parts.map(str::parse::<i32>).collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?;
        eprintln!("calling {class}.{method}{sig} {args:?}");
        let result=rt.probe_static(lib,class,method,sig,&args)?;
        eprintln!("returned {result:?}");
    }
    Ok(())
}

// Exercise the shared host scheduler without claiming to execute Android Java.
// Each batch still consists exclusively of verified static native calls.
fn schedule(rt:crate::bundle::Runtime,libs:&[&str],spec:&str,calls:&[&str],movie:Option<Movie>,binding:Option<ActivityBinding>)->Result<(),String>{
    use crate::activity::{Activity,Event};
    let fields=spec.split_ascii_whitespace().map(str::parse::<u32>)
        .collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?;
    let [width,height,frames,c,s,r]:[u32;6]=fields.try_into().map_err(|_|"bad lifecycle fields")?;
    if !(1..=4096).contains(&width)||!(1..=4096).contains(&height)||!(1..=120).contains(&frames)
        ||s==0||r==0||u64::from(c)+u64::from(s)+u64::from(r)>=calls.len() as u64 {
        return Err("invalid lifecycle bounds".into());
    }
    let (create,rest)=calls.split_at(c as usize);
    let (init,rest)=rest.split_at(s as usize);
    let (resize,render)=rest.split_at(r as usize);
    let mut driver=Activity::create(rt,libs,|rt,event|{
        if !matches!(event,Event::Frame(_)){eprintln!("host lifecycle {event:?}");}
        match event {
            Event::Create=>{
                if let Some(b)=&binding {b.live.set(true);}
                invoke(rt,create)
            }
            Event::SurfaceCreated(_)=>invoke(rt,init),
            Event::SurfaceChanged(..)=>invoke(rt,resize),
            Event::Frame(_)=>{
                invoke(rt,render)?;
                unsafe{present()};
                // Never re-enter the ARM interpreter from inside a Java callback.
                if let Some(m)=&movie {
                    if m.pending.replace(false){invoke(rt,&[m.completion.as_str()])?;}
                }
                Ok(())
            }
            Event::Destroy=>{
                if let Some(b)=&binding {b.live.set(false);}
                Ok(())
            }
            Event::Resume|Event::Pause|Event::SurfaceDestroyed(_)=>Ok(()),
        }
    })?;
    driver.resume()?;
    let surface=driver.surface_created()?;
    if driver.frame(surface)? {return Err("frame before resize".into());}
    if !driver.surface_changed(surface,width,height)? {return Err("surface lost".into());}
    for i in 0..frames {
        if i>0 && i==frames/2 {
            driver.pause()?;
            if driver.frame(surface)? {return Err("frame while paused".into());}
            eprintln!("host paused frame suppressed after {i}");
            driver.resume()?;
        }
        if !driver.frame(surface)? {return Err("missing scheduled frame".into());}
    }
    driver.destroy()?;
    if binding.is_some_and(|b|b.live.get()){return Err("unreleased DEX activity".into());}
    eprintln!("PASS host lifecycle frames={frames}");
    Ok(())
}
