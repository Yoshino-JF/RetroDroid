// JNI indexes strings in UTF-16 code units. Modified UTF-8 encodes each
// unit separately, even when a region ends in the middle of a pair.
fn jni_mutf8(units: impl Iterator<Item=u16>) -> Vec<u8> {
    let mut bytes=Vec::new();
    for c in units {
        match c {
            1..=127=>bytes.push(c as u8),
            0..=0x7ff=>bytes.extend_from_slice(&[0xc0|(c>>6) as u8,0x80|(c&63) as u8]),
            _=>bytes.extend_from_slice(&[0xe0|(c>>12) as u8,
                0x80|((c>>6)&63) as u8,0x80|(c&63) as u8]),
        }
    }
    bytes
}

fn jni_decode_mutf8(bytes:&[u8])->String {
    // Retain ordinary UTF-8 accepted by the existing bridge. Only NUL and
    // surrogate code units need different decoding from standard UTF-8.
    if let Ok(s)=std::str::from_utf8(bytes) {return s.to_owned()}
    let mut units=Vec::new();
    let mut start=0;
    let mut i=0;
    while i<bytes.len() {
        let (unit,size)=match &bytes[i..] {
            [0xc0,0x80,..]=>(0,2),
            [0xed,b @ 0xa0..=0xbf,c @ 0x80..=0xbf,..]=>
                (0xd000|(((*b&63) as u16)<<6)|((*c&63) as u16),3),
            _=>{i+=1;continue}
        };
        units.extend(String::from_utf8_lossy(&bytes[start..i]).encode_utf16());
        units.push(unit);
        i+=size;
        start=i;
    }
    units.extend(String::from_utf8_lossy(&bytes[start..]).encode_utf16());
    String::from_utf16_lossy(&units)
}

fn jni_string_region(emu:&mut Emu,handle:u32,start:u32,utf:bool)->Flow {
    let (len,dst)=(emu.arg(3),emu.arg(4));
    let s=emu.hle.jni.string(handle).unwrap_or_default();
    if (start as i32)<0 || (len as i32)<0 ||
        start as u64 + len as u64 > s.encode_utf16().count() as u64 {
        let class=emu.hle.jni.new_obj(JObj::Class("java/lang/StringIndexOutOfBoundsException".into()));
        exception_dispatch(emu,14,class,0);
        return Flow::Ret;
    }
    if len==0 {return Flow::Ret}
    let units=s.encode_utf16().skip(start as usize).take(len as usize);
    let data=if utf {jni_mutf8(units)} else {units.flat_map(u16::to_le_bytes).collect()};
    if dst<crate::mem::LIB_BASE || (!utf && dst%2!=0) ||
        dst as u64 + data.len() as u64 > crate::mem::GUEST_SIZE as u64 {
        return Flow::Fault("invalid JNI string region destination".into());
    }
    // The caller may have allocated exactly the encoded size.
    emu.mem.write_bytes(dst,&data);
    Flow::Ret
}
