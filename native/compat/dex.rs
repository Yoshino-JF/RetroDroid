//! Bounded DEX 035 callbacks. Real inputs use read-only leaf evaluation.
//! Only the local fixture gets a class initializer and one instance.
//! No host services, dynamic linking, exception handlers or native calls.
use std::collections::BTreeMap;
type Result<T> = std::result::Result<T, &'static str>;
type Fields = BTreeMap<usize, Vec<u8>>;

fn bytes(b:&[u8],off:usize,n:usize)->Result<&[u8]> {
    b.get(off..off.checked_add(n).ok_or("offset overflow")?).ok_or("DEX bounds")
}
fn word(b:&[u8],p:usize)->Result<usize> {
    Ok(u16::from_le_bytes(bytes(b,p,2)?.try_into().unwrap()) as usize)
}
fn uint(b:&[u8],p:usize)->Result<usize> {
    Ok(u32::from_le_bytes(bytes(b,p,4)?.try_into().unwrap()) as usize)
}
fn uleb(b:&[u8],p:&mut usize)->Result<usize> {
    let mut n=0usize;
    for shift in (0..=28).step_by(7) {
        let v=*b.get(*p).ok_or("truncated ULEB")? as usize;
        *p+=1;
        if shift==28 && v>15 {return Err("ULEB overflow")}
        n|=(v&127)<<shift;
        if v<128 {return Ok(n)}
    }
    Err("bad ULEB")
}

struct Image(Vec<u8>);
impl Image {
    fn table(&self,header:usize,stride:usize)->Result<(usize,usize)>{
        let n=uint(&self.0,header)?;
        let p=uint(&self.0,header+4)?;
        if n>65536 || (n>0 && (p<112 || p%4!=0)) {return Err("table bounds")}
        bytes(&self.0,p,n*stride)?;
        Ok((p,n))
    }
    fn item(&self,header:usize,stride:usize,i:usize)->Result<usize>{
        let (p,n)=self.table(header,stride)?;
        if i>=n {return Err("table index")}
        Ok(p+i*stride)
    }
    fn string(&self,i:usize)->Result<&[u8]>{
        let mut p=uint(&self.0,self.item(56,4,i)?)?;
        let n=uleb(&self.0,&mut p)?;
        if n>4096 {return Err("string budget")}
        let data=bytes(&self.0,p,n+1)?;
        if data[n]!=0 || !data[..n].is_ascii() || data[..n].contains(&0) {return Err("non-ASCII DEX string")}
        Ok(&data[..n])
    }
    fn ty(&self,i:usize)->Result<&[u8]> {
        self.string(uint(&self.0,self.item(64,4,i)?)?)
    }
    fn method(&self,i:usize)->Result<(usize,&[u8],&[u8])>{
        let p=self.item(88,8,i)?;
        let proto=self.item(72,12,word(&self.0,p+2)?)?;
        if uint(&self.0,proto+8)?!=0 {return Err("DEX parameters unsupported")}
        Ok((word(&self.0,p)?,self.string(uint(&self.0,p+4)?)?,self.ty(uint(&self.0,proto+4)?)?))
    }
}

#[derive(Clone)]
enum Value { Empty, Text(usize), Array(Vec<u8>), This }

pub struct Dex {
    image:Image, class:usize, entries:BTreeMap<usize,usize>,
    parent:usize, virtuals:BTreeMap<usize,usize>, references:Vec<usize>,
    declared:Vec<usize>, members:Vec<usize>, fields:Fields, pure:bool,
}

impl Dex {
    // In pure mode the caller may evaluate a leaf method of a class that
    // has not been initialized. No field reads/writes or static calls allowed.
    pub fn open(data:Vec<u8>,owner:&str,pure:bool)->Result<Self>{
        let b=&data[..];
        if b.len()>16<<20 || bytes(b,0,8)?!=b"dex\n035\0" || uint(b,32)?!=b.len()
            || uint(b,36)?!=112 || uint(b,40)?!=0x12345678 {return Err("unsupported DEX header")}
        let image=Image(data);
        let (base,count)=image.table(96,32)?;
        let descriptor=format!("L{owner};");
        let b=&image.0;
        let mut found=None;
        for i in 0..count {
            let p=base+32*i;
            let class=uint(b,p)?;
            if image.ty(class)?==descriptor.as_bytes() {
                if found.is_some(){return Err("duplicate class")}
                found=Some((class,p));
            }
        }
        let (class,p)=found.ok_or("missing class")?;
        let parent=uint(b,p+8)?;
        if !pure && (uint(b,p+28)?!=0 || image.ty(parent)?!=b"Ljava/lang/Object;") {
            return Err("class initialization required")
        }
        let mut off=uint(b,p+24)?;
        if off<112{return Err("no class data")}
        let counts=[uleb(b,&mut off)?,uleb(b,&mut off)?,uleb(b,&mut off)?,uleb(b,&mut off)?];
        if counts.iter().any(|&n|n>4096){return Err("class budget")}
        let mut declared=Vec::new();
        let mut entries=BTreeMap::new();
        let mut virtuals=BTreeMap::new();
        let mut references=Vec::new();
        let mut members=Vec::new();
        let mut init=None;
        for (kind,&count) in counts.iter().enumerate(){
            let mut id=0usize;
            for i in 0..count {
                let delta=uleb(b,&mut off)?;
                if delta==0 && i!=0 {return Err("duplicate member")}
                id=id.checked_add(delta).ok_or("member overflow")?;
                let flags=uleb(b,&mut off)?;
                if kind>=2 {
                    let code=uleb(b,&mut off)?;
                    let p=image.item(88,8,id)?;
                    if word(b,p)?!=class {return Err("foreign method")}
                    let valid=flags&0x20520==0 && code>=112 && code%4==0;
                    if !pure && image.string(uint(b,p+4)?)?==b"<clinit>" {
                        if !valid || kind!=2 || flags&8==0 || image.method(id)?.2!=b"V" || init.replace(id).is_some(){
                            return Err("bad class initializer")
                        }
                    }
                    if valid && kind==2 && flags&8!=0 {entries.insert(id,code);}
                    if valid && !pure && kind==3 && flags&8==0 {virtuals.insert(id,code);}
                }else{
                    let p=image.item(80,8,id)?;
                    if word(b,p)?!=class || (flags&8!=0)!=(kind==0) {return Err("bad field")}
                    let ty=word(b,p+2)?;
                    if kind==0 && ty==class {references.push(id);}
                    if !pure && image.ty(ty)?==b"[B" {
                        if kind==0 {declared.push(id);} else {members.push(id);}
                    }
                }
            }
        }
        let mut vm=Self{image,class,parent,entries,virtuals,declared,members,references,fields:Fields::new(),pure};
        if let Some(id)=init {
            let mut fields=Fields::new();
            vm.run(id,false,&mut fields,0,&mut 256)?;
            vm.fields=fields;
            vm.entries.remove(&id);
        }
        Ok(vm)
    }
    fn entry(&self,name:&str,ret:&[u8],instance:bool)->Result<usize>{
        if name.starts_with('<'){return Err("unsupported entry")}
        let mut id=None;
        let map=if instance {&self.virtuals} else {&self.entries};
        for &k in map.keys(){
            if let Ok((_,n,t))=self.image.method(k) {
                if n==name.as_bytes() && ret==t && id.replace(k).is_some(){return Err("ambiguous method")}
            }
        }
        id.ok_or("entry not found")
    }
    // Evaluate a read-only getter over a single borrowed JNI reference.
    // Only its named, self-typed static field is visible. The caller owns
    // the lifetime and verifies the producer and getter from the same APK.
    pub fn borrowed(&self,name:&str,parent:&[u8],field:&str,handle:u32)->Result<u32>{
        if !self.pure || handle==0 || self.image.ty(self.parent)?!=parent {
            return Err("inactive or incompatible receiver")
        }
        let id=self.entry(name,parent,false)?;
        let p=self.entries[&id];
        let b=&self.image.0;
        bytes(b,p,16)?;
        let n=uint(b,p+12)?;
        let registers=word(b,p)?;
        if !(1..=16).contains(&registers) || word(b,p+2)?!=0 || word(b,p+4)?>16 ||
            word(b,p+6)?!=0 || n>512 {return Err("unsupported reference getter")}
        let code=bytes(b,p+16,2*n)?;
        let mut regs=[None;16];
        let mut pc=0;
        while pc<n {
            let ins=word(code,2*pc)?;
            let reg=ins>>8;
            if reg>=registers {return Err("reference register")}
            match ins&255 {
                0x62=>{
                    let idx=word(code,2*(pc+1))?;
                    let slot=self.image.item(80,8,idx)?;
                    if !self.references.contains(&idx) || self.image.string(uint(b,slot+4)?)?!=field.as_bytes(){
                        return Err("unbound reference")
                    }
                    regs[reg]=Some(handle);
                    pc+=2;
                }
                0x39=>{
                    // if-nez. Refuse null, unassigned or backward branches.
                    let delta=word(code,2*(pc+1))?;
                    if regs[reg].is_none() || delta<2 || pc+delta>=n {return Err("reference branch")}
                    let target=pc+delta;
                    pc+=2;
                    // Check instruction boundaries even in the untaken arm.
                    while pc<target {
                        pc+=match word(code,2*pc)?&255 {
                            0x1a|0x62=>2, 0x6e=>3, _=>return Err("unsupported branch body")
                        };
                    }
                    if pc!=target {return Err("unaligned branch")}
                }
                0x11 if pc+1==n=>return regs[reg].ok_or("unassigned reference"),
                _=>return Err("unsupported reference operation"),
            }
        }
        Err("missing reference return")
    }
    pub fn call(&mut self,name:&str,ret:&[u8])->Result<Option<Vec<u8>>>{
        self.dispatch(name,ret,false)
    }
    #[cfg(test_fixture)]
    pub fn instance(&mut self,name:&str,ret:&[u8])->Result<Option<Vec<u8>>>{
        self.dispatch(name,ret,true)
    }
    fn dispatch(&mut self,name:&str,ret:&[u8],instance:bool)->Result<Option<Vec<u8>>>{
        let id=self.entry(name,ret,instance)?;
        let mut fields=self.fields.clone();
        let result=self.run(id,instance,&mut fields,0,&mut 256)?;
        self.fields=fields;
        Ok(result)
    }
    fn run(&self,id:usize,instance:bool,fields:&mut Fields,depth:u8,fuel:&mut u32)->Result<Option<Vec<u8>>>{
        if depth>=8{return Err("DEX call depth")}
        let (class,_,ret)=self.image.method(id)?;
        if class!=self.class || !(ret==b"[B"||ret==b"V"){return Err("unsupported target")}
        let map=if instance {&self.virtuals} else {&self.entries};
        let p=*map.get(&id).ok_or("not a concrete method")?;
        let data=&self.image.0;
        bytes(data,p,16)?;
        let (registers,outs,n)=(word(data,p)?,word(data,p+4)?,uint(data,p+12)?);
        if registers>16 || registers<instance as usize || word(data,p+2)?!=instance as usize || outs>16 || word(data,p+6)?!=0 || n>512 {
            return Err("unsupported code item")
        }
        let code=bytes(data,p+16,n*2)?;
        let mut regs=vec![Value::Empty;registers];
        if instance {regs[registers-1]=Value::This;}
        let mut pending=None;
        let mut pc=0;
        while pc<n {
            *fuel=fuel.checked_sub(1).ok_or("instruction budget")?;
            let ins=word(code,pc*2)?;
            let (op,a)=(ins&255,ins>>8);
            pc+=1;
            if pending.is_some() && op!=0x0c {return Err("unused object result")}
            if op==0x0e && a==0 && pc==n && ret==b"V"{return Ok(None)}
            if op==0x71 && a==0 && !self.pure {
                let target=word(code,pc*2)?;
                if word(code,(pc+1)*2)?!=0 {return Err("bad invoke-static")}
                pc+=2;
                pending=self.run(target,false,fields,depth+1,fuel)?;
                continue;
            }
            if op==0x6e && a==0x10 && outs>=1 {
                let (owner,name,ty)=self.image.method(word(code,pc*2)?)?;
                let r=word(code,(pc+1)*2)?;
                pc+=2;
                if self.image.ty(owner)?!=b"Ljava/lang/String;" || name!=b"getBytes" || ty!=b"[B" {
                    return Err("external Java call")
                }
                let Some(Value::Text(i))=regs.get(r) else{return Err("expected String")};
                pending=Some(self.image.string(*i)?.to_vec());
                continue;
            }
            let local=matches!(op,0x54|0x5b);
            if local && !matches!(regs.get(a>>4),Some(Value::This)){return Err("wrong receiver")}
            let reg=regs.get_mut(if local {a&15} else {a}).ok_or("register index")?;
            match op {
                0x1a=>{let i=word(code,pc*2)?;pc+=1;self.image.string(i)?;*reg=Value::Text(i);}
                0x0c=>*reg=Value::Array(pending.take().ok_or("missing result")?),
                0x54|0x5b|0x62|0x69 if !self.pure=>{
                    let field=word(code,pc*2)?;pc+=1;
                    let allowed=if local {&self.members} else {&self.declared};
                    if !allowed.contains(&field){return Err("foreign field")}
                    if op==0x62 || op==0x54 {
                        *reg=Value::Array(fields.get(&field).ok_or("unset field")?.clone());
                    }else{
                        let Value::Array(value)=reg else{return Err("expected bytes")};
                        if fields.len()>=16 && !fields.contains_key(&field){return Err("field budget")}
                        fields.insert(field,value.clone());
                    }
                }
                0x11 if pc==n && ret==b"[B"=>{
                    let Value::Array(value)=reg else{return Err("bad object return")};
                    return Ok(Some(std::mem::take(value)))
                }
                _=>return Err("unsupported DEX opcode"),
            }
        }
        Err("missing DEX return")
    }
}
