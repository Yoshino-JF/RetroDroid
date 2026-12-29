// Mirrors the 1.8.2 PlayerPrefs editor within a single diagnostic process.
// No game save directory or Android SharedPreferences file is touched.
#[derive(Default)]
struct DtPreferences {
    // Local change counter only. Restored snapshots start a new session at 0.
    revision: u64,
    values: std::collections::HashMap<String,JValue>,
    // None is a staged removal, never a Java null value.
    pending: std::collections::HashMap<String,Option<JValue>>,
}

impl DtPreferences {
    // Temporary lab format. Only committed local preferences cross the
    // process boundary. Never read or write the Android preferences path.
    const MAX_SNAPSHOT:usize=4*1024*1024;

    fn snapshot(&self)->Result<Vec<u8>,String> {
        fn bytes(buf:&mut Vec<u8>,value:&[u8])->Result<(),String> {
            if value.len()>DtPreferences::MAX_SNAPSHOT || buf.len()+4+value.len()>DtPreferences::MAX_SNAPSHOT {
                return Err("preference snapshot too large".into());
            }
            buf.extend_from_slice(&(value.len() as u32).to_le_bytes());
            buf.extend_from_slice(value);
            Ok(())
        }
        let mut out=b"DTP1".to_vec();
        if self.values.len()>128 {return Err("too many preference keys".into());}
        out.push(self.values.len() as u8);
        let mut entries=self.values.iter().collect::<Vec<_>>();
        entries.sort_by_key(|(k,_)|*k);
        for (key,v) in entries {
            bytes(&mut out,key.as_bytes())?;
            match v {
                JValue::Int(x)=>{out.push(1);out.extend_from_slice(&x.to_le_bytes());}
                JValue::Float(x)=>{out.push(2);out.extend_from_slice(&x.to_bits().to_le_bytes());}
                JValue::Str(Some(s))=>{out.push(3);bytes(&mut out,s.as_bytes())?;}
                _=>return Err("unhandled preference type".into()),
            }
            if out.len()>Self::MAX_SNAPSHOT {return Err("preference snapshot too large".into());}
        }
        Ok(out)
    }

    fn restore(mut data:&[u8])->Result<Self,String> {
        fn take<'a>(data:&mut &'a [u8],n:usize)->Result<&'a [u8],String>{
            if n>data.len() {return Err("short preference data".into());}
            let (head,tail)=data.split_at(n);
            *data=tail;
            Ok(head)
        }
        fn word(data:&mut &[u8])->Result<u32,String>{
            let v=take(data,4)?;
            Ok(u32::from_le_bytes([v[0],v[1],v[2],v[3]]))
        }
        fn string(data:&mut &[u8])->Result<String,String>{
            let n=word(data)? as usize;
            std::str::from_utf8(take(data,n)?).map(str::to_owned).map_err(|_|"invalid preference text".into())
        }
        if data.len()>Self::MAX_SNAPSHOT || take(&mut data,4)?!=b"DTP1" {
            return Err("invalid preference snapshot".into());
        }
        let count=take(&mut data,1)?[0];
        if count>128 {return Err("too many preference keys".into());}
        let mut prefs=Self::default();
        for _ in 0..count {
            let key=string(&mut data)?;
            let value=match take(&mut data,1)?[0] {
                1=>JValue::Int(word(&mut data)? as i32),
                2=>JValue::Float(f32::from_bits(word(&mut data)?)),
                3=>JValue::Str(Some(string(&mut data)?)),
                _=>return Err("invalid preference type".into()),
            };
            if prefs.values.insert(key,value).is_some(){return Err("duplicate preference key".into());}
        }
        if !data.is_empty(){return Err("trailing preference data".into());}
        Ok(prefs)
    }

    fn save_session(&self)->Result<(),String>{
        use std::io::Write;
        let bytes=self.snapshot()?;
        let mut out=std::fs::File::create_new("dt-prefs.bin").map_err(|e|e.to_string())?;
        out.write_all(&bytes).map_err(|e|e.to_string())?;
        out.sync_all().map_err(|e|e.to_string())?;
        eprintln!("PREFS exported keys={} pending={}",self.values.len(),self.pending.len());
        Ok(())
    }

    fn load_session()->Result<Self,String>{
        use std::io::Read;
        let file=std::fs::File::open("dt-prefs.bin").map_err(|e|e.to_string())?;
        let mut data=Vec::new();
        file.take(Self::MAX_SNAPSHOT as u64+1).read_to_end(&mut data).map_err(|e|e.to_string())?;
        let prefs=Self::restore(&data)?;
        eprintln!("PREFS imported keys={}",prefs.values.len());
        Ok(prefs)
    }

    fn stage(&mut self,key:&str,value:&JValue)->bool {
        let present=self.pending.get(key).map_or_else(||self.values.contains_key(key),Option::is_some);
        let live=self.values.keys().filter(|k|!self.pending.contains_key(*k)).count()
            + self.pending.values().filter(|v|v.is_some()).count();
        if !present && live>=128 {
            return false;
        }
        self.pending.insert(key.to_owned(),Some(value.clone()));
        true
    }

    fn remove(&mut self,key:&str) {
        // Unity 1.8.2 PlayerPrefs.DeleteKey stages Editor.remove until Sync.
        // Removing an uncommitted new key cancels its write. Unknown keys
        // need no tombstone in this isolated, single-editor session.
        if self.values.contains_key(key) {
            self.pending.insert(key.to_owned(),None);
        } else {
            self.pending.remove(key);
        }
    }

    fn sync(&mut self) {
        let n=self.pending.len();
        if n==0 {return;}
        for (key,value) in self.pending.drain() {
            if let Some(v)=value {self.values.insert(key,v);}
            else {self.values.remove(&key);}
        }
        eprintln!("PREFS session commit changed={n} keys={}",self.values.len());
        self.revision+=1;
    }

    // The DEX GetFloat exception path also preserves the caller's default.
    fn get_float(&mut self,key:&str,default:f32)->f32 {
        match self.read(key) {
            Some(JValue::Float(v))=>v,
            _=>default,
        }
    }

    fn read(&mut self,key:&str)->Option<JValue> {
        // DEX getters (including HasKey) call Sync before querying.
        self.sync();
        self.values.get(key).cloned()
    }
}

fn dt_check_preferences() {
    let mut saved=DtPreferences::default();
    assert!(saved.stage("i",&JValue::Int(-3)));
    assert!(saved.stage("f",&JValue::Float(-0.0)));
    assert!(saved.stage("s",&JValue::Str(Some("存档".into()))));
    saved.sync();
    saved.remove("i");
    assert!(saved.stage("pending",&JValue::Int(4)));
    let mut bytes=saved.snapshot().unwrap();
    let mut restored=DtPreferences::restore(&bytes).unwrap();
    assert_eq!(restored.snapshot().unwrap(),bytes);
    assert!(matches!(restored.read("i"),Some(JValue::Int(-3))));
    assert_eq!(restored.get_float("f",2.0).to_bits(),(-0.0f32).to_bits());
    assert!(matches!(restored.read("s"),Some(JValue::Str(Some(s))) if s=="存档"));
    assert!(restored.read("pending").is_none());
    for cut in 0..bytes.len() {assert!(DtPreferences::restore(&bytes[..cut]).is_err());}
    bytes.push(0);
    assert!(DtPreferences::restore(&bytes).is_err());
    bytes.pop();
    bytes[4]=129;
    assert!(DtPreferences::restore(&bytes).is_err());
    let mut p=DtPreferences::default();
    assert_eq!(p.get_float("test",2.75),2.75);
    assert!(p.stage("test",&JValue::Float(-0.0)));
    assert_eq!(p.get_float("test",1.0).to_bits(),(-0.0f32).to_bits());
    assert!(p.pending.is_empty());
    assert!(p.stage("test",&JValue::Int(4)));
    assert_eq!(p.get_float("test",-0.125),-0.125);
    let mut p=DtPreferences::default();
    assert!(p.stage("test",&JValue::Int(3)));
    assert!(p.values.is_empty());
    assert!(p.stage("test",&JValue::Int(7)));
    assert!(matches!(p.read("test"),Some(JValue::Int(7))));
    assert!(p.pending.is_empty());
    assert!(p.stage("test",&JValue::Str(Some("abc".into()))));
    p.sync();
    p.sync();
    assert!(matches!(p.read("test"),Some(JValue::Str(Some(s))) if s=="abc"));
    for i in 1..128 {assert!(p.stage(&i.to_string(),&JValue::Int(i)));}
    assert!(!p.stage("overflow",&JValue::Int(0)));
    assert!(p.stage("test",&JValue::Int(42)));
    assert!(matches!(p.read("test"),Some(JValue::Int(42))));
    p.remove("test");
    assert!(p.values.contains_key("test"));
    assert!(p.stage("replacement",&JValue::Int(9)));
    assert!(!p.stage("test",&JValue::Int(8)));
    assert!(p.read("test").is_none());
    assert_eq!(p.values.len(),128);
    p.remove("replacement");
    p.remove("replacement");
    assert!(p.stage("replacement",&JValue::Int(10)));
    assert!(matches!(p.read("replacement"),Some(JValue::Int(10))));
    p.remove("replacement");
    p.sync();
    assert!(p.stage("new",&JValue::Int(1)));
    p.remove("new");
    p.remove("missing");
    assert!(p.pending.is_empty());
    assert!(p.read("new").is_none());
    assert!(matches!(p.read("1"),Some(JValue::Int(1))));
    assert!(DtPreferences::default().read("test").is_none());
}
