// Only the isolated CPU lab uses this copy. The release and WebView engine are untouched.
import fs from 'node:fs';
const preview=process.argv.includes('--preview');
const workspace=process.argv.find(a=>a.startsWith('--candidate='))?.slice('--candidate='.length);
if(workspace!==undefined && (!preview || !/^cache-lab-[a-f0-9]{32}$/.test(workspace)))throw Error('Unexpected candidate workspace');
const dir=workspace?`out/${workspace}/src/`:preview?'out/rd-preview/src/':'out/rd-lab/src/';
fs.cpSync('.tools/reference/mc2-runtime/engine/src',dir,{recursive:true});
fs.copyFileSync('native/rd/bridge.rs',dir+'bridge.rs');
if(preview){
  fs.copyFileSync('native/rd/divide.rs',dir+'divide.rs');
  fs.copyFileSync('native/preview/screen.rs',dir+'screen.rs');
  fs.copyFileSync('native/preview/profile.rs',dir+'profile.rs');
  fs.appendFileSync(dir+'lib.rs','\nmod screen;\nmod profile;\n#[cfg(rd_divide_probe)] mod divide;\n');
  const ctor='pub fn new(lib_bytes: &[u8], plat: Box<dyn Platform>) -> Result<Emu, String> {';
  edit('lib.rs',[
    [ctor,ctor+' Self::new_with_divide(lib_bytes,plat,false) }\n'+
     '    fn new_with_divide(lib_bytes: &[u8], plat: Box<dyn Platform>, _fast: bool) -> Result<Emu, String> {'],
    ['|name, is_func| hle.resolve_import(name, is_func)',
     '|name, is_func| { let fallback=hle.resolve_import(name,is_func);\n'+
     '            #[cfg(rd_divide_probe)] if _fast && is_func { return divide::resolve(name).unwrap_or(fallback) } fallback }']
  ]);
}
function edit(path,pairs){
  let s=fs.readFileSync(dir+path,'utf8').replaceAll('\r\n','\n');
  for(const [a,b] of pairs){
    if(s.split(a).length!==2)throw Error('Unexpected engine revision at '+a);
    s=s.replace(a,b);
  }
  fs.writeFileSync(dir+path,s);
}
edit('cpu/mod.rs',[
  ['pub thumb: bool,','pub thumb: bool,\n    pub extra_cpsr: u32,'],
  ['thumb: true,','thumb: true, extra_cpsr: 0,']
]);
edit('lib.rs',[
  ['pub mod cpu;', 'pub mod cpu;\nmod bridge;'],
  ['pub struct Emu {','pub struct Emu {\n    native: Option<bridge::Engine>,'],
  ['let mut emu = Emu { cpu:', 'let mut emu = Emu { native:None, cpu:'],
  ['let blk = self.cache.get(&self.mem, pc, self.cpu.thumb);',
   'if self.native.is_some(){\n'+
   '    if self.icount-start>=budget {return Stop::Budget;}\n'+
   '    if let Err(e)=bridge::step(self,budget-(self.icount-start)){return Stop::Fault(e);}\n'+
   '    continue;\n'+
   '}\nlet blk = self.cache.get(&self.mem, pc, self.cpu.thumb);']
]);
