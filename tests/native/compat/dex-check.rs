#[path="../../../native/compat/dex.rs"] mod dex;
use dex::Dex;

fn read(vm:&mut Dex)->Vec<u8>{
    vm.call("current",b"[B").unwrap().unwrap()
}

#[no_mangle]
pub extern "C" fn check()->i32{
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
