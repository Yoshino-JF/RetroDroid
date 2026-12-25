fn heap_write_cases() {
    use crate::{hle::heap::Heap, mem::{HEAP_BASE, HEAP_END, Memory}};
    let mut mem = Memory::new();
    let mut heap = Heap::new(HEAP_BASE, HEAP_END);
    mem.watch_frame(28);
    mem.write_epoch(28);
    heap.mark_epoch(1, 27);
    let earlier = heap.malloc(&mut mem, 16);
    assert_ne!(earlier, 0);

    heap.mark_epoch(1, 28);
    mem.w32(earlier, 123);
    assert_eq!(mem.write_state(earlier, 4), "untracked");
    let p = heap.malloc(&mut mem, 60);
    assert_ne!(p, 0);
    assert_eq!(mem.write_state(p, 0), "untracked");
    assert_eq!(mem.write_state(p, 4), "unseen");
    mem.w8(p, 1);
    assert_eq!(mem.write_state(p, 4), "partial");
    mem.w8(p + 1, 0);
    mem.w16(p + 2, 0);
    assert_eq!(mem.write_state(p, 4), "nonzero");
    mem.w32(p, 0);
    assert_eq!(mem.write_state(p, 4), "nonzero");
    mem.w32(p + 4, 0);
    assert_eq!(mem.write_state(p + 4, 4), "zero-only");
    mem.w64(p + 8, 1 << 32);
    assert_eq!(mem.write_state(p + 8, 4), "zero-only");
    assert_eq!(mem.write_state(p + 12, 4), "nonzero");

    mem.fill(p + 16, 0, 4);
    assert_eq!(upload_ptr(&mem,p+16,4),mem.slice(p+16,4).as_ptr());
    assert!(upload_ptr(&mem,0,0).is_null());
    assert_eq!(mem.write_state(p + 16, 4), "zero-only");
    assert_eq!(mem.write_summary(p+16,4).1,"fill last_write=fill last_frame=28");
    mem.write_bytes(p + 20, &[0, 1, 0, 0]);
    assert_eq!(mem.write_state(p + 20, 4), "nonzero");
    // Copies observe current bytes, even when the source used to be nonzero.
    mem.copy_within(p + 24, p, 4);
    mem.copy_within(p + 28, p + 20, 4);
    assert_eq!(mem.write_state(p + 24, 4), "zero-only");
    assert_eq!(mem.write_state(p + 28, 4), "nonzero");
    assert!(!readback_ptr(&mut mem,p+32,4).is_null());
    mem.slice_mut(p + 32, 4)[0] = 1;
    assert_eq!(mem.write_state(p + 32, 4), "unknown");
    assert_eq!(mem.write_state(p + 36, 4), "unseen");

    let old = heap.malloc(&mut mem, 16);
    assert_ne!(old, 0);
    mem.fill(old, 7, 4);
    assert_eq!(mem.write_state(old, 4), "nonzero");
    assert!(heap.free(&mut mem, old));
    let fresh = heap.malloc(&mut mem, 16);
    assert_eq!(fresh, old);
    assert_eq!(mem.write_state(fresh, 4), "unseen");
    mem.w32(fresh, 5);
    let moved = heap.realloc(&mut mem, fresh, 80);
    assert_ne!(moved, 0);
    assert_ne!(moved, fresh);
    assert_eq!(mem.write_state(moved, 4), "nonzero");
    assert_eq!(mem.write_state(moved + 16, 4), "unseen");

    // Only allocation time selects the frame. Later writes still count.
    heap.mark_epoch(1, 29);
    mem.write_epoch(29);
    mem.w32(p+16,0);
    assert_eq!(mem.write_summary(p+16,4),("zero-only","scalar+fill last_write=external-scalar last_frame=29".into()));
    mem.w8(p+24,0);
    assert_eq!(mem.write_summary(p+24,4).1,"scalar+copy last_write=varied");
    // Across a page boundary only the part overwritten by a copy changes.
    heap.mark_epoch(1,28);
    let range=heap.memalign(&mut mem,4096,8192);
    assert_ne!(range,0);
    mem.write_bytes(range+4094,&[1,0,0,0]);
    assert_eq!(mem.write_state(range+4094,4),"nonzero");
    mem.copy_within(range+4095,range+4094,3);
    assert_eq!(mem.write_summary(range+4095,3).1,"bytes+copy last_write=copy last_frame=29");
    mem.copy_within(range+4098,range,usize::MAX);
    assert_eq!(mem.write_state(range+4098,1),"unseen");
    heap.mark_epoch(1,29);
    mem.w16(p + 36, 0);
    assert_eq!(mem.write_state(p + 36, 4), "partial");
    assert_eq!(heap.realloc(&mut mem, p, 64), p);
    assert_eq!(mem.write_state(p, 4), "nonzero");
    mem.w32(p + 60, 0);
    assert_eq!(mem.write_state(p + 60, 4), "zero-only");
    let later = heap.malloc(&mut mem, 16);
    assert_eq!(later, fresh);
    mem.w32(later, 5);
    assert_eq!(mem.write_state(later, 4), "untracked");
    // A same-frame label is not evidence unless the latest overlapping
    // store matches the entire field. Losing the record must fail closed.
    let value=p+40;
    let tag=|mem:&mut Memory|{
        mem.store_origin=6;
        mem.w32(value,0);
        mem.store_origin=0;
        mem.label_store(0,|_,_|("block-entry",None));
    };
    mem.begin_write_block();
    tag(&mut mem);
    assert_eq!(mem.last_store(value,4),Some(("block-entry","current")));
    assert_eq!(mem.last_store(value,2),None);
    mem.begin_write_block();
    mem.fill(value+4,0,4);
    assert_eq!(mem.last_store(value,4),Some(("block-entry","prior")));
    mem.w8(value+3,0);
    assert_eq!(mem.last_store(value,4),None);
    tag(&mut mem);
    mem.copy_within(value-1,value+5,2);
    assert_eq!(mem.last_store(value,4),None);
    tag(&mut mem);
    for _ in 0..1024 {mem.w32(value+4,0);}
    assert_eq!(mem.last_store(value,4),None);
    tag(&mut mem);
    assert!(heap.free(&mut mem,p));
    assert_eq!(mem.last_store(value,4),None);
    println!("PASS guest heap write history across frames, copies, realloc and reuse");
    drop(mem);
    initialization_write_cases();
}

fn initialization_write_cases() {
    use crate::{hle::heap::Heap, mem::{HEAP_BASE, HEAP_END, Memory}};
    let mut mem = Memory::new();
    let mut heap = Heap::new(HEAP_BASE, HEAP_END);
    mem.watch_frame(28);
    heap.mark_epoch(1, 0);
    let before = heap.malloc(&mut mem, 16);
    assert_ne!(before, 0);
    mem.w32(before, 1);
    assert_eq!(mem.write_state(before, 4), "untracked");

    mem.watch_initialization();
    let initial = heap.malloc(&mut mem, 16);
    assert_ne!(initial, 0);
    assert_eq!(mem.write_state(initial, 4), "unseen");
    mem.fill(initial, 0, 4);
    assert_eq!(mem.write_summary(initial, 4), ("zero-only", "fill last_write=fill last_frame=0".into()));

    // A later write in the same block must not change the load snapshot.
    mem.begin_write_block();
    mem.note_read_region(1,5,Some(initial),2);
    mem.w32(initial,7);
    mem.note_read_region(2,5,Some(initial+4),4);
    mem.complete_block(0,0,&heap);
    mem.store_origin=6;
    mem.w32(initial+8,0);
    let mut checked=false;
    mem.label_store(0,|history,_|{
        let (pos,field)=history.back().unwrap().5.indexed.unwrap();
        assert_eq!((pos,field.state,field.born),(1,"live",Some((1,0))));
        assert_eq!(field.writes.unwrap().summary("inner_"),
            ("zero-only","fill inner_last_write=fill inner_last_frame=0".into()));
        checked=true;
        ("unknown",None)
    });
    mem.store_origin=0;
    assert!(checked);
    assert_eq!(mem.write_state(initial,4),"nonzero");

    // A new activity can allocate its own frame-zero fields and write older ones.
    heap.mark_epoch(2, 0);
    let second = heap.malloc(&mut mem, 16);
    assert_ne!(second, 0);
    assert_eq!(mem.write_state(second, 4), "unseen");
    mem.w32(initial, 7);
    assert_eq!(mem.write_state(initial, 4), "nonzero");
    assert_eq!(mem.write_state(before, 4), "untracked");

    heap.mark_epoch(2, 28);
    mem.write_epoch(28);
    let frame = heap.malloc(&mut mem, 16);
    assert_ne!(frame, 0);
    mem.w32(frame, 1);
    mem.w32(initial, 0);
    assert_eq!(mem.write_state(frame, 4), "nonzero");
    assert_eq!(mem.write_summary(initial, 4),
        ("nonzero", "scalar+fill last_write=external-scalar last_frame=28".into()));

    heap.mark_epoch(2, 29);
    mem.write_epoch(29);
    assert!(heap.free(&mut mem, initial));
    let other = heap.malloc(&mut mem, 16);
    assert_eq!(other, initial);
    mem.w32(other, 3);
    assert_eq!(mem.write_state(other, 4), "untracked");
    mem.w32(second, 0);
    assert_eq!(mem.write_state(second, 4), "zero-only");

    heap.mark_epoch(3, 0);
    mem.write_epoch(0);
    assert!(heap.free(&mut mem, other));
    let reused = heap.malloc(&mut mem, 16);
    assert_eq!(reused, other);
    assert_eq!(mem.write_state(reused, 4), "unseen");
    assert_eq!(mem.write_state(frame, 4), "nonzero");
    // The earlier allocation at this address had a visit to site 2.
    // A different site on a same-sized allocation is not a match.
    for (addr,site) in [(frame,2),(second,4),(reused,4),(reused,2)] {
        mem.begin_write_block();
        mem.note_read_region(0,5,Some(addr),site);
        mem.complete_block(0,0,&heap);
    }
    mem.store_origin=6;
    mem.w32(reused+8,0);
    let mut last=None;
    mem.label_store(0,|history,_|{
        last=history.back().unwrap().5.indexed;
        ("unknown",None)
    });
    let field=last.unwrap().1;
    let run=crate::mem::IndexRun{base:Default::default(),samples:1,zeros:0,nonzero:0,step:"single",coverage:"partial",
        before:field.visit.map(|v|v.1),follow:"unknown"};
    assert_eq!(mem.visit_summary(field,&run),
        " site_before=0 site_first_frame=0 other_sites=1 site_peers=2 peers_ever_nonzero=1 site_total=1 site_frame0=1 site_zero_only=0 site_nonzero=0 site_draws=0 last_draw=0 in_last=0");
    // Both reads commit at block end. Only the second one follows its STR.
    for read_first in [true,false] {
        mem.begin_write_block();
        if read_first {mem.note_read_region(1,5,Some(reused),2)}
        mem.w32(reused+8,0);
        mem.label_store(0,|_,_|("unknown",None));
        if !read_first {mem.note_read_region(2,5,Some(reused),2)}
        mem.complete_block(0,0,&heap);
        let expected=format!("site_interleaved=0 site_until_store=1 site_after_store={}",u8::from(!read_first));
        assert!(mem.visit_intervals(reused+8,4,field,&run).unwrap().contains(&expected));
    }
    println!("PASS optional initialization write history across activities and reuse");
    mem.store_origin=0;
    payload_history_cases(&mut mem,&mut heap);
    adjacent_frame_cases(&mut mem,&mut heap);
}

fn adjacent_frame_cases(mem:&mut crate::mem::Memory,heap:&mut crate::hle::heap::Heap) {
    // Resetting the watch must clear both opt-ins. Test the upper bound too.
    for (first,next,init) in [(28,true,false),(28,false,false),(119,true,true)] {
        mem.watch_frame(first);
        if init {mem.watch_initialization();}
        if next {mem.watch_next_frame();}
        let mut live=Vec::new();
        for frame in [0,first-1,first,first+1,first+2] {
            if frame>120 {continue}
            heap.mark_epoch(5,frame);
            mem.write_epoch(frame);
            let p=heap.malloc(mem,16);
            assert_ne!(p,0);
            let selected=frame==first || (init && frame==0) || (next && frame==first+1);
            assert_eq!(mem.write_state(p,4),if selected {"unseen"}else{"untracked"});
            live.push((p,selected));
        }
        // Selection follows allocation time even after the write epoch advances.
        for (p,selected) in live {
            mem.w32(p,1);
            assert_eq!(mem.write_state(p,4),if selected {"nonzero"}else{"untracked"});
            assert!(heap.free(mem,p));
        }
    }
    println!("PASS optional adjacent heap frames, initialization and reset");
}

fn payload_history_cases(mem:&mut crate::mem::Memory,heap:&mut crate::hle::heap::Heap) {
    heap.mark_epoch(4,0);
    mem.write_epoch(0);
    let p=heap.malloc(mem,13);
    let cap=heap.capacity(mem,p).unwrap();
    let neighbor=heap.malloc(mem,16);
    assert!(cap>=16 && neighbor>p+cap && neighbor-p<=64);
    // Capture the committed read using a store outside the measured payload.
    let capture=|mem:&mut crate::mem::Memory| {
        let mut field=None;
        mem.store_origin=6;
        mem.w32(neighbor,7);
        mem.label_store(0,|history,_|{
            field=history.back().unwrap().5.indexed;
            ("unknown",None)
        });
        mem.store_origin=0;
        field.unwrap().1
    };
    mem.fill(p,0,cap as usize);
    mem.begin_write_block();
    mem.note_read_region(0,5,Some(p),8);
    // Only the last byte in the rounded capacity is nonzero.
    mem.w32(p+cap-4,0x80000000);
    mem.w32(p+cap-4,0);
    mem.complete_block(0,0,heap);
    let old=capture(mem);
    assert!(mem.payload_history(heap,old).contains(
        "payload_writes=3 before_index=1 after_index=2 nonzero_writes=1"));

    // Preserve the guest header. Nonzero bytes outside p do not count for p.
    let end=p+cap-1;
    let bytes=mem.slice(end,(neighbor-end+1) as usize).to_vec();
    mem.write_bytes(end,&bytes);
    assert!(mem.payload_history(heap,old).contains(
        "payload_writes=4 before_index=1 after_index=3 nonzero_writes=1"));
    assert!(heap.free(mem,p));
    crate::mem::mark_probe(|m|{m.stage="surface";m.reads=3;});
    let reused=heap.malloc(mem,13);
    assert_eq!(reused,p);
    assert_eq!(mem.payload_history(heap,old)," payload_history=changed");
    mem.begin_write_block();
    crate::mem::mark_probe(|m|{m.stage="render";m.reads+=1;});
    mem.note_read_region(0,5,Some(reused),8);
    crate::mem::mark_probe(|m|*m=Default::default());
    mem.complete_block(0,0,heap);
    let fresh=capture(mem);
    assert!(mem.payload_history(heap,fresh).contains(
        "payload_writes=0 before_index=0 after_index=0 nonzero_writes=0"));
    // A partial write followed by restoration is invisible to polling.
    let ptr=neighbor+4;
    mem.w32(ptr,reused);
    mem.begin_write_block();
    mem.note_reference(2,3,ptr,reused,0);
    mem.w8(ptr+1,0);
    mem.w32(ptr,reused);
    mem.w8(ptr+4,0);
    mem.complete_block(0,0,heap);
    // Recover the private dynamic block ID using the same history hook
    // as the ordinary store classifier.
    let mut block=None;
    mem.store_origin=6;
    mem.w32(neighbor,0);
    mem.label_store(0,|history,_|{block=history.back().map(|v|v.4);("unknown",None)});
    mem.store_origin=0;
    let base=crate::mem::IndexBase{load:Some((block.unwrap(),2,3)),adjacent:(false,true),..Default::default()};
    mem.w32(ptr+4,reused+13);
    let report=mem.reference_summary(heap,fresh,&base,2);
    assert!(report.contains("ref_state=same ref_touches=2"),"{report}");
    assert!(report.contains("ref_next_at_fault=request-end"),"{report}");
    assert!(report.contains("table_phase=surface table_sizes=0 table_misses=0 table_reads=3"),"{report}");
    assert!(report.contains("first_index_phase=render first_index_sizes=0 first_index_misses=0 first_index_reads=4"),"{report}");
    assert!(report.contains("owner_after_ref=5 "),"{report}");
    assert!(report.contains("base_samples=1 base_during_surface=0 base_before_more_reads=1"),"{report}");
    mem.w32(ptr+4,reused+4);
    assert!(mem.reference_summary(heap,fresh,&base,2).contains("ref_next_at_fault=interior"));
    mem.w32(ptr,reused);
    mem.begin_write_block();
    mem.note_reference(1,2,ptr,reused,0);
    mem.complete_block(1,0,heap);
    let alt=heap.malloc(mem,8);
    assert_ne!(alt,0);
    mem.w32(ptr,alt);
    mem.begin_write_block();
    mem.note_reference(1,2,ptr,alt,0);
    mem.complete_block(1,0,heap);
    let report=mem.reference_summary(heap,fresh,&base,2);
    assert!(report.contains("ref_matched=2 ref_total=3 ref_switches=1 ref_state=different-live"),"{report}");
    assert!(heap.free(mem,neighbor));
    assert!(mem.reference_summary(heap,fresh,&base,2).contains("ref_state=slot-changed"));
    assert!(heap.free(mem,alt));
    println!("PASS payload write counts at first indexed read, overlap and reuse");
}
