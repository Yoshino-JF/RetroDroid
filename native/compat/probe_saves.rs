// Included inside the staged profile module. Each interpreter owns a fresh
// profile with no directory, no host file handles and no imported snapshot.
#[derive(Default)]
pub(crate) struct ProbeSaves {
    live:Profile,
    committed:Option<Vec<u8>>,
    loads:u64,
    stores:u64,
    deletes:u64,
    checkpoints:u64,
    fault:Option<&'static str>,
}
impl ProbeSaves {
    pub(crate) fn load(&mut self,key:&str)->Option<Vec<u8>> {
        self.loads+=1;
        if !super::valid_save_key(key) {return None}
        self.live.load(key)
    }
    pub(crate) fn store(&mut self,key:&str,data:&[u8]) {
        if self.fault.is_some() {return}
        if !super::valid_save_key(key) {self.fault=Some("invalid save key");return}
        // VFS rename stores the new name before deleting the old one.
        // Allow a single temporary copy, enforce the final size in encode.
        let files=&self.live.files;
        let retained:usize=files.iter().filter(|(k,_)|k.as_str()!=key).map(|(_,v)|v.len()).sum();
        if data.len()>LIMIT || retained+data.len()>2*LIMIT ||
            (files.len()>=129 && !files.contains_key(key)) {
            self.fault=Some("probe save staging limit");
            return
        }
        self.live.store(key,data);
        self.stores+=1;
    }
    pub(crate) fn delete(&mut self,key:&str) {
        if self.fault.is_some() {return}
        if !super::valid_save_key(key) {self.fault=Some("invalid save key");return}
        self.live.delete(key);
        self.deletes+=1;
    }
    pub(crate) fn checkpoint(&mut self)->Result<(),String> {
        self.checkpoints+=1;
        if let Some(error)=self.fault {return Err(error.into())}
        if !self.live.dirty {return Ok(())}
        let next=self.live.seq.checked_add(1).ok_or("probe save sequence")?;
        let snapshot=encode(next,&self.live.files).map_err(|e|e.to_string())?;
        self.committed=Some(snapshot);
        self.live.seq=next;
        self.live.dirty=false;
        Ok(())
    }
    pub(crate) fn summary(&self)->String {
        format!("Guest saves loads={} hits={} stores={} deletes={} files={} bytes={} checkpoints={} committed={} dirty={} staging_fault={}",
            self.loads,self.live.loads,self.stores,self.deletes,self.live.files.len(),
            self.live.files.values().map(Vec::len).sum::<usize>(),self.checkpoints,
            self.live.seq,self.live.dirty,self.fault.is_some())
    }
    #[cfg(compat_test)]
    pub(crate) fn cases() {
        let mut s=Self::default();
        assert!(s.load("app/slot").is_none());
        s.store("app/slot",b"first");
        s.checkpoint().unwrap();
        s.store("app/slot",b"second");
        assert_eq!(s.load("app/slot").unwrap(),b"second");
        let (seq,files)=parse(s.committed.as_ref().unwrap()).unwrap();
        assert_eq!(seq,1);
        assert_eq!(files["app/slot"],b"first");
        assert!(Self::default().load("app/slot").is_none());
        for i in 1..128 {s.store(&format!("app/{i}"),b"");}
        s.checkpoint().unwrap();
        s.store("app/new",b"second");
        assert!(s.checkpoint().is_err());
        assert_eq!(parse(s.committed.as_ref().unwrap()).unwrap().0,2);
        s.delete("app/slot");
        s.checkpoint().unwrap();
        let (seq,files)=parse(s.committed.as_ref().unwrap()).unwrap();
        assert_eq!(seq,3);
        assert_eq!(files.len(),128);
        assert_eq!(files["app/new"],b"second");
        s.store("app/new",&vec![0;LIMIT]);
        assert!(s.checkpoint().is_err());
        assert_eq!(parse(s.committed.as_ref().unwrap()).unwrap().0,3);
        let mut other=Self::default();
        other.store("app/a",b"ok");
        other.store("app/../x",b"bad");
        other.delete("app/a");
        assert!(other.checkpoint().is_err());
        assert_eq!(other.load("app/a").unwrap(),b"ok");
        assert!(other.load("app/../x").is_none());
        let mut full=Self::default();
        for i in 0..130 {full.store(&format!("other/{i}"),b"");}
        assert_eq!(full.live.files.len(),129);
        assert!(full.checkpoint().is_err());
        assert!(full.summary().contains("staging_fault=true"));
        println!("PASS in-memory probe snapshot isolation, staged rename, invalid keys and quota rollback");
    }
}
