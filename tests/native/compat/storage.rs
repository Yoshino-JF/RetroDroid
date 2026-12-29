fn amz_probe(file:&std::path::Path,keys:Vec<std::ffi::OsString>)->std::io::Result<()>{
    use crate::storage::amz::{Amz,update_crc};
    let mut a=Amz::open(file)?;
    for key in keys {
        let key=key.to_str().ok_or(std::io::ErrorKind::InvalidInput)?;
        let size=a.size(key).ok_or(std::io::ErrorKind::NotFound)?;
        let mut buf=[0u8;4096];
        let start=std::time::Instant::now();
        let mut first=0;
        let mut crc=0;
        let before=a.decoded;
        for (i,offset) in [0,4096,131068,size.saturating_sub(4096),size/2,0,size].into_iter().enumerate(){
            let n=a.read(key,offset,&mut buf)?;
            assert_eq!(n as u64,size.saturating_sub(offset).min(4096));
            crc=update_crc(crc,&buf[..n]);
            if i==0 {first=start.elapsed().as_micros();}
        }
        println!("AMZ {key} size={size} ranges={crc:08x} decoded={} firstUs={first} totalUs={}",a.decoded-before,start.elapsed().as_micros());
    }
    let (entries,verified,points)=a.stats();
    println!("PASS AMZ entries={entries} verified={verified} checkpoints={points} executed=0");
    Ok(())
}

fn amz_cases(){
    use std::fs;
    use crate::storage::amz::Amz;
    let mut a=Amz::open("roundtrip.amz".as_ref()).unwrap();
    assert_eq!(a.stats(),(6,0,0));
    assert_eq!(a.size("empty"),Some(0));
    let mut out=[0u8;8192];
    assert!(a.read("absent",0,&mut out).is_err());
    assert_eq!(a.read("large",u64::MAX,&mut out).unwrap(),0);
    assert_eq!(a.stats(),(6,0,0));
    let lib=fs::read("arm.so").unwrap();
    for name in ["plain","libprobe.so"]{
        let n=a.read(name,43,&mut out).unwrap();
        assert_eq!(&out[..n],&lib[43..(43+out.len()).min(lib.len())]);
    }
    assert_eq!(a.read("empty",0,&mut out).unwrap(),0);
    let size=(10<<20)+9;
    for off in [0,8192,131068,9<<20,(8<<20)-5,4<<20,size-17] {
        let before=a.decoded;
        let n=a.read("large",off,&mut out).unwrap();
        assert_eq!(n as u64,(size-off).min(out.len() as u64));
        for (i,v) in out[..n].iter().enumerate(){
            let pos=off+i as u64;
            assert_eq!(*v,(pos*37+pos/17) as u8);
        }
        if off==8192 {assert_eq!(a.decoded-before,8192);}
        if off==9<<20 {assert_eq!(a.decoded-before,(1<<20)+8192);}
    }
    assert_eq!(a.stats(),(6,4,2));
    assert!(Amz::open("truncated.amz".as_ref()).is_err());
    let mut bad=Amz::open("corrupt.amz".as_ref()).unwrap();
    assert_eq!(bad.read("libprobe.so",0,&mut out[..1]).unwrap(),1);
    assert!(bad.read("tail",0,&mut out).is_err());
    assert_eq!(bad.stats(),(6,1,0));
    let data=fs::read("roundtrip.amz").unwrap();
    // Change one stored byte but keep all three CRC fields mutually consistent.
    let mut changed=data.clone();
    let stored=changed.windows(lib.len()).rposition(|w|w==lib).unwrap();
    changed[stored+lib.len()-1]^=1;
    fs::write("payload-crc.amz",changed).unwrap();
    let mut tampered=Amz::open("payload-crc.amz".as_ref()).unwrap();
    out.fill(25);
    assert_eq!(tampered.read("plain",0,&mut out[..1]).unwrap_err().to_string(),"AMZ CRC mismatch");
    assert_eq!(out,[25;8192]);
    assert_eq!(tampered.stats(),(6,0,0));
    assert_eq!(a.read("large",4<<20,&mut out).unwrap(),8192);
    assert_eq!(a.read("plain",0,&mut out).unwrap(),lib.len().min(out.len()));
    let before=a.decoded;
    assert_eq!(a.read("large",8<<20,&mut out).unwrap(),8192);
    assert_eq!(a.decoded-before,8192);
    let base=4+u32::from_be_bytes(data[..4].try_into().unwrap()) as usize;
    for (id,index) in [30,base+30,base+45,data.len()-22].into_iter().enumerate(){
        let mut bytes=data.clone();
        bytes[index]^=if id==0 {b'l'^b'/'}else{1};
        let file=format!("invalid-{id}.amz");
        fs::write(&file,bytes).unwrap();
        let result=Amz::open(file.as_ref());
        if id==0 {assert!(result.is_err());continue;}
        let mut reader=result.unwrap();
        out.fill(25);
        assert!(reader.read(if id==3 {"tail"}else{"libprobe.so"},0,&mut out).is_err());
        assert_eq!(out,[25;8192]);
        assert_eq!(reader.stats(),(6,0,0));
    }
    println!("PASS AMZ lazy verified mount, sequential, checkpoint seek, stored, EOF, malformed archive rejection");
}

mod game_template { include!("game_template.rs"); }

fn storage_cases() {
    use crate::storage::{Mounted,Pack};
    use std::{fs, path::PathBuf, time::{SystemTime,UNIX_EPOCH}};
    let stamp=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let root=PathBuf::from(format!("storage-{stamp}"));
    fs::create_dir(&root).unwrap();
    let index=root.join("ranges.tsv");
    let payload=root.join("sample.bin");
    let mut bytes=vec![0u8;131080];
    bytes[131068..131076].copy_from_slice(b"abcdefgh");
    bytes.rotate_left(131070);
    fs::write(&payload,&bytes).unwrap();
    // Unordered physical slices straddle a 128 KiB cache boundary.
    let plan="app/slot\t131080\t131070\t10\t0\nempty\t0\t0\t0\t10\napp/slot\t131080\t0\t131070\t10\n";
    let pack=||Pack::open(&index,&payload);
    for bad in [
        plan.replace("app/slot","../slot"),
        plan.replace("app/slot","app\\slot"),
        plan.replace("131070\t10\t0","131069\t10\t0"),
        plan.replace("\t131080\t","\t131081\t"),
        plan.replace("\t10\t0\n","\t10\t1\n"),
        format!("{plan}empty\t0\t0\t0\t131080\n"),
        "huge\t2\t18446744073709551615\t2\t0\n".to_string(),
    ] {
        fs::write(&index,bad).unwrap();
        assert!(pack().is_err());
    }
    fs::write(&index,plan).unwrap();
    assert_eq!(pack().unwrap().probe().unwrap(),(2,131080,2));
    {
        use crate::storage::{ResourceSource,SaveSlot};
        let host=||Box::new(Host(Rc::new(Seen::default())));
        let open=|slot|game_template::mount(ResourceSource::Indexed{index:&index,payload:&payload},&root,slot,host());
        let missing=root.join("missing.amz");
        assert!(game_template::mount(ResourceSource::Amz(&missing),&root,SaveSlot::Player,host()).is_err());
        assert!(!root.join("rdcompat-v1").exists());
        let (_,mut player)=open(SaveSlot::Player).unwrap();
        assert!(open(SaveSlot::Player).is_err());
        let mut bytes=[0;8];
        assert_eq!(player.file_read("app/slot",131068,&mut bytes),8);
        assert_eq!(&bytes,b"abcdefgh");
        player.save_store("app/slot",b"player");
        player.checkpoint().unwrap();
        for slot in [SaveSlot::Diagnostic,SaveSlot::Benchmark] {
            let (_,mut separate)=open(slot).unwrap();
            assert!(separate.save_load("app/slot").is_none());
            separate.save_store("app/slot",slot.name().as_bytes());
            separate.checkpoint().unwrap();
        }
        drop(player);
        for slot in [SaveSlot::Player,SaveSlot::Diagnostic,SaveSlot::Benchmark] {
            let (_,mut restored)=open(slot).unwrap();
            assert_eq!(restored.save_load("app/slot").unwrap(),slot.name().as_bytes());
        }
        println!("PASS game template mount, failed archive, writer lock and three isolated slots");
    }
    let one=Roots::new("org.synthetic.one","/sdcard/vendor/title/").unwrap();
    let two=Roots::new("org.synthetic.two","/sdcard/vendor/title/").unwrap();
    let mount=|roots:&Roots,user:&str|Mounted::open(roots,pack().unwrap(),&root,user,
        Box::new(Host(Rc::new(Seen::default()))));
    for (name,jit) in [("arm",false),("arm",true),("thumb",false),("thumb",true)] {
        let user=format!("{name}-{jit}");
        let lib=fs::read(format!("{name}.so")).unwrap();
        let mounted=mount(&one,&user).unwrap();
        assert!(mount(&one,&user).is_err(),"concurrent writer");
        assert!(two.check_host(&mounted).is_err());
        let mut rt=Direct::load(&lib,one.clone(),Box::new(mounted),jit).unwrap();
        rt.emu.run_init_array().unwrap();
        rt.begin_frame();
        let line=rt.emu.call_export("mount_probe",&[]).unwrap();
        assert_eq!(line,0,"{name} jit={jit} mount at posix_probe.c:{line}");
        rt.checkpoint().unwrap();
        let line=rt.emu.call_export("mount_finish",&[]).unwrap();
        assert_eq!(line,0,"{name} jit={jit} finish at posix_probe.c:{line}");
        rt.checkpoint().unwrap();
        drop(rt);
        let mut first=mount(&one,&user).unwrap();
        assert_eq!(first.restored(),2);
        assert_eq!(first.save_load("app/pending").unwrap(),b"open");
        assert_eq!(first.save_load("app/slot").unwrap(),b"next");
        for mut other in [mount(&two,&user).unwrap(),mount(&one,&user.to_uppercase()).unwrap()] {
            assert!(other.save_load("app/slot").is_none());
            other.save_store("app/slot",b"different");
            other.checkpoint().unwrap();
        }
        first.save_store("app/over",&vec![0;1<<20]);
        assert!(first.checkpoint().is_err(),"oversize snapshot");
        drop(first);
        let mut first=mount(&one,&user).unwrap();
        assert_eq!(first.restored(),2);
        assert_eq!(first.save_load("app/slot").unwrap(),b"next");
        let launch=|mounted:Mounted| {
            let mut rt=Direct::load(&lib,one.clone(),Box::new(mounted),jit).unwrap();
            rt.emu.run_init_array().unwrap();
            rt.begin_frame();
            rt
        };
        let run=|rt:&mut Direct,export:&str| {
            let line=rt.emu.call_export(export,&[]).unwrap();
            assert_eq!(line,0,"{name} jit={jit} {export} at posix_probe.c:{line}");
        };
        let mut rt=launch(first);
        run(&mut rt,"mount_replace");
        for _ in 0..2 {assert!(rt.checkpoint().unwrap_err().contains("save too large"));}
        run(&mut rt,"mount_reduce");
        rt.checkpoint().unwrap();
        rt.checkpoint().unwrap();
        drop(rt);
        let mut committed=mount(&one,&user).unwrap();
        assert_eq!(committed.restored(),3);
        assert_eq!(committed.save_load("app/slot").unwrap(),b"ABC\0D");
        let mut cold=launch(committed);
        run(&mut cold,"mount_cold");
        drop(cold);
        println!("PASS storage {name} jit={jit} rejected twice, retry, cold guest replacement and binary append");
        println!("PASS storage {name} jit={jit} read-only ranges, open-file checkpoint, profiles and writer lock");
    }
    assert_eq!(fs::read(&payload).unwrap(),bytes);
    // A private fixture, with two known generations. Never touch original saves.
    let fixture=root.join("recovery");
    fs::create_dir(&fixture).unwrap();
    let reopen=||Mounted::open(&one,pack().unwrap(),&fixture,"only",
        Box::new(Host(Rc::new(Seen::default()))));
    let mut p=reopen().unwrap();
    for value in [1u8,2] {p.save_store("app/slot",&[value]);p.checkpoint().unwrap();}
    drop(p);
    let only_child=|dir:PathBuf|{
        let mut entries=fs::read_dir(dir).unwrap();
        let child=entries.next().unwrap().unwrap().path();
        assert!(entries.next().is_none());
        child
    };
    let slots=only_child(only_child(only_child(fixture.clone())));
    fs::write(slots.join("slot2"),b"broken test snapshot").unwrap();
    let mut recovered=reopen().unwrap();
    assert!(recovered.recovered());
    assert_eq!(recovered.restored(),1);
    assert_eq!(recovered.save_load("app/slot").unwrap(),[1]);
    drop(recovered);
    fs::write(slots.join("slot1"),b"broken test snapshot").unwrap();
    assert!(reopen().is_err());
    let mut interrupted=mount(&one,"short-read").unwrap();
    interrupted.save_store("app/slot",b"safe");
    interrupted.checkpoint().unwrap();
    fs::write(&payload,b"cut").unwrap();
    let mut buf=[0;8];
    assert_eq!(interrupted.file_read("app/slot",131068,&mut buf),0);
    interrupted.save_store("app/slot",b"bad");
    assert!(interrupted.checkpoint().is_err());
    drop(interrupted);
    fs::write(&payload,&bytes).unwrap();
    assert_eq!(mount(&one,"short-read").unwrap().save_load("app/slot").unwrap(),b"safe");
    println!("PASS storage invalid indexes, size limit, previous slot recovery and all-corrupt refusal");
}
