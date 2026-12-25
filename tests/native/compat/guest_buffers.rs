// Shared by the WASM transfer bridge and the host's synthetic heap tests.
fn valid_buffer(addr:u32,n:u32)->bool{
    addr>=crate::mem::LIB_BASE && n<=16<<20 &&
        (addr as usize).checked_add(n as usize).is_some_and(|end|end<=crate::mem::GUEST_SIZE)
}
fn readback_ptr(mem:&mut Memory,addr:u32,n:u32)->*mut u8{
    if n==0 {return std::ptr::null_mut()}
    assert!(valid_buffer(addr,n),"buffer exceeds guest memory");
    mem.slice_mut(addr,n as usize).as_mut_ptr()
}
fn upload_ptr(mem:&Memory,addr:u32,n:u32)->*const u8{
    if n==0 {return std::ptr::null()}
    assert!(valid_buffer(addr,n),"buffer exceeds guest memory");
    mem.slice(addr,n as usize).as_ptr()
}

// Never follow an unchecked guest pointer. Explicit lengths can include NUL,
// whereas each negative length requests a bounded C string.
fn shader_source_parts(mem:&Memory,a:&[u32],mut visit:impl FnMut(i32,&[u8]))->Result<(),u32>{
    let (count,ptrs,lens)=(a[1],a[2],a[3]);
    if count==0 {return Ok(())}
    if (count as i32)<0 {return Err(0x0501)}
    if count>128 {return Err(0x0505)}
    let array=|p:u32|p%4==0 && valid_buffer(p,count*4);
    if !array(ptrs) || (lens!=0 && !array(lens)) {return Err(0x0501)}
    let mut remain=1usize<<20;
    for i in 0..count {
        let p=mem.r32(ptrs+i*4);
        let n=if lens==0 {-1}else{mem.r32(lens+i*4) as i32};
        if !valid_buffer(p,1) {return Err(0x0501)}
        let part=if n<0 {
            let bytes=mem.slice(p,remain+1);
            let Some(end)=bytes.iter().position(|&c|c==0) else {
                return Err(if bytes.len()>remain {0x0505}else{0x0501})
            };
            &bytes[..end]
        }else{
            if n as usize>remain {return Err(0x0505)}
            if !valid_buffer(p,n as u32) {return Err(0x0501)}
            mem.slice(p,n as usize)
        };
        remain-=part.len();
        visit(n,part);
    }
    Ok(())
}

fn shader_info_log(mem:&mut Memory,a:&[u32],text:&[u8]){
    let (cap,len,dst)=(a[1],a[2],a[3]);
    assert!(text.len()<=65536 && text.last()==Some(&0));
    let n=(text.len()-1).min(cap.saturating_sub(1) as usize);
    // Validate both writes before touching either guest output. The caller's
    // capacity never determines an allocation or a host pointer span.
    assert!(len==0 || (len%4==0 && valid_buffer(len,4)),"info log length");
    if cap!=0 {
        assert!(valid_buffer(dst,n as u32+1),"info log output");
        mem.write_cstr(dst,&text[..n]);
    }
    if len!=0 {mem.w32(len,n as u32)}
}

fn active_variable(mem:&mut Memory,a:&[u32],data:&[u8]){
    assert!(data.len()>=9 && data.last()==Some(&0) && a[2]<=1<<20);
    let n=(data.len()-9).min(a[2].saturating_sub(1) as usize);
    for p in [a[3],a[4],a[5]] {
        assert!(p==0 || (p%4==0 && valid_buffer(p,4)),"active variable output");
    }
    if a[2]!=0 {
        assert!(valid_buffer(a[6],n as u32+1));
        mem.write_cstr(a[6],&data[8..8+n]);
    }
    if a[3]!=0 {mem.w32(a[3],n as u32)}
    if a[4]!=0 {mem.w32(a[4],u32::from_le_bytes(data[..4].try_into().unwrap()))}
    if a[5]!=0 {mem.w32(a[5],u32::from_le_bytes(data[4..8].try_into().unwrap()))}
}

// Only RGBA8 crosses the diagnostic bridge. Stage the entire read so even
// a failure in the last chunk cannot partially overwrite guest memory.
fn read_guest_pixels(mem:&mut Memory,a:&[u32],pack:u32,
    mut fetch:impl FnMut(i32,i32,u32,u32,&mut [u8])->u32)->u32 {
    let (x,y,w,h)=(a[0] as i32,a[1] as i32,a[2],a[3]);
    let (format,ty,addr)=(a[4],a[5],a[6]);
    if w>4096 || h>4096 || x.checked_add(w as i32).is_none() ||
        y.checked_add(h as i32).is_none() {return 0x0501}
    if format!=0x1908 || ty!=0x1401 {
        return if matches!(format,0x1906..=0x190a) &&
            matches!(ty,0x1401|0x8033|0x8034|0x8363) {0x0502}else{0x0500};
    }
    if w==0 || h==0 {return 0}
    assert!(matches!(pack,1|2|4|8),"bad GL_PACK_ALIGNMENT");
    let row=w*4;
    let stride=row.next_multiple_of(pack);
    let span=stride*(h-1)+row;
    assert!(valid_buffer(addr,span),"invalid pixel readback range");
    let mut data=vec![0u8;(row*h) as usize];
    // Four bytes in the 64 KiB reply carry the driver error.
    let step=65532/row;
    for first in (0..h).step_by(step as usize) {
        let rows=step.min(h-first);
        let chunk=&mut data[(first*row) as usize..((first+rows)*row) as usize];
        let err=fetch(x,y+first as i32,w,rows,chunk);
        if err!=0 {return err}
    }
    for (i,src) in data.chunks_exact(row as usize).enumerate() {
        mem.slice_mut(addr+i as u32*stride,src.len()).copy_from_slice(src);
    }
    0
}
