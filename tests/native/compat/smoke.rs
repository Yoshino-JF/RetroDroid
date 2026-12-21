use crate::{direct::{Direct,Roots,check_segment},mem::{Memory,LIB_BASE,STATIC_BASE},platform::{Platform,JValue},hle};
use std::{cell::Cell, rc::Rc};
include!("storage_cases.rs");
include!("activity_cases.rs");

// Link a reviewed file as bytes only. No Emu, CPU, host platform, or guest calls.
fn link_report() -> Result<(),String> {
    let mut args=std::env::args_os().skip(1);
    let path=args.next().ok_or("missing library")?;
    if path=="--amz" {
        let file=args.next().ok_or("missing archive")?;
        let keys:Vec<_>=args.collect();
        if keys.is_empty(){return Err("expected member names".into())}
        return amz_probe(file.as_ref(),keys).map_err(|e|e.to_string());
    }
    if path=="--mount" {
        let index=args.next().ok_or("missing resource index")?;
        let payload=args.next().ok_or("missing payload")?;
        if args.next().is_some(){return Err("expected index and payload".into());}
        let mut pack=crate::storage::Pack::open(index.as_ref(),payload.as_ref())?;
        let (files,bytes,probes)=pack.probe().map_err(|e|e.to_string())?;
        println!("PASS read-only mount files={files} bytes={bytes} boundaryReads={probes} executed=0");
        return Ok(());
    }
    if path=="--group" {
        let files:Vec<_>=args.collect();
        if files.is_empty() || files.len()>32 {return Err("expected 1..32 libraries".into());}
        let bytes = files.iter().map(|p|std::fs::read(p).map_err(|e|e.to_string()))
            .collect::<Result<Vec<_>,_>>()?;
        let parts:Vec<_>=bytes.iter().map(|b|b.as_slice()).collect();
        let linked=crate::bundle::Linked::link(&parts)?;
        for row in linked.report(){println!("{row}");}
        println!("PASS group-link libraries={} executed=0",parts.len());
        return Ok(());
    }
    if args.next().is_some() {return Err("use --group for multiple libraries".into());}
    let bytes=std::fs::read(path).map_err(|err|err.to_string())?;
    crate::direct::check_elf(&bytes)?;
    let mut mem=Memory::new();
    let mut state=hle::State::new(&mut mem);
    let mut imports=std::collections::BTreeSet::new();
    let lib=crate::loader::load_elf(&mut mem,&bytes,LIB_BASE,&mut |name,func|{
        imports.insert(name.to_owned());
        state.resolve_import(name,func)
    })?;
    if !state.missing.is_empty() {
        return Err(format!("unregistered imports: {}",state.missing.join(", ")));
    }
    for pc in &lib.init_array {
        if !(lib.base..lib.base+lib.size).contains(&(pc & !1)) {
            return Err("constructor outside library".into());
        }
    }
    let jni=lib.exports.keys().filter(|n|n.starts_with("Java_")||*n=="JNI_OnLoad").count();
    println!("PASS link-only imports={} JNI={} end=0x{:x} constructors={} executed=0",
        imports.len(),jni,lib.base+lib.size,lib.init_array.len());
    Ok(())
}

#[no_mangle]
pub extern "C" fn link_only() -> i32 {
    match link_report() {
        Ok(()) => 0,
        Err(err) => { eprintln!("link-only: {err}"); 1 }
    }
}

#[derive(Default)]
struct Seen {saved:Cell<bool>,gl:Cell<u32>,read:Cell<bool>,logs:Cell<u8>,events:std::cell::RefCell<Vec<String>>,
    #[cfg(compat_gles)] surface:std::cell::RefCell<Option<Pbuffer>>}
struct Host(Rc<Seen>);
fn wide_bounds(e: &mut crate::Emu) {
    let old = e.cpu.r;
    let last = crate::mem::GUEST_SIZE as u32 - 4;
    let target = e.hle.scratch;
    e.mem.w32(last, 0x754c);
    e.mem.w32(target, 42);
    for (name, args) in [
        ("wmemset", [target, 1, u32::MAX]),
        ("wmemcpy", [target, last, 2]),
        ("wmemmove", [last, target, 2]),
        ("wmemcmp", [last, target, 2]),
        ("wcscmp", [last, last, 0]),
        ("wcsncpy", [target, last, 2]),
    ] {
        let f = e.hle.registry[name];
        e.cpu.r[..3].copy_from_slice(&args);
        assert!(matches!(f(e), hle::Flow::Fault(_)), "{name} must reject an invalid range");
        assert_eq!(e.mem.r32(target), 42);
        assert_eq!(e.mem.r32(last), 0x754c);
    }
    e.mem.w32(last, 0);
    e.mem.w32(target, 0);
    e.cpu.r = old;
}
fn numeric_cases(e:&mut crate::Emu){
    let mut run=|suffix:&str,first:u64,second:u64|->Option<u64>{
        let f=e.hle.registry[format!("__aeabi_{suffix}").as_str()];
        let old=e.cpu.r;
        e.cpu.r[..4].copy_from_slice(&[first as u32,(first>>32)as u32,second as u32,(second>>32)as u32]);
        let result=match f(e){
            hle::Flow::Ret=>Some(e.arg64(0)),
            hle::Flow::Fault(_)=>None,
            _=>panic!("unexpected helper control flow"),
        };
        e.cpu.r=old;result
    };
    let pair=|a:f32,b:f32|a.to_bits() as u64|((b.to_bits() as u64)<<32);
    for (op,v) in [("add",9.0f64),("sub",3.),("mul",18.),("div",2.)]{
        assert_eq!(run(&format!("d{op}"),6f64.to_bits(),3f64.to_bits()),Some(v.to_bits()));
        assert_eq!(run(&format!("f{op}"),pair(6.,3.),0).unwrap() as u32,(v as f32).to_bits());
    }
    for (a,b) in [(1f64,2f64),(2.,1.),(-0.,0.),(f64::NAN,1.)]{
        for (op,v) in [("eq",a==b),("ge",a>=b),("gt",a>b),("le",a<=b),("lt",a<b)]{
            assert_eq!(run(&format!("dcmp{op}"),a.to_bits(),b.to_bits()).unwrap() as u32,v as u32);
            assert_eq!(run(&format!("fcmp{op}"),pair(a as f32,b as f32),0).unwrap() as u32,v as u32);
        }
    }
    assert_eq!(run("lmul",u64::MAX,3),Some(u64::MAX-2));
    assert_eq!(run("f2d",pair(-1.25,0.),0),Some((-1.25f64).to_bits()));
    assert_eq!(run("d2f",2.5f64.to_bits(),0).unwrap() as u32,2.5f32.to_bits());
    for (stem,v) in [("i2",-1f64),("ui2",u32::MAX as f64)]{
        assert_eq!(run(&format!("{stem}d"),u32::MAX as u64,0),Some(v.to_bits()));
        assert_eq!(run(&format!("{stem}f"),u32::MAX as u64,0).unwrap() as u32,(v as f32).to_bits());
    }
    assert_eq!(run("f2iz",pair(-4.75,0.),0).unwrap() as i32,-4);
    assert_eq!(run("d2uiz",4294967295.75f64.to_bits(),0).unwrap() as u32,u32::MAX);
    assert_eq!(run("d2iz",(-4.75f64).to_bits(),0).unwrap() as i32,-4);
    assert_eq!(run("d2lz",(-4294967296.5f64).to_bits(),0).unwrap() as i64,-4294967296);
    for (v,expected) in [
        (-0.0,0),(-0.875,0),(2147483647.99,0x7fff_ffff),(2147483648.,0x8000_0000),
        (-2147483649.,0x7fff_ffff),(4294967295.75,0xffff_ffff),(-4294967295.75,1),
        (4294967296.,0x7fff_ffff),(-4294967296.,0x8000_0000),
        (1700000007698.03,0x7fff_ffff),(-1700000007698.03,0x8000_0000),
        (f64::INFINITY,0x7fff_ffff),(f64::NEG_INFINITY,0x8000_0000),
        (f64::from_bits(0x7ff8_0000_0000_0000),0x7fff_ffff),
        (f64::from_bits(0xfff8_0000_0000_0000),0x8000_0000),
    ]{
        assert_eq!(run("d2iz",v.to_bits(),0).unwrap() as u32,expected);
    }
    assert_eq!(run("d2lz",f64::INFINITY.to_bits(),0),None);
    assert_eq!(run("d2uiz",(-1f64).to_bits(),0),None);
    assert_eq!(run("f2iz",pair(f32::INFINITY,0.),0),None);
}
impl Platform for Host{
    fn log(&mut self,msg:&str){
        if let Some(event)=msg.strip_prefix("[stdout] bundle:") {
            self.0.events.borrow_mut().push(event.to_owned());
            return;
        }
        match msg {
            "[stdout] 世界:42" => self.0.logs.set(self.0.logs.get()|1),
            "[syslog 6] probe 27" => self.0.logs.set(self.0.logs.get()|2),
            _ => eprintln!("{}",msg),
        }
    }
    fn now_ms(&mut self)->f64{0.0}
    fn wall_time(&mut self)->f64{1700000000.0}
    fn file_size(&mut self,key:&str)->Option<u64>{(key=="data/file").then_some(3)}
    fn file_read(&mut self,key:&str,offset:u64,out:&mut[u8])->usize{
        assert_eq!(key,"data/file");assert_eq!(offset,0);
        out[..3].copy_from_slice(b"abc");self.0.read.set(true);3
    }
    fn save_load(&mut self,_:&str)->Option<Vec<u8>>{None}
    fn save_store(&mut self,key:&str,bytes:&[u8]){
        assert_eq!(key,"app/slot");assert_eq!(bytes,b"abc");self.0.saved.set(true);
    }
    fn save_delete(&mut self,_:&str){panic!("unexpected save deletion")}
    fn gl(&mut self,_memory:&mut Memory,id:u32,a:&[u32])->u32{
        #[cfg(compat_gles)]
        if let Some(gl)=self.0.surface.borrow_mut().as_mut(){
            return gl.call(_memory,hle::gl::GL_FUNCS[id as usize],a);
        }
        let i=self.0.gl.get();
        match (i,hle::gl::GL_FUNCS[id as usize]) {
            (0,"glClear")=>assert_eq!(a[0],0x4000),
            (1,"glFlush")=>(),
            _=>panic!("unexpected GL dispatch"),
        }
        self.0.gl.set(i+1);0
    }
    fn java_call(&mut self,class:&str,name:&str,sig:&str,args:&[JValue])->JValue{
        match (class,name,sig,args) {
            ("sample/one/Game","GetCurrentTime","()J",[]) => JValue::Long(111),
            ("sample/two/Game","GetCurrentTime","()J",[]) => JValue::Long(222),
            ("sample/one/Game","input","(BZSI)I",
                [JValue::Int(-3),JValue::Int(1),JValue::Int(-300),JValue::Int(42)]) => JValue::Int(123),
            _ => panic!("unexpected Java call {class}.{name}{sig} {args:?}"),
        }
    }
}
fn bundle_cases() {
    use crate::bundle::Linked;
    let peer = std::fs::read("libpeer.so").unwrap();
    let client = std::fs::read("libclient.so").unwrap();
    let wrong = std::fs::read("libwrong.so").unwrap();
    let roots = || Roots::new("org.synthetic.bundle","/sdcard/bundle/").unwrap();
    assert!(Linked::link(&[&client]).err().unwrap().contains("missing dependency libpeer.so"));
    assert!(Linked::link(&[&peer,&peer]).err().unwrap().contains("duplicate SONAME"));
    // Only mutate in-memory copies of our own fixtures.
    let mut cycle=client.clone();
    let soname=b"libclient.so\0";
    let offset=cycle.windows(soname.len()).position(|b|b==soname).unwrap();
    cycle[offset..offset+11].copy_from_slice(b"libpeer.so\0");
    assert!(Linked::link(&[&cycle]).err().unwrap().contains("cyclic dependencies"));
    let mut full=peer.clone();
    let ph=u32::from_le_bytes(full[28..32].try_into().unwrap()) as usize;
    let count=u16::from_le_bytes(full[44..46].try_into().unwrap()) as usize;
    let load=(ph..ph+count*32).step_by(32).rev().find(|&p|full[p..p+4]==1u32.to_le_bytes()).unwrap();
    let va=u32::from_le_bytes(full[load+8..load+12].try_into().unwrap());
    full[load+20..load+24].copy_from_slice(&(STATIC_BASE-LIB_BASE-va).to_le_bytes());
    let failure=Linked::link(&[&client,&full]).err().unwrap();
    assert!(failure.contains("libclient.so exceeds shared library window"),"{failure}");
    println!("PASS bundle rejected missing dependency, duplicate SONAME, cycle and aggregate overflow");
    for jit in [false,true] {
        let seen = Rc::new(Seen::default());
        let linked = Linked::link(&[&client,&peer]).unwrap();
        let rows=linked.report();
        assert!(rows[0].starts_with("libpeer.so ") && rows[1].contains(" peer=2 "), "{rows:?}");
        let mut rt=linked.attach(roots(),Box::new(Host(seen.clone())),jit).unwrap();
        assert!(rt.call("libclient.so","exercise",&[]).is_err());
        assert!(rt.start(&["absent.so"]).is_err());
        assert!(seen.events.borrow().is_empty());
        rt.start(&["libpeer.so","libclient.so","libclient.so"]).unwrap();
        assert!(rt.start(&[]).is_err());
        assert_eq!(rt.call("libclient.so","same_name",&[]).unwrap(),22);
        assert_eq!(rt.call("libpeer.so","same_name",&[]).unwrap(),11);
        assert!(rt.call("libpeer.so","JNI_OnLoad",&[]).is_err());
        assert!(rt.call("libpeer.so","peer_value",&[]).is_err());
        let line = rt.call("libclient.so","exercise",&[]).unwrap();
        assert_eq!(line,0,"client.c:{line}");
        assert_eq!(rt.call_static_ints("demo/Client","value","(I)I",&[1]).unwrap(),Some(42));
        assert_eq!(rt.call_static_ints("demo/Client","value","(III)I",&[1,-3,5]).unwrap(),Some(44));
        assert!(rt.call_static_ints("demo/Client","value","(I)I",&[]).is_err());
        assert!(rt.call_static_ints("other/Client","value","(I)I",&[1]).is_err());
        assert!(rt.call_static_ints("demo/Client","unexpected","(I)I",&[1]).is_err());
        assert_eq!(rt.call_static_ints("demo/Client","clear","()V",&[]).unwrap(),None);
        assert!(rt.call_static_ints("demo/Client","value","(I)I",&[1]).is_err());
        rt.shutdown().unwrap();
        assert!(rt.shutdown().is_err());
        assert!(rt.call("libclient.so","exercise",&[]).is_err());
        assert_eq!(&*seen.events.borrow(), &["peer-init","client-init","peer-load","client-load","cleared",
            "client-unload","peer-unload","client-fini","peer-fini"]);
        drop(rt);
        seen.events.borrow_mut().clear();
        let mut implicit=Linked::link(&[&client,&peer]).unwrap().attach(roots(),Box::new(Host(seen.clone())),jit).unwrap();
        implicit.start(&["libclient.so"]).unwrap();
        implicit.shutdown().unwrap();
        assert_eq!(&*seen.events.borrow(),&["peer-init","client-init","client-load","client-unload","client-fini","peer-fini"]);
        drop(implicit);
        seen.events.borrow_mut().clear();
        let mut bad=Linked::link(&[&peer,&wrong]).unwrap().attach(roots(),Box::new(Host(seen.clone())),jit).unwrap();
        assert!(bad.start(&["libpeer.so","libwrong.so"]).unwrap_err().contains("rejected JNI version 0x7777"));
        assert!(bad.call("libwrong.so","exercise",&[]).is_err());
        assert!(bad.start(&[]).is_err());
        assert_eq!(&*seen.events.borrow(),&["peer-init","client-init","peer-load","client-load","peer-unload","client-fini","peer-fini"]);
        println!("PASS bundle jit={jit} ARM+Thumb function/data dynamic lookup JNI registration, order and rollback");
    }
}

#[no_mangle]
pub extern "C" fn compat_smoke(){
    crate::pcm::tests::run();
    amz_cases();
    storage_cases();
    activity_cases();
    bundle_cases();
    use crate::cpu::{arm::decode, inst::Inst};
    for op in [0xf2c00050,0xf4410acd,0xf4420ac3] {
        assert!(matches!(decode(op,0), Inst::Invalid(word) if word==op));
    }
    assert!(matches!(decode(0xfa000000,0), Inst::BlxImm{..}));
    use crate::cpu::inst::{Addr,MulL};
    assert!(matches!(decode(0xe1630c83,0),Inst::SmulXY{rd:3,rn:3,rm:12,nt:false,mt:false,ra:15}));
    assert!(matches!(decode(0xe1032ce1,0),Inst::SmulXY{rd:3,rn:1,rm:12,nt:true,mt:true,ra:2}));
    assert!(matches!(decode(0xe7cf6412,0),Inst::Bfi{rd:6,rn:2,lsb:8,width:8}));
    assert!(matches!(decode(0xe7c7601f,0),Inst::Bfi{rd:6,rn:15,lsb:0,width:8}));
    assert!(matches!(decode(0xe7c06412,0),Inst::Invalid(_)));
    {
        use crate::cpu::{Cpu,inst::{Block,Decoded,COND_AL}};
        let mut cpu=Cpu::new();
        let mut mem=Memory::new();
        let block=|word|Block{arm:true,insts:vec![Decoded{inst:decode(word,0),pc:0,cond:COND_AL}],end:4};
        let p=LIB_BASE;
        // STRB r1,[r3,r2,ASR #20] with a negative offset. Address shifts must
        // preserve carry and write only the selected byte.
        cpu.r[1]=0x43;
        cpu.r[2]=0xaa000000;
        cpu.r[3]=p+0x560;
        cpu.c=true;
        mem.w32(p,0x11111111);
        cpu.exec_block(&mut mem,&block(0xe7c31a42));
        assert_eq!((cpu.r[3],mem.r32(p)),(p+0x560,0x11111143));
        assert!(cpu.fault.is_none() && cpu.c);
        // LSR #32 yields zero. RRX rotates carry into the high bit. ROR
        // rotates the least significant byte back to the bottom here.
        for (word,base,index) in [(0xe7c31022,p,0xffff_ffff),
                                  (0xe7c31062,p.wrapping_add(0x80000000),0),
                                  (0xe7c31462,p,0x100)]{
            cpu.r[3]=base;
            cpu.r[2]=index;
            mem.w32(p,0);
            cpu.exec_block(&mut mem,&block(word));
            assert_eq!(mem.r32(p),if word==0xe7c31462 {0x4300}else{0x43});
            assert!(cpu.fault.is_none() && cpu.c);
        }
        println!("PASS A32 STRB with ASR, LSR, RRX, ROR and preserved carry");
        mem.w32(p,0x12345678);
        cpu.r[5]=p;
        cpu.r[6]=0x77665544;
        cpu.exec_block(&mut mem,&block(0xe1053096));
        assert_eq!((cpu.r[3],mem.r32(p)),(0x12345678,0x77665544));
        cpu.r[5]+=1;
        cpu.exec_block(&mut mem,&block(0xe1456096));
        assert_eq!((cpu.r[6],mem.r32(p)),(0x55,0x77664444));
        cpu.exec_block(&mut mem,&block(0xe1053096));
        assert!(cpu.fault.is_some());
        assert!(matches!(decode(0xe1055096,0),Inst::Invalid(_)));
        println!("PASS A32 SWP, SWPB, overlap and alignment");
    }
    assert!(matches!(decode(0xe7e71452,0),Inst::Bfx{signed:false,rd:1,rn:2,lsb:8,width:8}));
    assert!(matches!(decode(0xe7a71452,0),Inst::Bfx{signed:true,rd:1,rn:2,lsb:8,width:8}));
    assert!(matches!(decode(0xe7ff1452,0),Inst::Invalid(_)));
    assert!(matches!(decode(0xe6e23073,0),Inst::Ext{k:crate::cpu::inst::ExtK::Uxtb,rd:3,rn:2,rm:3,rot:0}));
    assert!(matches!(decode(0xe6bf3873,0),Inst::Ext{k:crate::cpu::inst::ExtK::Sxth,rd:3,rn:15,rm:3,rot:16}));
    assert!(matches!(decode(0xe0d320d1,0),Inst::Ld{sz:crate::cpu::inst::Sz::Sb,rt:2,a:Addr::Imm{rn:3,off:1,pre:false,wb:true}}));
    assert!(matches!(decode(0xe19320f1,0),Inst::Ld{sz:crate::cpu::inst::Sz::Sh,rt:2,a:Addr::Reg{rn:3,rm:1,pre:true,wb:false,..}}));
    assert!(matches!(decode(0xeddf7a04,0x1000),Inst::VMem{load:true,dbl:false,vd:15,a:Addr::Lit(0x1018)}));
    assert!(matches!(decode(0xe0c30293,0),Inst::MulL{k:MulL::Smull,lo:0,hi:3,rn:3,rm:2}));
    assert!(matches!(decode(0xe0d30293,0),Inst::Invalid(_)));
    assert!(matches!(decode(0xe0000291,0),Inst::Mul{s:false,rd:0,rn:1,rm:2}));
    assert!(matches!(decode(0xe9840084,0),Inst::Stm{rn:4,list:0x84,wb:false,db:false,shifted:true}));
    assert!(matches!(decode(0xe8140084,0),Inst::Ldm{rn:4,list:0x84,wb:false,db:true,shifted:true}));
    assert!(matches!(decode(0xe0203291,0),Inst::Mla{sub:false,rd:0,ra:3,rn:1,rm:2}));
    let state=hle::State::new(&mut Memory::new());
    let mut names:Vec<_>=state.registry.keys().chain(state.data_syms.keys()).copied().collect();
    names.sort_unstable();names.dedup();
    std::fs::write("registry.txt",names.join("\n")).unwrap();
    println!("HLE names={} GL slots={}",names.len(),hle::gl::GL_FUNCS.len());
    let room=STATIC_BASE-LIB_BASE;
    assert!(check_segment(LIB_BASE,0,room,4).is_ok());
    assert!(check_segment(LIB_BASE,0,room+1,4).is_err());
    assert!(check_segment(LIB_BASE,u32::MAX,2,0).is_err());
    assert!(Roots::new("org.synthetic.one","/data/").is_err());
    assert!(Roots::new("org.synthetic.one","/sdcard/../").is_err());
    for name in ["arm","thumb","missing","oversize"]{
        let bytes=std::fs::read(format!("{name}.so")).unwrap();
        for jit in [false,true]{
            let seen=Rc::new(Seen::default());
            let roots=Roots::new("org.synthetic.one","/sdcard/vendor/title/").unwrap();
            let result=Direct::load(&bytes,roots,Box::new(Host(seen.clone())),jit);
            if name=="missing"||name=="oversize"{
                let msg=result.err().expect("invalid library accepted");
                assert!(msg.contains(if name=="missing"{"absent_import"}else{"PT_LOAD"}),"{msg}");
                println!("PASS rejected {name} jit={jit} {msg}");continue;
            }
            let mut runtime=result.unwrap();
            numeric_cases(&mut runtime.emu);
            wide_bounds(&mut runtime.emu);
            assert!(runtime.emu.lib.size>0x700000);
            runtime.emu.run_init_array().unwrap();
            runtime.begin_frame();
            let value=runtime.emu.call_export("compat_probe",&[17]).unwrap();
            assert_eq!(value,118);assert!(seen.saved.get()&&seen.read.get()&&seen.gl.get()==2);
            assert_eq!(runtime.emu.call_export("numeric_probe",&[(-17i32) as u32]).unwrap(),1);
            let line=runtime.emu.call_export("bionic_probe",&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} failed at bionic.c:{line}");
            assert_eq!(seen.logs.get(),3);
            for probe in ["aux_probe","cond_probe"] {
                let line=runtime.emu.call_export(probe,&[]).unwrap();
                assert_eq!(line,0,"{name} jit={jit} {probe} failed at posix_probe.c:{line}");
            }
            let env = runtime.emu.hle.jni.env;
            let line=runtime.emu.call_export("jni_probe",&[env]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} JNI failed at posix_probe.c:{line}");
            println!("PASS {name} jit={jit} span={:x} result={value} VFS save glClear glFlush AEABI Bionic EXIDX cond JNI",runtime.emu.lib.size);
        }
    }
}
