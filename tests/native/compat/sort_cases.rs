// Direct HLE tests use only a synthetic allocation and private callbacks.
fn sort_cases(e:&mut crate::Emu) {
    use crate::hle::Flow;
    use crate::mem::{GUEST_SIZE,RETURN_MAGIC,THREAD_EXIT_MAGIC};
    let saved=e.cpu.clone();
    let original_ticks=e.icount;
    let base=e.hle.heap.malloc(&mut e.mem,8193*7+2)+1;
    let compare=e.hle.thunk_fn("test_sort_byte",|e|{
        let (a,b)=(e.mem.r8(e.arg(0)),e.mem.r8(e.arg(1)));
        e.ret((a as i32-b as i32) as u32);
        Flow::Ret
    });
    let fail=e.hle.thunk_fn("test_sort_fault",|e|{
        if e.mem.r8(e.arg(0))==2 {return Flow::Fault("synthetic comparator".into())}
        e.ret(1);
        Flow::Ret
    });
    let blocked=e.hle.thunk_fn("test_sort_blocked",|_|Flow::Block);
    let expired=e.hle.thunk_fn("test_sort_expired",|e|{
        e.icount+=hle::thread::MAIN_SLICE;
        Flow::Jump
    });
    let exact=e.hle.thunk_fn("test_sort_exact",|e|{
        e.icount+=hle::thread::MAIN_SLICE;
        e.ret(1);
        Flow::Ret
    });
    let sort=e.hle.registry["qsort"];
    let run=|e:&mut crate::Emu,args:[u32;4]|{
        e.cpu.r[..4].copy_from_slice(&args);
        let before=(e.cpu.r,e.cpu.pc,e.cpu.thumb);
        let result=sort(e);
        assert_eq!((e.cpu.r,e.cpu.pc,e.cpu.thumb),before);
        assert_eq!((e.hle.sort_bytes,e.hle.callback_depth),(0,0));
        result
    };
    e.mem.write_bytes(base,&[4,3,2,1]);
    for (args,msg) in [
        ([0,2,1,compare],"array span"),
        ([GUEST_SIZE as u32-3,2,2,compare],"array span"),
        ([base,u32::MAX,u32::MAX,compare],"array span"),
        ([base,9_000_000,1,compare],"workspace limit"),
        ([base,2,1,RETURN_MAGIC],"comparator address"),
        ([base,2,1,THREAD_EXIT_MAGIC|1],"comparator address"),
        ([base,2,1,0],"comparator address"),
        ([base,2,1,GUEST_SIZE as u32],"comparator address"),
        ([base,4,1,fail],"synthetic comparator"),
        ([base,4,1,blocked],"callback blocked"),
        ([base,4,1,expired],"budget exhausted"),
    ] {
        assert!(matches!(run(e,args),Flow::Fault(s) if s.contains(msg)),"{msg}");
        assert_eq!(e.mem.slice(base,4),[4,3,2,1]);
    }
    assert!(matches!(run(e,[base,2,1,exact]),Flow::Ret),"return at exact budget");
    assert_eq!(e.mem.slice(base,4),[3,4,2,1]);
    e.hle.callback_depth=8;
    assert!(matches!(sort(e),Flow::Fault(s) if s.contains("nesting limit")));
    assert_eq!((e.hle.callback_depth,e.hle.sort_bytes),(8,0));
    e.hle.callback_depth=0;
    assert_eq!(e.mem.slice(base,4),[3,4,2,1]);

    // The reference sort compares only the key. The rest of each record
    // detects swaps across equal keys, damaged tails and cycle errors.
    for (n,stride) in (0..=128u32).map(|n|(n,5usize))
        .chain([1,2,3,4095,4096,4097,8192,8193].map(|stride|(7,stride))) {
        let mut records=Vec::new();
        let mut bytes=Vec::new();
        for i in 0..n {
            let mut record:Vec<_>=(0..stride).map(|j|(i as usize*31+j*17) as u8).collect();
            record[0]=((i*17+n*3)%11) as u8;
            bytes.extend_from_slice(&record);
            records.push(record);
        }
        records.sort_by_key(|r|r[0]);
        e.mem.w8(base-1,0x91);
        e.mem.write_bytes(base,&bytes);
        e.mem.w8(base+bytes.len() as u32,0xe7);
        assert!(matches!(run(e,[base,n,stride as u32,compare]),Flow::Ret));
        assert_eq!(e.mem.r8(base-1),0x91);
        assert_eq!(e.mem.r8(base+bytes.len() as u32),0xe7);
        assert!(e.mem.slice(base,bytes.len())==records.concat(),"n={n} stride={stride}");
    }
    e.hle.heap.free(&mut e.mem,base-1);
    e.cpu=saved;
    e.icount=original_ticks;
    println!("PASS qsort 137 reference arrays, invalid spans, callback failures and exact budget return");
}
