//! Copy shader inputs and checked reflection outputs across the wasm boundary.
use crate::mem::{Memory,LIB_BASE,GUEST_SIZE};

#[derive(Default)]
pub struct Attributes {
    enabled:u32,array:u32,element:u32,values:[Option<[u32;6]>;32],draws:u32,
}
fn draw(op:u32,id:u32,param:u32,data:&[u8]){
    let out=send(op,id,param,data);
    assert_eq!(u32::from_le_bytes(out.try_into().unwrap()),0,"GLES draw op {op}");
}
impl Attributes {
    pub fn call(&mut self,mem:&Memory,name:&str,a:&[u32])->bool{
        match name {
            "glBindBuffer"=>{
                if a[0]==0x8892 {self.array=a[1]}else if a[0]==0x8893 {self.element=a[1]}
                return false
            }
            "glEnableVertexAttribArray"|"glDisableVertexAttribArray"=>{
                assert!(a[0]<32);
                if name=="glEnableVertexAttribArray" {self.enabled|=1<<a[0]}else{self.enabled&=!(1<<a[0])}
                return false
            }
            "glVertexAttribPointer"=>{
                assert!(a[0]<32);
                self.values[a[0] as usize]=Some([a[1],a[2],a[3]&255,a[4],a[5],self.array]);
                return true
            }
            "glDrawElements"|"glDrawArrays"=>(),
            _=>return false,
        }
        let indexed=name=="glDrawElements";
        let count=if indexed {a[1]}else{a[2]};
        if count==0{return true}
        assert!(count<=1048576 && a[0]<=6,"bad draw size");
        let mut indices=Vec::new();
        let last=if indexed {
            let width=match a[2] {0x1401=>1,0x1403=>2,0x1405=>4,_=>panic!("index type")};
            let len=count*width;
            if self.element==0 {
                assert!(super::valid_buffer(a[3],len),"bad client indices");
                indices.extend_from_slice(mem.slice(a[3],len as usize));
            }else{
                assert!(a[3]<=(16<<20)-len && a[3]%width==0,"index offset");
                indices.resize(len as usize,0);
                for (i,c) in indices.chunks_mut(65536).enumerate(){
                    let n=c.len() as u32;
                    assert_eq!(unsafe{super::transfer(53,0x8893,n,a[3]+i as u32*65536,c.as_mut_ptr())},n);
                }
            }
            indices.chunks_exact(width as usize).map(|b|{
                let mut word=[0;4];word[..b.len()].copy_from_slice(b);u32::from_le_bytes(word)
            }).max().unwrap()
        }else{a[1].checked_add(count-1).expect("array overflow")};
        assert!(last<1048576);
        for i in 0..32 {
            if self.enabled&(1<<i)==0 {continue}
            let [size,ty,norm,stride,p,buf]=self.values[i].expect("unset enabled vertex attribute");
            let unit=match ty {0x1400|0x1401=>1,0x1402|0x1403=>2,0x1406|0x140c=>4,_=>panic!("attribute type {ty:#x}")};
            assert!((1..=4).contains(&size) && stride<=2048);
            let n=last*(if stride==0 {size*unit}else{stride})+size*unit;
            let header=[size,ty,norm,stride,if buf==0 {0}else{p},buf];
            let mut data:Vec<u8>=header.into_iter().flat_map(u32::to_le_bytes).collect();
            if buf==0 {
                assert!(super::valid_buffer(p,n),"bad client vertices");
                data.extend_from_slice(mem.slice(p,n as usize));
            }
            draw(86,i as u32,last,&data);
        }
        if indexed {draw(88,a[0],a[2],&indices)}else{draw(87,a[0],a[1],&count.to_le_bytes())}
        self.draws+=1;
        if self.draws<=5 {super::emit(&format!("GLES {name} count={count} last={last}"));}
        true
    }
}

#[link(wasm_import_module="probe")]
extern "C" {
    fn shader(op:u32,id:u32,param:u32,p:*const u8,n:usize,out:*mut u8,cap:usize)->usize;
}
fn send(op:u32,id:u32,param:u32,data:&[u8])->Vec<u8>{
    let mut out=vec![0;if op>=72 {65536}else{4}];
    let n=unsafe{shader(op,id,param,data.as_ptr(),data.len(),out.as_mut_ptr(),out.len())};
    assert!(n>0 && n<=out.len());
    out.truncate(n);
    out
}
fn string(mem:&Memory,p:u32,limit:usize)->&[u8]{
    assert!(p>=LIB_BASE && (p as usize)<GUEST_SIZE);
    let raw=mem.slice(p,limit+1);
    &raw[..raw.iter().position(|&v|v==0).expect("unterminated GL string")]
}
fn output(mem:&mut Memory,p:u32,v:u32){
    assert!(super::checked_range(p,4),"GL output address");
    mem.w32(p,v);
}
fn put_string(mem:&mut Memory,dst:u32,cap:u32,len:u32,text:&[u8]){
    assert!(cap<=1<<20 && text.last()==Some(&0));
    let n=(text.len()-1).min(cap.saturating_sub(1) as usize);
    if cap>0{
        assert!(super::valid_buffer(dst,n as u32+1));
        mem.write_cstr(dst,&text[..n]);
    }
    if len!=0 {output(mem,len,n as u32);}
}
pub fn dispatch(mem:&mut Memory,name:&str,a:&[u32],trace:bool)->Option<u32>{
    let op=match name{
        "glUniform1f"|"glUniform1fv"=>76,"glUniform2fv"=>77,"glUniform3fv"=>78,"glUniform4fv"=>79,
        "glUniform1i"|"glUniform1iv"=>80,"glUniform2iv"=>81,"glUniform3iv"=>82,"glUniform4iv"=>83,
        "glUniformMatrix4fv"=>84,"glVertexAttrib4f"=>85,
        "glCreateShader"=>60,"glCreateProgram"=>61,"glShaderSource"=>62,
        "glCompileShader"=>63,"glAttachShader"=>64,"glLinkProgram"=>65,
        "glGetShaderiv"=>66,"glGetProgramiv"=>67,"glGetAttribLocation"=>68,
        "glGetUniformLocation"=>69,"glDeleteShader"=>70,"glDeleteProgram"=>71,
        "glGetShaderInfoLog"=>72,"glGetProgramInfoLog"=>73,
        "glGetActiveAttrib"=>74,"glGetActiveUniform"=>75,
        _=>return None
    };
    let id=if op==61 {0}else{a[0]};
    if (76..=85).contains(&op) {
        let scalar=matches!(name,"glUniform1f"|"glUniform1i"|"glVertexAttrib4f");
        let count=if scalar {1}else{a[1]};
        assert!(count<=4096,"uniform count");
        if count==0 {return Some(0)}
        let width=match op {84=>16,85=>4,_=>(op-76)%4+1};
        let owned:Vec<u8>;
        let data=if scalar {
            owned=a[1..=width as usize].iter().flat_map(|v|v.to_le_bytes()).collect();
            &owned[..]
        }else{
            let p=if op==84 {assert_eq!(a[2] as u8,0);a[3]}else{a[2]};
            let len=(count*width*4) as usize;
            assert!(super::checked_range(p,len));
            mem.slice(p,len)
        };
        let out=send(op,id,count,data);
        assert_eq!(u32::from_le_bytes(out.try_into().unwrap()),0,"driver error in {name}");
        return Some(0);
    }
    let param=if matches!(op,64|66|67|74|75){a[1]}else{0};
    let mut source=Vec::new();
    let data=match op{
        62=>{
            let count=a[1] as usize;
            assert!((1..=128).contains(&count) && super::checked_range(a[2],count*4));
            assert!(a[3]==0 || super::checked_range(a[3],count*4));
            let mut lengths=Vec::new();
            for i in 0..a[1]{
                let p=mem.r32(a[2]+4*i);
                let n=if a[3]==0 {-1}else{mem.r32(a[3]+4*i) as i32};
                let remain=(1<<20)-source.len();
                let bytes=if n<0 {string(mem,p,remain)}else{
                    assert!((n as usize)<=remain && super::valid_buffer(p,n as u32));
                    mem.slice(p,n as usize)
                };
                if trace {lengths.push((n,bytes.len()));}
                source.extend_from_slice(bytes);
            }
            if trace {super::emit(&format!("segments shader={id} bytes={} lengths={lengths:?}",source.len()));}
            source.as_slice()
        }
        68|69=>string(mem,a[1],4095),
        _=>&[],
    };
    let out=send(op,id,param,data);
    if op>=74 {
        assert!(out.len()>=9);
        output(mem,a[4],u32::from_le_bytes(out[..4].try_into().unwrap()));
        output(mem,a[5],u32::from_le_bytes(out[4..8].try_into().unwrap()));
        put_string(mem,a[6],a[2],a[3],&out[8..]);
        return Some(0);
    }
    if op>=72 {
        if out==[0xff] {
            super::emit(&format!("GLES {name} id={id} invalid object, error queued"));
            return Some(0);
        }
        put_string(mem,a[3],a[1],a[2],&out);
        return Some(0);
    }
    let value=u32::from_le_bytes(out.try_into().unwrap());
    if op==66||op==67 {
        output(mem,a[2],value);
        if param==0x8b81||param==0x8b82 {
            super::emit(&format!("GLES {name} id={id} status={value}"));
            if value==0 {
                let info=send(if op==66 {72}else{73},id,0,&[]);
                super::emit(&format!("compiler {:?}",String::from_utf8_lossy(&info[..info.len().min(200)])));
            }
        }
        return Some(0);
    }
    Some(value)
}
