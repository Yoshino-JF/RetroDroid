//! Co-resident, reviewed ARM32 ELF inputs. Linking has no CPU or host callbacks.
//! One address space per set, no filesystem or host dynamic linker fallback.
use crate::{
    bridge::Engine, direct::{check_elf,Roots}, hle::{self,Flow}, loader::{self,LoadedLib},
    mem::{Memory,LIB_BASE,STATIC_BASE}, platform::Platform, Emu,
};
use std::collections::{HashMap,HashSet,VecDeque};

const SYSTEM: &[&str] = &[
    "libc.so","libm.so","libdl.so","libstdc++.so","liblog.so","libz.so","libandroid.so",
    "libEGL.so","libGLESv1_CM.so","libGLESv2.so","libOpenSLES.so","libjnigraphics.so",
];

struct Spec {
    name: String,
    needed: Vec<String>,
    align: u32,
    span: u32,
}

// Read DT_NEEDED and DT_SONAME before mapping, including stripped images.
// Dynamic string addresses are virtual addresses, not necessarily file offsets.
fn spec(bytes: &[u8]) -> Result<Spec,String> {
    check_elf(bytes)?;
    let word = |i: usize| -> Result<u32,String> {
        Ok(u32::from_le_bytes(bytes.get(i..i+4).ok_or("truncated ELF word")?.try_into().unwrap()))
    };
    let ph = word(28)? as usize;
    let stride = u16::from_le_bytes([bytes[42],bytes[43]]) as usize;
    let count = u16::from_le_bytes([bytes[44],bytes[45]]) as usize;
    if stride != 32 || count == 0 || count > 512 { return Err("unsupported ELF program table".into()); }
    let mut loads = Vec::new();
    let (mut align, mut span) = (4096u32,0u32);
    let mut dynamic = None;
    for i in 0..count {
        let p = ph+i*stride;
        let (kind,offset,va,file,mem) = (word(p)?,word(p+4)?,word(p+8)?,word(p+16)?,word(p+20)?);
        if kind != 1 && kind != 2 { continue; }
        if offset as u64 + file as u64 > bytes.len() as u64 || file > mem {
            return Err("invalid ELF file range".into());
        }
        if kind == 2 {
            if dynamic.replace((offset as usize,file as usize)).is_some() || file % 8 != 0 {
                return Err("invalid PT_DYNAMIC".into());
            }
        } else {
            let a = word(p+28)?.max(1);
            if !a.is_power_of_two() || va % a != offset % a { return Err("invalid segment alignment".into()); }
            align = align.max(a);
            span = span.max(va.checked_add(mem).ok_or("ELF size overflow")?);
            loads.push((va,offset,file));
        }
    }
    let (start,len) = dynamic.ok_or("no PT_DYNAMIC")?;
    let (mut table,mut size,mut name) = (None,None,None);
    let mut needed = Vec::new();
    let mut terminated = false;
    for pos in (start..start+len).step_by(8) {
        let value = word(pos+4)?;
        match word(pos)? {
            0 => {terminated=true;break;}
            1 => needed.push(value),
            5 => table=Some(value),
            10 => size=Some(value),
            14 => name=Some(value),
            7 | 36 | 0x6000000f | 0x60000011 | 0x6fffe000 => return Err("unsupported relocation format".into()),
            _ => {}
        }
    }
    if !terminated || span == 0 { return Err("incomplete dynamic image".into()); }
    let addr = table.ok_or("missing DT_STRTAB")?;
    let len = size.ok_or("missing DT_STRSZ")?;
    let pos = loads.iter().find_map(|&(va,offset,file)| {
        let rel = addr.checked_sub(va)?;
        (rel.checked_add(len)? <= file).then(|| offset as usize + rel as usize)
    }).ok_or("unmapped dynamic strings")?;
    let strings = &bytes[pos..pos+len as usize];
    let read = |off: u32| -> Result<String,String> {
        let b = strings.get(off as usize..).ok_or("bad dynamic name offset")?;
        let n = b.iter().position(|c| *c==0).ok_or("unterminated dynamic name")?;
        if !(1..=255).contains(&n) || !b[..n].iter().all(|c| c.is_ascii_alphanumeric() || b"_+.-".contains(c)) {
            return Err("invalid SONAME or dependency name".into());
        }
        Ok(String::from_utf8(b[..n].to_vec()).unwrap())
    };
    let name = read(name.ok_or("bundle requires DT_SONAME")?)?;
    if SYSTEM.contains(&name.as_str()) { return Err(format!("reserved system library {name}")); }
    let needed = needed.into_iter().map(read).collect::<Result<Vec<_>,_>>()?;
    Ok(Spec{name,needed,align,span})
}

fn order(specs: &[Spec]) -> Result<Vec<usize>,String> {
    let mut names = HashSet::new();
    for s in specs {
        if !names.insert(&s.name) { return Err(format!("duplicate SONAME {}",s.name)); }
    }
    for s in specs {
        for dep in &s.needed {
            if !SYSTEM.contains(&dep.as_str()) && !names.contains(dep) {
                return Err(format!("{} missing dependency {dep}",s.name));
            }
        }
    }
    let mut result: Vec<usize> = Vec::new();
    while result.len()<specs.len() {
        let i = specs.iter().enumerate().position(|(i,s)| !result.contains(&i) &&
            s.needed.iter().all(|n| SYSTEM.contains(&n.as_str()) ||
                result.iter().any(|&j| specs[j].name==*n))).ok_or("cyclic dependencies")?;
        result.push(i);
    }
    Ok(result)
}

#[derive(Default)]
pub(crate) struct Modules {
    pub(crate) extra: Vec<LoadedLib>,
    names: Vec<String>,
    handles: Vec<u32>,
    scopes: Vec<Vec<usize>>,
    error: u32,
    pending_errors: HashSet<u32>,
    methods: HashMap<(String,String,String),u32>,
    classes: HashMap<String,u32>,
}

pub struct Linked {
    mem: Memory,
    hle: hle::State,
    images: Vec<LoadedLib>,
    modules: Modules,
    resolved: Vec<(usize,usize)>,
}

fn code(lib: &LoadedLib, address: u32) -> bool {
    lib.executable.iter().any(|r| r.contains(&(address & !1)))
}

impl Linked {
    #[cfg(any(compat_probe,art_loader))]
    pub(crate) fn activity_object(&mut self,class:&str)->u32{
        self.hle.jni.new_obj(crate::hle::jni::JObj::Other(class.into()))
    }
    pub fn link(inputs: &[&[u8]]) -> Result<Self,String> {
        if inputs.is_empty() || inputs.len()>32 { return Err("expected 1..32 images".into()); }
        let specs = inputs.iter().map(|b| spec(b)).collect::<Result<Vec<_>,_>>()?;
        let sequence = order(&specs)?;
        let mut modules = Modules::default();
        let mut end = LIB_BASE;
        let mut bases = Vec::new();
        for &i in &sequence {
            let s = &specs[i];
            let base = end.checked_add(s.align-1).ok_or("alignment overflow")? & !(s.align-1);
            end = base.checked_add(s.span).ok_or("image end overflow")?;
            if end > STATIC_BASE { return Err(format!("{} exceeds shared library window",s.name)); }
            bases.push(base);
            modules.names.push(s.name.clone());
            modules.handles.push(0);
        }
        let mut images: Vec<LoadedLib> = Vec::new();
        let mut resolved = Vec::new();
        let mut mem = Memory::new();
        let mut hle = hle::State::new(&mut mem);
        modules.error = hle.static_alloc(64,4);
        mem.write_cstr(modules.error,b"guest library, symbol or handle unavailable");
        hle.registry.insert("dlopen",open);
        hle.registry.insert("dlsym",symbol);
        hle.registry.insert("dlclose",close);
        hle.registry.insert("dlerror",error);
        for (slot,&i) in sequence.iter().enumerate() {
            let mut scope = Vec::new();
            let mut pending = VecDeque::from([slot]);
            while let Some(parent) = pending.pop_front() {
                for dep in &specs[sequence[parent]].needed {
                    if let Some(j) = modules.names.iter().position(|s| s==dep) {
                        if !scope.contains(&j) { scope.push(j); pending.push_back(j); }
                    }
                }
            }
            let mut cross = HashSet::new();
            let mut host = HashSet::new();
            let lib = loader::load_elf(&mut mem,inputs[i],bases[slot],&mut |name,func| {
                if let Some(&addr) = scope.iter().find_map(|&j| images[j].exports.get(name)) {
                    cross.insert(name.to_owned());
                    return addr;
                }
                host.insert(name.to_owned());
                hle.resolve_import(name,func)
            })?;
            if !hle.missing.is_empty() {
                return Err(format!("{} unregistered imports: {}",specs[i].name,hle.missing.join(", ")));
            }
            if lib.size != specs[i].span || lib.init_array.iter().chain(&lib.fini_array)
                .chain(lib.exports.get("JNI_OnLoad")).chain(lib.exports.get("JNI_OnUnload"))
                .any(|&pc| !code(&lib,pc)) {
                return Err(format!("{} invalid executable entry",specs[i].name));
            }
            modules.scopes.push(scope);
            resolved.push((host.len(),cross.len()));
            images.push(lib);
        }
        Ok(Self {mem,hle,images,modules,resolved})
    }

    pub fn report(&self) -> Vec<String> {
        self.images.iter().enumerate().map(|(i,lib)| {
            let (host,cross) = self.resolved[i];
            format!("{} [0x{:x},0x{:x}) host={} peer={} init={} fini={} onload={} onunload={}",
                self.modules.names[i],lib.base,lib.base+lib.size,host,cross,lib.init_array.len(),
                lib.fini_array.len(),lib.exports.contains_key("JNI_OnLoad"),lib.exports.contains_key("JNI_OnUnload"))
        }).collect()
    }

    // Explicit transition to execution capability, only for trusted test libraries.
    pub fn attach(mut self, roots: Roots, host:Box<dyn Platform>, jit:bool) -> Result<Runtime,String> {
        roots.check_host(host.as_ref())?;
        self.hle.vfs.roots=roots;
        let first=self.images.remove(0);
        self.modules.extra=self.images;
        let mut emu=Emu::from_linked(self.mem,self.hle,first,host,self.modules)?;
        if jit { emu.native=Some(Engine::attach(&mut emu)?); }
        Ok(Runtime{emu,phase:Phase::Linked,registered:Vec::new()})
    }
}

fn image(e:&Emu,i:usize) -> &LoadedLib {
    if i==0 { &e.lib } else { &e.modules.extra[i-1] }
}

// Opaque guest handles refer only to members of the prelinked set. They
// never open a new file or map a library from the machine running this test.
const HANDLE: u32 = 0x7100_0000;
fn handle(e:&Emu) -> Option<usize> {
    let index = e.arg(0).checked_sub(HANDLE)? as usize;
    (*e.modules.handles.get(index)? > 0).then_some(index)
}
fn result(e:&mut Emu, value:Option<u32>, failed:u32) -> Flow {
    if value.is_none() { e.modules.pending_errors.insert(e.hle.threads.cur_tid()); }
    e.ret(value.unwrap_or(failed));
    Flow::Ret
}
fn open(e:&mut Emu) -> Flow {
    let name=e.mem.cstr(e.arg(0));
    let slot=e.modules.names.iter().position(|s| s==&name);
    let value=slot.and_then(|i| {
        e.modules.handles[i]=e.modules.handles[i].checked_add(1)?;
        Some(HANDLE+i as u32)
    });
    #[cfg(compat_probe)]
    if value.is_none(){
        let class=match name.as_str(){
            "libEGL.so"|"libGLESv1_CM.so"|"libGLESv2.so"=>"graphics",
            "libOpenSLES.so"=>"audio",
            ""=>"empty",
            n if SYSTEM.contains(&n)=>"system",
            _=>"other",
        };
        crate::probe::loader_miss(false,class)
    }
    result(e,value,0)
}
fn symbol(e:&mut Emu) -> Flow {
    let name=e.mem.cstr(e.arg(1));
    let value=handle(e).and_then(|i| {
        std::iter::once(&i).chain(&e.modules.scopes[i])
            .find_map(|&j| image(e,j).exports.get(&name).copied())
    });
    #[cfg(compat_probe)]
    if value.is_none(){crate::probe::loader_miss(true,"symbol")}
    result(e,value,0)
}
fn close(e:&mut Emu) -> Flow {
    let value=handle(e).map(|i| {e.modules.handles[i]-=1;0});
    result(e,value,u32::MAX)
}
fn error(e:&mut Emu) -> Flow {
    let pending=e.modules.pending_errors.remove(&e.hle.threads.cur_tid());
    e.ret(if pending {e.modules.error} else {0});
    Flow::Ret
}

// Android ARM32 JNINativeMethod is a triple of guest pointers. Validate
// the whole batch before publishing any of it. Never dereference host pointers.
fn method_text(mem:&Memory,p:u32) -> Option<String> {
    if p==0 || p as usize>=crate::mem::GUEST_SIZE {return None;}
    let bytes=mem.slice(p,(crate::mem::GUEST_SIZE-p as usize).min(4096));
    let n=bytes.iter().position(|b| *b==0)?;
    if n==0 {return None;}
    std::str::from_utf8(&bytes[..n]).ok().map(str::to_owned)
}

pub(crate) fn register_natives(e:&mut Emu,remove:bool) -> Flow {
    let (class,table,count)=(e.arg(1),e.arg(2),e.arg(3));
    let Some(hle::jni::JObj::Class(name))=e.hle.jni.get(class) else {
        e.ret(u32::MAX);
        return Flow::Ret;
    };
    let name=name.clone();
    if remove {
        e.modules.methods.retain(|(c,_,_),_| *c!=name);
        e.modules.classes.remove(&name);
        e.ret(0);
        return Flow::Ret;
    }
    let batch=(|| {
        if count>4096 || table==0 || table as u64+12*count as u64>crate::mem::GUEST_SIZE as u64 {
            return None;
        }
        let mut methods=HashMap::new();
        for i in 0..count {
            let row=table+12*i;
            let method=method_text(&e.mem,e.mem.r32(row))?;
            let sig=method_text(&e.mem,e.mem.r32(row+4))?;
            let pc=e.mem.r32(row+8);
            if !sig.starts_with('(') || !sig.contains(')') ||
                !std::iter::once(&e.lib).chain(&e.modules.extra).any(|lib| code(lib,pc)) {
                return None;
            }
            if methods.insert((name.clone(),method,sig),pc).is_some() {return None;}
        }
        Some(methods)
    })();
    if let Some(methods)=batch {
        e.modules.methods.extend(methods);
        e.modules.classes.insert(name,class);
        e.ret(0);
    } else {
        e.ret(u32::MAX);
    }
    Flow::Ret
}

pub(crate) fn jni_version(v:u32) -> bool {
    matches!(v,0x00010001|0x00010002|0x00010004|0x00010006)
}
#[derive(PartialEq)]
enum Phase { Linked, Ready, SavingShutdown, Failed, Stopped }

pub struct Runtime {
    emu: Emu,
    phase: Phase,
    registered: Vec<usize>,
}

impl Runtime {
    /// Use only when the backend actually loses its GL object namespace.
    pub fn discard_buffer_mappings(&mut self) -> usize {
        crate::hle::gl::discard_buffer_mappings(&mut self.emu)
    }

    #[cfg(compat_probe)]
    fn worker_states(&self)->[usize;4] {
        use crate::hle::thread::TState;
        let mut states=[0usize;4];
        for t in self.emu.hle.threads.list.iter().skip(1) {
            states[match t.state {
                TState::Ready=>0,TState::Sleeping(_)=>1,TState::Done=>3,_=>2,
            }]+=1;
        }
        states
    }

    #[cfg(compat_probe)]
    pub(crate) fn worker_checkpoint(&self,activity:u32,stage:&str) {
        let [ready,sleeping,waiting,done]=self.worker_states();
        crate::probe::emit(&format!("worker checkpoint activity={activity} stage={stage} ready={ready} sleeping={sleeping} waiting={waiting} done={done} switches={}",self.emu.hle.threads.switches));
    }

    // Rendering can return before the cooperative scheduler runs a mixer.
    // Give existing workers a bounded turn, on the same ARM owner thread.
    #[cfg(art_loader)]
    pub(crate) fn service_audio(&mut self)->Result<(),String> {
        if self.phase!=Phase::Ready {return Err("worker service outside ready phase".into());}
        if !self.emu.hle.jni.playing_audio(){return Ok(());}
        let result=crate::hle::thread::run_background(&mut self.emu,120_000);
        if result.is_err(){self.phase=Phase::Failed;}
        result
    }

    // Optional desktop experiment. Only already-created guest threads run,
    // on the existing interpreter, between completed foreground calls.
    #[cfg(compat_probe)]
    pub(crate) fn service_workers(&mut self,frame:usize,budget:u64)->Result<u64,String> {
        use crate::hle::thread::run_background;
        if self.phase!=Phase::Ready || budget>400_000 {return Err("invalid worker service request".into())}
        let states=self.worker_states();
        let start=self.emu.icount;
        let switches=self.emu.hle.threads.switches;
        let result=run_background(&mut self.emu,budget);
        let used=self.emu.icount-start;
        if frame==1 || frame%8==0 || result.is_err() || (frame<=4 && used>0) {
            let [ready,sleeping,waiting,done]=states;
            crate::probe::emit(&format!("workers frame={frame} ready={ready} sleeping={sleeping} waiting={waiting} done={done} switches={switches} idle_instructions={used} idle_switches={}",
                self.emu.hle.threads.switches-switches));
        }
        if result.is_err() {self.phase=Phase::Failed;}
        result.map(|()|used)
    }

    #[cfg(compat_probe)]
    pub(crate) fn watch_heap_frame(&mut self,frame:u32,include_init:bool,include_next:bool) {
        self.emu.mem.watch_frame(frame);
        if include_init {self.emu.mem.watch_initialization();}
        if include_next {self.emu.mem.watch_next_frame();}
    }

    #[cfg(compat_probe)]
    pub(crate) fn report_direct_reads(&self) {
        let now=crate::mem::Milestone::now();
        crate::probe::field_window::report(Default::default(),now,&self.emu.hle.heap,None,0,Some(now.io.totals()));
    }

    #[cfg(compat_probe)]
    pub(crate) fn mark_heap_epoch(&mut self,activity:u32,frame:u32) {
        self.emu.hle.heap.mark_epoch(activity,frame);
        self.emu.mem.write_epoch(frame);
    }

    fn index(&self,name:&str) -> Result<usize,String> {
        self.emu.modules.names.iter().position(|s|s==name).ok_or_else(||format!("unknown library {name}"))
    }

    // ELF constructors follow dependency order. The adapter explicitly names
    // Java-loaded libraries, since DT_NEEDED alone never implies JNI_OnLoad.
    pub fn start(&mut self,java_loads:&[&str]) -> Result<(),String> {
        if self.phase!=Phase::Linked {return Err("already started or stopped".into());}
        let mut plan=Vec::new();
        for name in java_loads {
            let i=self.index(name)?;
            if !plan.contains(&i) {plan.push(i);}
        }
        self.phase=Phase::Failed;
        #[cfg(compat_probe)]
        crate::mem::mark_probe(|m|m.stage="constructors");
        for i in 0..self.emu.modules.names.len() {
              for (n,pc) in image(&self.emu,i).init_array.clone().into_iter().enumerate() {
                  self.emu.call(pc,&[]).map_err(|err|format!("{} constructor {n} at {pc:#x}: {err}",self.emu.modules.names[i]))?;
              }
        }
        #[cfg(compat_probe)]
        crate::mem::mark_probe(|m|m.stage="jni-load");
        for i in plan {
            self.register_java_image(i)?;
        }
        self.phase=Phase::Ready;
        Ok(())
    }

    fn register_java_image(&mut self,i:usize) -> Result<(),String> {
        if let Some(&pc)=image(&self.emu,i).exports.get("JNI_OnLoad") {
            let vm=self.emu.hle.jni.vm;
            let version=self.emu.call(pc,&[vm,0]).map_err(|err|format!("{} JNI_OnLoad: {err}",self.emu.modules.names[i]))?;
            if !jni_version(version) {
                // Only previously accepted JNI libraries receive OnUnload.
                self.teardown()?;
                return Err(format!("{} rejected JNI version 0x{version:x}",self.emu.modules.names[i]));
            }
        }
        self.registered.push(i);
        Ok(())
    }

    /// A subsequent System.loadLibrary for a previously linked ELF. Never
    /// reopen a file, rerun constructors or accept an unreviewed module.
    pub fn load_java_library(&mut self,name:&str) -> Result<(),String> {
        if self.phase!=Phase::Ready {return Err("runtime not ready".into());}
        let i=self.index(name)?;
        if self.registered.contains(&i) {return Ok(());}
        self.phase=Phase::Failed;
        self.register_java_image(i)?;
        self.phase=Phase::Ready;
        Ok(())
    }

    pub fn call(&mut self,library:&str,export:&str,args:&[u32]) -> Result<u32,String> {
        if self.phase!=Phase::Ready {return Err("runtime not ready".into());}
        if args.len()>256 {return Err("too many raw call arguments".into());}
        let lib=image(&self.emu,self.index(library)?);
        let pc=*lib.exports.get(export).ok_or_else(||format!("no export {export} in {library}"))?;
        if !code(lib,pc) || matches!(export,"JNI_OnLoad"|"JNI_OnUnload") {
            return Err("invalid public call target".into());
        }
        let result=self.emu.call(pc,args);
        if result.is_err() {self.phase=Phase::Failed;}
        result
    }

    /// Caller supplies a verified static declaration. Registration alone
    /// cannot tell static from instance methods. Accept only jint arguments
    /// and jint/void results; do not guess object handles or ABI padding.
    pub fn call_static_ints(&mut self,class:&str,method:&str,sig:&str,args:&[i32])
        -> Result<Option<i32>,String> {
        if self.phase!=Phase::Ready {return Err("runtime not ready".into());}
        let (params,ret)=sig.strip_prefix('(').and_then(|s|s.split_once(')')).ok_or("invalid JNI signature")?;
        if !matches!(ret,"I"|"V") || params.len()!=args.len() || args.len()>255 || !params.bytes().all(|b|b==b'I') {
            return Err("unsupported JNI signature or arity".into());
        }
        let key=(class.to_owned(),method.to_owned(),sig.to_owned());
        let pc=*self.emu.modules.methods.get(&key).ok_or("no registered native for descriptor")?;
        let handle=*self.emu.modules.classes.get(class).ok_or("class not registered")?;
        let mut words=vec![self.emu.hle.jni.env,handle];
        words.extend(args.iter().map(|&n|n as u32));
        match self.emu.call(pc,&words) {
            Ok(v)=>Ok((ret=="I").then_some(v as i32)),
            Err(err)=>{self.phase=Phase::Failed;Err(err)}
        }
    }

    pub fn checkpoint(&mut self) -> Result<(),String> {
        if self.phase!=Phase::Ready {return Err("runtime not ready".into());}
        self.emu.checkpoint()
    }

    // Test-only explicit static JNI exports. The host must check the descriptor
    // and owner against the DEX before writing the probe plan.
    #[cfg(any(compat_probe,art_loader))]
    pub(crate) fn probe_static(&mut self,lib:&str,class:&str,method:&str,sig:&str,args:&[i32])
        -> Result<Option<i32>,String> {
        if !class.split('/').chain(std::iter::once(method)).all(|s| !s.is_empty() && s.bytes().all(|b|b.is_ascii_alphanumeric()))
            || args.len()>16 || ![format!("({})V","I".repeat(args.len())),format!("({})I","I".repeat(args.len()))].contains(&sig.to_owned()) {
            return Err("unsupported probe signature".into());
        }
        let export=format!("Java_{}_{}",class.replace('/',"_"),method);
        let handle=self.emu.hle.jni.new_obj(crate::hle::jni::JObj::Class(class.into()));
        let mut words=vec![self.emu.hle.jni.env,handle];
        words.extend(args.iter().map(|&v|v as u32));
        self.call(lib,&export,&words).map(|v|sig.ends_with('I').then_some(v as i32))
    }

    // ARMv7 Android JNI passes scalar floats as softfp words. The adapter
    // verifies the non-static declaration and retains one handle per receiver.
    #[cfg(art_loader)]
    pub(crate) fn probe_instance_int(&mut self,lib:&str,class:&str,method:&str,receiver:&mut Option<u32>)
        -> Result<i32,String> {
        if !class.split('/').chain(std::iter::once(method)).all(|s| !s.is_empty() && s.bytes().all(|b|b.is_ascii_alphanumeric())) {
            return Err("unsupported receiver or method".into());
        }
        let handle=*receiver.get_or_insert_with(||self.emu.hle.jni.new_obj(crate::hle::jni::JObj::Other(class.into())));
        let export=format!("Java_{}_{}",class.replace('/',"_"),method);
        self.call(lib,&export,&[self.emu.hle.jni.env,handle]).map(|v|v as i32)
    }

    #[cfg(art_loader)]
    pub(crate) fn probe_three_floats(&mut self,lib:&str,class:&str,method:&str,receiver:&mut Option<u32>,args:[u32;3])
        -> Result<(),String> {
        if !class.split('/').chain(std::iter::once(method)).all(|s| !s.is_empty() && s.bytes().all(|b|b.is_ascii_alphanumeric())) {
            return Err("unsupported receiver or method".into());
        }
        let handle=*receiver.get_or_insert_with(||self.emu.hle.jni.new_obj(crate::hle::jni::JObj::Other(class.into())));
        let export=format!("Java_{}_{}",class.replace('/',"_"),method);
        self.call(lib,&export,&[self.emu.hle.jni.env,handle,args[0],args[1],args[2]]).map(|_|())
    }

    pub(crate) fn begin_frame(&mut self) {
        if let Some(cpu)=self.emu.native.as_mut() {cpu.begin_frame(self.emu.icount);}
    }

    pub(crate) fn shutdown_pending(&self)->bool { self.phase==Phase::SavingShutdown }

    pub fn shutdown(&mut self) -> Result<(),String> {
        if self.phase==Phase::Ready {
            self.phase=Phase::Failed;
            self.teardown()?;
            // JNI_OnUnload and finalizers have run and cannot be replayed.
            self.phase=Phase::SavingShutdown;
        }
        if !self.shutdown_pending() {return Err("runtime not ready".into());}
        self.emu.checkpoint()?;
        self.phase=Phase::Stopped;
        Ok(())
    }

    fn teardown(&mut self) -> Result<(),String> {
        let vm=self.emu.hle.jni.vm;
        for &i in self.registered.iter().rev() {
            if let Some(&pc)=image(&self.emu,i).exports.get("JNI_OnUnload") {
                self.emu.call(pc,&[vm,0])?;
            }
        }
        for i in (0..self.emu.modules.names.len()).rev() {
            for pc in image(&self.emu,i).fini_array.clone() {self.emu.call(pc,&[])?;}
        }
        self.emu.modules.methods.clear();
        self.emu.modules.classes.clear();
        Ok(())
    }
}

impl Runtime {
    #[cfg(art_jit)]
    pub(crate) fn warm_ranges(&self) -> Vec<std::ops::Range<u32>> {
        std::iter::once(&self.emu.lib).chain(self.emu.modules.extra.iter())
            .flat_map(|lib|lib.executable.iter().cloned()).collect()
    }
}
