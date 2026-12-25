//! Import-free WebAssembly regression check. Only run the audited method
//! subset. No APK is embedded, and resource inputs live in memory only.
use super::dex::{Dex,ResourceResult};
use std::{cell::RefCell,rc::Rc};

thread_local! {
    static INPUTS:RefCell<[Vec<u8>;3]>=RefCell::new(Default::default());
}

#[no_mangle]
pub extern "C" fn reserve_input(slot:usize,size:usize)->*mut u8 {
    assert!(slot<3 && size>0 && size<=if slot==2 {4096}else{4<<20});
    INPUTS.with(|inputs|{
        let mut inputs=inputs.borrow_mut();
        assert!(inputs[slot].is_empty());
        inputs[slot].resize(size,0);
        inputs[slot].as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn replay()->u32{
    let [image,sample,plan]=INPUTS.with(|inputs|inputs.take());
    let image=Rc::new(image);
    let plan=std::str::from_utf8(&plan).unwrap();
    let mut lines=plan.lines();
    let package=lines.next().unwrap();
    let app=lines.next().unwrap();
    let mut class=Dex::shared(image.clone(),&format!("{package}/{app}"),true).unwrap();
    let mut checks=0;
    for line in lines.by_ref().take_while(|s|*s!="--"){
        let mut fields=line.splitn(3,' ');
        let method=fields.next().unwrap();
        let source=fields.next().unwrap();
        let expected=fields.next().unwrap();
        if source!="-" {class.bind_surface(method,source.parse().unwrap()).unwrap();}
        assert_eq!(class.call(method,b"[B").unwrap().unwrap(),expected.as_bytes());
        checks+=1;
    }
    let spec:Vec<_>=lines.collect();
    let [owner,raw,id,renderer,view,init,native,full,bytes,length]=spec.as_slice() else{panic!("bad replay plan")};
    let loader=Dex::shared(image,&format!("{package}/{owner}"),true).unwrap();
    let id=i32::from_str_radix(id,16).unwrap();
    assert_eq!(loader.read_resource(raw,id,&sample).unwrap(),sample);
    // Static projection only. Do not call native code or manufacture a
    // lifecycle event, installation, account or service result.
    let field=loader.resource_init(&format!("{package}/{renderer}"),&format!("{package}/{view}"),init,native).unwrap();
    assert_eq!(loader.read_bound_resource(full,id,&sample,field).unwrap(),sample);
    let ResourceResult::Bytes(data)=loader.indexed_resource(bytes,id,&sample,field,0,b"[B").unwrap() else{panic!()};
    assert_eq!(data,sample);
    let ResourceResult::Length(n)=loader.indexed_resource(length,id,&sample,field,0,b"I").unwrap() else{panic!()};
    assert_eq!(n as usize,sample.len());
    checks+4
}
