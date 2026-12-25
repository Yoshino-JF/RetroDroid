//! One Java environment per isolated application. This layer owns JNI object
//! lifetimes and approved callbacks, never host paths, a JVM or a network.
use super::dex::{Dex,ResourceResult};
use crate::platform::JValue;
use std::{cell::Cell, collections::{BTreeMap, HashMap}, rc::Rc};

#[derive(Clone,Copy,Debug,PartialEq)]
enum State { Pending(u32), Live(u32), Retired(u32) }

#[derive(Clone)]
pub struct Activity {
    getter:String,
    first:u32,
    field:Option<String>,
    next:Option<u32>,
    state:Rc<Cell<State>>,
}

impl Activity {
    pub fn new(getter:String,first:u32,field:Option<String>,next:Option<u32>,scheduled:bool)->Result<Self,String>{
        if first==0 || next==Some(0) || next==Some(first) || (!scheduled && next.is_some()) ||
            !getter.ends_with("()Landroid/app/Activity;") || !getter.contains('.') {
            return Err("bad activity registration".into());
        }
        let state=if scheduled {State::Pending(first)} else {State::Live(first)};
        Ok(Self{getter,first,field,next,state:Rc::new(Cell::new(state))})
    }
    pub fn create(&self)->Result<(),String>{
        let State::Pending(id)=self.state.get() else{return Err("out of order activity creation".into())};
        self.state.set(State::Live(id));
        Ok(())
    }
    pub fn retire(&self)->Result<(),String>{
        self.state.set(State::Retired(self.current()?));
        Ok(())
    }
    pub fn recreates(&self)->bool {self.next.is_some()}
    pub fn retired(&self)->bool {matches!(self.state.get(),State::Retired(_))}
    pub fn prepare_replacement(&self)->Result<(),String>{
        if self.state.get()!=State::Retired(self.first){return Err("invalid replacement".into())}
        self.state.set(State::Pending(self.next.ok_or("no replacement")?));
        Ok(())
    }
    pub fn current(&self)->Result<u32,String>{
        match self.state.get(){
            State::Live(id)=>Ok(id),
            _=>Err("inactive activity".into()),
        }
    }
    pub fn generation(&self)->Result<u8,String>{
        Ok(if self.current()?==self.first {1} else {2})
    }
    fn owner(&self)->&str {self.getter.split_once('.').unwrap().0}
}

#[derive(Clone,Copy)]
enum Entry { Int(i32), Bytes(usize), DexBytes(usize), Display(u32) }

pub enum Reply { Value(JValue), Display(u32) }

// A single read-only APK entry bound to the live Activity generation.
// Only explicitly registered indexed readers can receive static JNI calls.
pub struct ResourceLink {
    loader:Dex, owner:String, native:String, reader:String,
    indexed:Option<(String,String)>,
    id:i32, source:Vec<u8>, field:usize,
    context:Activity, active:Cell<Option<u32>>, log:fn(&str),
}
impl ResourceLink {
    pub fn owner(&self)->&str{&self.owner}
    pub fn matches(&self,line:&str)->bool{
        let mut parts=line.split_ascii_whitespace().skip(1);
        parts.next()==Some(self.owner.as_str()) && parts.next()==Some(self.native.as_str()) &&
            parts.next()==Some("()V") && parts.next().is_none()
    }
    pub fn after_native(&self)->Result<(),String>{
        let current=self.context.current()?;
        if self.active.get().is_some(){return Err("duplicate resource initialization".into())}
        let output=self.loader.read_bound_resource(&self.reader,self.id,&self.source,self.field)?;
        if output!=self.source{return Err("bound resource differs".into())}
        if let Some((bytes,length))=&self.indexed{
            let JValue::Int(size)=self.indexed_call(length,"(I)I",0)? else{return Err("invalid length type".into())};
            let JValue::Bytes(body)=self.indexed_call(bytes,"(I)[B",0)? else{return Err("invalid bytes type".into())};
            if size as usize!=self.source.len() || body!=self.source{return Err("indexed resource mismatch".into())}
            (self.log)(&format!("DEX indexed resource check generation={} bytes={size} parity=exact",self.context.generation()?));
        }
        self.active.set(Some(current));
        (self.log)(&format!("DEX bound resource check {}.{} generation={} bytes={} parity=exact",
            self.owner,self.reader,self.context.generation()?,output.len()));
        Ok(())
    }
    fn indexed_call(&self,name:&str,sig:&str,index:i32)->Result<JValue,String>{
        let (bytes,length)=self.indexed.as_ref().ok_or("no indexed resource bindings")?;
        let ret:&[u8]=match sig {
            "(I)[B" if name==bytes=>b"[B",
            "(I)I" if name==length=>b"I",
            _=>return Err("unregistered resource method".into()),
        };
        if index!=0 {return Err("resource index outside registered range".into())}
        match self.loader.indexed_resource(name,self.id,&self.source,self.field,index,ret)?{
            ResourceResult::Bytes(data) if data==self.source=>Ok(JValue::Bytes(data)),
            ResourceResult::Length(len) if len as usize==self.source.len()=>Ok(JValue::Int(len)),
            _=>Err("unexpected resource result".into()),
        }
    }
    fn dispatch(&self,name:&str,sig:&str,args:&[JValue])->Result<Reply,String>{
        if self.active.get()!=Some(self.context.current()?){return Err("inactive resource owner".into())}
        let [JValue::Int(index)]=args else{return Err("expected one resource index".into())};
        let value=self.indexed_call(name,sig,*index)?;
        (self.log)(&format!("DEX resource dispatch {name}{sig} generation={}",self.context.generation()?));
        Ok(Reply::Value(value))
    }
    pub fn retire(&self)->Result<(),String>{
        if self.active.get()!=Some(self.context.current()?){return Err("stale resource owner".into())}
        self.active.set(None);
        (self.log)(&format!("DEX resource scope retired generation={}",self.context.generation()?));
        Ok(())
    }
}

pub struct Environment {
    pub resources:Option<Rc<ResourceLink>>,
    entries:HashMap<String,Entry>,
    activity:Option<Activity>,
    phone:u32,
    classes:BTreeMap<String,Dex>,
    read:fn(usize)->Result<Vec<u8>,String>,
    log:fn(&str),
}

impl Environment {
    pub fn new(table:&str,keys:&[String],activity:Option<Activity>,phone:u32,
               read:fn(usize)->Result<Vec<u8>,String>,log:fn(&str))->Result<Self,String>{
        if phone==0 || activity.as_ref().is_some_and(|a|a.first==phone || a.next==Some(phone)){
            return Err("invalid service reference".into())
        }
        let mut entries=HashMap::new();
        let mut surfaces=HashMap::new();
        let mut check=None;
        let mut lifecycle=None;
        let mut resources=None;
        for row in table.lines().filter(|s|!s.is_empty()){
            let (key,raw)=row.split_once(' ').ok_or("malformed Java table")?;
            if key=="@resource-lifecycle" {
                if activity.is_none() || lifecycle.replace(raw).is_some(){return Err("invalid resource lifecycle".into())}
                continue
            }
            if key=="@resource" {
                if keys.is_empty() || check.replace(raw).is_some(){return Err("invalid resource check".into())}
                continue
            }
            let raw=if let Some((slot,site))=raw.split_once(' '){
                if !keys.iter().any(|k|k==key) || !key.ends_with("()[B"){return Err("unapproved surface field".into())}
                surfaces.insert(key,site.parse::<usize>().map_err(|_|"invalid surface offset")?);
                slot
            }else{raw};
            let value=raw.parse::<i32>().map_err(|_|"bad DEX constant")?;
            let entry=if key.ends_with("()V") && (0..=1).contains(&value){
                Entry::Display(value as u32)
            }else if key.ends_with("()[B") && (18..65534).contains(&value){
                Entry::Bytes(value as usize)
            }else if key.ends_with("()I") || (key.ends_with("()Z") && (0..=1).contains(&value)){
                Entry::Int(value)
            }else{return Err(format!("invalid Java binding: {key}"))};
            if entries.insert(key.to_owned(),entry).is_some(){return Err(format!("duplicate Java binding: {key}"))}
        }
        let mut classes=BTreeMap::new();
        if lifecycle.is_some() && check.is_none(){return Err("missing resource input".into())}
        if !keys.is_empty(){
            let image=Rc::new(read(65535)?);
            if let Some(spec)=check {
                let (path,raw_id)=spec.split_once(' ').ok_or("missing resource id")?;
                let (owner,name)=path.split_once('.').ok_or("missing resource owner")?;
                let id=i32::from_str_radix(raw_id,16).map_err(|_|"bad resource id")?;
                let source=read(65534)?;
                let loader=Dex::shared(image.clone(),owner,true)?;
                if loader.read_resource(name,id,&source)?!=source{return Err("resource mismatch".into())}
                log(&format!("DEX resource check {path} id=0x{id:08x} bytes={} parity=exact",source.len()));
                if let Some(spec)=lifecycle {
                    let parts=spec.split_ascii_whitespace().collect::<Vec<_>>();
                    let [renderer,view,init,native,reader,extra @ ..]=parts.as_slice() else{return Err("bad resource lifecycle".into())};
                    let indexed=match extra{
                        []=>None,
                        [bytes,length] if bytes!=length=>Some((bytes.to_string(),length.to_string())),
                        _=>return Err("invalid indexed resource bindings".into()),
                    };
                    let field=loader.resource_init(renderer,view,init,native)?;
                    resources=Some(Rc::new(ResourceLink{loader,owner:owner.into(),native:native.to_string(),
                        reader:reader.to_string(),id,source,field,context:activity.clone().ok_or("missing resource owner")?,
                        indexed,active:Cell::new(None),log}));
                    log(&format!("DEX resource projection {owner}.{init} native={native} field={field}"));
                }
            }
            for key in keys {
                let (owner,_)=key.split_once('.').ok_or("malformed DEX key")?;
                match entries.get(key).copied() {
                    Some(Entry::Bytes(slot))=>{ entries.insert(key.clone(),Entry::DexBytes(slot)); }
                    _=>return Err(format!("missing or duplicate DEX reference: {key}"))
                }
                if !classes.contains_key(owner){
                    classes.insert(owner.to_owned(),Dex::shared(image.clone(),owner,true)?);
                }
                if let Some(&site)=surfaces.get(key.as_str()){
                    let method=key.split_once('.').unwrap().1.strip_suffix("()[B").ok_or("bad surface getter")?;
                    classes.get_mut(owner).ok_or("missing surface class")?.bind_surface(method,site)?;
                    log(&format!("DEX surface field {key} source={site}"));
                }
            }
            if let Some(a)=activity.as_ref().filter(|a|a.field.is_some()){
                if !classes.contains_key(a.owner()){
                    classes.insert(a.owner().to_owned(),Dex::shared(image.clone(),a.owner(),true)?);
                }
            }
            log(&format!("Java process DEX images=1 classes={} callbacks={}",classes.len(),keys.len()));
        }
        Ok(Self{resources,entries,activity,phone,classes,read,log})
    }

    fn instance(&self,id:u32,c:&str,n:&str,s:&str,args:&[JValue])->Result<JValue,String>{
        let a=self.activity.as_ref().ok_or("missing application context")?;
        if (c==a.owner() || matches!(c,"android/app/Activity"|"android/content/Context"))
            && n=="getSystemService" && s=="(Ljava/lang/String;)Ljava/lang/Object;" {
            if id!=a.current()? {return Err("stale or foreign Context receiver".into())}
            if let [JValue::Str(Some(service))]=args {
                if service=="phone" {
                    (self.log)(&format!("Android service phone: active Context generation={}",a.generation()?));
                    return Ok(JValue::Object(self.phone));
                }
            }
            return Err("unsupported Android service".into())
        }
        if c=="android/telephony/TelephonyManager" && n=="getDeviceId" && s=="()Ljava/lang/String;" {
            if id!=self.phone || !args.is_empty(){return Err("invalid telephony receiver".into())}
            (self.log)("No telephony device ID");
            return Ok(JValue::Str(None))
        }
        Err("unbound instance method".into())
    }

    pub fn invoke(&mut self,receiver:Option<u32>,c:&str,n:&str,s:&str,args:&[JValue])->Result<Reply,String>{
        if let Some(id)=receiver {return self.instance(id,c,n,s,args).map(Reply::Value)}
        if let Some(link)=self.resources.as_ref().filter(|r|r.owner()==c && r.indexed.is_some() && !args.is_empty()){
            return link.dispatch(n,s,args)
        }
        if !args.is_empty(){return Err("unsupported static arguments".into())}
        let key=format!("{c}.{n}{s}");
        if let Some(a)=self.activity.as_ref().filter(|a|a.getter==key){
            let active=a.current()?;
            if let Some(field)=&a.field {
                let class=self.classes.get(c).ok_or("missing DEX activity")?;
                let id=class.borrowed(n,b"Landroid/app/Activity;",field,active)?;
                if id!=active{return Err("activity identity mismatch".into())}
                (self.log)(&format!("DEX executed {key} borrowed=live identity=exact generation={}",a.generation()?));
                return Ok(Reply::Value(JValue::Object(id)))
            }
            (self.log)(&format!("JNI activity {c}.{n}"));
            return Ok(Reply::Value(JValue::Object(active)))
        }
        let result=match self.entries.get(&key).copied(){
            Some(Entry::Display(mode))=>return Ok(Reply::Display(mode)),
            Some(Entry::Int(i))=>{
                (self.log)(&format!("DEX constant {key} = {i}"));
                JValue::Int(i)
            }
            Some(Entry::Bytes(slot))=>{
                let data=(self.read)(slot)?;
                (self.log)(&format!("Java bytes {key} bytes={}",data.len()));
                JValue::Bytes(data)
            }
            Some(Entry::DexBytes(slot))=>{
                let class=self.classes.get_mut(c).ok_or("missing DEX owner")?;
                let data=class.call(n,b"[B")?.ok_or("missing DEX object")?;
                if data!=(self.read)(slot)?{return Err("DEX byte mismatch".into())}
                (self.log)(&format!("DEX executed {key} bytes={} parity=exact",data.len()));
                JValue::Bytes(data)
            }
            None=>{
                if let (Some(class),Some(ret))=(self.classes.get(c),s.strip_prefix("()")){
                    if let Ok((units,tries,lists))=class.static_code(n,ret.as_bytes()){
                        return Err(format!("unbound static DEX body: code_units={units} try_regions={tries} validated_handler_lists={lists}"))
                    }
                }
                return Err("unbound static method".into())
            }
        };
        Ok(Reply::Value(result))
    }
}
