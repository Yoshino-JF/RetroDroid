//! wasm32-unknown-unknown only. There is no WASI or native backend.
use crate::{direct::Roots,mem::Memory,platform::{Platform,JValue}};
#[path="shader.rs"] mod shader;
#[path="field_window.rs"] pub(crate) mod field_window;
use field_window::{record,Event as Audit};
include!("guest_buffers.rs");
#[path="dex.rs"] mod dex;
#[path="java.rs"] mod java;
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
    let list=matches!(op,2|3) && matches!(name,0x8df8|0x86a3);
    assert!((n>0 || list) && n<=out.len(),"bad GPU reply");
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
pub(crate) fn emit(s:&str){unsafe{report(s.as_ptr(),s.len())}}
fn guest_ms()->f64{(unsafe{elapsed_ms()}) + IDLE_CLOCK.with(|c|c.get().0)}
pub(crate) fn now_us()->u64{(guest_ms()*1000.) as u64}
macro_rules! eprintln { ($($x:tt)*)=>{emit(&format!($($x)*))} }
// Observe only method names and common resource signatures. Never log
// method arguments or conflate method resolution with actual calls.
thread_local! {
    static RESOURCE_TRACE:std::cell::RefCell<Option<(String,u32)>>=const {std::cell::RefCell::new(None)};
    static JAVA_AUDIT:std::cell::Cell<Option<u32>>=const {std::cell::Cell::new(None)};
    pub(crate) static PACE_AUDIO:std::cell::Cell<bool>=const {std::cell::Cell::new(false)};
    static LOADER_MISSES:std::cell::Cell<u8>=const {std::cell::Cell::new(0)};
    static CLASS_COUNTS:std::cell::Cell<[u64;3]>=const {std::cell::Cell::new([0;3])};
    static SAVE_OPENS:std::cell::RefCell<SaveOpens>=Default::default();
    static IDLE_CLOCK:std::cell::Cell<(f64,u64)>=const {std::cell::Cell::new((0.,0))};
    static HLE_COUNTS:std::cell::RefCell<[u64;HLE_EVENTS.len()]>=const {std::cell::RefCell::new([0;HLE_EVENTS.len()])};
}
// Output only static labels and counts. Do not log guest-provided names
// or arguments, even if the import table contains an unexpected alias.
const HLE_EVENTS:&[&str]=&[
    "pthread_attr_init","pthread_attr_destroy","pthread_attr_setstacksize","pthread_attr_setdetachstate",
    "pthread_key_delete","pthread_detach","pthread_kill","__cxa_guard_abort","__aeabi_atexit","__cxa_atexit",
    "atexit","__cxa_finalize","__aeabi_unwind_cpp_pr0","__aeabi_unwind_cpp_pr1","sigaction","signal",
    "raise","getenv","mprotect","cacheflush","setvbuf","setbuf","mkdir","opendir","readdir","closedir",
    "create_default","create_attr_used","create_attr_ignored","guard_init","guard_done","guard_release","guard_wait","guard_abort",
    "once_init","once_wait","once_done","once_abort",
    "finalizer_run",
    "sysconf_unhandled",
    "strtod","atof","strtol","strtoul","strtoll","strtoull","sscanf","fscanf","qsort",
    "snprintf","vsnprintf","sprintf","vsprintf",
    "setjmp","_setjmp","longjmp","_longjmp",
    "pthread_key_create","pthread_getspecific","pthread_setspecific","pthread_exit","tls_destructor",
    "dir_app","dir_data","dir_read","dir_seek","dir_fstat","dir_close",
    "env_storage","env_root","env_locale","env_home","env_temp","env_path","env_other",
    "sig_memory","sig_arithmetic","sig_other","sig_query","sig_install","other_stub",
];
pub(crate) fn stub_event(e:&crate::Emu){
    if !JAVA_AUDIT.with(|a|a.get().is_some()){return}
    let name=e.hle.thunk_name((e.cpu.pc-crate::mem::THUNK_BASE)/4);
    hle_event(name);
    if name=="getenv" {
        let p=e.arg(0);
        let bytes=if p!=0 && p<=crate::mem::GUEST_MASK-31 {e.mem.slice(p,32)}else{&[]};
        hle_event(match bytes.split(|b|*b==0).next().unwrap_or_default() {
            b"EXTERNAL_STORAGE"|b"SECONDARY_STORAGE"=>"env_storage",
            b"ANDROID_ROOT"|b"ANDROID_DATA"=>"env_root",
            b"LANG"|b"LC_ALL"|b"LC_MESSAGES"=>"env_locale",
            b"HOME"=>"env_home", b"TMPDIR"=>"env_temp",
            b"PATH"|b"LD_LIBRARY_PATH"=>"env_path", _=>"env_other",
        });
    }else if name=="sigaction" {
        hle_event(match e.arg(0) {7|11=>"sig_memory",8=>"sig_arithmetic",_=>"sig_other"});
        hle_event(if e.arg(1)==0 {"sig_query"}else{"sig_install"});
    }
}
// Includes stat and access routed through vfs_open. Keep only aggregate
// categories, never a guest-supplied save key or the contents of a save.
#[derive(Default)]
struct SaveOpens {
    app:u64,sdcard:u64,other:u64,write:u64,create:u64,root:u64,epoch:u64,
    root_reads:u64,root_writes:u64,
    init:u64,during_render:u64,
}
pub(crate) fn save_root(){SAVE_OPENS.with(|c|c.borrow_mut().root+=1);}
pub(crate) fn save_root_file(write:bool){
    SAVE_OPENS.with(|c|{
        let mut v=c.borrow_mut();
        if write {v.root_writes+=1}else{v.root_reads+=1}
    })
}
pub(crate) fn save_open(key:&str,write:bool,create:bool) {
    SAVE_OPENS.with(|c|{
        let mut v=c.borrow_mut();
        if key.starts_with("app/"){v.app+=1}
        else if key.starts_with("sdcard/"){v.sdcard+=1}
        else {v.other+=1}
        v.write+=u64::from(write);
        v.create+=u64::from(create);
        v.epoch+=1;
        match crate::mem::Milestone::now().stage {
            "constructors"|"jni-load"|"create"|"surface"|"resize"=>v.init+=1,
            "render"=>v.during_render+=1,
            _=>(),
        }
    })
}
pub(crate) fn hle_event(name:&str){
    if matches!(name,"create_default"|"create_attr_used"|"create_attr_ignored"){crate::mem::mark_probe(|m|m.creates+=1);}
    if !JAVA_AUDIT.with(|a|a.get().is_some()){return}
    let i=HLE_EVENTS.iter().position(|&n|n==name).unwrap_or(HLE_EVENTS.len()-1);
    HLE_COUNTS.with(|c|{
        let mut counts=c.borrow_mut();
        counts[i]=counts[i].saturating_add(1);
    });
}
pub(crate) fn class_event(index:usize){
    CLASS_COUNTS.with(|c|{let mut counts=c.get();counts[index]+=1;c.set(counts)});
}
// One marker per failed operation kind, no library or symbol names.
pub(crate) fn loader_miss(symbol:bool,class:&'static str){
    if !JAVA_AUDIT.with(|a|a.get().is_some()){return}
    LOADER_MISSES.with(|seen|{
        let bit=if symbol {2}else{1};
        if seen.get()&bit==0 {
            seen.set(seen.get()|bit);
            let op=if symbol {"dlsym"}else{"dlopen"};
            emit(&format!("JNI audit guest {op} miss first={class}"));
        }
    })
}
fn java_identifier(name:&str)->bool{
    !name.is_empty() && name.bytes().all(|b|b.is_ascii_alphanumeric() || matches!(b,b'_'|b'$'))
}
fn java_class(name:&str)->bool{
    name.len()<=192 && name.split('/').all(java_identifier)
}
// Return the remainder after one non-void JNI field type.
fn java_type(s:&str)->Option<&str>{
    let base=s.trim_start_matches('[');
    if s.len()-base.len()>255{return None}
    match *base.as_bytes().first()? {
        b'Z'|b'B'|b'C'|b'S'|b'I'|b'F'|b'J'|b'D'=>Some(&base[1..]),
        b'L'=>{
            let (class,rest)=base[1..].split_once(';')?;
            java_class(class).then_some(rest)
        }
        _=>None,
    }
}
fn java_signature(sig:&str,ctor:bool)->bool{
    let Some(mut args)=sig.strip_prefix('(') else{return false};
    while !args.starts_with(')'){
        let Some(rest)=java_type(args) else{return false};
        args=rest;
    }
    let ret=&args[1..];
    ret=="V" || (!ctor && java_type(ret)==Some(""))
}
fn audit_event(record:impl FnOnce()){
    JAVA_AUDIT.with(|state|{
        let Some(count)=state.get() else{return};
        if count>=16384{
            state.set(None);
            emit("JAVA_AUDIT invalid");
            return
        }
        state.set(Some(count+1));
        record();
    });
}
// Count only the selected fallback branches. Never record a guest method ID.
pub(crate) fn java_fallback(slot:Option<u32>){
    record(Audit::Call("jni_fallback"));
    audit_event(||match slot {
        Some(n)=>emit(&format!("JAVA_AUDIT fallback {n}")),
        None=>emit("JAVA_AUDIT fallback bad-method"),
    });
}
// This record is metadata only. Never log arguments, handles or results.
pub(crate) fn java_audit(kind:&str,class:&str,name:&str,sig:&str){
    if kind=="call" && class=="android/media/AudioTrack" && name=="write" {
        record(Audit::Call("audio_write"));
    }
    record(Audit::Call(match kind {"call"=>"jni_call","return"=>"jni_return","lookup"=>"jni_lookup",_=>"jni_other"}));
    audit_event(||{
        let ctor=name=="<init>";
        if !matches!(kind,"lookup"|"call"|"return") || !java_class(class) ||
            name.len()>96 || !(ctor || java_identifier(name)) ||
            sig.len()>384 || !java_signature(sig,ctor) {
            emit("JAVA_AUDIT invalid");
            return
        }
        eprintln!("JAVA_AUDIT {kind} {class} {name} {sig}");
    });
}
pub(crate) fn resource_event(kind:&str,class:&str,name:&str,sig:&str){
    RESOURCE_TRACE.with(|trace|{
        if let Some((owner,count))=trace.borrow_mut().as_mut(){
            if class!=owner || *count>=64 {return}
            *count+=1;
            let label=if name.len()<=96 && name.bytes().all(|b|b.is_ascii_alphanumeric() || b==b'_'){name}else{"other"};
            let signature=match sig{
                "(I)[B"|"(I)I"|"(Ljava/lang/String;)[B"|"(Ljava/lang/String;II)[B"|"(Ljava/lang/String;)I"=>sig,
                _=>" (other signature)",
            };
            eprintln!("JNI resource {kind} {label}{signature}");
            if *count==64 {eprintln!("JNI resource trace limit reached")}
        }
    });
}
fn bytes(slot:usize)->Result<Vec<u8>,String>{
    let len=unsafe{input(slot,std::ptr::null_mut(),0)};
    if len==0 || len>64<<20 {return Err("bad input length".into())}
    let mut data=vec![0;len];
    if unsafe{input(slot,data.as_mut_ptr(),len)}!=len {return Err("short input".into())}
    Ok(data)
}
#[derive(Default)]
struct RangeCount {
    hits: u64,
    bytes: u64,
}

struct AssetRange {
    key: String,
    start: u64,
    end: u64,
    cold: RangeCount,
    delivered: RangeCount,
}

thread_local! {
    static ASSET_RANGES: std::cell::RefCell<Vec<AssetRange>> = const {std::cell::RefCell::new(Vec::new())};
}

fn add_asset_range(spec: &str) -> Result<(),String> {
    let mut args=spec.split_ascii_whitespace();
    let key=args.next().ok_or("missing asset range key")?;
    let start=args.next().and_then(|n|n.parse::<u64>().ok()).ok_or("invalid asset range start")?;
    let end=args.next().and_then(|n|n.parse::<u64>().ok()).ok_or("invalid asset range end")?;
    if key.len()>128 || !key.split('/').all(|p|!p.is_empty() && p!="." && p!=".." &&
        p.bytes().all(|b|b.is_ascii_alphanumeric() || matches!(b,b'_'|b'.'|b'-')))
        || args.next().is_some() || start>=end || end>u64::from(u32::MAX)+1
    {
        return Err("invalid asset range".into());
    }
    ASSET_RANGES.with(|ranges|{
        let mut ranges=ranges.borrow_mut();
        if ranges.len()>=8 {return Err("asset range limit".into());}
        ranges.push(AssetRange{key:key.into(),start,end,cold:Default::default(),delivered:Default::default()});
        Ok(())
    })
}

pub(crate) fn observe_asset_range(key:&str, offset:u64, bytes:u32, cold:bool) {
    ASSET_RANGES.with(|ranges| for range in &mut *ranges.borrow_mut() {
        if range.key!=key {continue;}
        let overlap=range.end.min(offset.saturating_add(u64::from(bytes))).saturating_sub(range.start.max(offset));
        if overlap==0 {continue;}
        let count=if cold {&mut range.cold} else {&mut range.delivered};
        count.hits+=1;
        count.bytes=count.bytes.saturating_add(overlap);
    });
}

#[no_mangle]
pub extern "C" fn probe()->i32{
    std::panic::set_hook(Box::new(|e|eprintln!("panic {e}")));
    CLASS_COUNTS.with(|c|c.set([0;3]));
    SAVE_OPENS.with(|c|*c.borrow_mut()=Default::default());
    crate::mem::mark_probe(|m|*m=Default::default());
    IDLE_CLOCK.with(|c|c.set((0.,0)));
    HLE_COUNTS.with(|c|c.borrow_mut().fill(0));
    ASSET_RANGES.with(|c|c.borrow_mut().clear());
    let result=isolated_probe();
    ASSET_RANGES.with(|ranges| for range in &*ranges.borrow() {
        eprintln!("Guest asset overlap key={} start={} end={} cold_hits={} cold_bytes={} delivered_hits={} delivered_bytes={}",
            range.key,range.start,range.end,range.cold.hits,range.cold.bytes,range.delivered.hits,range.delivered.bytes);
    });
    if JAVA_AUDIT.with(|c|c.get().is_some()){
        let [unique,reused,compared]=CLASS_COUNTS.with(|c|c.get());
        eprintln!("JNI classes created={unique} reused={reused} comparisons={compared}");
        let (ms,count)=IDLE_CLOCK.with(|c|c.get());
        eprintln!("Guest idle advances={count} added_ms={ms:.3}");
        let counts=HLE_COUNTS.with(|c|*c.borrow());
        let labels:Vec<_>=HLE_EVENTS.iter().zip(counts).filter(|(_,n)|*n!=0)
            .map(|(name,n)|format!("{name}={n}")).collect();
        eprintln!("HLE observed {}",labels.join(" "));
    }
    match result{Ok(())=>0,Err(e)=>{eprintln!("FAIL {e}");1}}
}
#[derive(Clone)]
struct Movie {
    request:String,
    completion:String,
    pending:std::rc::Rc<std::cell::Cell<bool>>,
}
struct ProbeHost {
    saves:crate::storage::ProbeSaves,
    env:java::Environment,
    movie:Option<Movie>,
    attributes:shader::Attributes,
    trace_graphics:bool,
    reads:u64, missing:u64, gl:u64, java:u64, logs:u32, objects:u32,
}
impl Platform for ProbeHost {
    fn now_ms(&mut self)->f64 {guest_ms()}
    fn advance_idle(&mut self,deadline_ms:f64){
        let remaining=deadline_ms-guest_ms();
        if remaining>0. && remaining.is_finite() {
            IDLE_CLOCK.with(|c|{let (offset,count)=c.get();c.set((offset+remaining,count+1))});
        }
    }
    fn wall_time(&mut self)->f64 {1700000000.+self.now_ms()/1000.}
    fn log(&mut self,msg:&str) {
        self.logs+=1;
        if msg.starts_with("[jni] get field ") && msg.len()<180 {eprintln!("{msg:?}");}
    }
    fn file_size(&mut self,key:&str)->Option<u64>{
        let n=u64::try_from(unsafe{resource(key.as_ptr(),key.len(),0,std::ptr::null_mut(),0)}).ok();
        if n.is_none(){self.missing+=1;}
        crate::mem::mark_probe(|m|{m.sizes+=1;m.misses+=u64::from(n.is_none())});
        if self.missing+self.reads<40 || (n.is_none() && self.missing<=8) {eprintln!("size {key:?} {n:?}");}
        n
    }
    fn file_read(&mut self,key:&str,off:u64,out:&mut[u8])->usize{
        self.reads+=1;
        crate::mem::mark_probe(|m|m.reads+=1);
        let n=u32::try_from(off).ok().and_then(|off|usize::try_from(unsafe{resource(key.as_ptr(),key.len(),off,out.as_mut_ptr(),out.len())}).ok()).unwrap_or(0);
        observe_asset_range(key,off,n as u32,true);
        field_window::cold(key,n as u32,off==0,n<out.len());
        if self.reads<30 {eprintln!("read {key:?} {off} {n}");}
        n
    }
    fn save_load(&mut self,key:&str)->Option<Vec<u8>>{self.saves.load(key)}
    fn save_store(&mut self,key:&str,data:&[u8]){self.saves.store(key,data)}
    fn save_delete(&mut self,key:&str){self.saves.delete(key)}
    fn checkpoint(&mut self)->Result<(),String>{self.saves.checkpoint()}
    fn gl(&mut self,mem:&mut Memory,id:u32,args:&[u32])->u32{
        self.gl+=1;
        crate::mem::mark_probe(|m|m.gl+=1);
        let name=crate::hle::gl::GL_FUNCS.get(id as usize).copied().map(|name|match name {
            "glGenFramebuffersOES"=>"glGenFramebuffers",
            "glGenRenderbuffersOES"=>"glGenRenderbuffers",
            "glBindFramebufferOES"=>"glBindFramebuffer",
            "glBindRenderbufferOES"=>"glBindRenderbuffer",
            "glDeleteFramebuffersOES"=>"glDeleteFramebuffers",
            "glDeleteRenderbuffersOES"=>"glDeleteRenderbuffers",
            "glRenderbufferStorageOES"=>"glRenderbufferStorage",
            "glFramebufferRenderbufferOES"=>"glFramebufferRenderbuffer",
            "glFramebufferTexture2DOES"=>"glFramebufferTexture2D",
            "glCheckFramebufferStatusOES"=>"glCheckFramebufferStatus",
            "glGenerateMipmapOES"=>"glGenerateMipmap",
            _=>name,
        });
        record(Audit::Call("gl"));
        match name.unwrap_or("") {
            "glBindBuffer"=>record(Audit::Bind(args[1])),
            "glDrawElements"|"glDrawArrays"=>record(Audit::Call("draw")),
            "glCreateShader"=>record(Audit::Call("shader_create")),
            "glCreateProgram"=>record(Audit::Call("program_create")),
            "glShaderSource"=>record(Audit::Call("source")),
            "glCompileShader"=>record(Audit::Call("compile")),
            "glLinkProgram"=>record(Audit::Call("link")),
            _=>()
        }
        if self.attributes.call(mem,name.unwrap_or(""),args){return 0;}
        if name==Some("glReadPixels") {
            let pack=u32::from_le_bytes(query(2,0x0d05).try_into().unwrap());
            let mut reply=vec![0u8;65536];
            return read_guest_pixels(mem,args,pack,|x,y,w,h,dst|{
                let n=unsafe{gpu(59,x as u32,reply.as_mut_ptr(),reply.len(),y as u32,w,h)};
                let error=u32::from_le_bytes(reply[..4].try_into().unwrap());
                assert_eq!(n,if error==0 {dst.len()+4}else{4},"bad pixel reply");
                if error==0 {dst.copy_from_slice(&reply[4..n]);}
                error
            });
        }
        if let Some(value)=shader::dispatch(mem,name.unwrap_or(""),args,self.trace_graphics){return value}
        if let Some(func @ ("glCopyTexImage2D"|"glCopyTexSubImage2D"))=name {
            let op=if func=="glCopyTexImage2D" {89}else{90};
            assert_eq!(args.len(),8);
            // The source is the current framebuffer. No guest pixels or
            // addresses cross this interface and no upload is recorded.
            return unsafe{texture(op,args.as_ptr(),std::ptr::null(),0)};
        }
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
            let p=upload_ptr(mem,addr,n);
            let error=unsafe{texture(if sub {55}else{54},args.as_ptr(),p,n)};
            assert_eq!(error,0,"driver error in {func}");
            record(Audit::Texture{n});
            return 0;
        }
        if id==0xffff_0001 {
            return unsafe{transfer(52,args[0],0,0,std::ptr::null_mut())};
        }
        if id==0xffff_0002 {
            let (target,addr,size)=(args[0],args[1],args[2]);
            assert!(size<=16<<20);
            let ptr=readback_ptr(mem,addr,size);
            for off in (0..size).step_by(65536){
                let n=(size-off).min(65536);
                assert_eq!(unsafe{transfer(53,target,n,off,ptr.add(off as usize))},n);
            }
            return 0;
        }
        let delete_kind=match name {
            Some("glDeleteTextures")=>Some(0),
            Some("glDeleteFramebuffers")=>Some(1),
            Some("glDeleteRenderbuffers")=>Some(2),
            Some("glDeleteBuffers")=>Some(3),
            _=>None,
        };
        if let Some(kind)=delete_kind {
            let (count,addr)=(args[0] as i32,args[1]);
            if count==0 {return 0;}
            assert!(count<=4096,"too many deletion object names");
            let n=count.max(0) as u32*4;
            assert!(n==0 || checked_range(addr,n as usize),"bad deletion object name array");
            let names=upload_ptr(mem,addr,n);
            let error=unsafe{transfer(57,count as u32,n,kind,names.cast_mut())};
            assert_eq!(error,0,"driver error in {name:?}");
            if kind==3 && count>0 {
                for word in mem.slice(addr,n as usize).chunks_exact(4) {
                    self.attributes.delete_buffer(u32::from_le_bytes(word.try_into().unwrap()));
                }
            }
            return 0;
        }
        if let Some(func @ ("glBufferData"|"glBufferSubData"))=name {
            let target=args[0];
            let alloc=func=="glBufferData";
            let (n,addr,param)=if alloc {(args[1],args[2],args[3])}else{(args[2],args[3],args[1])};
            assert!(matches!(target,0x8892|0x8893) && n<=16<<20,"bad target or signed size");
            if !alloc {assert!(param<=(16<<20)-n,"bad signed subdata offset");}
            let ptr=if alloc && addr==0 {std::ptr::null()} else {upload_ptr(mem,addr,n)};
            if self.gl<=100 {eprintln!("{func} target={target:#x} bytes={n} null={} usageOrOffset={param:#x}",addr==0);}
            // The transfer ABI also carries op 53. Only that op writes back.
            let actual=unsafe{transfer(if alloc {50}else{51},target,n,param,ptr.cast_mut())};
            assert!(if alloc {actual==n}else{actual>=param+n},"unexpected driver buffer size");
            record(Audit::Upload{id:self.attributes.bound_buffer(target),alloc,n,data:!ptr.is_null()});
            return 0;
        }
        if name==Some("glGetError") {
            let error=u32::from_le_bytes(query(4,0).try_into().unwrap());
            record(Audit::Error(error));
            return error;
        }
        if let Some(func @ ("glGetIntegerv"|"glGetFloatv"))=name {
            let (pname,addr)=(args[0],args[1]);
            let float=func=="glGetFloatv";
            let data=query(if float {3}else{2},pname);
            if data.is_empty(){return 0}
            assert!(checked_range(addr,data.len()),"GLint write exceeds guest memory");
            mem.write_bytes(addr,&data);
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
            mem.write_bytes(addr,&data);
            self.objects+=count;
            if generate==5 {
                for v in data.chunks_exact(4) {record(Audit::NewBuffer(u32::from_le_bytes(v.try_into().unwrap())))}
            }
            eprintln!("GLES {name:?} count={count} first={}",mem.r32(addr));
            return 0;
        }
        if name==Some("glCheckFramebufferStatus"){
            let status=u32::from_le_bytes(query(49,args[0]).try_into().unwrap());
            record(Audit::Call(if status==0x8cd5 {"fbo_ok"}else{"fbo_incomplete"}));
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
            "glGenerateMipmap"=>58,
            _=>panic!("GL backend required: {id} {name:?}"),
        };
        let mut reply=[0u8;4];
        let n=unsafe{gpu(op,args[0],reply.as_mut_ptr(),4,args[1],args[2],args[3])};
        assert_eq!(n,4);
        if op==32 {return u32::from_le_bytes(reply);} // glUseProgram
        assert_eq!(u32::from_le_bytes(reply),0,"driver error in {name:?}");
        if self.gl<=40 {eprintln!("GLES {name:?} ok");}
        0
    }
    fn java_call(&mut self,c:&str,n:&str,s:&str,args:&[JValue])->JValue{
        self.java_invoke(None,c,n,s,args)
    }
    fn java_invoke(&mut self,receiver:Option<u32>,c:&str,n:&str,s:&str,args:&[JValue])->JValue{
        if let Some(m)=&self.movie {
            if receiver.is_none() && s=="()V" && args.is_empty() && m.request==format!("{c}.{n}{s}") {
                assert!(!m.pending.get(),"duplicate video request");
                eprintln!("Movie requested {c}.{n}{s}");
                let frames=unsafe{movie()};
                assert!((1..=7200).contains(&frames),"video decode failed");
                m.pending.set(true);
                return JValue::Void;
            }
        }
        match self.env.invoke(receiver,c,n,s,args) {
            Ok(java::Reply::Value(value))=>value,
            Ok(java::Reply::Display(mode))=>{unsafe{display(mode)};JValue::Void}
            Err(reason)=>{
                self.java+=1;
                eprintln!("unhandled Java {c:?} {n:?} {s:?} receiver={} reason={reason}",
                    if receiver.is_some() {"instance"}else{"static"});
                panic!("unimplemented Java callback")
            }
        }
    }
}
impl Drop for ProbeHost {
    fn drop(&mut self) {
        eprintln!("{}",self.saves.summary());
        SAVE_OPENS.with(|c|{
            let v=c.borrow();
            eprintln!("Guest save opens app={} sdcard={} other={} write={} create={} root_queries={} root_reads={} root_writes={} init={} render={} last_epoch={}",
                v.app,v.sdcard,v.other,v.write,v.create,v.root,v.root_reads,v.root_writes,v.init,v.during_render,v.epoch);
        });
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
    let telephony=linked.activity_object("android/telephony/TelephonyManager");
    let trace_graphics=lines.clone().next()==Some("@trace-graphics");
    if trace_graphics {lines.next();}
    let trace_java=lines.clone().next()==Some("@trace-java");
    if trace_java {lines.next();}
    while let Some(spec)=lines.clone().next().and_then(|l|l.strip_prefix("@watch-asset ")) {
        add_asset_range(spec)?;
        lines.next();
    }
    let watch=if let Some(value)=lines.clone().next().and_then(|l|l.strip_prefix("@trace-heap ")) {
        lines.next();
        Some(value.parse::<u32>().ok().filter(|n|(1..=120).contains(n)).ok_or("bad heap frame")?)
    }else{None};
    let watch_init=lines.clone().next()==Some("@trace-heap-init");
    if watch_init {
        if watch.is_none(){return Err("heap initialization trace requires a frame".into())}
        lines.next();
    }
    let watch_next=lines.clone().next()==Some("@trace-heap-next");
    if watch_next {lines.next();}
    let workers=if let Some(value)=lines.clone().next().and_then(|l|l.strip_prefix("@workers ")) {
        lines.next();
        Some(value.parse::<u64>().ok().filter(|n|*n<=400_000).ok_or("bad worker budget")?)
    }else{None};
    let early=lines.clone().next()==Some("@workers-before-render");
    if early {
        if workers.unwrap_or(0)==0 {return Err("early service needs a positive budget".into())}
        lines.next();
    }
    let pace_audio=lines.clone().next()==Some("@pace-audio");
    if pace_audio {lines.next();}
    PACE_AUDIO.with(|state|state.set(pace_audio));
    JAVA_AUDIT.with(|state|state.set(trace_java.then_some(0)));
    LOADER_MISSES.with(|seen|seen.set(0));
    let mut dex_keys=Vec::new();
    while let Some(key)=lines.clone().next().and_then(|l|l.strip_prefix("@dex ")){
        if dex_keys.len()>=16 || !key.ends_with("()[B"){return Err("bad DEX plan".into())}
        dex_keys.push(key.to_owned());
        lines.next();
    }
    let mut field=None;
    let mut replacement=None;
    if let Some(value)=lines.clone().next().and_then(|l|l.strip_prefix("@dex-reference ")){
        if activity.is_none() || dex_keys.is_empty() || value.is_empty() || value.len()>128 {
            return Err("bad DEX activity binding".into());
        }
        field=Some(value.to_owned());
        lines.next();
        if lines.clone().next()==Some("@intro-recreate"){
            lines.next();
            let (class,_)=getter.trim().split_once('.').ok_or("missing activity class")?;
            if !lines.clone().next().is_some_and(|s|s.starts_with("@lifecycle ")){
                return Err("invalid intro lifecycle".into())
            }
            replacement=Some(linked.activity_object(class));
        }
    }
    let movie=if let Some(spec)=lines.clone().next().and_then(|l|l.strip_prefix("@movie ")){
        lines.next();
        let (request,completion)=spec.split_once(' ').ok_or("bad movie binding")?;
        if !request.ends_with("()V")||!completion.ends_with(" ()V") ||
            !lines.clone().next().is_some_and(|l|l.starts_with("@lifecycle ")) {
            return Err("invalid video lifecycle".into());
        }
        Some(Movie{request:request.into(),completion:completion.into(),pending:Default::default()})
    }else{None};
    let lifecycle=lines.clone().next().and_then(|s|s.strip_prefix("@lifecycle "));
    let scheduled=lifecycle.is_some();
    if watch_next {
        let frame=watch.ok_or("next heap trace requires a frame")?;
        let frames=lifecycle.and_then(|s|s.split_ascii_whitespace().nth(2))
            .and_then(|n|n.parse::<u32>().ok());
        if !frames.is_some_and(|n|frame<n && n<=120) {
            return Err("next heap trace requires a scheduled following frame".into())
        }
    }
    if workers.is_some() && !scheduled {return Err("workers require lifecycle".into())}
    if pace_audio && !scheduled {return Err("audio pacing requires lifecycle".into())}
    if field.is_some() && !scheduled {return Err("DEX activity requires lifecycle".into());}
    let binding=activity.map(|(getter,id)|java::Activity::new(getter,id,field,replacement,scheduled)).transpose()?;
    let env=java::Environment::new(constants,&dex_keys,binding.clone(),telephony,bytes,emit)?;
    let resources=env.resources.clone();
    if resources.is_some() && !scheduled {return Err("resource binding requires lifecycle".into())}
    RESOURCE_TRACE.with(|s|*s.borrow_mut()=resources.as_ref().map(|r|(r.owner().to_owned(),0)));
    field_window::reset(watch_init);
    let host=ProbeHost{saves:Default::default(),env,movie:movie.clone(),trace_graphics,attributes:Default::default(),reads:0,missing:0,gl:0,java:0,logs:0,objects:0};
    let mut rt=linked.attach(roots,Box::new(host),false)?;
    if let Some(n)=watch {rt.watch_heap_frame(n,watch_init,watch_next);}
    eprintln!("starting {libs:?}");
    if let Some(spec)=lifecycle {
        let calls:Vec<_>=lines.skip(1).collect();
        schedule(rt,&libs,spec,&calls,movie,binding,resources,workers,early)?;
    }else{
        rt.start(&libs)?;
        crate::mem::mark_probe(|m|m.stage="direct");
        eprintln!("PASS constructors and JNI_OnLoad");
        for line in lines {
            if line=="@present" {unsafe{present()};continue;}
            invoke(&mut rt,&[line])?;
        }
        if watch_init {rt.report_direct_reads();}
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
fn schedule(rt:crate::bundle::Runtime,libs:&[&str],spec:&str,calls:&[&str],movie:Option<Movie>,binding:Option<java::Activity>,
            resources:Option<std::rc::Rc<java::ResourceLink>>,workers:Option<u64>,early:bool)->Result<(),String>{
    use crate::activity::{Activity,CreateScope,Event};
    let fields=spec.split_ascii_whitespace().map(str::parse::<u32>)
        .collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?;
    let [width,height,frames,c,s,r,process @ ..]=fields.as_slice() else {return Err("bad lifecycle fields".into())};
    let (width,height,frames,c,s,r)=(*width,*height,*frames,*c,*s,*r);
    if !(1..=4096).contains(&width)||!(1..=4096).contains(&height)||!(1..=120).contains(&frames)
        ||s==0||r==0||u64::from(c)+u64::from(s)+u64::from(r)>=calls.len() as u64 {
        return Err("invalid lifecycle bounds".into());
    }
    let (create,rest)=calls.split_at(c as usize);
    let mut create_scope=CreateScope::new(create.len(),process.iter().map(|&i|i as usize).collect())?;
    if let Some(link)=&resources {
        if binding.is_none() || create.iter().filter(|line|link.matches(line)).count()!=1 {
            return Err("expected one scheduled resource initialization".into())
        }
        if process.iter().any(|&i|link.matches(create[i as usize])){
            return Err("Activity resource initialization cannot be process-scoped".into());
        }
    }
    let (init,rest)=rest.split_at(s as usize);
    let (resize,tail)=rest.split_at(r as usize);
    let (render,touch)=tail.split_at(tail.iter().position(|l|l.starts_with("@touch ")).unwrap_or(tail.len()));
    if render.is_empty() || (!touch.is_empty() && (frames<16 || width<4 || height<2 ||
        touch.len()!=3 || touch.iter().any(|l|!l.starts_with("@touch ") || !l.ends_with(" (III)V") ||
            l.split_ascii_whitespace().count()!=5))) {
        return Err("invalid touch plan".into())
    }
    let mut frame=0usize;
    let mut activity=0;
    let mut driver=Activity::create(rt,libs,|rt,event|{
        if event==Event::Create {activity+=1;}
        SAVE_OPENS.with(|c|c.borrow_mut().epoch=0);
        crate::mem::mark_probe(|m|m.stage=match event {
            Event::Create=>"create",Event::SurfaceCreated(_)=>"surface",Event::SurfaceChanged(..)=>"resize",
            Event::Frame(_)=>"render",_=>"lifecycle",
        });
        rt.mark_heap_epoch(activity,if matches!(event,Event::Frame(_)){(frame+1) as u32}else{0});
        if !matches!(event,Event::Frame(_)){eprintln!("host lifecycle {event:?}");}
        match event {
            Event::Create=>{
                if let Some(b)=&binding {b.create()?;}
                for i in create_scope.calls() {
                    let line=create[i];
                    invoke(rt,&[line])?;
                    if let Some(link)=resources.as_ref().filter(|r|r.matches(line)){
                        link.after_native()?;
                    }
                }
                Ok(())
            }
            Event::SurfaceCreated(_)|Event::SurfaceChanged(..)=>{
                let creating=matches!(event,Event::SurfaceCreated(_));
                invoke(rt,if creating {init}else{resize})?;
                if workers.is_some(){rt.worker_checkpoint(activity,if creating {"surface"}else{"resize"});}
                Ok(())
            }
            Event::Frame(_)=>{
                frame+=1;
                let mut remaining=workers;
                if frame==1 && workers.is_some() {
                    rt.worker_checkpoint(activity,"before-render");
                    if let Some(budget)=workers.filter(|_|early) {
                        crate::mem::mark_probe(|m|m.stage="early-workers");
                        let used=rt.service_workers(0,budget)?;
                        remaining=Some(budget.saturating_sub(used));
                        rt.worker_checkpoint(activity,"after-early-workers");
                        crate::mem::mark_probe(|m|m.stage="render");
                    }
                }
                // Frame events are suppressed while paused. Input is sent on
                // the guest thread, between complete native render calls.
                if !touch.is_empty() && matches!(frame,12|14|16) {
                    let index=(frame-12)/2;
                    let x=if index==0 {width/4} else {width/2};
                    let method=touch[index].strip_prefix("@touch ").ok_or("touch entry")?;
                    let call=format!("{method} {x} {} 0",height/2);
                    crate::mem::mark_probe(|m|m.stage="touch");
                    invoke(rt,&[call.as_str()])?;
                    crate::mem::mark_probe(|m|m.stage="render");
                    eprintln!("touch returned before frame={frame} phase={index} x={x} y={} id=0",height/2);
                }
                invoke(rt,render)?;
                unsafe{present()};
                // Never re-enter the ARM interpreter from inside a Java callback.
                if let Some(m)=&movie {
                    if m.pending.replace(false){invoke(rt,&[m.completion.as_str()])?;}
                }
                if let Some(budget)=remaining {
                    crate::mem::mark_probe(|m|m.stage="workers");
                    rt.service_workers(frame,budget)?;
                }
                Ok(())
            }
            Event::Destroy=>{
                if let Some(link)=&resources{
                    link.retire()?;
                }
                if let Some(b)=&binding {b.retire()?;}
                Ok(())
            }
            Event::Resume|Event::Pause|Event::SurfaceDestroyed(_)=>Ok(()),
            Event::RenderFocus(..)=>Err("renderer focus requires an explicit native binding".into()),
        }
    })?;
    driver.resume()?;
    let mut surface=driver.surface_created()?;
    if driver.frame(surface)? {return Err("frame before resize".into());}
    if !driver.surface_changed(surface,width,height)? {return Err("surface lost".into());}
    if let Some(b)=&binding {
        if b.recreates() {
            let old=surface;
            driver.recreate(|| {
                if !b.retired(){return Err("stale intro binding".into())}
                let count=unsafe{self::movie()};
                if !(1..=7200).contains(&count){return Err("intro decode incomplete".into())}
                b.prepare_replacement()?;
                eprintln!("intro decoded frames={count} recreating host activity");
                Ok(())
            })?;
            driver.resume()?;
            surface=driver.surface_created()?;
            if !driver.surface_changed(surface,width,height)? || driver.frame(old)? || b.generation()?!=2{
                return Err("invalid recreated surface".into());
            }
            eprintln!("intro lifecycle new surface active, old surface retired");
        }
    }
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
    if binding.is_some_and(|b|!b.retired()){return Err("unreleased DEX activity".into());}
    eprintln!("PASS host lifecycle frames={frames}");
    Ok(())
}
