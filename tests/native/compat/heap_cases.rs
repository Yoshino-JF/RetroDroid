fn heap_cases() {
    use crate::{hle::heap::Heap, mem::{HEAP_BASE, HEAP_END, Memory}};
    let mut mem = Memory::new();
    // One full reply followed by a driver error must leave *all* rows intact.
    let bytes=129*520;
    let dst=crate::mem::GUEST_SIZE as u32-bytes as u32;
    mem.slice_mut(dst,bytes).fill(0x5a);
    let mut reads=0;
    let rc=read_guest_pixels(&mut mem,&[3,2,129,129,0x1908,0x1401,dst],8,
        |x,y,w,h,payload|{
            reads+=1;
            assert_eq!((x,w),(3,129));
            assert!(payload.len()<=65532);
            payload.fill(0xff);
            if reads==1 {assert_eq!((y,h),(2,127));0}
            else {assert_eq!((y,h),(129,2));0x0506}
        });
    assert_eq!((rc,reads),(0x0506,2));
    assert!(mem.slice(dst,bytes).iter().all(|&v|v==0x5a));
    mem.slice_mut(dst,bytes).fill(0);
    println!("PASS guest pixel readback late failure preserves all destination rows");
    let mut heap = Heap::new(HEAP_BASE, HEAP_END);
    assert_eq!(heap.field_state(HEAP_BASE + 64, 4), "unknown");

    heap.mark_epoch(1,0);
    let p = heap.malloc(&mut mem, 13);
    let first_id=heap.indexed_position(p).unwrap().0;
    assert_eq!(heap.indexed_position(p+9),Some((first_id,9,13)));
    assert_eq!(heap.indexed_position(p+10),None);
    assert_eq!(heap.field_epoch(p+4,4),Some((1,0)));
    let cap = heap.capacity(&mem, p).unwrap();
    assert_eq!(heap.field_state(p, 0), "unknown");
    assert_eq!(heap.field_state(p + 9, 4), "live");
    assert_eq!(heap.field_state(p + 10, 4), "crossing");
    assert_eq!(heap.field_state(p + 13, cap - 13), "padding");
    assert_eq!(heap.field_state(p + cap - 1, 2), "crossing");
    assert!(heap.free(&mut mem, p));
    assert_eq!(heap.field_state(p + 8, 4), "freed");
    assert_eq!(heap.indexed_position(p),None);
    assert_eq!(heap.field_epoch(p+4,4),None);
    heap.mark_epoch(2,3);

    // A reused small block must take the new request size, even without moving.
    let q = heap.malloc(&mut mem, 9);
    assert_eq!(q, p);
    assert_ne!(heap.indexed_position(q).unwrap().0,first_id);
    assert_eq!(heap.field_epoch(q+4,4),Some((2,3)));
    heap.mark_epoch(2,4);
    assert_eq!(heap.field_state(q + 9, 4), "padding");
    assert_eq!(heap.realloc(&mut mem, q, 15), q);
    assert_eq!(heap.field_epoch(q+4,4),Some((2,3)));
    assert_eq!(heap.field_state(q + 11, 4), "live");
    assert_eq!(heap.field_state(q + 12, 4), "crossing");
    mem.w32(q + 4, 0x12345678);
    let moved = heap.realloc(&mut mem, q, 47);
    assert_ne!(moved, 0);
    assert_ne!(moved, q);
    assert_eq!(heap.field_epoch(moved+4,4),Some((2,4)));
    assert_eq!(mem.r32(moved + 4), 0x12345678);
    assert_eq!(heap.field_state(q + 4, 4), "freed");
    assert_eq!(heap.field_state(moved + 43, 4), "live");
    assert_eq!(heap.field_state(moved + 47, 1), "padding");

    let aligned = heap.memalign(&mut mem, 64, 33);
    assert_ne!(aligned, 0);
    assert_eq!(aligned % 64, 0);
    assert_eq!(heap.field_state(aligned + 29, 4), "live");
    assert_eq!(heap.field_state(aligned + 33, 4), "padding");

    // Keep a live neighbor above the large block so free cannot retract brk.
    let large = heap.malloc(&mut mem, 12288);
    let limit = large + heap.capacity(&mem, large).unwrap();
    let guard = heap.malloc(&mut mem, 32);
    assert_ne!(guard, 0);
    assert!(heap.free(&mut mem, large));
    assert_eq!(heap.field_state(large + 4096, 4), "freed");
    let a = heap.malloc(&mut mem, 4093);
    let b = heap.malloc(&mut mem, 4091);
    for (ptr, size) in [(a, 4093), (b, 4091)] {
        assert!(ptr >= large && ptr + size <= limit);
        assert_eq!(heap.field_state(ptr + size - 4, 4), "live");
        assert_eq!(heap.field_state(ptr + size, 1), "padding");
    }
    assert!(a + 4093 <= b || b + 4091 <= a);
    assert_eq!(heap.field_state(limit - 4, 4), "freed");
    assert!(heap.free(&mut mem, a));
    assert_eq!(heap.field_state(a + 8, 4), "freed");
    assert_eq!(heap.field_state(b + 8, 4), "live");
    assert_eq!(heap.field_state(guard, 4), "live");
    // A failed aligned allocation cannot donate padding past the heap end.
    let mut tiny = Heap::new(HEAP_BASE, HEAP_BASE + 1024);
    assert_eq!(tiny.memalign(&mut mem,4096,16),0);
    assert_eq!(tiny.malloc(&mut mem,3000),0,"failed alignment left a phantom free block");
    // An individually valid request must not overlap a later small object.
    let mut tiny = Heap::new(HEAP_BASE, HEAP_BASE + 3500);
    assert_eq!(tiny.memalign(&mut mem,4096,16),0);
    assert_eq!(tiny.memalign(&mut mem,u32::MAX,8),0);
    assert_eq!(tiny.malloc(&mut mem,u32::MAX),0);
    let small=tiny.malloc(&mut mem,16);
    assert_ne!(small,0);
    let next=tiny.malloc(&mut mem,3000);
    assert_ne!(next,0);
    assert!(next>=small+16 && next+3000<=HEAP_BASE+3500,
        "failed alignment left a phantom free block");
    println!("PASS guest heap field bounds, reuse, realloc, alignment and splitting");
}
