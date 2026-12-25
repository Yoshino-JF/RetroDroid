//! Read-only Resources execution. Only a single application resource ID
//! exists in this Context. Temporary stream fields never escape the call.
use super::{bytes,uint,word,Dex,Image,Result};

const CONTEXT:&[u8]=b"Landroid/content/Context;";
const RESOURCES:&[u8]=b"Landroid/content/res/Resources;";
const STREAM:&[u8]=b"Ljava/io/InputStream;";
const ASSETS:&[u8]=b"Landroid/content/res/AssetManager;";

impl Image {
    fn matches_method(&self,id:usize,owner:usize,name:&[u8],args:&[&[u8]],ret:&[u8])->Result<bool>{
        let m=self.item(88,8,id)?;
        if word(&self.0,m)?!=owner || self.string(uint(&self.0,m+4)?)?!=name{return Ok(false)}
        let proto=self.item(72,12,word(&self.0,m+2)?)?;
        if self.ty(uint(&self.0,proto+4)?)?!=ret{return Ok(false)}
        let p=uint(&self.0,proto+8)?;
        if p==0{return Ok(args.is_empty())}
        if p<112 || p%4!=0 || uint(&self.0,p)?!=args.len(){return Ok(false)}
        let types=bytes(&self.0,p,4+args.len()*2)?;
        for (i,arg) in args.iter().enumerate(){
            if self.ty(word(types,4+i*2)?)?!=*arg{return Ok(false)}
        }
        Ok(true)
    }
}

#[derive(Clone,Copy,PartialEq)]
enum Reg { Empty, Int(i32), Wide(i64), WideTail, Context, Resources, Stream, Buffer }

pub enum ResourceResult { Bytes(Vec<u8>), Length(i32) }
impl ResourceResult {
    fn bytes(self)->Result<Vec<u8>>{
        if let Self::Bytes(data)=self{Ok(data)}else{Err("expected resource bytes")}
    }
}

fn stream_read(cursor:&mut Option<usize>,data:&[u8],dst:&mut [u8])->Result<Reg>{
    let pos=cursor.ok_or("unopened stream")?;
    let src=data.get(pos..).ok_or("invalid resource cursor")?;
    let n=dst.len().min(src.len());
    dst[..n].copy_from_slice(&src[..n]);
    *cursor=Some(pos+n);
    Ok(Reg::Int(if n==0 && !dst.is_empty(){-1}else{n as i32}))
}

impl Dex {
    fn own_field(&self,id:usize,ty:&[u8])->Result<()>{
        let p=self.image.item(80,8,id)?;
        if !self.object_fields.contains(&id) || word(&self.image.0,p)?!=self.class ||
            self.image.ty(word(&self.image.0,p+2)?)?!=ty{return Err("invalid resource field")}
        Ok(())
    }
    // Recognize the constructor's direct Context parameter store. This
    // establishes the source, without constructing the Android UI on the host.
    fn context_source(&self,view:&str)->Result<usize>{
        let view_ty=format!("L{view};");
        let mut source=None;
        for &(id,p) in &self.constructors{
            if !self.image.matches_method(id,self.class,b"<init>",&[CONTEXT,view_ty.as_bytes()],b"V")?{continue}
            let h=bytes(&self.image.0,p,26)?;
            let n=word(h,0)?;
            if !(3..=16).contains(&n) || word(h,2)?!=3 || word(h,4)?<1 || word(h,6)?!=0 ||
                uint(h,12)?<5 || word(h,16)?!=0x1070 || word(h,20)?!=n-3 ||
                word(h,22)?!=0x69+((n-2)<<8) || self.image.ty(self.parent)?!=b"Ljava/lang/Object;" ||
                !self.image.matches_method(word(h,18)?,self.parent,b"<init>",&[],b"V")? {
                return Err("unsupported Context source")
            }
            let field=word(h,24)?;
            self.own_field(field,CONTEXT)?;
            if source.replace(field).is_some(){return Err("ambiguous Context source")}
        }
        source.ok_or("missing Context source")
    }
    // Translate only a complete, branch-free loader initializer. Its first
    // operation must match the existing native schedule. The returned field
    // may only be used after that native call succeeds for a live Context.
    pub fn resource_init(&self,renderer:&str,view:&str,init:&str,native:&str)->Result<usize>{
        let holder=Dex::shared(self.image.0.clone(),renderer,true)?;
        let context=holder.context_source(view)?;
        let id=self.entry(init,b"V",false)?;
        let b=bytes(&self.image.0,self.entries[&id],16+46)?;
        if !self.pure || word(b,0)?!=1 || word(b,2)?!=0 || word(b,4)?!=1 ||
            word(b,6)?!=0 || uint(b,12)?!=23 {return Err("unsupported resource initializer")}
        let op=|n:usize|word(b,16+2*n);
        let method=op(1)?;
        if op(0)?!=0x71 || op(2)?!=0 || !self.static_natives.contains(&method) ||
            !self.image.matches_method(method,self.class,native.as_bytes(),&[],b"V")? {
            return Err("unverified resource native")
        }
        for (pc,accessor,ty) in [(3,b"getResources".as_slice(),RESOURCES),(11,b"getAssets".as_slice(),ASSETS)]{
            let call=op(pc+3)?;
            let owner=word(&self.image.0,self.image.item(88,8,call)?)?;
            if op(pc)?!=0x62 || op(pc+1)?!=context || op(pc+2)?!=0x106e || op(pc+4)?!=0 ||
                op(pc+5)?!=0x0c || op(pc+6)?!=0x69 || self.image.ty(owner)?!=CONTEXT ||
                !self.image.matches_method(call,owner,accessor,&[],ty)? {
                return Err("unsupported Context service assignment")
            }
            self.own_field(op(pc+7)?,ty)?;
        }
        if op(19)?!=0x12 || op(20)?!=0x69 || op(22)?!=0x0e {
            return Err("unsupported resource initializer tail")
        }
        self.own_field(op(21)?,STREAM)?;
        Ok(op(10)?)
    }
    // Interpret a static (int, Context) -> byte[] read in its own scope.
    // No fabricated Activity or application initialization. Only the normal
    // path runs. Resource errors abort, never synthesize guest exceptions.
    pub fn read_resource(&self,name:&str,resource:i32,data:&[u8])->Result<Vec<u8>>{
        self.run_resource(name,resource,data,None,resource,b"[B")?.bytes()
    }
    pub fn read_bound_resource(&self,name:&str,resource:i32,data:&[u8],field:usize)->Result<Vec<u8>>{
        self.own_field(field,RESOURCES)?;
        self.run_resource(name,resource,data,Some(field),resource,b"[B")?.bytes()
    }
    // The method computes the resource ID. Neither the index nor a value
    // embedded in bytecode can expand the single permitted resource set.
    pub fn indexed_resource(&self,name:&str,resource:i32,data:&[u8],field:usize,index:i32,ret:&[u8])->Result<ResourceResult>{
        self.own_field(field,RESOURCES)?;
        if index<0 || !(ret==b"[B" || ret==b"I"){return Err("invalid resource index or type")}
        self.run_resource(name,resource,data,Some(field),index,ret)
    }
    fn run_resource(&self,name:&str,resource:i32,data:&[u8],service:Option<usize>,arg:i32,ret:&[u8])->Result<ResourceResult>{
        use Reg::*;
        if !self.pure || resource==0 || data.len()>16<<20 || name.starts_with('<'){
            return Err("invalid resource context")
        }
        let mut target=None;
        let inputs:&[&[u8]]=if service.is_some(){&[b"I"]}else{&[b"I",CONTEXT]};
        for (&id,&code) in &self.entries{
            if self.image.matches_method(id,self.class,name.as_bytes(),inputs,ret)? &&
                target.replace(code).is_some(){return Err("ambiguous resource method")}
        }
        let p=target.ok_or("missing resource method")?;
        let header=bytes(&self.image.0,p,16)?;
        let count=word(header,0)?;
        let outs=word(header,4)?;
        let n=uint(header,12)?;
        if !(inputs.len()..=16).contains(&count) || word(header,2)?!=inputs.len() || outs>5 || !(1..=256).contains(&n){
            return Err("unsupported resource method")
        }
        let code=bytes(&self.image.0,p+16,2*n)?;
        self.image.catches(p,n)?;
        let mut regs=vec![Empty;count];
        regs[count-inputs.len()]=Int(arg);
        if service.is_none(){regs[count-1]=Context;}
        let mut field=None;
        let mut buffer=None;
        let mut cursor=None;
        let mut closed=false;
        let mut pending=Empty;
        let mut pc=0;
        let next=|pc:&mut usize|->Result<usize>{let w=word(code,*pc*2)?;*pc+=1;Ok(w)};
        while pc<n {
            let ins=next(&mut pc)?;
            let (op,a)=(ins&255,ins>>8);
            let (lo,hi)=(a&15,a>>4);
            let get=|i:usize|regs.get(i).copied().ok_or("invalid resource register");
            // Dalvik permits ignoring a call's result.
            let result=std::mem::replace(&mut pending,Empty);
            let (dst,value)=match op {
                0x12=>(lo,Int((hi as i32 ^ 8)-8)),
                0x14=>{
                    let literal=uint(code,2*pc)? as i32;
                    pc+=2;
                    (a,Int(literal))
                }
                0x81=>{
                    let Int(value)=get(hi)? else{return Err("expected int for widening")};
                    (lo,Wide(i64::from(value)))
                }
                0x0b if matches!(result,Wide(_))=>(a,result),
                0x84=>{
                    let (Wide(value),WideTail)=(get(hi)?,get(hi+1)?) else{return Err("invalid wide register")};
                    (lo,Int(value as i32))
                }
                0xb0=>{
                    let (Int(lhs),Int(rhs))=(get(lo)?,get(hi)?) else{return Err("non-int addition")};
                    (lo,Int(lhs.wrapping_add(rhs)))
                }
                0x07 if matches!(get(hi)?,Stream|Context|Resources|Buffer)=>(lo,get(hi)?),
                0x0a if matches!(result,Int(_))=>(a,result),
                0x0c if matches!(result,Stream|Resources|Buffer)=>(a,result),
                0x23=>{
                    let Int(len)=get(hi)? else{return Err("bad array length")};
                    if self.image.ty(next(&mut pc)?)?!=b"[B" || len<0 || len as usize>data.len() || buffer.is_some(){
                        return Err("bad resource array")
                    }
                    buffer=Some(vec![0u8;len as usize]);
                    (lo,Buffer)
                }
                0x69|0x62=>{
                    let id=next(&mut pc)?;
                    if op==0x62 && service==Some(id){
                        *regs.get_mut(a).ok_or("bad Resources receiver")?=Resources;
                        continue
                    }
                    if !self.stream_fields.contains(&id){return Err("unbound stream field")}
                    if op==0x69 {
                        match get(a)?{
                            Stream if !closed && field.is_none()=>field=Some(id),
                            Int(0) if closed && field==Some(id)=>field=None,
                            _=>return Err("invalid stream assignment"),
                        }
                        continue
                    }
                    if field!=Some(id){return Err("missing stream field")}
                    (a,Stream)
                }
                0x6e=>{
                    let method=next(&mut pc)?;
                    let packed=next(&mut pc)?;
                    if lo!=0 || hi==0 || hi>4 || hi>outs || packed>>(4*hi)!=0{return Err("bad resource invoke")}
                    let mut args=[Empty;4];
                    for (i,r) in args[..hi].iter_mut().enumerate(){*r=get((packed>>(4*i))&15)?;}
                    let owner=word(&self.image.0,self.image.item(88,8,method)?)?;
                    let sig=|class:&[u8],method_name:&[u8],params:&[&[u8]],ret:&[u8]|->Result<bool>{
                        Ok(self.image.ty(owner)?==class && self.image.matches_method(method,owner,method_name,params,ret)?)
                    };
                    pending=match args[..hi]{
                        [Context] if sig(CONTEXT,b"getResources",&[],RESOURCES)?=>Resources,
                        [Resources,Int(id)] if id==resource && cursor.is_none() &&
                            sig(RESOURCES,b"openRawResource",&[b"I"],STREAM)?=>{
                            cursor=Some(0usize);
                            Stream
                        }
                        [Stream] if !closed && sig(STREAM,b"available",&[],b"I")?=>
                            Int((data.len()-cursor.ok_or("unopened stream")?) as i32),
                        [Stream,Wide(amount),WideTail] if !closed && ((packed>>4)&15)+1==packed>>8 &&
                            sig(STREAM,b"skip",&[b"J"],b"J")?=>{
                            let pos=cursor.ok_or("unopened stream")?;
                            // Clamp before conversion so a large positive long
                            // cannot wrap the cursor on wasm32.
                            let n=amount.clamp(0,(data.len()-pos) as i64);
                            cursor=Some(pos+n as usize);
                            Wide(n)
                        }
                        [Stream,Buffer] if !closed && sig(STREAM,b"read",&[b"[B"],b"I")?=>{
                            let dst=buffer.as_mut().ok_or("missing byte array")?;
                            stream_read(&mut cursor,data,dst)?
                        }
                        [Stream,Buffer,Int(start),Int(len)] if !closed && start>=0 && len>=0 &&
                            sig(STREAM,b"read",&[b"[B",b"I",b"I"],b"I")?=>{
                            let array=buffer.as_mut().ok_or("missing byte array")?;
                            let slice=array.get_mut(start as usize..).and_then(|b|b.get_mut(..len as usize))
                                .ok_or("read outside byte array")?;
                            stream_read(&mut cursor,data,slice)?
                        }
                        [Stream] if sig(STREAM,b"close",&[],b"V")?=>{closed=true;Empty}
                        _=>return Err("unsupported resource invoke"),
                    };
                    continue
                }
                0x0f if ret==b"I" && closed && field.is_none() && cursor==Some(0)=>{
                    let Int(len)=get(a)? else{return Err("bad resource length register")};
                    if len!=data.len() as i32{return Err("resource length mismatch")}
                    return Ok(ResourceResult::Length(len))
                }
                0x11 if ret==b"[B" && get(a)?==Buffer && closed && field.is_none() && cursor==Some(data.len())=>
                    return buffer.map(ResourceResult::Bytes).ok_or("missing resource output"),
                _=>return Err("unsupported resource instruction"),
            };
            if matches!(value,Wide(_)){
                *regs.get_mut(dst+1).ok_or("wide register exceeds frame")?=WideTail;
            }
            *regs.get_mut(dst).ok_or("invalid resource destination")?=value;
        }
        Err("missing resource return")
    }
}
