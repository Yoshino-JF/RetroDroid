// Exercise rejected contexts directly, without making a C caller perform a
// jump into an expired function or into another thread.
fn jump_cases(e:&mut crate::Emu) {
    use crate::hle::Flow;
    use crate::mem::{GUEST_SIZE,LIB_BASE,STACK_END};
    let saved=e.cpu.clone();
    let save=e.hle.registry["setjmp"];
    let jump=e.hle.registry["longjmp"];
    let b=e.hle.heap.malloc(&mut e.mem,256);
    let snapshot=|e:&crate::Emu|(e.cpu.r,e.cpu.s,e.cpu.pc,e.cpu.thumb,e.cpu.fpscr,e.cpu.extra_cpsr);
    let top=GUEST_SIZE as u32;
    let tail=e.mem.slice(top-128,128).to_vec();
    for addr in [0,4,top-127,top,u32::MAX] {
        e.cpu.r[0]=addr;
        let before=snapshot(e);
        assert!(matches!(save(e),Flow::Fault(s) if s.contains("invalid guest buffer")));
        assert!(matches!(jump(e),Flow::Fault(s) if s.contains("invalid guest buffer")));
        assert_eq!(snapshot(e),before);
        assert_eq!(e.mem.slice(top-128,128),tail);
    }
    e.mem.fill(b,0xa5,256);
    e.cpu.r[0]=b;
    e.cpu.r[13]=STACK_END-256;
    e.cpu.r[14]=LIB_BASE+1;
    assert!(matches!(save(e),Flow::Ret));
    assert!(e.mem.slice(b+128,128).iter().all(|&v|v==0xa5));
    let tid=e.hle.threads.cur_tid();
    for (off,value,reason) in [
        (32,0,"saved stack"),(32,STACK_END+4,"saved stack"),(32,STACK_END-1,"saved stack"),
        (36,0,"return address"),(36,LIB_BASE+2,"return address"),(36,top,"return address"),
        (108,0,"invalid guest buffer"),(112,tid.wrapping_add(1),"wrong guest thread"),
        (116,u32::MAX,"expired guest callback"),(120,1,"expired guest callback"),
    ] {
        let old=e.mem.r32(b+off);
        e.mem.w32(b+off,value);
        e.cpu.r[0]=b;
        e.cpu.r[4]=0x778899aa;
        let before=snapshot(e);
        assert!(matches!(jump(e),Flow::Fault(s) if s.contains(reason)),"{reason}");
        assert_eq!(snapshot(e),before);
        assert!(e.hle.callback_frames.jump_to.is_none());
        e.mem.w32(b+off,old);
    }
    // Reuse one live environment, including return values with a set sign bit.
    for value in [0,1,99,0x8000_0000,u32::MAX] {
        e.cpu.r[0]=b;
        e.cpu.r[1]=value;
        e.cpu.extra_cpsr=0x060f_fc00;
        assert!(matches!(jump(e),Flow::Jump));
        assert_eq!(e.cpu.r[0],value.max(1));
        assert_eq!((e.cpu.pc,e.cpu.thumb,e.cpu.extra_cpsr),(LIB_BASE,true,0x000f_0000));
    }
    e.cpu=saved.clone();
    let save_thunk=e.hle.thunk_for("setjmp");
    let jump_thunk=e.hle.thunk_for("longjmp");
    assert!(matches!(e.checked_callback(save_thunk,&[b]),Ok((0,_))));
    // The next callback occupies the same depth, but is a different invocation.
    assert!(matches!(e.checked_callback(jump_thunk,&[b,42]),
        Err(crate::CallbackExit::Fault(s)) if s.contains("expired guest callback")));
    assert_eq!(e.hle.callback_depth,0);
    assert!(e.hle.callback_frames.jump_to.is_none());
    e.hle.heap.free(&mut e.mem,b);
    e.cpu=saved;
    println!("PASS jump buffer bounds, rejected contexts, repeated restores and expired callback identity");
}
