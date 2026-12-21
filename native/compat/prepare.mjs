// Run the pinned direct-CPU preparation in a disposable build tree.
// No write access to the release generator, its workspace or the checkout.
import fs from 'node:fs';
import path from 'node:path';
import {execFileSync} from 'node:child_process';
const work=process.argv[2];
if(process.argv.length!==3||!/^out\/compat-[a-f0-9]{32}$/.test(work))throw Error('Expected an isolated compatibility build');
const ref='.tools/reference/mc2-runtime';
const git=(...args)=>execFileSync('git',['-C',ref,...args],{encoding:'utf8'}).trim();
if(git('rev-parse','HEAD')!=='096714007fd04f8b0a139bd515f7f99131eba8f9'||git('status','--porcelain','--','engine'))
    throw Error('Unreviewed upstream engine');
const root=process.cwd();
const stage=path.join(work,'stage');
fs.mkdirSync(stage);
for(const f of [ref+'/engine/src','native/rd/bridge.rs'])fs.cpSync(f,path.join(stage,f),{recursive:true});
process.chdir(stage);
try{await import('../rd/prepare.mjs');}finally{process.chdir(root);}
const src=path.join(stage,'out/rd-lab/src');
function edit(file,transform){
    const p=path.join(src,file);
    let s=fs.readFileSync(p,'utf8').replaceAll('\r\n','\n');
    function change(a,b){
        if(s.split(a).length!==2)throw Error('Unexpected source '+file+' at '+a);
        s=s.replace(a,()=>b);
    }
    function cut(a,b,replacement=''){
        const i=s.indexOf(a),j=s.indexOf(b,i+1);
        if(i<0||j<0)throw Error('Missing range in '+file+' at '+a);
        change(s.slice(i,j),replacement);
    }
    transform(change,cut);
    fs.writeFileSync(p,s);
}
edit('lib.rs',(swap,cut)=>{
    swap('pub mod game;','pub mod direct;\npub mod bundle;\npub mod storage;\npub mod activity;\n#[cfg(compat_test)] mod smoke;');
    swap('pub mod wasm;', 'mod probe;\n#[cfg(any(compat_probe,compat_test))] mod pcm;');
    swap('mod bridge;', `#[cfg(not(compat_probe))] mod bridge;
#[cfg(compat_probe)] mod bridge {
    pub struct Engine;
    impl Engine {
        pub fn attach(_: &mut crate::Emu)->Result<Self,String>{Err("interpreter only".into())}
        pub fn begin_frame(&mut self,_:u64){}
    }
    pub fn step(_: &mut crate::Emu,_:u64)->Result<(),String>{Err("interpreter only".into())}
}`);
    swap('    pub lib: LoadedLib,','    pub lib: LoadedLib,\n    pub(crate) modules: bundle::Modules,');
    swap('        let cache = BlockCache::new(lib.text_start, lib.text_end);',`        Self::from_linked(mem, hle, lib, plat, Default::default())
    }
    pub(crate) fn from_linked(mem:Memory, hle:hle::State, lib:LoadedLib,
        plat:Box<dyn Platform>, modules:bundle::Modules) -> Result<Emu,String> {
        let cache = BlockCache::new(lib.text_start, lib.text_end);`);
    swap('Emu { native:None, cpu:', 'Emu { modules, native:None, cpu:');
    swap('        match self.lib.symbolize(addr) {', `        let image = self.modules.extra.iter()
            .find(|lib| lib.mapped.iter().any(|r| r.contains(&addr))).unwrap_or(&self.lib);
        match image.symbolize(addr) {`);
    cut('    /// Entry of HUDControl::Render','    /// Debug: function entries');
    cut('render_pc: 1,','traced: Vec::new()');
    cut('        game::install_probes','        Ok(emu)');
    cut('            if pc == self.character_move_pc','            for p in self.probes');
    cut('            if (pc == self.text.hook_pcs','            if !self.traced.is_empty()');
    cut('            if pc == self.render_pc','            if self.trace {');
});
edit('bridge.rs',(swap)=>{
    swap('let end=(LIB_BASE+emu.lib.size+3)&!3;',`let last=emu.modules.extra.last().unwrap_or(&emu.lib);
        let end=(last.base+last.size+3)&!3;`);
    swap('use crate::{Emu,hle,mem::{Memory,LIB_BASE,GUEST_SIZE,THUNK_BASE,THUNK_END},platform::{Platform,JValue}};',
         'use crate::{Emu,mem::{LIB_BASE,GUEST_SIZE,THUNK_BASE,THUNK_END}};');
    swap('ffi::c_void,ptr::NonNull,time::Instant','ffi::c_void,ptr::NonNull');
});
const bridge=path.join(src,'bridge.rs');
const parts=fs.readFileSync(bridge,'utf8').split('struct Lab;');
if(parts.length!==2)throw Error('Unexpected bootstrap boundary');
fs.writeFileSync(bridge,parts[0]);
// The upstream interpreter assumes A32 is limited to PLT stubs. Compilers
// also use split immediates for regular ARM functions and large data offsets.
// A32 IB and DA start one word above the IA/DB low address. Writeback
// still uses the original base. Thumb-2 only issues IA and DB here.
for (const file of ['inst','thumb','mod']) {
    const p=path.join(src,'cpu',file+'.rs');
    let hits=0;
    const body=fs.readFileSync(p,'utf8').replace(/\b(Ldm|Stm) \{ (rn[^}\n]+) \}/g,(s,op,fields)=>{
        hits++;
        const extra=file==='inst'?'shifted: bool':file==='thumb'?'shifted: false':'shifted';
        return op+' { '+fields+', '+extra+' }';
    });
    if(hits!==(file==='thumb'?8:2))throw Error('Unexpected multiple-transfer definitions in '+file);
    fs.writeFileSync(p,body);
}
edit('cpu/inst.rs',(swap)=>{
    swap('LSL #sh]`','shift #sh]`');
    swap('Reg { rn: u8, rm: u8, sh: u8, add:', 'Reg { rn: u8, rm: u8, kind: Sh, sh: u8, add:');
    swap('pub enum Inst {','pub enum Inst {\n    Swp { byte:bool, rd:u8, rm:u8, rn:u8 },');
});
edit('cpu/mod.rs',(swap)=>{
    swap('Addr::Reg { rn, rm, sh, add, pre, wb }','Addr::Reg { rn, rm, kind, sh, add, pre, wb }');
    swap('let off = self.r[rm as usize] << sh;',
         'let off = shift_c(self.r[rm as usize],kind,sh as u32,self.c).0;');
    swap('            Inst::Ldrex { sz, rt, rn, off } => {',`            Inst::Swp { byte, rd, rm, rn } => {
                // Cooperative scheduling only switches between guest instructions.
                let a=self.r[rn as usize];
                if !byte && a%4!=0 {
                    self.fault=Some("unaligned SWP".into());
                    return Some(d.pc);
                }
                let sz=if byte {Sz::B}else{Sz::W};
                let prior=Self::load(mem,sz,a);
                Self::store(mem,sz,a,self.r[rm as usize]);
                self.r[rd as usize]=prior;
                self.excl=NO_EXCL;
            }
            Inst::Ldrex { sz, rt, rn, off } => {`);
    for(const op of ['Ldm','Stm']){
        const head='Inst::'+op+' { rn, list, wb, db, shifted } => {\n'+
            '                let cnt = list.count_ones();\n                let base = self.r[rn as usize];\n'+
            '                let mut a = if db { base.wrapping_sub(cnt * 4) } else { base };';
        swap(head,head+'\n                if shifted { a = a.wrapping_add(4); }');
    }
});
edit('cpu/thumb.rs',(swap)=>{
    swap('Addr::Reg { rn: rn3, rm, sh:', 'Addr::Reg { rn: rn3, rm, kind:Sh::Lsl, sh:');
    swap('Addr::Reg { rn, rm: (h2 & 0xf) as u8, sh:', 'Addr::Reg { rn, rm: (h2 & 0xf) as u8, kind:Sh::Lsl, sh:');
});
edit('cpu/arm.rs',(swap,cut)=>{
    swap(`                if sh != Sh::Lsl {
                    return Invalid(w);
                }
                Addr::Reg { rn, rm: (w & 0xf) as u8, sh: amt, add: u, pre: p, wb }`,
         `                let rm=(w & 0xf) as u8;
                if rm==15 || (wb && (rn==15 || rn==rd)) {return Invalid(w);}
                Addr::Reg { rn, rm, kind:sh, sh: amt, add: u, pre: p, wb }`);
    cut('            let db = match (p, u) {','        0b101 => {',`            if rn==15 || list==0 || bits(w,22,22)!=0 || (wb && list & (1<<rn)!=0) {return Invalid(w);}
            let (db,shifted)=(!u,p==u);
            if l { Ldm { rn, list, wb, db, shifted } }
            else { Stm { rn, list, wb, db, shifted } }
        }
`);
    swap('    let rn = bits(w, 19, 16) as u8;',`    // Only BLX immediate is supported in the unconditional A32 encoding
    // space. Never reinterpret Advanced SIMD as scalar ALU/load/store.
    if w >> 28 == 15 && bits(w, 27, 25) != 0b101 { return Invalid(w); }
    // VFP uses the same encoding in A32 and Thumb-2. The shared decoder
    // adds 4 for a literal address; A32 observes the current PC plus 8.
    if matches!(bits(w,27,24),12..=14) && matches!(bits(w,11,8),10|11) {
        return super::thumb::decode_vfp(w,pc.wrapping_add(4));
    }
    let rn = bits(w, 19, 16) as u8;`);
    swap('    match bits(w, 27, 25) {', `    if w & 0x0fb0_0ff0==0x0100_0090 {
        let rm=(w&15) as u8;
        if [rn,rm,rd].contains(&15) || rn==rm || rn==rd {return Invalid(w);}
        return Swp{byte:bits(w,22,22)!=0,rd,rm,rn};
    }
    // Signed halfword multiply with optional accumulation, SMULxy / SMLAxy.
    if w & 0x0ff0_0090 == 0x0100_0080 ||
       w & 0x0ff0_0090 == 0x0160_0080 {
        let acc=bits(w,22,22)==0;
        let (x,y)=((w&15) as u8,bits(w,11,8) as u8);
        if [rn,x,y].contains(&15) || (acc && rd==15) || (!acc && rd!=0) {return Invalid(w);}
        return SmulXY{rd:rn,rn:x,rm:y,nt:bits(w,5,5)!=0,mt:bits(w,6,6)!=0,ra:if acc {rd}else{15}};
    }
    // A32 integer multiply. Long and accumulate variants below do not set flags.
    if w & 0x0f80_00f0 == 0x0080_0090 {
        let (x,y)=((w&15) as u8,bits(w,11,8) as u8);
        if bits(w,20,20)!=0 || rd==rn || [rd,rn,x,y].contains(&15) {return Invalid(w);}
        let k=match bits(w,22,21) {
            0=>self::MulL::Umull,1=>self::MulL::Umlal,2=>self::MulL::Smull,_=>self::MulL::Smlal
        };
        return MulL{k,lo:rd,hi:rn,rn:x,rm:y};
    }
    if w & 0x0fc0_00f0 == 0x0000_0090 || w & 0x0ff0_00f0 == 0x0060_0090 {
        let (x,y)=((w&15) as u8,bits(w,11,8) as u8);
        let s=bits(w,20,20)!=0;
        if [rn,x,y].contains(&15){return Invalid(w);}
        if bits(w,21,21)==0 {
            if rd!=0 {return Invalid(w);}
            return Mul{s,rd:rn,rn:x,rm:y};
        }
        if rd==15 || s {return Invalid(w);}
        return Mla{rd:rn,rn:x,rm:y,ra:rd,sub:bits(w,22,22)!=0};
    }
    // A32 BFI/BFC. The second field gives the last destination bit.
    if w & 0x0fe0_0070 == 0x07c0_0010 {
        let (src,lsb,msb)=((w&15) as u8,bits(w,11,7) as u8,bits(w,20,16) as u8);
        if rd==15 || msb<lsb {return Invalid(w);}
        return Bfi{rd,rn:src,lsb,width:msb-lsb+1};
    }
    // A32 SBFX / UBFX. The encoded field is the width minus one.
    if w & 0x0fa0_0070 == 0x07a0_0050 {
        let (src,lsb,width)=((w&15) as u8,bits(w,11,7) as u8,bits(w,20,16) as u8+1);
        if src==15 || rd==15 || lsb+width>32 {return Invalid(w);}
        return Bfx{signed:bits(w,22,22)==0,rd,rn:src,lsb,width};
    }
    // A32 sign/zero extend with optional rotate and add.
    if w & 0x0fa0_03f0 == 0x06a0_0070 {
        let rm=(w&15) as u8;
        if rm==15 || rd==15 {return Invalid(w);}
        let k=match (bits(w,22,22),bits(w,20,20)) {
            (0,0)=>ExtK::Sxtb,(0,1)=>ExtK::Sxth,(1,0)=>ExtK::Uxtb,_=>ExtK::Uxth
        };
        return Ext{k,rd,rn,rm,rot:(bits(w,11,10)*8) as u8};
    }
    // A32 extra load/store: signed byte, halfword and paired transfers.
    if w & 0x0e00_0090 == 0x90 && bits(w,6,5)!=0 {
        let (pre,add,imm,write,l)=(bits(w,24,24)!=0,bits(w,23,23)!=0,bits(w,22,22)!=0,bits(w,21,21)!=0,bits(w,20,20)!=0);
        let wb=!pre || write;
        let op=bits(w,6,5);
        let pair=!l && op>=2;
        if (!pre && write) || rd==15 || (rn==15 && (!imm || wb || !(l || op==2))) ||
           (pair && (rd%2!=0 || rd>=14)) || (wb && (rd==rn || (pair && rd+1==rn))) {return Invalid(w);}
        let a=if imm {
            let v=(((w>>4)&0xf0)|(w&15)) as i32;
            Addr::Imm{rn,off:if add {v}else{-v},pre,wb}
        } else {
            let rm=(w&15) as u8;
            if rm==15 || bits(w,11,8)!=0 || (pair && op==2 && (rm==rd || rm==rd+1)) {return Invalid(w);}
            Addr::Reg{rn,rm,kind:Sh::Lsl,sh:0,add,pre,wb}
        };
        return match (op,l) {
            (1,false)=>St{sz:Sz::H,rt:rd,a},
            (2,false)=>Ldrd{rt:rd,rt2:rd+1,a},
            (3,false)=>Strd{rt:rd,rt2:rd+1,a},
            _=>Ld{sz:match op {1=>Sz::H,2=>Sz::Sb,_=>Sz::Sh},rt:rd,a}
        };
    }
    if w >> 28 != 15 && w & 0x0fff_0ff0 == 0x016f_0f10 {
        let rm = (w & 15) as u8;
        if rd==15 || rm==15 {return Invalid(w);}
        return Clz { rd, rm };
    }
    if w >> 28 != 15 && w & 0x0fb0_0000 == 0x0300_0000 {
        if rd == 15 {return Invalid(w);}
        let imm = ((w >> 4) & 0xf000) | (w & 0xfff);
        return if w & 0x0040_0000 != 0 { Movt { rd, imm: imm as u16 } }
               else { Alu { op: self::Alu::Mov, s:false, rd, rn:0, op2:Op2::Imm(imm) } };
    }
    match bits(w, 27, 25) {`);
});
edit('mem.rs',(swap)=>{
    swap('STATIC_BASE: u32 = 0x0080_0000','STATIC_BASE: u32 = 0x0100_0000');
    swap('STATIC_END: u32 = 0x0100_0000','STATIC_END: u32 = 0x0180_0000');
    swap('HEAP_BASE: u32 = 0x0100_0000','HEAP_BASE: u32 = STATIC_END');
});
edit('loader.rs',(swap)=>{
    swap('        for i in 0..sz / 4 {',`        if sz % 4 != 0 || ia as u64 + sz as u64 > max_addr as u64 {
            return Err("invalid DT_INIT_ARRAY".into());
        }
        for i in 0..sz / 4 {`);
    swap('        init_array.push(base + init);', '        if init != 0 { init_array.push(base.checked_add(init).ok_or("DT_INIT overflow")?); }');
    swap('    pub init_array: Vec<u32>,', `    pub init_array: Vec<u32>,
    pub fini_array: Vec<u32>,
    pub executable: Vec<std::ops::Range<u32>>,`);
    swap('    let mut dyn_off = None;', '    let mut dyn_off = None;\n    let mut executable = Vec::new();');
    swap('                mem.write_bytes(base + vaddr,', '                crate::direct::check_segment(base,vaddr,memsz,filesz)?;\n                if u32le(data,o+24) & 1 != 0 { executable.push(base+vaddr..base+vaddr+filesz as u32); }\n                mem.write_bytes(base + vaddr,');
    swap('        if shndx != 0 && !name.is_empty() {', `        let vis = mem.r8(s+13) & 3;
        if shndx != 0 && matches!(info >> 4,1|2) && matches!(vis,0|3) && !name.is_empty() {`);
    swap('    Ok(LoadedLib {',`    let mut fini_array = Vec::new();
    if let (Some(&fa),Some(&sz)) = (tags.get(&26),tags.get(&28)) {
        if sz % 4 != 0 || fa as u64 + sz as u64 > max_addr as u64 {
            return Err("invalid DT_FINI_ARRAY".into());
        }
        for i in (0..sz / 4).rev() {
            let addr = mem.r32(base + fa + 4*i);
            if addr != 0 && addr != u32::MAX { fini_array.push(addr); }
        }
    }
    if let Some(&addr) = tags.get(&13) {
        if addr != 0 { fini_array.push(base.checked_add(addr).ok_or("DT_FINI overflow")?); }
    }
    Ok(LoadedLib {
        executable, fini_array,`);
    swap('    pub exports: HashMap<String, u32>,', `    pub exidx: Option<(u32, u32)>,
    pub mapped: Vec<std::ops::Range<u32>>,
    pub exports: HashMap<String, u32>,`);
    swap('    let mut max_addr = 0u32;', `    let mut max_addr = 0u32;
    let mut mapped = Vec::new();
    let mut file_ranges = Vec::new();
    let mut exidx = None;`);
    swap('                max_addr = max_addr.max(vaddr + memsz);', `                mapped.push(base + vaddr..base + vaddr + memsz);
                file_ranges.push(vaddr..vaddr + filesz as u32);
                max_addr = max_addr.max(vaddr + memsz);`);
    swap('            2 => dyn_off = Some(vaddr),',`            2 => dyn_off = Some(vaddr),
            0x70000001 => {
                if exidx.is_some() || filesz != memsz as usize || memsz % 8 != 0 {
                    return Err("invalid PT_ARM_EXIDX".into());
                }
                exidx = Some((vaddr,memsz));
            }`);
    swap('    let dyn_off = dyn_off.ok_or("no PT_DYNAMIC")?;', `    let dyn_off = dyn_off.ok_or("no PT_DYNAMIC")?;
    if let Some((start,size)) = exidx {
        let end = start.checked_add(size).ok_or("PT_ARM_EXIDX overflow")?;
        if !file_ranges.iter().any(|r| r.start <= start && end <= r.end) {
            return Err("unmapped PT_ARM_EXIDX".into());
        }
        exidx = if size > 0 { Some((base + start,size / 8)) } else { None };
    }`);
    swap('        size: max_addr,','        size: max_addr,\n        mapped, exidx,');
    swap('&data[off..off + filesz]', 'data.get(off..off + filesz).ok_or("truncated PT_LOAD")?');
    swap('            let where_ = base + r_off;', `            if ty != 0 && (r_off as u64 + 4 > max_addr as u64 || sym as usize >= dynsyms.len()) {
                return Err("invalid relocation offset or symbol".into());
            }
            let where_ = base.wrapping_add(r_off);`);
});
// Share only the generic snapshot/CRC code; the HUD import path remains in preview.
fs.copyFileSync('native/compat/profile-base.rs',path.join(src,'profile.rs'));
edit('profile.rs',(swap)=>{
    swap('b"RDMC2105\\x01"','b"RDCOMPAT\\x01"');
    swap('    let mut b = MAGIC.to_vec();',`    if files.len()>128 {return Err(io::Error::other("too many save files"));}
    let mut b = MAGIC.to_vec();`);
});
edit('platform.rs',(swap)=>{
    swap('pub trait Platform {',`pub trait Platform {
    fn storage_roots(&self) -> Option<(&str,&str)> { None }
    fn checkpoint(&mut self) -> Result<(),String> { Ok(()) }`);
});
edit('hle/stdio.rs',(swap,cut)=>{
    cut('pub const GAME_ROOT:', 'enum Backing');
    swap('pub struct Vfs {','pub struct Vfs {\n    pub(crate) roots: crate::direct::Roots,');
    swap('            next_fd: 3,','            roots: Default::default(),\n            next_fd: 3,');
    swap('fn classify(path: &str)','fn classify(roots: &crate::direct::Roots, path: &str)');
    swap('path.strip_prefix(GAME_ROOT)','path.strip_prefix(roots.data.as_str())');
    swap('path.strip_prefix(APP_DIR)','path.strip_prefix(roots.app.as_str())');
    swap('let (is_data, key) = classify(&abs);','let (is_data, key) = classify(&self.hle.vfs.roots, &abs);');
    for(const arg of ['abs','a','b'])swap('classify(&'+arg+')','classify(&emu.hle.vfs.roots, &'+arg+')');
    swap('    if let Some(rest) = path.strip_prefix(roots.data.as_str()) {',`    if path == roots.data.trim_end_matches('/') {
        (true,String::new())
    } else if let Some(rest) = path.strip_prefix(roots.data.as_str()) {`);
    cut('        let saved = self.plat.save_load(&key);','        if self.hle.vfs.log_opens {\n            self.log(&format!("[vfs] open {} (r=',`        let backing = if is_data {
            if write || create || trunc || append { return -30; }
            if key.is_empty() {return -21;}
            let Some(size) = self.data_size(&key) else {return -2;};
            Backing::Data {path:key.clone(),size}
        } else {
            if !crate::storage::valid_save_key(&key) {return -22;}
            let saved = self.plat.save_load(&key);
            if saved.is_none() && !create {return -2;}
            let dirty = trunc || saved.is_none();
            let data = if trunc {Vec::new()} else {saved.unwrap_or_default()};
            Backing::Mem {path:key.clone(),data,dirty,persist:true}
        };
`);
    swap('    let (_, key) = classify(&emu.hle.vfs.roots, &abs);',`    let (ro,key) = classify(&emu.hle.vfs.roots, &abs);
    if ro {set_errno_ret(emu,-30);return Flow::Ret;}
    emu.flush_named(&key);
    if emu.plat.save_load(&key).is_none() {set_errno_ret(emu,-2);return Flow::Ret;}
    emu.retarget(&key,None);`);
    swap('    let (_, ka) = classify(&emu.hle.vfs.roots, &a);','    let (ra, ka) = classify(&emu.hle.vfs.roots, &a);');
    swap('    let (_, kb) = classify(&emu.hle.vfs.roots, &b);',`    let (rb, kb) = classify(&emu.hle.vfs.roots, &b);
    if ra || rb {set_errno_ret(emu,-30);return Flow::Ret;}
    if !crate::storage::valid_save_key(&kb) {set_errno_ret(emu,-22);return Flow::Ret;}
    emu.flush_named(&ka);
    if ka==kb && emu.plat.save_load(&ka).is_some() {emu.ret(0);return Flow::Ret;}`);
    swap('            emu.plat.save_store(&kb, &d);',`            emu.retarget(&kb,None);
            emu.retarget(&ka,Some((&kb,&b)));
            emu.plat.save_store(&kb, &d);`);
    swap('        let bytes = self.mem.slice(buf, len as usize).to_vec();',`        if let Some(OpenFile{backing:Backing::Mem{persist:true,data,..},append,pos,..})=self.hle.vfs.fds.get(&fd) {
            let start=if *append {data.len() as u64} else {*pos};
            if len>0 && start.saturating_add(len as u64)>1024*1024 {return -27;}
        }
        if len==0 {return 0;}
        let bytes = self.mem.slice(buf, len as usize).to_vec();`);
    swap('fn access(emu: &mut Emu) -> Flow {',`fn access(emu: &mut Emu) -> Flow {
    if emu.arg(1) & 2 != 0 {
        let p=normalize(&emu.hle.vfs.cwd, &emu.mem.cstr(emu.arg(0)));
        if classify(&emu.hle.vfs.roots,&p).0 {set_errno_ret(emu,-30);return Flow::Ret;}
    }`);
    swap('    write_stat(emu, st, size, false);\n    emu.ret(0);\n    Flow::Ret\n}\nfn stat(',`    write_stat(emu, st, size, false);
    if matches!(emu.hle.vfs.fds.get(&fd).map(|f|&f.backing),Some(Backing::Data{..})) {
        emu.mem.w32(st+16,0o100444);
    }
    emu.ret(0);
    Flow::Ret
}
fn stat(`);
    swap('    emu.vfs_close(fd);\n    write_stat(emu, st, size, false);',`    let ro=matches!(emu.hle.vfs.fds.get(&fd).map(|f|&f.backing),Some(Backing::Data{..}));
    emu.vfs_close(fd);
    write_stat(emu, st, size, false);
    if ro {emu.mem.w32(st+16,0o100444);}`);
    swap('fn fgetc(emu: &mut Emu)', 'pub(crate) fn fgetc(emu: &mut Emu)');
    swap('fn fopen(emu: &mut Emu) -> Flow {',`fn fopen(emu: &mut Emu) -> Flow {
    open_stream(emu, None)
}
fn open_stream(emu: &mut Emu, reuse: Option<u32>) -> Flow {`);
    swap('    let fp = match emu.hle.vfs.free_files.pop() {',`    attach_stream(emu, fd, w, reuse)
}
fn attach_stream(emu: &mut Emu, fd: i32, w: bool, reuse: Option<u32>) -> Flow {
    let fp = match reuse.or_else(|| emu.hle.vfs.free_files.pop()) {`);
    swap('fn fclose(emu: &mut Emu)', 'include!("compat_stdio.rs");\nfn fclose(emu: &mut Emu)');
    swap('    next_fd: i32,','    next_fd: i32,\n    paths: HashMap<i32, String>,\n    tmp_serial: u32,\n    tmp_buf: u32,\n    pub(crate) basename_buf: u32,');
    swap('            streams: HashMap::new(),','            streams: HashMap::new(),\n            paths: HashMap::new(),');
    swap('        self.hle.vfs.fds.insert(fd, f);','        self.hle.vfs.fds.insert(fd, f);\n        self.hle.vfs.paths.insert(fd,abs);');
    swap('                    self.hle.vfs.fds.remove(&fd);','                    self.hle.vfs.fds.remove(&fd);\n                    self.hle.vfs.paths.remove(&fd);');
    swap('            next_fd: 3,','            next_fd: 3,\n            tmp_serial: 0, tmp_buf: 0, basename_buf: 0,');
    swap('    st.vfs.sf_base = sf;',`    st.vfs.sf_base = sf;
    st.vfs.tmp_buf = st.static_alloc(32, 4);
    st.vfs.basename_buf = st.static_alloc(4096, 4);`);
});
edit('hle/libc.rs',(swap)=>{
    swap('fn strcmp(emu: &mut Emu)', 'pub(crate) fn strcmp(emu: &mut Emu)');
    swap('fn gmtime(emu: &mut Emu) -> Flow {', `fn gmtime(emu: &mut Emu) -> Flow {
    write_tm(emu, emu.hle.scratch + 2048)
}
pub(crate) fn write_tm(emu: &mut Emu, tm: u32) -> Flow {`);
    swap('    let tm = emu.hle.scratch + 2048;', '');
});
edit('hle/math.rs',(swap)=>{
    swap('fn frexp(v: f64)', 'pub(crate) fn frexp(v: f64)');
});
edit('hle/jni.rs',(swap,cut)=>{
    swap('        95..=103 | 145..=153 => {',`        #[cfg(compat_probe)]
        145 if emu.hle.jni.fields.get(a2.wrapping_sub(FIELD_BASE) as usize)
            .is_some_and(|(c,n,s)| c=="android/content/Context" && n=="TELEPHONY_SERVICE" && s=="Ljava/lang/String;") => {
            let h=emu.hle.jni.new_string("phone");
            emu.ret(h);
        }
        95..=103 | 145..=153 => {`);
    swap('pub struct Jni {',`#[cfg(compat_probe)]
#[path="track.rs"] mod track;
pub struct Jni {
    #[cfg(compat_probe)]
    tracks: HashMap<u32,crate::pcm::Track>,`);
    swap('            objs: Vec::new(),',`            objs: Vec::new(),
            #[cfg(compat_probe)]
            tracks: HashMap::new(),`);
    swap('        27 | 28 | 29 | 30 => {',`        #[cfg(compat_probe)]
        28..=30 if matches!(emu.hle.jni.get(a1),Some(JObj::Class(c)) if c==track::CLASS) => {
            let h=track::construct(emu,a2,idx-28);
            emu.ret(h);
        }
        #[cfg(compat_probe)]
        31 if matches!(emu.hle.jni.get(a1),Some(JObj::Other(c)) if c.contains('/')) => {
            let Some(JObj::Other(c))=emu.hle.jni.get(a1) else{unreachable!()};
            let h=emu.hle.jni.new_obj(JObj::Class(c.clone()));
            emu.ret(h);
        }
        27 | 28 | 29 | 30 => {`);
    swap('        215 | 216 | 217 | 218 => emu.ret(0),',`        215 | 216 => return crate::bundle::register_natives(emu, idx == 216),
        217 | 218 => emu.ret(0),`);
    swap('        4 | 6 | 7 => {',`        6 if !crate::bundle::jni_version(emu.arg(2)) => {
            let out=emu.arg(1);
            if out!=0 {emu.mem.w32(out,0);}
            emu.ret((-3i32) as u32); // JNI_EVERSION
        }
        4 | 6 | 7 => {`);
    // A short class name alone cannot identify a method across packages.
    cut('    let short = class.rsplit(', '    set_ret(emu, ret, v);',
        `    #[cfg(compat_probe)]
    if class==track::CLASS {
        let v=track::call(emu,&name,&sig,&args);
        set_ret(emu,ret,v);
        return;
    }
    let v = emu.plat.java_call(&class, &name, &sig, &args);
`);
    swap("                    'Z' | 'B' => JValue::Int(emu.mem.r8(a) as i32),",
        `                    'Z' => JValue::Int(emu.mem.r8(a) as i32),
                    'B' => JValue::Int(emu.mem.r8(a) as i8 as i32),`);
});
edit('hle/thread.rs',(swap)=>{
    swap('    WaitMutex(u32),','    WaitMutex(u32),\n    WaitCond(u32,u32),\n    Relock(u32),');
    swap('        TState::Ready => true,',`        TState::Ready => true,
        TState::WaitCond(_,_) => false,
        TState::Relock(m) => !emu.hle.threads.mutexes.contains_key(&m),`);
    swap('    switch_to(emu, i);\n    emu.hle.threads.list[i].state = TState::Ready;',`    switch_to(emu, i);
    if let TState::Relock(m) = emu.hle.threads.list[i].state {
        // Cooperative scheduling keeps selection + reacquisition atomic.
        assert!(try_lock(emu,m));
    }
    emu.hle.threads.list[i].state = TState::Ready;`);
    swap('fn mutex_init(emu: &mut Emu)', 'include!("compat_cond.rs");\nfn mutex_init(emu: &mut Emu)');
    swap('        "pthread_mutex_trylock" => mutex_trylock,', `        "pthread_mutex_trylock" => mutex_trylock,
        "pthread_cond_wait" => cond_wait, "pthread_cond_broadcast" => |e| cond_notify(e,true),
        "pthread_cond_signal" => |e| cond_notify(e,false),`);
});
edit('hle/mod.rs',(swap)=>{
    swap('        gl::register(&mut registry);','        gl::register(&mut registry);\n        crate::direct::register(&mut registry);');
    swap("    registry: HashMap<&'static str, HleFn>,","    pub(crate) registry: HashMap<&'static str, HleFn>,");
    swap('pub struct State {','pub struct State {\n    pub(crate) missing: Vec<String>,');
    swap('            thunks: Vec::new(),','            missing: Vec::new(),\n            thunks: Vec::new(),');
    swap('        if !is_func && !self.registry.contains_key(name) {',
        '        if !self.registry.contains_key(name) { self.missing.push(name.to_owned()); }\n        if !is_func && !self.registry.contains_key(name) {');
});
edit('hle/gl.rs',(swap)=>{
    swap('    let s = match name {',`    #[cfg(compat_probe)]
    let s = crate::probe::gl_string(name);
    #[cfg(not(compat_probe))]
    let s = match name {`);
    swap('    "glViewport",\n];','    "glViewport",\n    "glFlush",\n];');
});
for(const [from,to] of [['native/compat/direct.rs','direct.rs'],['native/compat/bionic.rs','bionic.rs'],
    ['native/compat/compat_cond.rs','hle/compat_cond.rs'],
    ['native/compat/bundle.rs','bundle.rs'],
    ['native/compat/storage.rs','storage.rs'],
    ['native/compat/amz.rs','amz.rs'],
    ['native/compat/pcm.rs','pcm.rs'],
    ['native/compat/track.rs','hle/track.rs'],
    ['native/compat/activity.rs','activity.rs'],
    ['tests/native/compat/storage.rs','storage_cases.rs'],
    ['tests/native/compat/probe.rs','probe.rs'],
    ['native/compat/dex.rs','dex.rs'],
    ['tests/native/compat/shader.rs','shader.rs'],
    ['tests/native/compat/activity.rs','activity_cases.rs'],
    ['tests/native/compat/test.frag','test.frag'],
    ['native/compat/compat_stdio.rs','hle/compat_stdio.rs'],['tests/native/compat/smoke.rs','smoke.rs']])
    fs.copyFileSync(from,path.join(src,to));
// Reuse the preview's GLES dispatcher in the desktop pbuffer diagnostic.
// Exclude the session driver and all game-specific initialization.
if(process.env.RD_COMPAT_GLES==='1'){
    const dispatcher=fs.readFileSync('native/compat/gles-base.inc','utf8');
    const call='GL_DO(glClear,a[0])';
    const display='display=eglGetDisplay(EGL_DEFAULT_DISPLAY);';
    if(dispatcher.split(call).length!==2 || dispatcher.split(display).length!==2)
        throw Error('Unexpected GL bridge layout');
    fs.writeFileSync(path.join(work,'staged_gl.h'),dispatcher
        .replace(call,call+'\n        GL_DO(glFlush)').replace(display,'display=displayForTest();'));
}
