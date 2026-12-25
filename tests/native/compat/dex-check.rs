#[path="../../../native/compat/dex.rs"] mod dex;
#[path="../../../native/compat/java.rs"] mod java;
mod platform {
    #[derive(Debug,PartialEq)]
    pub enum JValue { Str(Option<String>), Bytes(Vec<u8>), Int(i32), Object(u32) }
}
use dex::Dex;
use java::{Activity,Environment,Reply};
use platform::JValue;
use std::cell::Cell;
#[cfg(dex_replay)]
#[path="dex-replay.rs"] mod replay;

thread_local! { static PANIC_LOCATION:Cell<u32>=const { Cell::new(0) }; }
#[no_mangle]
pub extern "C" fn failure_line()->u32{PANIC_LOCATION.with(Cell::get)}

thread_local! { static LOADS:Cell<u32>=const { Cell::new(0) }; }
fn read_slot(slot:usize)->Result<Vec<u8>,String>{
    match slot {
        65534=>Ok(b"resource".to_vec()),
        65535=>{LOADS.with(|n|n.set(n.get()+1));Ok(include_bytes!(env!("DEX_FIXTURE")).to_vec())}
        18=>Ok(b"ready".to_vec()),
        19=>Ok(b"lab-ready".to_vec()),
        _=>Err("unknown slot".into())
    }
}
fn environment(){
    LOADS.with(|n|n.set(0));
    let activity=Activity::new("App.current()Landroid/app/Activity;".into(),17,None,Some(35),true).unwrap();
    let keys=["CallbackFixture.label()[B".into(),"CallbackFixture.describe()[B".into()];
    let table="CallbackFixture.label()[B 18\nCallbackFixture.describe()[B 19\nApp.display()V 1\nApp.size()I 4";
    let mut env=Environment::new(table,&keys,Some(activity.clone()),74,read_slot,|_|{}).unwrap();
    assert!(env.invoke(None,"App","current","()Landroid/app/Activity;",&[]).is_err());
    assert!(activity.prepare_replacement().is_err());
    for (id,generation) in [(17,1),(35,2)] {
        activity.create().unwrap();
        assert!(activity.create().is_err());
        assert_eq!(activity.generation(),Ok(generation));
        let Reply::Value(value)=env.invoke(None,"App","current","()Landroid/app/Activity;",&[]).unwrap() else{panic!()};
        assert_eq!(value,JValue::Object(id));
        for (method,slot) in [("label",18),("describe",19)] {
            let Reply::Value(value)=env.invoke(None,"CallbackFixture",method,"()[B",&[]).unwrap() else{panic!()};
            assert_eq!(value,JValue::Bytes(read_slot(slot).unwrap()));
        }
        assert!(env.invoke(Some(id),"CallbackFixture","label","()[B",&[]).is_err());
        let service="(Ljava/lang/String;)Ljava/lang/Object;";
        let args=[JValue::Str(Some("phone".into()))];
        assert!(matches!(env.invoke(Some(id),"App","getSystemService",service,&args),Ok(Reply::Value(JValue::Object(74)))));
        assert!(env.invoke(Some(if id==17 {35}else{17}),"App","getSystemService",service,&args).is_err());
        assert!(env.invoke(None,"App","getSystemService",service,&args).is_err());
        assert!(env.invoke(Some(id),"android/telephony/TelephonyManager","getDeviceId","()Ljava/lang/String;",&[]).is_err());
        assert!(matches!(env.invoke(Some(74),"android/telephony/TelephonyManager","getDeviceId","()Ljava/lang/String;",&[]),Ok(Reply::Value(JValue::Str(None)))));
        assert!(matches!(env.invoke(None,"App","display","()V",&[]),Ok(Reply::Display(1))));
        assert!(matches!(env.invoke(None,"App","size","()I",&[]),Ok(Reply::Value(JValue::Int(4)))));
        assert!(env.invoke(None,"CallbackFixture","forbidden","()[B",&[]).is_err());
        activity.retire().unwrap();
        assert!(activity.retired() && activity.recreates());
        assert!(env.invoke(Some(id),"App","getSystemService",service,&args).is_err());
        if generation==1 {activity.prepare_replacement().unwrap();}
    }
    assert!(activity.prepare_replacement().is_err());
    LOADS.with(|n|assert_eq!(n.get(),1));
    assert!(Environment::new("App.a()I 1\nApp.a()I 2",&[],None,74,read_slot,|_|{}).is_err());
    let mut wrong=Environment::new("CallbackFixture.label()[B 19",&keys[..1],None,74,read_slot,|_|{}).unwrap();
    assert!(wrong.invoke(None,"CallbackFixture","label","()[B",&[]).is_err());
}

fn resource_scopes(){
    let activity=Activity::new("App.current()Landroid/app/Activity;".into(),17,None,Some(35),true).unwrap();
    let keys=["CallbackFixture.label()[B".into()];
    let table="CallbackFixture.label()[B 18\n@resource CallbackFixture.loadResource 7f000001\n@resource-lifecycle CallbackFixture java/lang/Object initResources nativeStart readBound";
    let open=|s:&str|Environment::new(s,&keys,Some(activity.clone()),74,read_slot,|_|{});
    assert!(open(&table.replace("nativeStart","unknown")).is_err());
    assert!(open(&table.replace("java/lang/Object","java/lang/String")).is_err());
    assert!(Environment::new(table,&keys,None,74,read_slot,|_|{}).is_err());
    assert!(open(&format!("{table} indexedBytes indexedBytes")).is_err());
    // Even index zero must fail if the DEX names another resource ID.
    let mut mismatch=open(&format!("{table} indexedBytes indexedLength").replace("7f000001","7f000002")).unwrap();
    let mut unregistered=open(table).unwrap();
    let mut env=open(&format!("{table} indexedBytes indexedLength")).unwrap();
    let link=env.resources.clone().unwrap();
    let index=[JValue::Int(0)];
    let owner="CallbackFixture";
    assert!(env.invoke(None,owner,"indexedBytes","(I)[B",&index).is_err());
    assert_eq!(link.owner(),"CallbackFixture");
    assert!(!link.matches("lib Class nativeStart ()V"));
    assert!(link.matches("lib CallbackFixture nativeStart ()V"));
    assert!(link.after_native().is_err());
    for generation in 1..=2 {
        activity.create().unwrap();
        assert!(mismatch.resources.as_ref().unwrap().after_native().is_err());
        assert!(mismatch.invoke(None,owner,"indexedLength","(I)I",&index).is_err());
        unregistered.resources.as_ref().unwrap().after_native().unwrap();
        assert!(unregistered.invoke(None,owner,"indexedBytes","(I)[B",&index).is_err());
        unregistered.resources.as_ref().unwrap().retire().unwrap();
        assert!(link.retire().is_err());
        assert!(env.invoke(None,owner,"indexedLength","(I)I",&index).is_err());
        link.after_native().unwrap();
        assert!(matches!(env.invoke(None,owner,"indexedLength","(I)I",&index),Ok(Reply::Value(JValue::Int(8)))));
        assert!(matches!(env.invoke(None,owner,"indexedBytes","(I)[B",&index),Ok(Reply::Value(JValue::Bytes(b))) if b==b"resource"));
        for invalid in [-1,1,i32::MAX]{
            assert!(env.invoke(None,owner,"indexedLength","(I)I",&[JValue::Int(invalid)]).is_err());
        }
        assert!(env.invoke(None,owner,"indexedLength","(I)[B",&index).is_err());
        assert!(env.invoke(None,owner,"indexedBytes","(I)[B",&[JValue::Object(0)]).is_err());
        assert!(env.invoke(Some(17),owner,"indexedBytes","(I)[B",&index).is_err());
        assert!(env.invoke(None,"Other","indexedBytes","(I)[B",&index).is_err());
        assert!(link.after_native().is_err());
        link.retire().unwrap();
        assert!(env.invoke(None,owner,"indexedBytes","(I)[B",&index).is_err());
        assert!(link.retire().is_err());
        activity.retire().unwrap();
        assert!(link.after_native().is_err());
        if generation==1 {activity.prepare_replacement().unwrap();}
    }
}

fn read(vm:&mut Dex)->Vec<u8>{
    vm.call("current",b"[B").unwrap().unwrap()
}

#[no_mangle]
pub extern "C" fn check()->i32{
    std::panic::set_hook(Box::new(|info|{
        if let Some(site)=info.location(){
            let file=if site.file().ends_with("dex-check.rs"){1}
                else if site.file().ends_with("dex-replay.rs"){2}else{0};
            PANIC_LOCATION.with(|n|n.set(file*100000+site.line()));
        }
    }));
    environment();
    resource_scopes();
    let data=include_bytes!(env!("DEX_FIXTURE"));
    for n in [0,8,40,data.len()-1]{
        assert!(Dex::open(data[..n].to_vec(),"CallbackFixture",false).is_err());
    }
    let mut bad=data.to_vec();
    bad[100..104].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(Dex::open(bad,"CallbackFixture",false).is_err());
    assert!(Dex::open(data.to_vec(),"Other",false).is_err());
    for _ in 0..2{
        let mut vm=Dex::open(data.to_vec(),"CallbackFixture",false).unwrap();
        assert_eq!(read(&mut vm),b"initialized");
        assert!(vm.instance("snapshot",b"[B").is_err());
        assert!(vm.call("onCreate",b"V").is_err());
        assert!(vm.instance("create",b"V").is_err());
        assert_eq!(vm.instance("onCreate",b"V"),Ok(None));
        for (method,expected) in [("create","created"),("resume","ready"),("pause","paused"),("resume","ready")]{
            assert_eq!(vm.call(method,b"V"),Ok(None));
            assert_eq!(read(&mut vm),expected.as_bytes());
        }
        assert_eq!(vm.instance("snapshot",b"[B").unwrap().unwrap(),b"initialized");
        assert_eq!(vm.instance("onPause",b"V"),Ok(None));
        assert!(vm.instance("badUpdate",b"V").is_err());
        assert_eq!(vm.instance("snapshot",b"[B").unwrap().unwrap(),b"suspended");
        for (bad,ret) in [("forbidden",b"[B".as_slice()),("wrongType",b"[B"),("partial",b"V"),("missing",b"V"),("recursive",b"[B")]{
            assert!(vm.call(bad,ret).is_err());
            assert_eq!(read(&mut vm),b"ready");
        }
    }
    let mut vm=Dex::open(data.to_vec(),"CallbackFixture",true).unwrap();
    assert_eq!(vm.read_resource("skipSuffix",2,b"abcdef").unwrap(),b"cdef");
    assert_eq!(vm.read_resource("skipSuffix",-1,b"abcdef").unwrap(),b"abcdef");
    assert_eq!(vm.read_resource("skipSuffix",i32::MAX,b"abc").unwrap(),b"");
    assert_eq!(vm.read_resource("skipSuffix",1,b"").unwrap(),b"");
    assert_eq!(vm.read_resource("skipCount",2,b"abcd").unwrap(),b"cd");
    assert_eq!(vm.read_resource("skipCount",9,b"abc").unwrap(),b"\0\0\0");
    assert_eq!(vm.read_resource("skipClosed",1,b"abc"),Err("unsupported resource invoke"));
    assert_eq!(vm.call("viaParameter",b"[B").unwrap().unwrap(),b"through two frames");
    assert_eq!(vm.call("viaText",b"[B").unwrap().unwrap(),b"[[guest]]");
    assert!(vm.call("decorate",b"Ljava/lang/String;").is_err());
    assert_eq!(vm.call("textEntry",b"Ljava/lang/String;"),Err("unsupported target"));
    assert_eq!(vm.call("viaNullText",b"[B"),Err("bad object return"));
    assert_eq!(vm.call("viaObjectText",b"[B"),Err("unsupported target"));
    assert_eq!(vm.call("textCycle",b"[B"),Err("DEX call depth"));
    assert_eq!(vm.call("oversizedText",b"[B"),Err("builder budget"));
    assert_eq!(vm.call("catchText",b"[B").unwrap().unwrap(),b"[caught]");
    assert_eq!(vm.call("catchNested",b"[B").unwrap().unwrap(),b"caught in caller");
    assert_eq!(vm.call("escapeNested",b"[B"),Err("uncaught guest NullPointerException"));
    assert_eq!(vm.call("cycleRoot",b"[B"),Err("DEX call depth"));
    assert!(vm.call("cannotCatchInterpreterError",b"[B").is_err());
    assert!(vm.call("encode",b"[B").is_err());
    assert!(vm.read_resource("loadResource",0,b"denied").is_err());
    assert_eq!(vm.read_resource("wrongResource",1,b"no"),Err("unsupported resource invoke"));
    assert_eq!(vm.read_resource("readClosed",1,b"no"),Err("unsupported resource invoke"));
    assert_eq!(vm.read_resource("readOverrun",1,b"no"),Err("read outside byte array"));
    assert!(vm.read_resource("formatBytes",1,b"wrong method").is_err());
    for blob in [b"\x00\xffsample".as_slice(),b"",b"again"]{
        assert_eq!(vm.read_resource("loadResource",1,blob).unwrap(),blob);
    }
    let stores:Vec<usize>=data.windows(8).enumerate().filter_map(|(i,b)|
        (i%2==0 && b[..2]==[0x1a,0] && b[4..6]==[0x69,0]).then_some(i)).collect();
    assert_eq!(stores.len(),1);
    let site=stores[0];
    assert!(vm.call("formatBytes",b"[B").is_err());
    for bad in [0,site+1,site+2,usize::MAX-1] {
        assert!(vm.bind_surface("formatBytes",bad).is_err());
    }
    assert!(vm.bind_surface("label",site).is_err());
    vm.bind_surface("formatBytes",site).unwrap();
    assert!(vm.bind_surface("formatBytes",site).is_err());
    assert!(vm.call("otherFormatBytes",b"[B").is_err());
    assert_eq!(vm.call("formatBytes",b"[B").unwrap().unwrap(),b"demo");
    let (units,regions,lists)=vm.static_code("handledNull",b"[B").unwrap();
    assert_eq!((regions,lists),(1,1));
    // Locate the synthetic code item by its size and throw-null prefix.
    let sites:Vec<_>=(112..data.len()-32).step_by(4).filter(|&p|
        data[p+12..p+16]==(units as u32).to_le_bytes() &&
        data[p+16..p+22]==[0x12,0,0x27,0,0x0d,0]).collect();
    assert_eq!(sites.len(),1);
    let table=sites[0]+16+((units+1)&!1)*2;
    for (offset,value) in [(0,255),(4,0),(6,0),(8,0),(9,0x40),(11,4)] {
        let mut damaged=data.to_vec();
        damaged[table+offset]=value;
        let mut bad=Dex::open(damaged,"CallbackFixture",true).unwrap();
        assert!(bad.static_code("handledNull",b"[B").is_err());
        assert!(bad.call("handledNull",b"[B").is_err());
    }
    // Zero signed count denotes a catch-all, with no typed entries.
    let mut catch_all=data.to_vec();
    catch_all[table+9..table+11].copy_from_slice(&[0,2]);
    let mut all=Dex::open(catch_all,"CallbackFixture",true).unwrap();
    assert_eq!(all.call("handledNull",b"[B").unwrap().unwrap(),b"caught");
    assert_eq!(vm.call("handledNull",b"[B").unwrap().unwrap(),b"caught");
    assert_eq!(vm.call("unmatchedNull",b"[B"),Err("uncaught guest NullPointerException"));
    assert_ne!(vm.call("forbiddenCatch",b"[B").unwrap_err(),"uncaught guest NullPointerException");
    assert!(vm.instance("onCreate",b"V").is_err());
    for entry in ["activity","checked"] {
        let parent=b"Ljava/lang/Object;";
        for handle in [17,35] {
            assert_eq!(vm.borrowed(entry,parent,"active",handle),Ok(handle));
        }
        assert!(vm.borrowed(entry,parent,"active",0).is_err());
        assert!(vm.borrowed(entry,parent,"other",17).is_err());
        assert!(vm.borrowed(entry,parent,"phase",17).is_err());
        assert!(vm.borrowed(entry,b"Landroid/app/Activity;","active",17).is_err());
    }
    assert!(vm.call("create",b"V").is_err());
    assert_eq!(vm.call("label",b"[B").unwrap().unwrap(),b"ready");
    1
}
