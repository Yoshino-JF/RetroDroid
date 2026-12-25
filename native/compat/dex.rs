//! Bounded DEX 035 callbacks. Real inputs use read-only evaluation.
//! Only the local fixture gets a class initializer and one instance.
//! No host services, dynamic linking or native calls. Guest throws are
//! separate from interpreter errors, which cannot be caught by DEX.
use std::collections::BTreeMap;
use std::rc::Rc;
use std::cell::RefCell;
type Result<T> = std::result::Result<T, &'static str>;
type Fields = BTreeMap<usize, Vec<u8>>;
#[path="dex_resources.rs"]
mod resources;
pub use resources::ResourceResult;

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

fn sleb(b:&[u8],p:&mut usize)->Result<i32>{
    let mut v=0i64;
    for shift in (0..=28).step_by(7){
        let x=*b.get(*p).ok_or("truncated SLEB")?;
        *p+=1;
        v|=i64::from(x&127)<<shift;
        if x&128==0 {
            if x&64!=0 {v|=(-1i64)<<(shift+7);}
            return i32::try_from(v).map_err(|_|"SLEB overflow")
        }
    }
    Err("bad SLEB")
}

// DEX 035 instruction boundaries. Variable-width payloads and reserved
// opcodes are deliberately excluded from the supported handler subset.
fn instruction_starts(code:&[u8])->Result<Vec<bool>>{
    let n=code.len()/2;
    let mut start=vec![false;n+1];
    let mut pc=0;
    while pc<n{
        start[pc]=true;
        let op=word(code,pc*2)?;
        pc+=match op&255{
            0 if op==0=>1,
            0x01|0x04|0x07|0x0a..=0x12|0x1d|0x1e|0x21|0x27|0x28|0x7b..=0x8f|0xb0..=0xcf=>1,
            0x02|0x05|0x08|0x13|0x15|0x16|0x19|0x1a|0x1c|0x1f|0x20|0x22|0x23|0x29|
            0x2d..=0x3d|0x44..=0x6d|0x90..=0xaf|0xd0..=0xe2=>2,
            0x03|0x06|0x09|0x14|0x17|0x1b|0x24..=0x26|0x2a..=0x2c|0x6e..=0x72|0x74..=0x78=>3,
            0x18=>5,
            _=>return Err("unsupported instruction layout")
        };
    }
    if pc!=n {return Err("incomplete instruction")}
    start[n]=true;
    Ok(start)
}

struct Catches {
    starts:Vec<bool>,
    ranges:Vec<(usize,usize,usize)>,
    handlers:BTreeMap<usize,Vec<(Option<usize>,usize)>>,
}

impl Catches {
    fn null_target(&self,img:&Image,pc:usize)->Result<Option<usize>>{
        if let Some(&(_,_,offset))=self.ranges.iter().find(|&&(a,b,_)|a<=pc && pc<b){
            for &(ty,address) in self.handlers.get(&offset).ok_or("invalid handler list")?{
                if let Some(id)=ty{
                    if !matches!(img.ty(id)?,b"Ljava/lang/NullPointerException;"|b"Ljava/lang/RuntimeException;"|
                        b"Ljava/lang/Exception;"|b"Ljava/lang/Throwable;"){continue}
                }
                return Ok(Some(address))
            }
        }
        Ok(None)
    }
}

struct Image(Rc<Vec<u8>>);
impl Image {
    fn catches(&self,p:usize,n:usize)->Result<Catches>{
        let b=&self.0;
        let count=word(b,p+6)?;
        if count>64 || n>4096 {return Err("handler budget")}
        let mut out=Catches{starts:vec![],ranges:vec![],handlers:BTreeMap::new()};
        if count==0 {return Ok(out)}
        let code=bytes(b,p+16,n*2)?;
        out.starts=instruction_starts(code)?;
        let end=p+16+n*2;
        if n%2!=0 && word(b,end)?!=0 {return Err("invalid try padding")}
        let table=end+(n%2)*2;
        bytes(b,table,count*8)?;
        let base=table+count*8;
        let mut cursor=base;
        let lists=uleb(b,&mut cursor)?;
        if !(1..=64).contains(&lists){return Err("handler count")}
        for _ in 0..lists{
            let offset=cursor-base;
            let size=sleb(b,&mut cursor)?;
            if !(-32..=32).contains(&size){return Err("catch budget")}
            let typed=size.unsigned_abs() as usize;
            let mut handlers=Vec::new();
            for j in 0..typed+usize::from(size<=0){
                let ty=if j<typed {
                    let id=uleb(b,&mut cursor)?;
                    let descriptor=self.ty(id)?;
                    if !descriptor.starts_with(b"L") || !descriptor.ends_with(b";"){return Err("invalid catch type")}
                    Some(id)
                }else{None};
                let target=uleb(b,&mut cursor)?;
                if target>=n || !out.starts[target] {return Err("invalid handler address")}
                handlers.push((ty,target));
            }
            out.handlers.insert(offset,handlers);
        }
        let mut prev=0;
        for i in 0..count{
            let at=table+i*8;
            let start=uint(b,at)?;
            let end=start.checked_add(word(b,at+4)?).ok_or("try overflow")?;
            let offset=word(b,at+6)?;
            if start<prev || start>=end || end>n || !out.starts[start] || !out.starts[end] ||
                !out.handlers.contains_key(&offset){return Err("invalid try range or offset")}
            out.ranges.push((start,end,offset));
            prev=end;
        }
        Ok(out)
    }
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
        self.prototype(i,false)
    }
    fn prototype(&self,i:usize,string_arg:bool)->Result<(usize,&[u8],&[u8])>{
        let p=self.item(88,8,i)?;
        let proto=self.item(72,12,word(&self.0,p+2)?)?;
        let params=uint(&self.0,proto+8)?;
        if string_arg {
            bytes(&self.0,params,6)?;
            if params<112 || params%4!=0 || uint(&self.0,params)?!=1 ||
                self.ty(word(&self.0,params+4)?)?!=b"Ljava/lang/String;" {return Err("expected String parameter")}
        }else if params!=0 {return Err("DEX parameters unsupported")}
        Ok((word(&self.0,p)?,self.string(uint(&self.0,p+4)?)?,self.ty(uint(&self.0,proto+4)?)?))
    }
    fn framework_field(&self,i:usize)->Result<Value>{
        let p=self.item(80,8,i)?;
        let class=self.ty(word(&self.0,p)?)?;
        let ty=self.ty(word(&self.0,p+2)?)?;
        let name=self.string(uint(&self.0,p+4)?)?;
        if class==b"Ljava/lang/System;" && name==b"out" && ty==b"Ljava/io/PrintStream;" {
            return Ok(Value::Output)
        }
        // These are the existing WebAssembly platform's public descriptors.
        // Never query the host or import per-user/device identifiers.
        if class!=b"Landroid/os/Build;" || ty!=b"Ljava/lang/String;" {return Err("unbound static field")}
        let s=match name {
            b"MANUFACTURER"=>"RDCompat", b"DEVICE"=>"wasm-armv7", b"MODEL"=>"WebAssembly ARMv7",
            _=>return Err("unbound Build field"),
        };
        Ok(Value::Text(s.as_bytes().to_vec()))
    }
    fn framework_call(&self,id:usize,direct:bool,receiver:&Value,arg:Option<&Value>)->Result<Option<Value>>{
        let (owner,name,ret)=self.prototype(id,arg.is_some())?;
        let class=self.ty(owner)?;
        if direct {
            if class!=BUILDER || name!=b"<init>" || ret!=b"V" || arg.is_some(){return Err("external constructor")}
            let Value::Builder(cell)=receiver else{return Err("bad constructor receiver")};
            if cell.borrow().is_some(){return Err("duplicate constructor")}
            *cell.borrow_mut()=Some(Vec::new());
            return Ok(None)
        }
        match (class,name,ret,receiver,arg){
            (b"Ljava/lang/String;",b"getBytes",b"[B",Value::Text(s),None)=>Ok(Some(Value::Array(s.clone()))),
            (BUILDER,b"append",BUILDER,Value::Builder(cell),Some(Value::Text(s)))=>{
                let mut content=cell.borrow_mut();
                let data=content.as_mut().ok_or("uninitialized builder")?;
                if data.len()+s.len()>1024 {return Err("builder budget")}
                data.extend_from_slice(s);
                Ok(Some(receiver.clone()))
            }
            (BUILDER,b"toString",b"Ljava/lang/String;",Value::Builder(cell),None)=>{
                Ok(Some(Value::Text(cell.borrow().as_ref().ok_or("uninitialized builder")?.clone())))
            }
            // The application's output stays inside the guest.
            (b"Ljava/io/PrintStream;",b"println",b"V",Value::Output,Some(Value::Text(_)))=>Ok(None),
            _=>Err("external Java call")
        }
    }
}

const BUILDER:&[u8]=b"Ljava/lang/StringBuilder;";
const STRING:&[u8]=b"Ljava/lang/String;";
// A guest throw may be caught by the caller. Interpreter errors always
// propagate through Result and can never activate a guest catch block.
enum Completion { Returned(Option<Vec<u8>>), ReturnedText(Vec<u8>), ThrownNull }
impl Completion {
    fn finish(self)->Result<Option<Vec<u8>>>{
        match self {
            Self::Returned(v)=>Ok(v),
            Self::ReturnedText(_)=>Err("internal String result"),
            Self::ThrownNull=>Err("uncaught guest NullPointerException"),
        }
    }
}
#[derive(Clone)]
enum Value { Empty, Null, NullException, Text(Vec<u8>), Array(Vec<u8>), This, Output, Builder(Rc<RefCell<Option<Vec<u8>>>>) }

pub struct Dex {
    image:Image, class:usize, entries:BTreeMap<usize,usize>,
    parent:usize, virtuals:BTreeMap<usize,usize>, references:Vec<usize>,
    declared:Vec<usize>, members:Vec<usize>, fields:Fields, pure:bool,
    static_strings:Vec<usize>, surface:BTreeMap<usize,(usize,Vec<u8>)>,
    stream_fields:Vec<usize>,
    object_fields:Vec<usize>, constructors:Vec<(usize,usize)>, static_natives:Vec<usize>,
}

impl Dex {
    // In pure mode the caller may evaluate a method of a class that
    // has not been initialized. Only explicitly bound surface strings can
    // be read from app fields. No app field writes. Same-class String
    // helpers inherit the caller's restrictions and instruction budget.
    #[cfg(test_fixture)]
    pub fn open(data:Vec<u8>,owner:&str,pure:bool)->Result<Self>{
        Self::shared(Rc::new(data),owner,pure)
    }
    pub fn shared(data:Rc<Vec<u8>>,owner:&str,pure:bool)->Result<Self>{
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
        let mut static_strings=Vec::new();
        let mut stream_fields=Vec::new();
        let mut object_fields=Vec::new();
        let mut constructors=Vec::new();
        let mut static_natives=Vec::new();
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
                    if pure && kind==2 {
                        if valid && flags&0x10008==0x10000 {constructors.push((id,code));}
                        if flags&0x20528==0x108 && code==0 {static_natives.push(id);}
                    }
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
                    if pure && kind==0 && flags&0x50==0 {object_fields.push(id);}
                    if pure && kind==0 && flags&0x50==0 && image.ty(ty)?==b"Ljava/lang/String;" {
                        static_strings.push(id);
                    }
                    if pure && kind==0 && flags&0x50==0 && image.ty(ty)?==b"Ljava/io/InputStream;" {
                        stream_fields.push(id);
                    }
                    if !pure && image.ty(ty)?==b"[B" {
                        if kind==0 {declared.push(id);} else {members.push(id);}
                    }
                }
            }
        }
        let mut vm=Self{image,class,parent,entries,virtuals,declared,members,references,fields:Fields::new(),pure,
            static_strings,stream_fields,object_fields,constructors,static_natives,surface:BTreeMap::new()};
        if let Some(id)=init {
            let mut fields=Fields::new();
            vm.run(id,false,None,&mut fields,0,&mut 256)?.finish()?;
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
    // Diagnostics only. No instruction evaluation outside the approved set.
    pub fn static_code(&self,name:&str,ret:&[u8])->Result<(usize,usize,usize)>{
        let p=self.entries[&self.entry(name,ret,false)?];
        let b=&self.image.0;
        bytes(b,p,16)?;
        let n=uint(b,p+12)?;
        bytes(b,p+16,n.checked_mul(2).ok_or("code overflow")?)?;
        let catches=self.image.catches(p,n)?;
        Ok((n,catches.ranges.len(),catches.handlers.len()))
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
    // The surface scanner supplies a byte offset, never the field value.
    // Decode const-string v0 / sput-object v0 from this same DEX. Bind only
    // to the named leaf getter and never initialize or mutate the class.
    pub fn bind_surface(&mut self,name:&str,site:usize)->Result<()>{
        if !self.pure || site<112 || site%2!=0 {return Err("invalid surface site")}
        let id=self.entry(name,b"[B",false)?;
        let b=&self.image.0;
        let pair=bytes(b,site,8)?;
        if word(pair,0)?!=0x1a || word(pair,4)?!=0x69 {return Err("invalid surface assignment")}
        let field=word(pair,6)?;
        let value=self.image.string(word(pair,2)?)?;
        if !self.static_strings.contains(&field) || value.is_empty() || value.len()>128 ||
            !value.iter().all(|c|c.is_ascii_alphanumeric() || b"_.-".contains(c)){
            return Err("invalid surface string")
        }
        let p=self.entries[&id];
        let code=bytes(b,p,30)?;
        if uint(code,12)?!=7 || word(code,6)?!=0 || word(code,16)?!=0x62 ||
            word(code,18)?!=field || word(code,20)?!=0x106e || word(code,24)?!=0 ||
            word(code,26)?!=0x0c || word(code,28)?!=0x11 || self.surface.contains_key(&id){
            return Err("invalid surface getter")
        }
        let (owner,method,ret)=self.image.method(word(code,22)?)?;
        if self.image.ty(owner)?!=b"Ljava/lang/String;" || method!=b"getBytes" || ret!=b"[B" {
            return Err("invalid surface conversion")
        }
        self.surface.insert(id,(field,value.to_vec()));
        Ok(())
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
        let result=self.run(id,instance,None,&mut fields,0,&mut 256)?.finish()?;
        self.fields=fields;
        Ok(result)
    }
    fn run(&self,id:usize,instance:bool,arg:Option<Vec<u8>>,fields:&mut Fields,depth:u8,fuel:&mut u32)->Result<Completion>{
        if depth>=8{return Err("DEX call depth")}
        let (class,name,ret)=self.image.prototype(id,arg.is_some())?;
        // Strings can cross internal call frames, never the public byte-array entry.
        let supported=if arg.is_some(){
            !instance && !name.starts_with(b"<") && (ret==b"[B" || ret==STRING)
        }else{ret==b"[B" || ret==b"V"};
        if class!=self.class || !supported {return Err("unsupported target")}
        let map=if instance {&self.virtuals} else {&self.entries};
        let p=*map.get(&id).ok_or("not a concrete method")?;
        let data=&self.image.0;
        bytes(data,p,16)?;
        let (registers,outs,n)=(word(data,p)?,word(data,p+4)?,uint(data,p+12)?);
        let inputs=instance as usize + arg.is_some() as usize;
        if registers>16 || registers<inputs || word(data,p+2)?!=inputs || outs>16 || n>512 {
            return Err("unsupported code item")
        }
        let code=bytes(data,p+16,n*2)?;
        let catches=self.image.catches(p,n)?;
        let guarded=!catches.ranges.is_empty();
        let mut caught=false;
        let mut regs=vec![Value::Empty;registers];
        if instance {regs[registers-1]=Value::This;}
        if let Some(s)=arg {regs[registers-1]=Value::Text(s);}
        let mut pending=None;
        let mut pc=0;
        while pc<n {
            *fuel=fuel.checked_sub(1).ok_or("instruction budget")?;
            let ins=word(code,pc*2)?;
            let (op,a)=(ins&255,ins>>8);
            pc+=1;
            if pending.is_some() && op!=0x0c {return Err("unused object result")}
            if op==0x0d {
                if !caught{return Err("move-exception outside catch")}
                *regs.get_mut(a).ok_or("exception register")?=Value::NullException;
                caught=false;
                continue;
            }
            // A handler may discard the exception without move-exception.
            caught=false;
            if op==0x27 {
                if !matches!(regs.get(a),Some(Value::Null|Value::NullException)){
                    return Err("unsupported thrown object")
                }
                let Some(handler)=catches.null_target(&self.image,pc-1)? else{return Ok(Completion::ThrownNull)};
                pc=handler;
                caught=true;
                continue;
            }
            if op==0x28 && guarded {
                let target=(pc-1).checked_add_signed(a as i8 as isize).ok_or("bad goto")?;
                if a==0 || target>=n || !catches.starts[target]{return Err("invalid goto")}
                pc=target;
                continue;
            }
            if op==0x0e && a==0 && (pc==n || guarded) && ret==b"V"{return Ok(Completion::Returned(None))}
            if op==0x71 && ((a==0 && !self.pure) || (a==0x10 && outs>=1)) {
                let call_pc=pc-1;
                let target=word(code,pc*2)?;
                let r=word(code,(pc+1)*2)?;
                let arg=if a==0x10 {
                    let Some(Value::Text(s))=regs.get(r) else{return Err("expected String argument")};
                    Some(s.clone())
                }else if r==0 {None}else{return Err("bad invoke-static")};
                pc+=2;
                match self.run(target,false,arg,fields,depth+1,fuel)? {
                    Completion::Returned(value)=>pending=value.map(Value::Array),
                    Completion::ReturnedText(text)=>pending=Some(Value::Text(text)),
                    Completion::ThrownNull=>{
                        let Some(handler)=catches.null_target(&self.image,call_pc)? else{return Ok(Completion::ThrownNull)};
                        pc=handler;
                        caught=true;
                    }
                }
                continue;
            }
            if matches!(op,0x6e|0x70) && matches!(a,0x10|0x20) && outs>=a>>4 {
                let id=word(code,pc*2)?;
                let r=word(code,(pc+1)*2)?;
                pc+=2;
                if r>>(4*(a>>4))!=0 {return Err("invalid invoke registers")}
                let receiver=regs.get(r&15).ok_or("invalid receiver")?;
                let arg=if a==0x20 {Some(regs.get(r>>4).ok_or("invalid argument")?)}else{None};
                pending=self.image.framework_call(id,op==0x70,receiver,arg)?;
                continue;
            }
            let local=matches!(op,0x54|0x5b);
            if local && !matches!(regs.get(a>>4),Some(Value::This)){return Err("wrong receiver")}
            let reg=regs.get_mut(if local {a&15} else {a}).ok_or("register index")?;
            match op {
                0x12 if a<16=>*reg=Value::Null,
                0x1a=>{let i=word(code,pc*2)?;pc+=1;*reg=Value::Text(self.image.string(i)?.to_vec());}
                0x0c=>*reg=pending.take().ok_or("missing result")?,
                0x22 if self.pure=>{
                    if self.image.ty(word(code,pc*2)?)?!=BUILDER {return Err("unsupported allocation")}
                    pc+=1;
                    *reg=Value::Builder(Default::default());
                }
                0x62 if self.pure=>{
                    let field=word(code,pc*2)?;
                    *reg=match self.surface.get(&id){
                        Some((bound,value)) if field==*bound=>Value::Text(value.clone()),
                        _=>self.image.framework_field(field)?,
                    };
                    pc+=1;
                }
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
                0x11 if (pc==n || guarded) && ret==b"[B"=>{
                    let Value::Array(value)=reg else{return Err("bad object return")};
                    return Ok(Completion::Returned(Some(std::mem::take(value))))
                }
                0x11 if (pc==n || guarded) && ret==STRING=>{
                    let Value::Text(text)=reg else{return Err("bad object return")};
                    return Ok(Completion::ReturnedText(std::mem::take(text)))
                }
                _=>return Err("unsupported DEX opcode"),
            }
        }
        Err("missing DEX return")
    }
}
