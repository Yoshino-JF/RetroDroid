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
        const i=s.indexOf(a),j=b===null?s.length:s.indexOf(b,i+1);
        if(i<0||j<0)throw Error('Missing range in '+file+' at '+a);
        change(s.slice(i,j),replacement);
    }
    transform(change,cut);
    fs.writeFileSync(p,s);
}
edit('lib.rs',(swap,cut)=>{
    swap('pub struct Emu {','include!("compat_callback.rs");\n\npub struct Emu {');
    const setup='pub fn setup_call(&mut self, func: u32, args: &[u32], ret: u32) {';
    swap(setup,setup+'\n        self.cpu.clear_exclusive();');
    // A saved outer context must not restore an old monitor after a callback.
    swap('let saved = self.cpu.clone();','self.cpu.clear_exclusive();\n        let saved = self.cpu.clone();');
    cut('                if pc == THREAD_EXIT_MAGIC {','                    hle::Flow::Ret => {',`                self.cpu.clear_exclusive();
                let flow = if pc == THREAD_EXIT_MAGIC {
                    hle::thread::exit_current(self, self.cpu.r[0])
                } else {
                    hle::dispatch(self, (pc - THUNK_BASE) / 4)
                };
                match flow {
`);
    const slice='    pub fn run_slice(&mut self, budget: u64) -> Stop {';
    swap(slice,slice+`
        #[cfg(any(compat_probe,compat_test))]
        self.mem.write_edge(||"slice-entry");`);
    const ret='                    hle::Flow::Ret => {';
    swap(ret,ret+`
                        #[cfg(any(compat_probe,compat_test))]
                        self.mem.write_edge(||"hle-return");`);
    swap('                    hle::Flow::Jump => {}',`                    hle::Flow::Jump => {
                        #[cfg(any(compat_probe,compat_test))]
                        self.mem.write_edge(||"hle-jump");
                        // Return to checked_callback before executing a PC
                        // restored outside the current synchronous callback.
                        if self.hle.callback_frames.jump_to.is_some() { return Stop::Return; }
                    }`);
    // If a host callback exhausts the slice, validate its return target
    // before yielding. Otherwise the dispatch loop checks it directly.
    const hostYield='                if self.icount - start >= budget {\n                    return Stop::Budget;';
    swap(hostYield,hostYield.replace('return Stop::Budget;',`if let Some(reason)=self.fetch_error() {return Stop::Fault(reason.into());}
                    return Stop::Budget;`));
    const execute='            let next = self.cpu.exec_block(&mut self.mem, blk);';
    swap('let blk = self.cache.get(&self.mem, pc, self.cpu.thumb);',
        'let (_idx,blk,prior)=self.cache.with_blocks(&self.mem,pc,self.cpu.thumb);');
    swap(execute,`            #[cfg(any(compat_probe,compat_test))]
            {self.mem.store_origin=if blk.arm {4}else{5};}
            let next=self.cpu.exec_with_prior(&mut self.mem,blk,prior);
            // A taken trap can now precede the last IT slot. Do not count
            // the unreachable suffix or report it as executed to the trace.
            let slots=if self.cpu.fault.is_some() {
                blk.insts.iter().position(|d|d.pc==next).map_or(blk.insts.len(),|i|i+1)
            }else{blk.insts.len()};
            #[cfg(any(compat_probe,compat_test))]
            {
                self.mem.store_origin=0;
                let skipped=if slots<blk.insts.len() && slots<128 {
                    let used=u128::MAX >> (128-blk.insts.len().min(128));
                    self.cpu.skipped | (used & (u128::MAX<<slots))
                }else{self.cpu.skipped};
                self.mem.complete_block(_idx,skipped,&self.hle.heap);
                self.mem.scan_edge(blk,next|u32::from(self.cpu.thumb),self.cpu.r[0]);
            }`);
    swap('self.icount += blk.insts.len() as u64;','self.icount += slots as u64;');
    // Low memory is not executable. Otherwise a null branch can run through
    // zero-filled memory into the first JNIEnv thunk and appear to return.
    // A short Thumb instruction fits at the last halfword. A wide prefix
    // there must never use a second halfword from masked address zero.
    swap('impl Emu {',`impl Emu {
    fn fetch_error(&self)->Option<&'static str> {
        let pc=self.cpu.pc;
        let top=crate::mem::GUEST_SIZE as u32;
        let thumb=self.cpu.thumb;
        if pc>top-4 && !(thumb && pc==top-2 && self.mem.r16(pc)>>11 < 0b11101) {
            return Some("instruction fetch outside guest memory");
        }
        if pc & (if thumb {1}else{3}) != 0 {
            return Some("unaligned guest instruction address");
        }
        None
    }`);
    swap('            let pc = self.cpu.pc;',`            let pc = self.cpu.pc;
            if pc < THUNK_BASE {
                return Stop::Fault(format!("guest PC below code range: null={} at dispatch",pc==0));
            }
            if let Some(reason)=self.fetch_error() {return Stop::Fault(reason.into());}`);
    const fault='                return Stop::Fault(format!("{} at {:08x} ({})", f, next, s));\n            }';
    const faultStart='            if let Some(f) = self.cpu.fault.take() {';
    swap(faultStart,faultStart+`
                #[cfg(any(compat_probe,compat_test))]
                let f=if let Some((address,width,site))=self.cpu.heap_read.take() {
                    let state=self.hle.heap.field_state(address,width);
                    if let Some((activity,frame))=self.hle.heap.field_epoch(address,width) {
                        let mut msg=format!("{f} parent_field={state} allocated_activity={activity} allocated_frame={frame}");
                        if self.mem.watching() {
                            let (history,kind)=self.mem.write_summary(address,width);
                            msg.push_str(&format!(" field_writes={history} write_kind={kind}"));
                            if matches!(history,"nonzero"|"zero-only") {
                                if let Some((source,block))=self.mem.last_store(address,width) {
                                    msg.push_str(&format!(" store_match=exact store_source={source} store_block={block}"));
                                    if let Some(info)=self.mem.incoming_store(address,width){
                                        let crate::mem::Origin{via,upstream:origin,chain,stack_write:slot,saved_source,..}=&info.origin;
                                        let edge=info.edge;
                                        msg.push_str(&format!(" via={via} incoming={edge} prior_source={origin} chain_source={chain}"));
                                        if let Some(state)=slot {msg.push_str(&format!(" stack_write={state}"))}
                                        if let Some(state)=saved_source {msg.push_str(&format!(" saved_source={state}"))}
                                    }
                                    if let Some(path)=self.mem.zero_path(address,width) {
                                        msg.push_str(&format!(" zero_predicate={} zero_skipped={} zero_incoming={}",path.predicate,path.skipped,path.incoming));
                                        if let Some(g)=&path.guard {
                                            msg.push_str(&format!(" zero_test={} zero_flags={} zero_operand={} zero_sibling={}",g.test,g.flags,g.operand,g.sibling));
                                            if let Some(src)=g.upstream {msg.push_str(&format!(" zero_operand_source={src}"))}
                                            if let Some(crate::mem::OperandAlu{op,pred,edge,path})=&g.alu {
                                                msg.push_str(&format!(" operand_alu={op} operand_predicate={pred} operand_incoming={edge}"));
                                                msg.push_str(&format!(" path_branch={} path_test={} path_repeat={} path_flags={} path_left={} path_right={} path_incoming={}",
                                                    path.branch,path.check.test,path.repeat,path.check.flags,path.check.left,path.check.right,path.incoming));
                                                if let Some(c)=&path.inner {
                                                    msg.push_str(&format!(" inner_test={} inner_flags={} inner_left={} inner_right={}",c.test,c.flags,c.left,c.right));
                                                    msg.push_str(&format!(" inner_outcomes={}",c.outcomes));
                                                    if let Some((area,mode))=c.read {
                                                        msg.push_str(&format!(" inner_area={area} inner_mode={mode}"));
                                                    }
                                                    if let Some(field @ crate::mem::IndexedField{state,born,writes,..})=c.field {
                                                        msg.push_str(&format!(" inner_field={state}"));
                                                        if let Some((a,f))=born {
                                                            msg.push_str(&format!(" inner_activity={a} inner_frame={f}"));
                                                            if let Some(facts)=writes {
                                                                let (state,kind)=facts.summary("inner_");
                                                                msg.push_str(&format!(" inner_writes={state} inner_kind={kind}"));
                                                                if let Some(run)=&c.run {
                                                                    msg.push_str(&format!(" indexed_samples={} zero_only={} ever_nonzero={} step={} coverage={}",
                                                                        run.samples,run.zeros,run.nonzero,run.step,run.coverage));
                                                                    if run.coverage=="full-stride" {
                                                                        let gaps=self.mem.gap_history(&self.hle.heap,field,run);
                                                                        msg.push_str(&format!(" gaps_at_fault={gaps}"));
                                                                    }
                                                                    msg.push_str(&self.mem.visit_summary(field,run));
                                                                    msg.push_str(&self.mem.payload_history(&self.hle.heap,field));
                                                                    msg.push_str(&self.mem.reference_summary(&self.hle.heap,field,&run.base,run.samples));
                                                                    msg.push_str(&self.mem.scan_summary(&self.hle.heap,field,run,address,width));
                                                                    if let Some(intervals)=self.mem.visit_intervals(address,width,field,run) {
                                                                        msg.push_str(&intervals);
                                                                    }else{msg.push_str(" site_intervals=unknown")}
                                                                    if let Some(prior)=g.prior {
                                                                        msg.push_str(&format!(" prior_zero_stores={} prior_draws={} prior_init={}",
                                                                            prior.count,(prior.earlier_frames>>1).count_ones(),prior.earlier_frames&1!=0));
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    msg.push_str(&self.mem.use_summary(address,width,site));
                                    if let Some(info)=self.mem.incoming_store(address,width).filter(|v|v.origin.pair.is_some()) {
                                        msg.push_str(&format!(" copy_stack={} paired_slots={}",info.origin.copy_status,info.origin.pair_count));
                                        if let Some(copy)=info.origin.copy {msg.push_str(&format!(" nested_calls={}",copy.nested))}
                                        let [moves,blocks,calls,returns,gap]=info.origin.trace_counts;
                                        msg.push_str(&format!(" copy_trace={} trace_moves={moves} trace_blocks={blocks} trace_calls={calls} trace_returns={returns} before_save_call={gap}",info.origin.trace_status));
                                    }
                                }else{
                                    msg.push_str(" store_match=unconfirmed");
                                }
                            }
                        }
                        msg
                    }else{
                        format!("{f} parent_field={state}")
                    }
                }else{f};`);
    swap(fault,fault+`
            if next < THUNK_BASE {
                use crate::cpu::inst::Inst;
                // r15 holds the PC of the executed instruction plus the
                // architecture's pipeline offset, even on a conditional exit.
                let at=self.cpu.r[15].wrapping_sub(if blk.arm {8}else{4});
                let branch=match blk.insts.iter().find(|d|d.pc==at).map(|d|d.inst) {
                    Some(Inst::BlxReg{..})=>"indirect call",
                    Some(Inst::Bx{rm:14})=>"branch via link register",
                    Some(Inst::Bx{..})=>"indirect branch",
                    Some(Inst::Ldm{rn:13,..})=>"stack restore",
                    Some(Inst::Ldm{..})=>"multiple load",
                    Some(Inst::Alu{..})=>"ALU write to PC",
                    Some(Inst::Bl{..}|Inst::BlxImm{..}|Inst::B{..})=>"direct branch",
                    _=>"other block exit",
                };
                let isa=if blk.arm {"ARM"}else{"Thumb"};
                return Stop::Fault(format!("guest PC below code range: null={} after {isa} {branch}",next==0));
            }
            if let Some(reason)=self.fetch_error() {return Stop::Fault(reason.into());}`);
    const backtrace='    pub fn backtrace(&self) -> String {';
    swap(backtrace,backtrace+'\n        if self.cpu.pc < THUNK_BASE || self.fetch_error().is_some() {return "invalid guest PC (register dump omitted)".into()}');
    swap('        for i in 0..512 {','        for i in 0..((crate::mem::GUEST_SIZE as u32).saturating_sub(sp)/4).min(512) {');
    swap('pub mod game;','pub mod direct;\npub mod bundle;\npub mod storage;\npub mod activity;\n#[cfg(compat_test)] mod smoke;');
    swap('pub mod wasm;', 'mod probe;\n#[cfg(any(compat_probe,compat_test,art_loader))] mod pcm;');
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
    // HLE and return sentinels remain dispatchable with no guest budget.
    // Stop before the instruction probes or cache for an empty CPU slice.
    cut('            if pc == self.character_move_pc','            for p in self.probes',
        '            if self.icount-start>=budget {return Stop::Budget;}\n');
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
// A budget stop is a scheduling opportunity, not necessarily a context
// switch. Consume the continuation only once, on this CPU and desktop JIT.
edit('bridge.rs',(swap)=>{
    const run='fn rd_run(cpu:*mut c_void,s:*mut Regs,ticks:u32)->i32;';
    swap(run,run+'\n    #[cfg(any(compat_test,art_jit))]\n    fn rd_compat_resume(cpu:*mut c_void,s:*mut Regs,ticks:u32)->i32;');
    swap('    let rc=unsafe{rd_run(raw,&mut s,budget.min(4096) as u32)};',`    let ticks=budget.min(4096) as u32;
    #[cfg(any(compat_test,art_jit))]
    let rc=unsafe {
        if std::mem::take(&mut c.jit_resume) {rd_compat_resume(raw,&mut s,ticks)}
        else {rd_run(raw,&mut s,ticks)}
    };
    #[cfg(not(any(compat_test,art_jit)))]
    let rc=unsafe{rd_run(raw,&mut s,ticks)};`);
    swap('1 if used>0=>engine.slices+=1,',`1 if used>0=>{
            #[cfg(any(compat_test,art_jit))]
            { c.jit_resume=s.r[15]>=LIB_BASE; }
            engine.slices+=1;
        },`);
});
// The shared preview object has no exclusive monitor. Build a private
// bridge from the same sources and headers for the desktop compatibility test.
fs.copyFileSync('native/rd/cpu.cpp',path.join(src,'compat_cpu.cpp'));
edit('compat_cpu.cpp',(swap)=>{
    swap('        cfg.code_cache_size=cacheMiB*1024*1024;',`#ifdef RD_ARM64_BANKS
        if(!valid) cacheMiB=192;
#endif
        cfg.code_cache_size=cacheMiB*1024*1024;`);
    swap('int rd_run(rd_cpu* c,rd_state* s,uint32_t ticks){','static int compat_step(rd_cpu* c,rd_state* s,uint32_t ticks,bool resume){');
    swap('        j.Reset();',`        if (!resume || c->result!=RD_BUDGET || j.Regs()[15]!=s->r[15] || (j.Cpsr()&32)!=(s->cpsr&32)) {
            j.Reset();
            c->monitor.ClearProcessor(0);
        }`);
    swap('void rd_destroy(rd_cpu* cpu){',`int rd_run(rd_cpu* c,rd_state* s,uint32_t ticks){return compat_step(c,s,ticks,false);}
extern "C" int rd_compat_resume(rd_cpu* c,rd_state* s,uint32_t ticks){return compat_step(c,s,ticks,true);}
void rd_destroy(rd_cpu* cpu){`);
    swap('using namespace Dynarmic;','#include <dynarmic/interface/exclusive_monitor.h>\nusing namespace Dynarmic;');
    swap('    std::unique_ptr<A32::Jit> jit;',`    ExclusiveMonitor monitor{1};
    std::unique_ptr<A32::Jit> jit;`);
    swap('        cfg.callbacks=this;', '        cfg.callbacks=this;\n        cfg.global_monitor=&monitor;');
    // A single CPU executes one guest thread at a time. Dynarmic calls
    // the conditional write under the monitor lock.
    const methods=[8,16,32,64].map(n=>
        `    bool MemoryWriteExclusive${n}(uint32_t a,uint${n}_t v,uint${n}_t old) override{return conditional_write(a,v,old);}`);
    const fallback='    void InterpreterFallback(';
    swap(fallback,`    template<class T> bool conditional_write(uint32_t a,T v,T old){
        if(a<0x10000 || a%sizeof(T) || !allowed(a,sizeof(T))){halt(RD_FAULT);return false;}
        if(read<T>(a)!=old)return false;
        write(a,v);
        return true;
    }
${methods.join('\n')}
${fallback}`);
});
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
    swap('pub enum Inst {','pub enum Inst {\n    Neon(super::neon::Op),\n    Swp { byte:bool, rd:u8, rm:u8, rn:u8 },');
});
edit('cpu/mod.rs',(swap,cut)=>{
    swap('pub mod arm;', 'pub mod arm;\npub mod neon;\nmod exclusive;');
    swap('pub excl: u32,','excl: Option<exclusive::Reservation>,\n    #[cfg(any(compat_test,art_jit))] pub(crate) jit_resume: bool,');
    swap('const NO_EXCL: u32 = 0xffff_ffff;', '');
    swap('excl: NO_EXCL,','excl: None,\n            #[cfg(any(compat_test,art_jit))] jit_resume: false,');
    const beforeLoad=(match,address,len)=>swap(match,
        `#[cfg(compat_probe)]\n                crate::probe::field_window::data_load(${address},${len});\n                ${match}`);
    // Central scalar load covers LDR (including PC), LDREX and SWP. SWP
    // must be observed before its write retires a pending watch.
    const scalarLoad='fn load(mem: &Memory, sz: Sz, a: u32) -> u32 {';
    swap(scalarLoad,scalarLoad+`
        #[cfg(compat_probe)]
        crate::probe::field_window::data_load(a,scalar_width(sz));`);
    // Check the effective guest address, before any data observation,
    // register writeback or PC mode change. Low PC faults still need the
    // existing source diagnostics. Scalar accesses can be unaligned.
    const guardScalar=(address,len)=>`
                if !guest_memory_span(${address},${len}) {
                    self.fault=Some("scalar transfer outside guest memory".into());
                    return Some(d.pc);
                }`;
    for(const op of ['Ld','St']){
        const head='Inst::'+op+' { sz, rt, a } => {\n                let (addr, wb) = self.addr(&a);';
        swap(head,head+guardScalar('addr','scalar_width(sz)'));
    }
    beforeLoad('let v1 = mem.r32(addr);','addr',8);
    swap('let off = if half { mem.r16(base.wrapping_add(idx * 2)) as u32 } else { mem.r8(base.wrapping_add(idx)) as u32 };',
        `let width=if half {2}else{1};
                let addr=base.wrapping_add(idx.wrapping_mul(width));${guardScalar('addr','width')}
                #[cfg(compat_probe)]
                crate::probe::field_window::data_load(addr,width);
                let off=if half {mem.r16(addr) as u32}else{mem.r8(addr) as u32};`);
    const single='let (addr, _) = self.addr(&a);';
    swap(single,single+`
                let bytes=if dbl {8} else {4};
                if !guest_data_span(addr,bytes) {
                    self.fault=Some("VFP transfer outside guest data range".into());
                    return Some(d.pc);
                }
                #[cfg(compat_probe)]
                if load {crate::probe::field_window::data_load(addr,bytes);}`);
    const multiple='let mut a = if db { base.wrapping_sub(total) } else { base };';
    swap(multiple,multiple+`
                if !guest_data_span(a,total) {
                    self.fault=Some("VFP transfer outside guest data range".into());
                    return Some(d.pc);
                }
                #[cfg(compat_probe)]
                if load {crate::probe::field_window::data_load(a,total);}`);
    swap('let reg = vd.wrapping_add(i);','let reg = vd + i;');
    swap('self.set_d_bits(reg & 31, v);','self.set_d_bits(reg, v);');
    swap('mem.w64(a, self.d_bits(reg & 31));','mem.w64(a, self.d_bits(reg));');
    swap('self.s[(reg & 63) as usize] = mem.r32(a);','self.s[reg as usize] = mem.r32(a);');
    swap('mem.w32(a, self.s[(reg & 63) as usize]);','mem.w32(a, self.s[reg as usize]);');
    swap('            Inst::Invalid(w) => {',`            Inst::Neon(op) => {
                if let Err(reason)=op.execute(self,mem) {
                    self.fault=Some(reason.into());
                    return Some(d.pc);
                }
            }
            Inst::Invalid(w) => {`);
    swap('                        let v = mem.r32(a);\n                        if i == 15 {',`                        let v = mem.r32(a);
                        #[cfg(compat_probe)]
                        crate::probe::field_window::data_load(a,4);
                        #[cfg(any(compat_probe,compat_test))]
                        if i!=15 && rn!=13 && mem.watching() {
                            mem.note_reference(_index,i as u8,a,v,0);
                        }
                        if i == 15 {`);
    const ldm='                let mut newpc = None;';
    swap(ldm,`                #[cfg(any(compat_probe,compat_test))]
                if rn==13 {mem.note_stack_read(a,list,!db && !shifted,wb);}
${ldm}`);
    const afterStm='                if wb {\n                    self.r[rn as usize] = if db { base.wrapping_sub(cnt * 4) } else { base.wrapping_add(cnt * 4) };';
    swap(afterStm,`                #[cfg(any(compat_probe,compat_test))]
                if rn==13 && wb && db && !shifted {
                    mem.note_stack_save(base.wrapping_sub(cnt*4),list,
                        ||blk.insts.iter().position(|x|x.pc==d.pc).unwrap_or(usize::MAX));
                }
${afterStm}`);
    const get='    pub fn get(&mut self, mem: &Memory, pc: u32, thumb: bool) -> &Block {';
    swap(get,get+`
        self.with_blocks(mem,pc,thumb).1
    }
    pub(crate) fn with_blocks(&mut self,mem:&Memory,pc:u32,thumb:bool)
        -> (usize,&Block,&[Block]) {`);
    swap('        &self.blocks[idx as usize]',
        '        (idx as usize,&self.blocks[idx as usize],&self.blocks)');
    swap('    fn exec(&mut self, mem: &mut Memory, d: &Decoded, arm: bool) -> Option<u32> {',
        `    fn exec(&mut self, mem: &mut Memory, d: &Decoded, blk:&Block, _prior:&[Block], _index:usize) -> Option<u32> {
        let arm=blk.arm;
        #[cfg(any(compat_probe,compat_test))]
        if mem.watching() {
            let kind=match d.inst {
                Inst::St{..}=>Some("str"),Inst::Strd{..}=>Some("strd"),Inst::Stm{..}=>Some("stm"),
                Inst::VMem{load:false,..}=>Some("vstr"),Inst::VMulti{load:false,..}=>Some("vstm"),
                Inst::Neon(neon::Op::Transfer{load:false,..})=>Some("vst1"),
                Inst::Swp{..}=>Some("swp"),Inst::Strex{..}|Inst::Strexd{..}=>Some("exclusive"),
                _=>None,
            };
            if let Some(k)=kind {mem.store_site(d.pc|u32::from(!arm),k)}
        }`);
    swap('impl Cpu {',`#[cfg(any(compat_probe,compat_test))]
include!("store_source.rs");
fn scalar_width(sz:Sz)->u32 {
    match sz {Sz::B|Sz::Sb=>1,Sz::H|Sz::Sh=>2,Sz::W=>4}
}
fn guest_memory_span(start:u32,len:u32)->bool {
    u64::from(start)+u64::from(len)<=crate::mem::GUEST_SIZE as u64
}
fn guest_data_span(start:u32,len:u32)->bool {
    start>=crate::mem::THUNK_BASE && guest_memory_span(start,len)
}
fn integer_transfer_range(start:u32,len:u32)->bool {
    len!=0 && start&3==0 && guest_data_span(start,len)
}
impl Cpu {`);
    const store='                Self::store(mem, sz, addr, v);';
    swap(store,`                #[cfg(any(compat_probe,compat_test))]
                let previous=std::mem::replace(&mut mem.store_origin,if arm {6}else{7});
${store}
                #[cfg(any(compat_probe,compat_test))]
                {
                    mem.store_origin=previous;
                    mem.label_store(d.pc | u32::from(!arm),|history,zero|store_source(blk,d,_prior,history,self.skipped,zero));
                }`);
    // Scratch guest offsets, never serialized. Only use reads proven to
    // belong to the current block and hand off one field on a fault.
    swap('pub struct Cpu {',`pub struct Cpu {
    #[cfg(any(compat_probe,compat_test))]
    pub(crate) skipped:u128,
    #[cfg(any(compat_probe,compat_test))]
    last_reads:[[u32;2];16],
    #[cfg(any(compat_probe,compat_test))]
    pub(crate) heap_read:Option<(u32,u32,u32)>,`);
    swap('            fault: None,',`            fault: None,
            #[cfg(any(compat_probe,compat_test))]
            skipped:0,
            #[cfg(any(compat_probe,compat_test))]
            last_reads:[[0;2];16],
            #[cfg(any(compat_probe,compat_test))]
            heap_read:None,`);
    const begin='    pub fn exec_block(&mut self, mem: &mut Memory, blk: &Block) -> u32 {';
    swap(begin,begin+`
        self.exec_with_prior(mem,blk,&[])
    }
    pub(crate) fn exec_with_prior(&mut self,mem:&mut Memory,blk:&Block,prior:&[Block])->u32 {
        #[cfg(any(compat_probe,compat_test))]
        {
            self.heap_read=None;
            self.skipped=0;
            mem.begin_write_block();
        }`);
    // Track skips where the CPU tests the condition. Re-evaluating with the
    // flags at a later store would be wrong if intervening code changed them.
    swap(`        for d in blk.insts.iter() {
            if d.cond != COND_AL && !self.cond(d.cond) {
                continue;`,`        for (_i,d) in blk.insts.iter().enumerate() {
            if d.cond != COND_AL && !self.cond(d.cond) {
                #[cfg(any(compat_probe,compat_test))]
                if _i<128 {self.skipped|=1u128<<_i;}
                continue;`);
    // Only examine the current decoded block on failure. Classify a proven
    // producer, never infer through conditional instructions or side effects.
    const exec='            if let Some(next) = self.exec(mem, d, blk.arm) {';
    swap(exec,exec.replace('self.exec(mem, d, blk.arm)','self.exec(mem, d, blk, prior, _i)')+`
                #[cfg(any(compat_probe,compat_test))]
                mem.write_edge(||if self.fault.is_some() {"other"} else {transfer_source(blk,d)});
                if next < crate::mem::THUNK_BASE {
                    if let (Some(message),Inst::Ld{rt:15,a,..})=(&mut self.fault,d.inst) {
                        message.push_str(" base_from=");
                        let (from,producer)=base_origin(blk,d,a);
                        message.push_str(from);
                        if let Some(prev)=producer {
                            if let Inst::Ld{rt:dest,a,..}=prev.inst {
                                let (parent,ancestor)=base_origin(blk,prev,a);
                                #[cfg(any(compat_probe,compat_test))]
                                {
                                    message.push_str(" base_source=");
                                    message.push_str(AREAS[load_area(self.last_reads[dest as usize][0]) as usize]);
                                }
                                message.push_str(" parent_from=");
                                message.push_str(parent);
                                #[cfg(any(compat_probe,compat_test))]
                                if let Some((Inst::Ld{sz,..},site))=ancestor.map(|x|(x.inst,x.pc|u32::from(!blk.arm))) {
                                    let address=self.last_reads[dest as usize][1];
                                    message.push_str(" parent_source=");
                                    message.push_str(AREAS[load_area(address) as usize]);
                                    if (crate::mem::HEAP_BASE..crate::mem::HEAP_END).contains(&address) {
                                        let width=match sz {Sz::B|Sz::Sb=>1,Sz::H|Sz::Sh=>2,Sz::W=>4};
                                        self.heap_read=Some((address,width,site));
                                    }
                                }
                                #[cfg(not(any(compat_probe,compat_test)))]
                                let _=(dest,ancestor);
                            }
                        }
                    }
                }`);
    swap('        blk.end\n    }',`        #[cfg(any(compat_probe,compat_test))]
        mem.write_edge(||"fallthrough");
        blk.end
    }`);
    const cache='/// Decoded-block cache keyed by (pc, mode).';
    swap(cache,`const AREAS:[&str;8]=["zero","low","reserved","image","static","heap","stack","outside"];
fn load_area(addr:u32)->u8 {
    use crate::mem::*;
    match addr {
        0=>0, 1..THUNK_BASE=>1, THUNK_BASE..LIB_BASE=>2,
        LIB_BASE..STATIC_BASE=>3, STATIC_BASE..HEAP_BASE=>4,
        HEAP_BASE..STACK_BASE=>5, STACK_BASE..STACK_END=>6,
        _=>7,
    }
}
fn base_origin<'a>(blk:&'a Block,d:&Decoded,a:Addr)->(&'static str,Option<&'a Decoded>) {
    let base=match a {
        Addr::Lit(_)=>return ("literal",None),
        Addr::Imm{rn,..}|Addr::Reg{rn,..}=>rn,
    };
    if base==15 {return ("pc",None)}
    let Some(pos)=blk.insts.iter().position(|x|x.pc==d.pc) else{return ("unknown",None)};
    for prev in blk.insts[..pos].iter().rev() {
        if prev.cond!=COND_AL {return ("unknown",None)}
        match prev.inst {
            Inst::Nop=>(),
            Inst::Ld{rt,a,..}=>{
                if rt==base {
                    let kind=match a {
                        Addr::Imm{rn:13,..}=>"stack-load",
                        Addr::Imm{pre:false,..}|Addr::Reg{pre:false,..}=>"post-load",
                        Addr::Imm{off:0,..}=>"load-at-base",
                        Addr::Imm{..}=>"offset-load",
                        Addr::Reg{..}=>"indexed-load",
                        Addr::Lit(_)=>"literal-load",
                    };
                    return (kind,Some(prev))
                }
                if matches!(a,Addr::Imm{rn,wb:true,..}|Addr::Reg{rn,wb:true,..} if rn==base){
                    return ("writeback",None)
                }
            }
            Inst::Alu{op:Alu::Cmp|Alu::Cmn|Alu::Tst|Alu::Teq,..}=>(),
            Inst::Alu{rd,..}=>if rd==base{return ("alu",None)},
            _=>return ("unknown",None),
        }
    }
    ("block-entry",None)
}

${cache}`);
    // Capture the address category before losing the load effective address.
    // Only code targets are checked. Reading low data addresses is unchanged.
    const loadWriteback=`                if let Some((rn, nv)) = wb {
                    self.r[rn as usize] = nv;
                }`;
    swap(loadWriteback+'\n                if rt == 15 {\n                    return Some(self.bx_write(v));\n                }',
        `                if rt == 15 {
                    let next=self.bx_write(v);
                    if next < crate::mem::THUNK_BASE {
                        // Inspect the original base, before pre/post-index writeback.
                        let (mode,base_zero)=match a {
                            Addr::Imm{rn,pre,..}=>(if pre {"imm-pre"}else{"imm-post"},self.r[rn as usize]==0),
                            Addr::Reg{rn,pre,..}=>(if pre {"reg-pre"}else{"reg-post"},self.r[rn as usize]==0),
                            Addr::Lit(_)=>("literal",false),
                        };
                        let area=AREAS[load_area(addr).max(1) as usize];
                        let isa=if arm {"ARM"}else{"Thumb"};
                        self.fault=Some(format!("guest PC below code range: null={} after {isa} load into PC source={area} zero_word={} mode={mode} base_zero={base_zero} address_zero={}",next==0,v==0,addr==0));
                    }
                    if let Some((rn,nv))=wb {self.r[rn as usize]=nv}
                    return Some(next);
                }
                #[cfg(any(compat_probe,compat_test))]
                {
                    let parent=match a {
                        Addr::Imm{rn,..}|Addr::Reg{rn,..}=>self.last_reads[rn as usize][0],
                        Addr::Lit(_)=>0,
                    };
                    self.last_reads[rt as usize]=[addr,parent];
                    let word=matches!((a,sz),(Addr::Reg{pre:true,..},Sz::W)).then_some(addr);
                    mem.note_read_region(_index,load_area(addr),word,d.pc | u32::from(!arm));
                    if matches!(sz,Sz::W) && mem.watching() {
                        let equal=match a {
                            Addr::Reg{rn,rm,pre:true,..}=>u8::from(self.r[rn as usize]==addr)
                                | (u8::from(self.r[rm as usize]==addr)<<1),
                            _=>0,
                        };
                        mem.note_reference(_index,rt,addr,v,equal);
                    }
                    let width=match sz {Sz::B|Sz::Sb=>1,Sz::H|Sz::Sh=>2,Sz::W=>4};
                    mem.note_heap_load(addr,width,d.pc | u32::from(!arm),v==0);
                }
${loadWriteback}`);
    swap('Addr::Reg { rn, rm, sh, add, pre, wb }','Addr::Reg { rn, rm, kind, sh, add, pre, wb }');
    swap('let off = self.r[rm as usize] << sh;',
         'let off = shift_c(self.r[rm as usize],kind,sh as u32,self.c).0;');
    cut('            Inst::Ldrex { sz, rt, rn, off } => {','            Inst::B { target } =>',`            Inst::Swp { byte, rd, rm, rn } => {
                // Cooperative scheduling only switches between guest instructions.
                let a=self.r[rn as usize];
                if !byte && a%4!=0 {
                    self.fault=Some("unaligned SWP".into());
                    return Some(d.pc);
                }
                let sz=if byte {Sz::B}else{Sz::W};${guardScalar('a','scalar_width(sz)')}
                let prior=Self::load(mem,sz,a);
                Self::store(mem,sz,a,self.r[rm as usize]);
                self.r[rd as usize]=prior;
                self.clear_exclusive();
            }
            Inst::Ldrex{..}|Inst::Strex{..}|Inst::Ldrexd{..}|Inst::Strexd{..} => {
                if let Err(reason)=exclusive::execute(self,mem,d.inst) {
                    self.fault=Some(reason.into());
                    return Some(d.pc);
                }
            }
            Inst::Clrex => self.clear_exclusive(),
`);
    swap('self.excl = NO_EXCL;', 'self.excl = None;\n        #[cfg(any(compat_test,art_jit))] { self.jit_resume=false; }');
    // Check the actual transfer, not the base or the writeback target.
    // Memory's individual word operations mask addresses, so validation
    // after the first word can both alias low memory and leave partial state.
    const guardInteger=(addr,len)=>`
                if !integer_transfer_range(${addr},${len}) {
                    self.fault=Some("invalid integer transfer range".into());
                    return Some(d.pc);
                }`;
    for(const op of ['Ldrd','Strd']){
        const head='Inst::'+op+' { rt, rt2, a } => {\n                let (addr, wb) = self.addr(&a);';
        swap(head,head+guardInteger('addr','8'));
    }
    for(const op of ['Ldm','Stm']){
        const head='Inst::'+op+' { rn, list, wb, db, shifted } => {\n'+
            '                let cnt = list.count_ones();\n                let base = self.r[rn as usize];\n'+
            '                let mut a = if db { base.wrapping_sub(cnt * 4) } else { base };';
        swap(head,head+'\n                if shifted { a = a.wrapping_add(4); }'+guardInteger('a','cnt * 4'));
    }
});
edit('cpu/thumb.rs',(swap)=>{
    // The high nibble of the second halfword is fixed for division,
    // unlike the destination pair in the adjacent long-multiply forms.
    swap(`        (1, 15) => Div { signed: true, rd: hi, rn, rm },
        (3, 15) => Div { signed: false, rd: hi, rn, rm },`,
        `        (1 | 3, 15) if lo==15 && ![hi,rn,rm].contains(&15) =>
            Div { signed:op1==1, rd:hi, rn, rm },`);
    // IT is represented in the predicates of its slots, never carried in
    // the cache key. A skipped trap must not split the group. A taken one
    // still exits from its own PC in Cpu::exec.
    swap('        if ends_block(&inst) || (insts.len() >= max && it.is_none()) {',
        `        let trap=matches!(inst,Inst::Invalid(_)|Inst::Udf(_)|Inst::Svc(_)|Inst::Bkpt(_));
        if (ends_block(&inst) && !(trap && it.is_some())) || (insts.len()>=max && it.is_none()) {`);
    swap('                it = Some((fc, mask));',`                if in_it || fc==15 {
                    insts.push(Decoded{inst:Inst::Invalid(hw1 as u32),cond:COND_AL,pc});
                    pc+=size;
                    break;
                }
                it = Some((fc, mask));`);
    swap('        let hw1 = fetch(pc);\n        let hw2 = fetch(pc + 2);',`        let top=crate::mem::GUEST_SIZE as u32;
        if pc>top-2 {break;}
        let hw1=fetch(pc);
        let hw2=if hw1>>11 >= 0b11101 {
            if pc>top-4 {break;}
            fetch(pc+2)
        } else {0};`);
    swap('decode_dual_excl(h1, h2, pc)','super::exclusive::thumb(decode_dual_excl(h1, h2, pc),h1<<16|h2)');
    // Shared VFP decoder for both ISAs. S0..S31 and D0..D31 are
    // independently numbered. Reject unsupported legacy FLDMX/FSTMX.
    swap('            let n = if dbl { cnt / 2 } else { cnt };',`            if cnt==0 || rn==15 || (dbl && (cnt%2!=0 || cnt>32)) {return Invalid(w);}
            let n = if dbl { cnt / 2 } else { cnt };
            if n > 32-vd {return Invalid(w);}`);
    swap('                let rt2 = vn4 as u8;',`                let rt2 = vn4 as u8;
                if w & 0xd0 != 0x10 || rt==15 || rt2==15 || (to_core && rt==rt2) || (!dbl && vm==31) {
                    return Invalid(w);
                }`);
    const wide='fn decode32(h1: u32, h2: u32, pc: u32) -> Inst {';
    swap(wide,wide+'\n    if let Some(op)=super::neon::thumb(h1 << 16 | h2) {return op;}');
    swap('Addr::Reg { rn: rn3, rm, sh:', 'Addr::Reg { rn: rn3, rm, kind:Sh::Lsl, sh:');
    swap('Addr::Reg { rn, rm: (h2 & 0xf) as u8, sh:', 'Addr::Reg { rn, rm: (h2 & 0xf) as u8, kind:Sh::Lsl, sh:');
});
edit('cpu/arm.rs',(swap,cut)=>{
    swap('        let w = fetch(pc);','        if pc>crate::mem::GUEST_SIZE as u32-4 {break;}\n        let w = fetch(pc);');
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
    swap('    let rn = bits(w, 19, 16) as u8;',`    // Never reinterpret unsupported Advanced SIMD as scalar ALU/load/store.
    if w == 0xf57f_f01f {return Clrex;}
    // A32 DSB/DMB, including the DMB ISH emitted by NDK acquire/release.
    // Cooperative VCPUs share one ordered interpreter with synchronous
    // memory accesses. No outstanding writes or per-core buffers to drain.
    if matches!(w & 0xffff_fff0, 0xf57f_f040 | 0xf57f_f050) {return Nop;}
    if w >> 28 == 15 && bits(w, 27, 25) != 0b101 {
        return super::neon::decode(w).map(Neon).unwrap_or(Invalid(w));
    }
    if w & 0x0f80_0ff0 == 0x0180_0f90 {return super::exclusive::arm(w);}
    // A32 SDIV/UDIV place the destination at bits 19..16 and the two
    // source registers at 3..0 and 11..8. Leave condition handling intact.
    if w & 0x0fd0_f0f0 == 0x0710_f010 {
        let (rd,rn,rm)=(bits(w,19,16) as u8,(w&15) as u8,bits(w,11,8) as u8);
        if [rd,rn,rm].contains(&15) {return Invalid(w);}
        return Div {signed:bits(w,21,21)==0,rd,rn,rm};
    }
    // VFP uses the same encoding in A32 and Thumb-2. The shared decoder
    // adds 4 for a literal address; A32 observes the current PC plus 8.
    if matches!(bits(w,27,24),12..=14) && matches!(bits(w,11,8),10|11) {
        return super::thumb::decode_vfp(w,pc.wrapping_add(4));
    }
    let rn = bits(w, 19, 16) as u8;`);
    swap('    match bits(w, 27, 25) {',`    // A32 byte/bit reversal uses the shared execution semantics.
    let reversal = w & 0x0fff_0ff0;
    if matches!(reversal, 0x06bf_0f30 | 0x06bf_0fb0 | 0x06ff_0f30 | 0x06ff_0fb0) {
        let rm = (w & 15) as u8;
        if rd == 15 || rm == 15 { return Invalid(w); }
        return match reversal {
            0x06bf_0f30 => Rev {rd,rm},
            0x06bf_0fb0 => Rev16 {rd,rm},
            0x06ff_0f30 => Rbit {rd,rm},
            _ => Revsh {rd,rm},
        };
    }
    match bits(w, 27, 25) {`);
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
    const cfg='#[cfg(any(compat_probe,compat_test))]';
    // Internal value comparison, not a guest load or a borrowed range.
    swap('impl Memory {',`impl Memory {
    pub(crate) fn exclusive_matches(&self, addr:u32, expected:&[u8]) -> bool {
        self.buf.get(addr as usize..).is_some_and(|rest|rest.starts_with(expected))
    }`);
    swap('pub struct Memory {',`${cfg}
include!("heap_writes.rs");
pub struct Memory {
    ${cfg}
    writes:Option<WriteTrace>,
    ${cfg}
    pub(crate) store_origin:u16,`);
    swap('Memory { buf: vec![0u8; GUEST_SIZE] }',`Memory { buf: vec![0u8; GUEST_SIZE],
            ${cfg}
            writes:None,
            ${cfg}
            store_origin:0,
        }`);
    // Record a write only once, after its final bytes are present. Split
    // stores crossing the mapped range already fall back to smaller stores.
    const byte='        unsafe { *self.buf.get_unchecked_mut((a & GUEST_MASK) as usize) = v }';
    swap(byte,byte+`
        ${cfg}
        self.note_write((a&GUEST_MASK) as usize,1,STORE);`);
    for(const width of [16,32]){
        const store='            unsafe { (self.buf.as_mut_ptr().add(a as usize) as *mut u'+width+').write_unaligned(v) }';
        swap(store,store+'\n            '+cfg+'\n            self.note_write(a as usize,'+(width/8)+',STORE);');
    }
    const borrow='    pub fn slice_mut(&mut self, a: u32, len: usize) -> &mut [u8] {';
    swap(borrow,borrow+`
        ${cfg}
        self.note_write((a&GUEST_MASK) as usize,len,EXPOSED);
        self.writable(a,len)
    }
    fn writable(&mut self,a:u32,len:usize)->&mut [u8]{`);
    swap('        self.slice_mut(a, data.len()).copy_from_slice(data);',`        self.writable(a,data.len()).copy_from_slice(data);
        ${cfg}
        self.note_write((a&GUEST_MASK) as usize,data.len(),BYTES);`);
    swap('        for b in self.slice_mut(a, len) {\n            *b = v;\n        }',`        self.writable(a,len).fill(v);
        ${cfg}
        self.note_write((a&GUEST_MASK) as usize,len,FILL);`);
    swap('        if s + len > GUEST_SIZE || d + len > GUEST_SIZE {',
         '        if len > GUEST_SIZE-s || len > GUEST_SIZE-d {');
    const copy='        self.buf.copy_within(s..s + len, d);';
    for(const bits of [8,16,32]) {
        const read=`    pub fn r${bits}(&self, a: u32) -> u${bits} {`;
        swap(read,read+`
        #[cfg(compat_probe)]
        crate::probe::field_window::raw((a&GUEST_MASK) as usize,${bits/8},false);`);
    }
    swap(`        match self.buf[start..].iter().position(|&b| b == 0) {
            Some(n) => n,
            None => GUEST_SIZE - start,
        }`,`        let len=self.buf[start..].iter().position(|&b|b==0).unwrap_or(GUEST_SIZE-start);
        #[cfg(compat_probe)]
        crate::probe::field_window::raw(start,(len+1).min(GUEST_SIZE-start),true);
        len`);
    swap('    pub fn slice(&self, a: u32, len: usize) -> &[u8] {',`    pub fn slice(&self, a: u32, len: usize) -> &[u8] {
        #[cfg(compat_probe)]
        crate::probe::field_window::touch((a&GUEST_MASK) as usize,len,crate::probe::field_window::BORROW);`);
    swap(copy,`        #[cfg(compat_probe)]
        crate::probe::field_window::touch(s,len,crate::probe::field_window::COPY_SOURCE);
${copy}
        ${cfg}
        self.note_write(d,len,COPY);`);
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
fs.appendFileSync(path.join(src,'profile.rs'),'#[cfg(any(compat_probe,compat_test))]\ninclude!("probe_saves.rs");\n');
edit('profile.rs',(swap)=>{
    swap('b"RDMC2105\\x01"','b"RDCOMPAT\\x01"');
    swap('    let mut b = MAGIC.to_vec();',`    if files.len()>128 {return Err(io::Error::other("too many save files"));}
    let mut b = MAGIC.to_vec();`);
});
edit('platform.rs',(swap)=>{
    swap('pub trait Platform {',`pub trait Platform {
    #[cfg(any(compat_probe,compat_test))]
    fn advance_idle(&mut self,_deadline_ms:f64) {}
    fn storage_roots(&self) -> Option<(&str,&str)> { None }
    fn checkpoint(&mut self) -> Result<(),String> { Ok(()) }`);
});
// Instrument the actual stub body. Registry entries may have been
// superseded by a later compatibility implementation.
for(const file of ['hle/stdio.rs','hle/thread.rs','hle/libc.rs']){
    edit(file,(swap)=>{
        const stub='fn ret0(emu: &mut Emu) -> Flow {';
        swap(stub,stub+`
    #[cfg(compat_probe)]
    crate::probe::stub_event(emu);`);
    });
}
edit('hle/stdio.rs',(swap,cut)=>{
    cut('fn fscanf(emu: &mut Emu)',null,'include!("compat_scan.rs");\n');
    cut('fn fprintf(emu: &mut Emu)', 'include!("compat_scan.rs");');
    cut('pub fn pread_into(', 'fn set_errno_ret(', 'include!("compat_mapping.rs");\n\n');
    // A line interrupted by an I/O failure must not look like a successful
    // unterminated line at EOF. Preserve the sticky error in FILE as well.
    swap('        if emu.vfs_read(fd, tmp, 1) != 1 {',`        let got = emu.vfs_read(fd, tmp, 1);
        if got < 0 {
            finish_stdio(emu, fp, fd, got);
            emu.ret(0);
            return Flow::Ret;
        }
        if got == 0 {`);
    cut('fn stream_fd(emu:', 'fn sync_flags(emu:');
    cut('fn fclose(emu:', 'fn fseek(emu:', 'include!("compat_stdio.rs");\ninclude!("compat_read.rs");\ninclude!("compat_stream.rs");\n');
    cut('fn fseek(emu:', 'fn ftell(emu:',`fn seek_stream(emu: &mut Emu, fp: u32, off: i64, whence: u32) -> Flow {
    let result = match stream_fd(emu, fp) {
        Some(fd) => {
            let result = emu.vfs_seek(fd, off, whence);
            if result >= 0 { sync_flags(emu, fp, fd); }
            result
        }
        None => -9,
    };
    set_errno_ret(emu, result.min(0));
    Flow::Ret
}
fn fseek(emu: &mut Emu) -> Flow {
    let (fp, off, whence) = (emu.arg(0), emu.arg(1) as i32 as i64, emu.arg(2));
    seek_stream(emu, fp, off, whence)
}
`);
    cut('fn fsetpos(emu:', 'fn fflush(emu:',`fn fsetpos(emu: &mut Emu) -> Flow {
    let (fp, pos) = (emu.arg(0), emu.arg(1));
    let offset = emu.mem.r32(pos) as i32 as i64;
    seek_stream(emu, fp, offset, 0)
}
`);
    cut('fn fflush(emu:', 'fn feof(emu:');
    cut('fn write_stream(emu:', 'fn fputc(emu:');
    swap('    let r = emu.vfs_read(fd, tmp, 1);\n    sync_flags(emu, fp, fd);',
         '    let r = emu.vfs_read(fd, tmp, 1);\n    finish_stdio(emu, fp, fd, r);');
    swap('        emu.vfs_seek(fd, 0, 0);\n        sync_flags(emu, fp, fd);',`        emu.vfs_seek(fd, 0, 0);
        if let Some(f) = emu.hle.vfs.fds.get_mut(&fd) { f.err = false; }
        sync_flags(emu, fp, fd);`);
    // The guest uses signed descriptor arguments. Negative file numbers
    // cannot denote a socket, even when their unsigned representation is large.
    for (const op of [15,16,17]) {
        const route=`if emu.arg(0) >= 512 { return super::net::call(emu, ${op}); }`;
        swap(route,route.replace('emu.arg(0)','(emu.arg(0) as i32)'));
    }
    swap('    pub fn vfs_close(&mut self, fd: i32) -> i32 {',`    pub fn vfs_close(&mut self, fd: i32) -> i32 {
        if fd < 0 { return -9; }`);
    swap('                if f.refs == 0 {',`                if f.refs == 0 {
                    // Keep the FILE allocation reserved until fclose. A new
                    // file reusing this fd must not inherit the old stream.
                    for linked in self.hle.vfs.streams.values_mut() {
                        if *linked == fd { *linked = -1; }
                    }`);
    swap('        if let Some(v) = self.hle.vfs.size_cache.get(key) {',`        if let Some(v) = self.hle.vfs.size_cache.get(key) {
            #[cfg(any(compat_probe,compat_test))]
            crate::mem::mark_probe(|m|m.io.lookup(v.is_some(),false));`);
    swap('        let v = self.plat.file_size(key);',`        let v = self.plat.file_size(key);
        #[cfg(any(compat_probe,compat_test))]
        crate::mem::mark_probe(|m|m.io.lookup(v.is_some(),true));`);
    cut('    fn read_data(', '    fn evict_chunks(');
    swap('                let u = f.unget.take();',`                if len == 0 {return 0}
                let available = file_len(f).saturating_sub(f.pos).saturating_add(u64::from(f.unget.is_some()));
                let delivered = u64::from(len).min(available);
                if delivered != 0 && (buf == 0 || u64::from(buf) + delivered > crate::mem::GUEST_SIZE as u64) {
                    f.err = true;
                    super::libc::set_errno(self,14);
                    return -14
                }
                let u = f.unget.take();`);
    cut('        let mut tmp = vec![0u8; want];', '    pub fn vfs_write(',`        let expected = size.saturating_sub(pos).min(want as u64) as usize;
        let n = self.read_asset(&key, size, pos, buf + off, expected);
        #[cfg(any(compat_probe,compat_test))]
        crate::mem::mark_probe(|m|m.io.transfer(size,pos,want,n));
        #[cfg(compat_probe)]
        if want!=0 {crate::probe::field_window::logical(&key,pos,n as u32,&self.hle.heap,buf+off);}
        let f = self.hle.vfs.fds.get_mut(&fd).unwrap();
        f.pos = pos + n as u64;
        if n < expected {
            f.err = true;
            super::libc::set_errno(self,5);
            if n == 0 && off == 0 {return -5}
        } else if n < want {
            f.eof = true;
        }
        n as i64 + i64::from(off)
    }

`);
    swap('        Some(fd) => emu.vfs_seek(fd, 0, 1),',
         '        Some(fd) => emu.stream_position(fd).map(i64::from).unwrap_or(-1),');
    swap('            let r = emu.vfs_seek(fd, 0, 1);',
         '            let Some(r)=emu.stream_position(fd) else {emu.ret(u32::MAX);return Flow::Ret};');
    cut('pub const GAME_ROOT:', 'enum Backing');
    swap('enum Backing {','enum Backing {\n    Directory { mode:u32 },');
    swap('pub struct Vfs {','pub struct Vfs {\n    pub(crate) roots: crate::direct::Roots,');
    swap('            next_fd: 3,','            roots: Default::default(),\n            next_fd: 3,');
    swap('fn classify(path: &str)','fn classify(roots: &crate::direct::Roots, path: &str)');
    swap('path.strip_prefix(GAME_ROOT)','path.strip_prefix(roots.data.as_str())');
    swap('path.strip_prefix(APP_DIR)','path.strip_prefix(roots.app.as_str())');
    swap('let (is_data, key) = classify(&abs);','let (is_data, key) = classify(&self.hle.vfs.roots, &abs);');
    for(const arg of ['abs','a','b'])swap('classify(&'+arg+')','classify(&emu.hle.vfs.roots, &'+arg+')');
    swap('    if let Some(rest) = path.strip_prefix(roots.data.as_str()) {',`    if path == roots.data.trim_end_matches('/') {
        (true,String::new())
    } else if path == roots.app.trim_end_matches('/') {
        (false,"app/".into())
    } else if let Some(rest) = path.strip_prefix(roots.data.as_str()) {`);
    swap('    pub fn vfs_open(&mut self, path: &str, read: bool, write: bool, create: bool, trunc: bool, append: bool) -> i32 {',`    pub fn vfs_open(&mut self, path: &str, read: bool, write: bool, create: bool, trunc: bool, append: bool) -> i32 {
        self.open_virtual(path,FileMode{read,write,create,trunc,append,at_end:append,..Default::default()})
    }
    fn open_virtual(&mut self,path:&str,mode:FileMode)->i32 {
        let FileMode {read,write,append,..}=mode;
        if path.is_empty() {return -2}`);
    // Check descriptor capacity before a truncating open can change a live file.
    cut('        let saved = self.plat.save_load(&key);','        if self.hle.vfs.log_opens {\n            self.log(&format!("[vfs] open {} (r=',`        let Some(fd)=self.hle.vfs.available_fd() else{return -24};
        let backing = match self.open_backing(is_data,key,mode) {
            Ok(b)=>b,
            Err(e)=>return e,
        };
`);
    swap('        let fd = self.hle.vfs.next_fd;\n        self.hle.vfs.next_fd += 1;', '');
    swap('        if append {\n            f.pos = file_len(&f);',
         '        if mode.at_end {\n            f.pos = file_len(&f);');
    swap('    Mem { path: String, data: Vec<u8>, dirty: bool, persist: bool },',
         '    Mem { path: String, contents: SharedContents, persist: bool },');
    swap('                    Backing::Mem { data, .. } => {',`                    Backing::Mem { contents, .. } => {
                        let file = contents.lock();
                        let data = &file.bytes;`);
    swap('        Backing::Mem { data, .. } => data.len() as u64,',
         '        Backing::Mem { contents, .. } => contents.len(),');
    cut('    pub fn vfs_flush(', '    pub fn vfs_close(');
    swap('                    Backing::Console(_) => return 0,',`                    Backing::Directory{..}=>{
                        #[cfg(compat_probe)]
                        {
                            crate::probe::hle_event("dir_read");
                            crate::mem::mark_probe(|m|m.dir_reads+=1);
                        }
                        f.err=true;
                        super::libc::set_errno(self,21);
                        return -21
                    }
                    Backing::Console(_) => return 0,`);
    cut('    pub fn vfs_write(', '    pub fn vfs_seek(');
    swap('        Backing::Console(_) => 0,','        Backing::Console(_) | Backing::Directory{..} => 0,');
    swap('        let len = file_len(f) as i64;',`        #[cfg(compat_probe)]
        if matches!(f.backing,Backing::Directory{..}) {crate::probe::hle_event("dir_seek");}
        let len = file_len(f) as i64;`);
    swap('        let np = base + off;',`        // Every current caller exposes a signed 32-bit offset.
        let Some(np) = base.checked_add(off) else { return -75; };
        if np > i64::from(i32::MAX) { return -75; } // EOVERFLOW`);
    swap('                f.refs -= 1;',`                #[cfg(compat_probe)]
                if matches!(f.backing,Backing::Directory{..}) {crate::probe::hle_event("dir_close");}
                f.refs -= 1;`);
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
    // Android ARM uses octal 040000 for O_DIRECTORY.
    swap('    let fd = emu.vfs_open(&path, acc != 1, acc != 0, flags & 0x40 != 0, flags & 0x200 != 0, flags & 0x400 != 0);',
         `    let fd = emu.open_virtual(&path, FileMode {
        read:acc!=1, write:acc!=0, create:flags&0x40!=0, exclusive:flags&0x80!=0,
        trunc:flags&0x200!=0, append:flags&0x400!=0, directory_only:flags&0o40000!=0,
        at_end:false,
    });`);
    swap('    let acc = flags & 3;',`    let acc = flags & 3;
    #[cfg(compat_probe)]
    trace_root_request(emu,&path,"open",flags);`);
    swap('    let fd = emu.vfs_open(&path, r, w, c, t, a);',`    #[cfg(compat_probe)]
    trace_root_request(emu,&path,if reuse.is_some() {"freopen"}else{"fopen"},u32::from(w));
    let fd = emu.open_virtual(&path, FileMode {
        read:r,write:w,create:c,trunc:t,append:a,at_end:a,
        exclusive:mode.contains('x'),directory_only:false,
    });`);
    const queryPath='    let path = emu.mem.cstr(emu.arg(0));';
    swap('fn access(emu: &mut Emu) -> Flow {\n'+queryPath,`fn access(emu: &mut Emu) -> Flow {
${queryPath}
    let mode=emu.arg(1);
    let p=normalize(&emu.hle.vfs.cwd,&path);
    let (data,key)=classify(&emu.hle.vfs.roots,&p);
    if !path.is_empty() && ((data && key.is_empty()) || (!data && key=="app/")) {
        #[cfg(compat_probe)]
        if data {
            static FIRST:std::sync::Once=std::sync::Once::new();
            FIRST.call_once(||crate::probe::emit("VFS resource root access"));
        }else{
            crate::probe::save_root();
        }
        set_errno_ret(emu,if mode & !7 != 0 {-22} else if data && mode & 2 != 0 {-30} else {0});
        return Flow::Ret;
    }
    if data && mode & 2 != 0 {set_errno_ret(emu,-30);return Flow::Ret;}`);
    swap('fn stat(emu: &mut Emu) -> Flow {\n'+queryPath,`fn stat(emu: &mut Emu) -> Flow {
${queryPath}
    let p=normalize(&emu.hle.vfs.cwd,&path);
    let (data,key)=classify(&emu.hle.vfs.roots,&p);
    if !path.is_empty() && ((data && key.is_empty()) || (!data && key=="app/")) {
        #[cfg(compat_probe)]
        if data {
            static FIRST:std::sync::Once=std::sync::Once::new();
            FIRST.call_once(||crate::probe::emit("VFS resource root stat"));
        }else{
            crate::probe::save_root();
        }
        let st=emu.arg(1);
        write_stat(emu,st,0,true);
        emu.mem.w32(st+16,if data {0o040555}else{0o040700});
        emu.ret(0);
        return Flow::Ret;
    }`);
    swap('    write_stat(emu, st, size, false);\n    emu.ret(0);\n    Flow::Ret\n}\nfn stat(',`    write_stat(emu, st, size, false);
    match emu.hle.vfs.fds.get(&fd).map(|f|&f.backing) {
        Some(Backing::Data{..})=>emu.mem.w32(st+16,0o100444),
        Some(Backing::Directory{mode})=>{
            #[cfg(compat_probe)]
            crate::probe::hle_event("dir_fstat");
            emu.mem.w32(st+16,*mode);
        }
        _=>()
    }
    emu.ret(0);
    Flow::Ret
}
fn stat(`);
    // Metadata queries require neither a spare fd nor a flush of live writers.
    cut('    let st = emu.arg(1);\n    let fd = emu.vfs_open(&path, true, false, false, false, false);',
        'fn access(emu:',`    let st = emu.arg(1);
    match emu.visible_size(&path,data,key) {
        Ok(size) => {
            write_stat(emu,st,size,false);
            if data {emu.mem.w32(st+16,0o100444);}
            emu.ret(0);
        }
        Err(e) => set_errno_ret(emu,i64::from(e)),
    }
    Flow::Ret
}
`);
    cut('    let fd = emu.vfs_open(&path, true, false, false, false, false);','fn remove(emu:',`    let result = emu.visible_size(&path,data,key);
    set_errno_ret(emu,result.map(|_|0).unwrap_or_else(i64::from));
    Flow::Ret
}
`);
    swap('fn fgetc(emu: &mut Emu)', 'pub(crate) fn fgetc(emu: &mut Emu)');
    swap('fn fopen(emu: &mut Emu) -> Flow {',`fn fopen(emu: &mut Emu) -> Flow {
    open_stream(emu, None)
}
fn open_stream(emu: &mut Emu, reuse: Option<u32>) -> Flow {`);
    swap('    let fp = match emu.hle.vfs.free_files.pop() {',`    attach_stream(emu, fd, w, reuse)
}
fn attach_stream(emu: &mut Emu, fd: i32, w: bool, reuse: Option<u32>) -> Flow {
    let fp = match reuse.or_else(|| emu.hle.vfs.free_files.pop()) {`);
    swap('    emu.mem.fill(fp, 0, FILE_SIZE as usize);',`    if fp == 0 {
        emu.vfs_close(fd);
        super::libc::set_errno(emu,12);
        emu.ret(0);
        return Flow::Ret;
    }
    emu.mem.fill(fp, 0, FILE_SIZE as usize);`);
    swap('    next_fd: i32,','    paths: HashMap<i32, String>,\n    tmp_serial: u32,\n    tmp_buf: u32,\n    pub(crate) basename_buf: u32,');
    swap('            streams: HashMap::new(),','            streams: HashMap::new(),\n            paths: HashMap::new(),');
    swap('        self.hle.vfs.fds.insert(fd, f);','        self.hle.vfs.fds.insert(fd, f);\n        self.hle.vfs.paths.insert(fd,abs);');
    swap('                    self.hle.vfs.fds.remove(&fd);','                    self.hle.vfs.fds.remove(&fd);\n                    self.hle.vfs.paths.remove(&fd);');
    swap('            next_fd: 3,','            tmp_serial: 0, tmp_buf: 0, basename_buf: 0,');
    swap('    st.vfs.sf_base = sf;',`    st.vfs.sf_base = sf;
    st.vfs.tmp_buf = st.static_alloc(32, 4);
    st.vfs.basename_buf = st.static_alloc(4096, 4);`);
});
edit('hle/fmt.rs',(swap,cut)=>{
    swap('/// Core formatter over a sequence of character units.', 'include!("compat_print.rs");\n\n/// Core formatter over a sequence of character units.');
    swap('va: &mut VaArgs, wide: bool) -> Vec<u32> {','va: &mut VaArgs, wide: bool, limit: usize) -> Printed {');
    swap('let mut out: Vec<u32> = Vec::new();','let mut out = Printed::new(limit);');
    swap('out.push(c);','out.append(&[c]);');
    swap("width = width * 10 + (fmt[i] - b'0' as u32) as usize;",
         "width = width.saturating_mul(10).saturating_add((fmt[i] - b'0' as u32) as usize);");
    swap('let mut p = 0;', 'let mut p = 0usize;');
    swap("p = p * 10 + (fmt[i] - b'0' as u32) as usize;",
         "p = p.saturating_mul(10).saturating_add((fmt[i] - b'0' as u32) as usize);");
    swap('let mut numeric = false;', 'let mut numeric = false;\n        let (mut zeroes, mut split) = (0usize, 0usize);');
    cut('                let mut digits = v.unsigned_abs().to_string();','            b\'u\' | b\'x\' | b\'X\' | b\'o\' => {',`                let digits = v.unsigned_abs().to_string();
                if prec != Some(0) || v != 0 { body.extend(digits.bytes().map(u32::from)); }
                zeroes = prec.unwrap_or(0).saturating_sub(body.len());
                numeric = prec.is_none();
            }
`);
    cut('                let mut digits = match conv {',"            b'p' => {",`                let digits = match conv {
                    b'x' => format!("{v:x}"), b'X' => format!("{v:X}"),
                    b'o' => format!("{v:o}"), _ => v.to_string(),
                };
                if prec != Some(0) || v != 0 { body.extend(digits.bytes().map(u32::from)); }
                zeroes = prec.unwrap_or(0).saturating_sub(body.len());
                if alt {
                    match conv {
                        b'x' if v != 0 => sign = "0x".into(),
                        b'X' if v != 0 => sign = "0X".into(),
                        b'o' if body.first() != Some(&u32::from(b'0')) => zeroes = zeroes.max(1),
                        _ => {}
                    }
                }
                numeric = prec.is_none();
            }
`);
    cut('                    let s = mem.cstr_bytes(p);','                    body.extend(s.iter().map(|&b| b as u32));',`                    let s = match prec {
                        Some(n) => {
                            let available = crate::mem::GUEST_SIZE.saturating_sub(p as usize);
                            let bytes = mem.slice(p, n.min(available));
                            &bytes[..bytes.iter().position(|&c| c == 0).unwrap_or(bytes.len())]
                        }
                        None => mem.cstr_bytes(p),
                    };
`);
    swap('                    body.extend(s.iter().map(|&b| b as u32));',`                    let spaces = width.saturating_sub(s.len());
                    if !left { out.pad(b' ', spaces); }
                    out.bytes(s);
                    if left { out.pad(b' ', spaces); }
                    continue;`);
    cut('                let mut s = fmt_float(v, conv, prec, alt);','                numeric = v.is_finite();',`                let (prefix, s, extra) = float_parts(v, conv, prec, alt, plus, space);
                sign = prefix;
                if extra != 0 {
                    let marker = if matches!(conv,b'a'|b'A') { ['p','P'] } else { ['e','E'] };
                    split = s.find(marker).unwrap_or(s.len());
                    zeroes = extra;
                }
                body.extend(s.bytes().map(u32::from));
`);
    cut('        let len = sign.len() + body.len();','/// Format a narrow printf string',`        let len = (sign.len() + body.len()).saturating_add(zeroes);
        let pad = width.saturating_sub(len);
        if !left && !(zero && numeric) { out.pad(b' ', pad); }
        out.bytes(sign.as_bytes());
        if !left && zero && numeric { out.pad(b'0', pad); }
        out.append(&body[..split]);
        out.pad(b'0', zeroes);
        out.append(&body[split..]);
        if left { out.pad(b' ', pad); }
    }
    out
}

`);
    cut('/// Format a narrow printf string', 'pub fn printf(emu:');
    swap('let s = format(emu, emu.arg(0), &mut va);',`let Some(s) = stream_format(emu, emu.arg(0), &mut va) else {
        super::libc::set_errno(emu, 75);
        emu.ret(u32::MAX);
        return Flow::Ret;
    };`);
    swap('let r = scan(emu, &input, &fmt, &mut va);',
         'let r = super::stdio::scan_string(emu, input, &fmt, &mut va);');
    cut('pub fn scan(emu: &mut Emu, inp:', null);
});
edit('hle/libc.rs',(swap,cut)=>{
    swap('"memalign" => memalign,', '"memalign" => memalign, "posix_memalign" => posix_memalign,');
    swap('    if p == 0 {\n        let msg = format!("[hle] malloc(',
        '    if p == 0 {\n        set_errno(emu, 12); // ENOMEM\n        let msg = format!("[hle] malloc(');
    swap('    let p = emu.hle.heap.memalign(&mut emu.mem, a, n);\n    emu.ret(p);',
        '    let p = emu.hle.heap.memalign(&mut emu.mem, a, n);\n    if p == 0 { set_errno(emu, 12); }\n    emu.ret(p);');
    swap('    let r = emu.hle.heap.realloc(&mut emu.mem, p, n);\n    emu.ret(r);',
        '    let r = emu.hle.heap.realloc(&mut emu.mem, p, n);\n    if r == 0 && n != 0 { set_errno(emu, 12); }\n    emu.ret(r);');
    swap('fn calloc(emu:', `fn posix_memalign(emu: &mut Emu) -> Flow {
    let (out, align, size) = (emu.arg(0), emu.arg(1), emu.arg(2));
    if align < 4 || !align.is_power_of_two() {
        emu.ret(22); // EINVAL
        return Flow::Ret;
    }
    let end = u64::from(out) + 4;
    if out < crate::mem::THUNK_BASE || end > crate::mem::GUEST_SIZE as u64 {
        emu.ret(14); // EFAULT for an out-of-range guest pointer.
        return Flow::Ret;
    }
    let ptr = emu.hle.heap.memalign(&mut emu.mem, align, size);
    if ptr == 0 {
        emu.ret(12); // ENOMEM
    } else {
        emu.mem.w32(out, ptr);
        emu.ret(0);
    }
    Flow::Ret
}
fn calloc(emu:`);
    swap('    let n = emu.arg(0).wrapping_mul(emu.arg(1));\n    let p = emu.hle.heap.malloc(&mut emu.mem, n);\n    if p != 0 {\n        emu.mem.fill(p, 0, n as usize);\n    }',`    let Some(n) = emu.arg(0).checked_mul(emu.arg(1)) else {
        set_errno(emu, 12); // ENOMEM
        emu.ret(0);
        return Flow::Ret;
    };
    let p = emu.hle.heap.malloc(&mut emu.mem, n);
    if p == 0 {
        set_errno(emu, 12); // ENOMEM
    } else {
        emu.mem.fill(p, 0, n as usize);
    }`);
    swap('"__aeabi_atexit" => ret0, "__cxa_atexit" => ret0, "atexit" => ret0,',
        '"__aeabi_atexit" => super::thread::aeabi_atexit, "__cxa_atexit" => super::thread::cxa_atexit, "atexit" => super::thread::plain_atexit,');
    swap('"__cxa_finalize" => ret0,','"__cxa_finalize" => super::thread::cxa_finalize,');
    cut('// jmp_buf layout (ours):', 'fn setlocale(emu:', 'include!("compat_jump.rs");\n\n');
    cut('fn qsort(emu: &mut Emu)', '// ---------------- process / errors', 'include!("compat_sort.rs");\n\n');
    cut('/// Parse a floating-point number prefix.', 'fn strerror(emu:', `pub(crate) mod float_prefix {
    include!("compat_float.rs");
}
fn read_double(emu: &mut Emu, end: u32) -> Flow {
    let start = emu.arg(0);
    let (value, n, range) = float_prefix::parse(emu.mem.cstr_bytes(start));
    if range { set_errno(emu, 34); }
    if end != 0 { emu.mem.w32(end, start.wrapping_add(n as u32)); }
    emu.ret_f64(value);
    Flow::Ret
}
fn strtod(emu: &mut Emu) -> Flow {
    read_double(emu, emu.arg(1))
}
fn atof(emu: &mut Emu) -> Flow {
    read_double(emu, 0)
}
`);
    // The ARM32 time ABI passes a 4-byte time_t or a pair of 32-bit words.
    // Reject the whole span before masked memory access or advancing time.
    swap('fn gettimeofday(emu: &mut Emu) -> Flow {\n    let tv = emu.arg(0);',`fn time_span(p: u32, size: u32) -> bool {
    p >= crate::mem::THUNK_BASE && u64::from(p)+u64::from(size) <= crate::mem::GUEST_SIZE as u64
}
fn time_error(emu: &mut Emu, errno: u32) -> Flow {
    set_errno(emu, errno);
    emu.ret(u32::MAX);
    Flow::Ret
}
fn gettimeofday(emu: &mut Emu) -> Flow {
    let tv = emu.arg(0);
    if tv != 0 && !time_span(tv, 8) {return time_error(emu, 14);}`);
    swap('fn time(emu: &mut Emu) -> Flow {\n    let p = emu.arg(0);',`fn time(emu: &mut Emu) -> Flow {
    let p = emu.arg(0);
    if p != 0 && !time_span(p, 4) {return time_error(emu, 14);}`);
    cut('fn nanosleep(emu: &mut Emu)', 'fn usleep(emu: &mut Emu)', `fn nanosleep(emu: &mut Emu) -> Flow {
    let ts = emu.arg(0);
    if !time_span(ts, 8) {return time_error(emu, 14);}
    let sec = emu.mem.r32(ts) as i32;
    let nsec = emu.mem.r32(ts + 4) as i32;
    if sec < 0 || !(0..1_000_000_000).contains(&nsec) {
        return time_error(emu, ERRNO_EINVAL);
    }
    super::thread::sleep_ms(emu, f64::from(sec)*1000.0 + f64::from(nsec)/1e6)
}
`);
    // Bionic defines distinct selectors for these two page-size aliases.
    swap('0x27 => 4096, // _SC_PAGESIZE','0x27 | 0x28 => 4096, // _SC_PAGESIZE, _SC_PAGE_SIZE');
    cut('fn mmap(emu: &mut Emu)', 'fn inet_addr(', 'use super::stdio::{mmap,munmap};\n\n');
    cut('fn cxa_guard_acquire(emu: &mut Emu)', '// ---------------- AEABI helpers',
        'use super::thread::{cxa_guard_acquire,cxa_guard_release,cxa_guard_abort};\n\n');
    swap('"__cxa_guard_abort" => ret0', '"__cxa_guard_abort" => cxa_guard_abort');
    swap('        6 => 100,        // CLK_TCK\n        _ => 0,',`        6 => 100,        // CLK_TCK
        _ => {#[cfg(compat_probe)] crate::probe::hle_event("sysconf_unhandled");0},`);
    swap('fn strcmp(emu: &mut Emu)', 'pub(crate) fn strcmp(emu: &mut Emu)');
    swap('fn gmtime(emu: &mut Emu) -> Flow {', `fn gmtime(emu: &mut Emu) -> Flow {
    write_tm(emu, emu.hle.scratch + 2048)
}
pub(crate) fn write_tm(emu: &mut Emu, tm: u32) -> Flow {`);
    swap('    let tm = emu.hle.scratch + 2048;', '');
    swap('    let t = emu.mem.r32(emu.arg(0)) as i32 as i64;',`    let src = emu.arg(0);
    if !time_span(src, 4) || !time_span(tm, 44) {
        set_errno(emu, 14);
        emu.ret(0);
        return Flow::Ret;
    }
    let t = emu.mem.r32(src) as i32 as i64;
    store_utc(emu, tm, t);
    emu.ret(tm);
    Flow::Ret
}
fn store_utc(emu: &mut Emu, tm: u32, t: i64) {`);
    swap('    emu.ret(tm);\n    Flow::Ret\n}\nfn mktime(emu: &mut Emu) -> Flow {\n    let tm = emu.arg(0);',`}
fn mktime(emu: &mut Emu) -> Flow {
    let tm = emu.arg(0);
    if !time_span(tm, 44) {return time_error(emu, 14);}`);
    swap('    let y = if mon < 2 { year - 1 } else { year };',`    let year = year + mon.div_euclid(12);
    let mon = mon.rem_euclid(12);
    let y = if mon < 2 { year - 1 } else { year };`);
    // tm_mon is zero-based. March starts the civil year in this formula.
    swap('    let mp = (mon + 9) % 12;', '    let mp = (mon + 10) % 12;');
    swap('    emu.ret(t as u32);',`    // Keep the input intact when ARM32 time_t cannot represent the result.
    if i32::try_from(t).is_err() {return time_error(emu, 75);}
    store_utc(emu, tm, t);
    emu.ret(t as u32);`);
});
edit('hle/math.rs',(swap)=>{
    swap('fn frexp(v: f64)', 'pub(crate) fn frexp(v: f64)');
});
edit('platform.rs',(swap)=>{
    const call='    fn java_call(&mut self, class: &str, name: &str, sig: &str, args: &[JValue]) -> JValue;';
    swap(call,call+`
    #[cfg(any(compat_probe,art_loader))]
    fn java_invoke(&mut self, receiver: Option<u32>, class: &str, name: &str, sig: &str, args: &[JValue]) -> JValue {
        let _=receiver;
        self.java_call(class,name,sig,args)
    }`);
});
edit('hle/heap.rs',(swap)=>{
    // A failed bump must leave both the high-water mark and free lists
    // untouched. Check the full aligned interval before donating padding.
    swap('        let pad = user - HDR - hs;',`        let next=(user-HDR).checked_add(total)?;
        if next > self.end {return None}
        let pad = user - HDR - hs;`);
    swap(`        if hs as u64 + total as u64 > self.end as u64 {
            return None;
        }
        self.brk = hs + total;`,'        self.brk = next;');
    swap('        let align = align.max(8).next_power_of_two();',`        if size > self.end - self.start {return 0}
        let Some(align) = align.max(8).checked_next_power_of_two() else{return 0};`);
    swap('            if sz > need + align * 4 + 4096 * 16 {',
         '            if sz as u64 > need as u64 + align as u64 * 4 + 4096 * 16 {');
    const cfg='#[cfg(any(compat_probe,compat_test))]';
    swap('pub struct Heap {',`${cfg}
include!("heap_fields.rs");
pub struct Heap {
    pub(super) mapped_pages: BTreeMap<u32,u32>,
    ${cfg}
    fields: FieldIndex,`);
    swap('            brk: start,',`            brk: start,
            mapped_pages:BTreeMap::new(),
            ${cfg}
            fields: FieldIndex::default(),`);
    swap('            self.account(cap as i64);\n            return p;',`            self.account(cap as i64);
            ${cfg}
            self.fields.allocate(p,size,cap);
            ${cfg}
            mem.watch_block(p,cap,Some(self.fields.epoch.1));
            return p;`);
    swap('        self.account(cap as i64);\n        hs + HDR',`        self.account(cap as i64);
        ${cfg}
        self.fields.allocate(hs+HDR,size,cap);
        ${cfg}
        mem.watch_block(hs+HDR,cap,Some(self.fields.epoch.1));
        hs + HDR`);
    swap('        mem.w32(p - 4, MAGIC_FREE);',`        ${cfg}
        self.fields.update(p,cap,None);
        if !self.mapped_pages.is_empty() {self.mapped_pages.remove(&p);}
        #[cfg(compat_probe)]
        crate::probe::field_window::touch(p as usize,cap as usize,crate::probe::field_window::RELEASE);
        ${cfg}
        mem.watch_block(p,cap,None);
        mem.w32(p - 4, MAGIC_FREE);`);
    const same='        if size <= cap && (cap <= SMALL_MAX || size > cap / 2) {';
    swap(same,same+`
            #[cfg(compat_probe)]
            crate::probe::field_window::touch(p as usize,cap as usize,crate::probe::field_window::RELEASE|crate::probe::field_window::IN_PLACE);
            ${cfg}
            self.fields.update(p,cap,Some(size));`);
});
edit('hle/jni.rs',(swap,cut)=>{
    // Count fallback hits in the actual branches, after any special cases.
    // In particular the working AudioTrack constructor and Context field
    // reader must not be counted as stubs.
    const fallback='#[cfg(compat_probe)] crate::probe::java_fallback(Some(idx));';
    const badId='            emu.log(&format!("[jni] call with bad method id {:08x}", mid));';
    swap(badId,'            #[cfg(compat_probe)] crate::probe::java_fallback(None);\n'+badId);
    const unknown='            let name = ENV_NAMES.get(idx as usize).copied().unwrap_or("?");';
    swap(unknown,'            '+fallback+'\n'+unknown);
    for(const [pattern,body] of [
        ['32','emu.ret(1),'],['104..=112 | 154..=162','{}'],['173','emu.ret(0),'],['174','{}']
    ])swap('        '+pattern+' => '+body,
        '        '+pattern+' => { '+fallback+' '+body.replace(',',';')+' }');
    for(const pattern of ['31','172 | 177 | 178 | 180..=182']){
        const arm='        '+pattern+' => {';
        swap(arm,arm+'\n            '+fallback);
    }
    swap('            let key = (class.clone(), name.clone(), sig.clone());',
        `            #[cfg(compat_probe)]
            crate::probe::java_audit("lookup",&class,&name,&sig);
            #[cfg(compat_probe)]
            crate::probe::resource_event("lookup",&class,&name,&sig);
            let key = (class.clone(), name.clone(), sig.clone());`);
    // NewObject, NewObjectV and NewObjectA do not go through invoke.
    // AllocObject (27) has no constructor and must not count as a call.
    swap('fn env_dispatch(emu: &mut Emu) -> Flow {',
        `#[cfg(compat_probe)]
fn audit_ctor(emu:&Emu,class:u32,mid:u32,kind:&str){
    if let (Some(JObj::Class(owner)),Some(m))=(
        emu.hle.jni.get(class),emu.hle.jni.methods.get(mid.wrapping_sub(METHOD_BASE) as usize)
    ){
        if owner==&m.class && m.name=="<init>"{
            crate::probe::java_audit(kind,owner,&m.name,&m.sig);
            return
        }
    }
    crate::probe::java_audit(kind,"","","");
}
fn env_dispatch(emu: &mut Emu) -> Flow {`);
    swap('    let idx = (emu.cpu.pc - emu.hle.jni.env_thunk_base) / 4;',`    let thread = &emu.hle.threads.list[emu.hle.threads.cur];
    if !thread.jni_attached || thread.jni_env != emu.arg(0) {
        return Flow::Fault("JNIEnv is not attached to the current guest thread".into());
    }
    let idx = (emu.cpu.pc - emu.hle.jni.env_thunk_base) / 4;`);
    swap('pub enum JObj {','pub enum JObj {\n    Throwable(u32, Option<String>),');
    cut('        13 | 14 => emu.ret(0),','        18 => {',
        '        13..=17 | 228 => exception_dispatch(emu, idx, a1, a2),\n');
    swap('        228 => emu.ret(0),\n','');
    swap('        95..=103 | 145..=153 => {',`        #[cfg(any(compat_probe,art_loader))]
        145 if emu.hle.jni.fields.get(a2.wrapping_sub(FIELD_BASE) as usize)
            .is_some_and(|(c,n,s)| c=="android/content/Context" && n=="TELEPHONY_SERVICE" && s=="Ljava/lang/String;") => {
            let h=emu.hle.jni.new_string("phone");
            emu.ret(h);
        }
        95..=103 | 145..=153 => {
            ${fallback}`);
    swap('pub struct Jni {',`#[cfg(any(compat_probe,art_loader))]
#[path="track.rs"] mod track;
pub struct Jni {
    class_handles:HashMap<String,u32>,
    #[cfg(any(compat_probe,art_loader))]
    tracks: HashMap<u32,crate::pcm::Track>,
    #[cfg(any(compat_probe,art_loader))]
    audio_wait:u64,`);
    swap('            objs: Vec::new(),',`            objs: Vec::new(),
            class_handles:HashMap::new(),
            #[cfg(any(compat_probe,art_loader))]
            tracks: HashMap::new(),
            #[cfg(any(compat_probe,art_loader))]
            audio_wait:0,`);
    // Class objects already live for the lifetime of this one-loader VM.
    // Reuse them on every entry path, including static native callbacks.
    swap('    pub fn new_obj(&mut self, o: JObj) -> u32 {',`    pub fn new_obj(&mut self, o: JObj) -> u32 {
        if let JObj::Class(name)=o {
            if let Some(&h)=self.class_handles.get(&name) {
                #[cfg(compat_probe)] crate::probe::class_event(1);
                return h
            }
            let h=self.allocate_object(JObj::Class(name.clone()));
            self.class_handles.insert(name,h);
            #[cfg(compat_probe)] crate::probe::class_event(0);
            return h
        }
        self.allocate_object(o)
    }

    fn known_class(&self,h:u32)->Option<&str> {
        match self.get(h)? {
            JObj::Class(_)=>Some("java/lang/Class"),
            JObj::Str(_)=>Some("java/lang/String"),
            JObj::Ints(_)=>Some("[I"),
            JObj::Throwable(class,_)=>match self.get(*class)? {
                JObj::Class(c)=>Some(c),
                _=>None,
            },
            JObj::Other(c) if c.contains('/')=>Some(c),
            _=>None,
        }
    }

    fn allocate_object(&mut self, o:JObj)->u32 {`);
    swap('        24 => emu.ret((a1 == a2) as u32),',`        24 => {
            #[cfg(compat_probe)]
            if matches!(emu.hle.jni.get(a1),Some(JObj::Class(_))) || matches!(emu.hle.jni.get(a2),Some(JObj::Class(_))) {
                crate::probe::class_event(2);
            }
            emu.ret((a1==a2) as u32);
        }`);
    swap('    Flow::Ret\n}\n\nconst ENV_NAMES:',`    #[cfg(any(compat_probe,art_loader))]
    {
        let wait=std::mem::take(&mut emu.hle.jni.audio_wait);
        if let Some(flow)=crate::pcm::defer_worker(emu,wait){return flow}
    }
    Flow::Ret
}

const ENV_NAMES:`);
    swap('        27 | 28 | 29 | 30 => {',`        #[cfg(any(compat_probe,art_loader))]
        28..=30 if matches!(emu.hle.jni.get(a1),Some(JObj::Class(c)) if c==track::CLASS) => {
            #[cfg(compat_probe)]
            audit_ctor(emu,a1,a2,"call");
            let h=track::construct(emu,a2,idx-28);
            emu.ret(h);
            #[cfg(compat_probe)]
            audit_ctor(emu,a1,a2,"return");
        }
        31 if emu.hle.jni.known_class(a1).is_some() => {
            let class=emu.hle.jni.known_class(a1).unwrap().to_owned();
            let h=emu.hle.jni.new_obj(JObj::Class(class));
            emu.ret(h);
        }
        27 | 28 | 29 | 30 => {
            ${fallback}
            #[cfg(compat_probe)]
            if idx!=27 {audit_ctor(emu,a1,a2,"call");}`);
    swap('            let h = emu.hle.jni.new_obj(JObj::Other("object".into()));\n            emu.ret(h);',
        `            let h = emu.hle.jni.new_obj(JObj::Other("object".into()));
            emu.ret(h);
            #[cfg(compat_probe)]
            if idx!=27 {audit_ctor(emu,a1,a2,"return");}`);
    swap('        215 | 216 | 217 | 218 => emu.ret(0),',`        215 | 216 => return crate::bundle::register_natives(emu, idx == 216),
        217 | 218 => emu.ret(0),`);
    swap('    env_thunk_base: u32,', '    env_table: u32,\n    env_thunk_base: u32,');
    swap('            env_thunk_base: 0,', '            env_table: 0,\n            env_thunk_base: 0,');
    swap('    st.jni.env = env;', '    st.jni.env = env;\n    st.jni.env_table = table;');
    swap('            // NewString(env, jchar*, len)',`            // NewString(env, jchar*, len)
            if a2!=0 && (a1<crate::mem::LIB_BASE || a1%2!=0 ||
                a1 as u64+2*a2 as u64>crate::mem::GUEST_SIZE as u64) {
                return Flow::Fault("invalid JNI UTF-16 source".into());
            }`);
    swap('        165 | 224 => {',`        165 | 224 => {
            if a2!=0 && (a2<crate::mem::LIB_BASE || a2 as usize>=crate::mem::GUEST_SIZE) {
                return Flow::Fault("invalid JNI string copy flag".into());
            }`);
    swap('            for (i, c) in u.iter().enumerate() {',`            if p==0 {emu.ret(0);return Flow::Ret}
            for (i, c) in u.iter().enumerate() {`);
    cut('        167 => {','        171 => {',`        167 => {
            if a1<crate::mem::LIB_BASE || a1 as usize>=crate::mem::GUEST_SIZE {
                return Flow::Fault("invalid JNI string source".into());
            }
            let bytes=emu.mem.cstr_bytes(a1);
            if bytes.len()==crate::mem::GUEST_SIZE-a1 as usize {
                return Flow::Fault("unterminated JNI string".into());
            }
            let value=jni_decode_mutf8(bytes);
            let h=emu.hle.jni.new_string(&value);
            emu.ret(h);
        }
        168 => {
            let s=emu.hle.jni.string(a1).unwrap_or_default();
            let n=s.encode_utf16().map(|u|match u {1..=127=>1,0..=0x7ff=>2,_=>3}).sum::<u32>();
            emu.ret(n);
        }
        169 => {
            if a2!=0 && (a2<crate::mem::LIB_BASE || a2 as usize>=crate::mem::GUEST_SIZE) {
                return Flow::Fault("invalid JNI string copy flag".into());
            }
            let s=emu.hle.jni.string(a1).unwrap_or_default();
            let data=jni_mutf8(s.encode_utf16());
            let p=emu.hle.heap.malloc(&mut emu.mem,data.len() as u32+1);
            if p!=0 {
                emu.mem.write_cstr(p,&data);
                if a2!=0 {emu.mem.w8(a2,1)}
            }
            emu.ret(p);
        }
`);
    cut('        220 => {','        226 =>',
        '        220 | 221 => return jni_string_region(emu,a1,a2,idx==221),\n');
    cut('fn vm_dispatch(emu:', '/// Parse a JNI method signature',
        'include!("compat_jni_vm.rs");\ninclude!("compat_jni_strings.rs");\n\n');
    // A short class name alone cannot identify a method across packages.
    cut('    let short = class.rsplit(', '    set_ret(emu, ret, v);',
        `    if name=="getMessage" && sig=="()Ljava/lang/String;" &&
        matches!((emu.cpu.pc-emu.hle.jni.env_thunk_base)/4,34..=36 | 64..=66) {
        if let Some(JObj::Throwable(_,message))=emu.hle.jni.get(emu.arg(1)) {
            let value=JValue::Str(message.clone());
            set_ret(emu,ret,value);
            return;
        }
    }
    #[cfg(any(compat_probe,art_loader))]
    if class==track::CLASS && (cfg!(compat_probe) || name!="getMinBufferSize") {
        #[cfg(compat_probe)]
        crate::probe::java_audit("call",&class,&name,&sig);
        let v=track::call(emu,&name,&sig,&args);
        set_ret(emu,ret,v);
        #[cfg(compat_probe)]
        crate::probe::java_audit("return",&class,&name,&sig);
        return;
    }
    #[cfg(compat_probe)]
    let v = {
        crate::probe::resource_event("call",&class,&name,&sig);
        // Preserve jobject for virtual and nonvirtual calls. Static JNI
        // passes a jclass in the same slot, never an instance receiver.
        let slot=(emu.cpu.pc-emu.hle.jni.env_thunk_base)/4;
        let target=emu.arg(1);
        let receiver=match slot {
            34..=93 => {
                assert!(target!=0 && emu.hle.jni.get(target).is_some(),"invalid JNI receiver");
                Some(target)
            }
            114..=143 => {
                assert!(matches!(emu.hle.jni.get(target),Some(JObj::Class(_))),"invalid JNI static class");
                None
            }
            _=>panic!("unexpected JNI call family"),
        };
        crate::probe::java_audit("call",&class,&name,&sig);
        emu.plat.java_invoke(receiver,&class,&name,&sig,&args)
    };
    #[cfg(art_loader)]
    let v = {
        let slot=(emu.cpu.pc-emu.hle.jni.env_thunk_base)/4;
        let receiver=(34..=93).contains(&slot).then(|| emu.arg(1));
        emu.plat.java_invoke(receiver,&class,&name,&sig,&args)
    };
    #[cfg(not(any(compat_probe,art_loader)))]
    let v = emu.plat.java_call(&class, &name, &sig, &args);
`);
    swap('    set_ret(emu, ret, v);',`    set_ret(emu, ret, v);
    #[cfg(compat_probe)]
    crate::probe::java_audit("return",&class,&name,&sig);`);
    swap("                    'Z' | 'B' => JValue::Int(emu.mem.r8(a) as i32),",
        `                    'Z' => JValue::Int(emu.mem.r8(a) as i32),
                    'B' => JValue::Int(emu.mem.r8(a) as i8 as i32),`);
});
edit('hle/thread.rs',(swap,cut)=>{
    swap('    pub tls: HashMap<u32, u32>,','    pub tls: HashMap<u32, u32>,\n    once_frames: Vec<OnceFrame>,');
    swap('    mutexes: HashMap<u32, (u32, u32)>,', '    finalizers: Vec<Finalizer>,\n    once_owners: HashMap<u32,u32>,\n    mutexes: HashMap<u32, (u32, u32)>,');
    swap('    mutexes: HashMap<u32, (u32, u32)>,', '    guards: HashMap<u32,u32>,\n    mutexes: HashMap<u32, (u32, u32)>,');
    swap('mutexes: HashMap::new(),', 'finalizers: Vec::new(), once_owners: HashMap::new(), guards: HashMap::new(), mutexes: HashMap::new(),');
    swap('    // Release any mutexes it still holds.', '    emu.hle.threads.guards.retain(|_, owner| *owner != tid);\n    // Release any mutexes it still holds.');
    swap('    pub tls: HashMap<u32, u32>,','    pub tls: HashMap<u32, u32>,\n    cleanup: Option<Cleanup>,\n    finalize_frames: Vec<FinalizeFrame>,');
    swap('    cleanup: Option<Cleanup>,', '    pub(super) jni_env: u32,\n    pub(super) jni_attached: bool,\n    pub(super) jni_pending: Option<super::jni::PendingException>,\n    cleanup: Option<Cleanup>,');
    swap('tls: HashMap::new(), start: 0', 'tls: HashMap::new(), jni_env: self.jni.env, jni_attached: true, jni_pending: None, cleanup: None, once_frames: Vec::new(), finalize_frames: Vec::new(), start: 0');
    swap('tls: HashMap::new(), start }', 'tls: HashMap::new(), jni_env: 0, jni_attached: false, jni_pending: None, cleanup: None, once_frames: Vec::new(), finalize_frames: Vec::new(), start }');
    swap('    t.state = TState::Done;', '    t.jni_attached = false;\n    t.jni_pending = None;\n    t.state = TState::Done;');
    swap('    next_key: u32,','    next_key: u32,\n    keys: HashMap<u32,u32>,');
    swap('next_key: 1, stack_next:', 'next_key: 1, keys: HashMap::new(), stack_next:');
    swap('"pthread_key_delete" => ret0', '"pthread_key_delete" => key_delete, "pthread_equal" => pthread_equal');
    swap('pub fn exit_current(emu: &mut Emu, rv: u32) {','fn finish_exit(emu: &mut Emu, rv: u32) {');
    cut('fn pthread_exit(emu: &mut Emu)', 'fn pthread_self(emu:', `fn pthread_exit(emu: &mut Emu) -> Flow {
    exit_current(emu, emu.arg(0))
}

`);
    cut('fn key_create(emu: &mut Emu)', null, 'include!("compat_tls.rs");\n');
    swap('const MAIN_SLICE: u64 =','pub(crate) const MAIN_SLICE: u64 =');
    swap('let saved = emu.cpu.clone();','emu.cpu.clear_exclusive();\n    let saved = emu.cpu.clone();');
    swap('    let mut size = DEFAULT_STACK;',`    let mut size = DEFAULT_STACK;
    #[cfg(compat_probe)]
    if attr==0 {crate::probe::hle_event("create_default");}`);
    swap('        if s >= 64 * 1024 && s <= 16 << 20 {',`        #[cfg(compat_probe)]
        crate::probe::hle_event(if s>=64*1024 && s<=16<<20 {"create_attr_used"}else{"create_attr_ignored"});
        if s >= 64 * 1024 && s <= 16 << 20 {`);
    // Only the offline interpreter advances its clock, and only after
    // the normal runnable search has found no eligible thread.
    swap('    best.map(|(i, _)| i)',`    #[cfg(any(compat_probe,compat_test))]
    if let Some((_,until))=best {emu.plat.advance_idle(until);}
    best.map(|(i, _)| i)`);
    swap('    if emu.hle.threads.list.len() <= 1 {\n        return Flow::Jump;',
         `    if emu.hle.threads.list.len() <= 1 {
        #[cfg(any(compat_probe,compat_test))]
        if ms>0.0 {
            let until=emu.plat.now_ms()+ms;
            emu.plat.advance_idle(until);
        }
        return Flow::Jump;`);
    // The desktop host parks the main context only between callbacks.
    // Rotate the first worker across short budgets and debit each slice.
    swap('    pub switches: u64,','    pub switches: u64,\n    idle_cursor: usize,');
    swap('next_tid: 1, switches: 0 }','next_tid: 1, switches: 0, idle_cursor: 0 }');
    const background='pub fn run_background(emu: &mut Emu, budget: u64) -> Result<(), String> {';
    swap(background,background+`
    if emu.hle.threads.cur!=0 {return Err("background service outside main context".into())}
    if budget==0 {return Ok(())}
    let mut stalled=0usize;`);
    swap('(emu.hle.threads.cur + k - 1) % (emu.hle.threads.list.len() - 1)',
        '(emu.hle.threads.idle_cursor + k - 1) % (emu.hle.threads.list.len() - 1)');
    swap(`        match emu.run_slice(BG_SLICE.min(budget)) {
            Stop::Return => return Err("background thread returned to host".into()),
            Stop::Budget | Stop::Blocked => {}`,`        emu.hle.threads.idle_cursor=i;
        let before=emu.icount;
        match emu.run_slice(BG_SLICE.min(budget-(before-start))) {
            Stop::Return => {
                switch_to(emu,0);
                return Err("background thread returned to host".into())
            }
            Stop::Budget | Stop::Blocked => {
                if emu.icount==before {
                    stalled+=1;
                    if stalled>=emu.hle.threads.list.len()-1 {break}
                }else{stalled=0}
            }`);
    swap('    WaitMutex(u32),','    WaitMutex(u32),\n    WaitGuard(u32),\n    WaitOnce(u32),\n    WaitCond(u32,u32),\n    Relock(u32),');
    swap('        TState::Ready => true,',`        TState::Ready => true,
        TState::WaitGuard(addr) => !emu.hle.threads.guards.contains_key(&addr),
        TState::WaitOnce(control) => !emu.hle.threads.once_owners.contains_key(&control),
        TState::WaitCond(_,_) => false,
        TState::Relock(m) => !emu.hle.threads.mutexes.contains_key(&m),`);
    cut('        TState::WaitMutex(a) => match', '        TState::WaitJoin',
        '        TState::WaitMutex(a) => !emu.hle.threads.mutexes.contains_key(&a),\n');
    swap('    switch_to(emu, i);\n    emu.hle.threads.list[i].state = TState::Ready;',`    switch_to(emu, i);
    if let TState::Relock(m) = emu.hle.threads.list[i].state {
        // Cooperative scheduling keeps selection + reacquisition atomic.
        assert_eq!(try_lock(emu,m,false),0);
    }
    emu.hle.threads.list[i].state = TState::Ready;`);
    cut('fn mutex_init(emu: &mut Emu)', 'include!("compat_tls.rs");',
        'include!("compat_cond.rs");\ninclude!("compat_mutex.rs");\ninclude!("compat_guard.rs");\ninclude!("compat_once.rs");\ninclude!("compat_exit.rs");\n\n');
    swap('        "pthread_mutex_trylock" => mutex_trylock,', `        "pthread_mutex_trylock" => mutex_trylock,
        "pthread_once" => pthread_once,
        "pthread_mutexattr_init" => mutex_attr_init, "pthread_mutexattr_destroy" => mutex_attr_destroy,
        "pthread_mutexattr_gettype" => mutex_attr_gettype, "pthread_mutexattr_settype" => mutex_attr_settype,
        "pthread_cond_wait" => cond_wait, "pthread_cond_broadcast" => |e| cond_notify(e,true),
        "pthread_cond_signal" => |e| cond_notify(e,false),`);
});
edit('hle/mod.rs',(swap)=>{
    const dispatch='pub fn dispatch(emu: &mut Emu, idx: u32) -> Flow {';
    swap(dispatch,dispatch+`
    #[cfg(compat_probe)]
    let (_scope,division)={
        let name=emu.hle.thunk_name(idx);
        if matches!(name,"strtod"|"atof"|"strtol"|"strtoul"|"strtoll"|"strtoull"|"sscanf"|"fscanf"|
                         "qsort"|"snprintf"|"vsnprintf"|"sprintf"|"vsprintf"|
                         "setjmp"|"_setjmp"|"longjmp"|"_longjmp"|"pthread_key_create"|"pthread_key_delete"|
                         "pthread_getspecific"|"pthread_setspecific"|"pthread_exit") {
            crate::probe::hle_event(name);
        }
        let r=&emu.cpu.r;
        let division=match name {
            "__aeabi_idiv"|"__aeabi_uidiv"|"__aeabi_idivmod"|"__aeabi_uidivmod" => Some((false,r[1]==0)),
            "__aeabi_ldivmod"|"__aeabi_uldivmod" => Some((true,r[2]==0 && r[3]==0)),
            _=>None,
        };
        (crate::probe::field_window::enter(name,emu.icount,emu.hle.threads.cur_tid()),division)
    };`);
    swap('        Some(f) => f(emu),',`        Some(f) => {
            let result=f(emu);
            #[cfg(compat_probe)]
            if matches!(result,Flow::Ret) {
                if let Some((wide,denominator_zero))=division {
                    let quotient_zero=emu.cpu.r[0]==0 && (!wide || emu.cpu.r[1]==0);
                    crate::probe::field_window::division_result(denominator_zero,quotient_zero);
                }
            }
            result
        },`);
    swap('        gl::register(&mut registry);','        gl::register(&mut registry);\n        crate::direct::register(&mut registry);');
    swap("    registry: HashMap<&'static str, HleFn>,","    pub(crate) registry: HashMap<&'static str, HleFn>,");
    swap('pub struct State {','pub struct State {\n    pub(crate) missing: Vec<String>,\n    pub(crate) callback_depth: u32,\n    pub(crate) callback_frames: crate::CallbackFrames,\n    pub(crate) sort_bytes: usize,');
    swap('            thunks: Vec::new(),','            missing: Vec::new(),\n            callback_depth: 0, callback_frames: Default::default(), sort_bytes: 0,\n            thunks: Vec::new(),');
    swap('        if !is_func && !self.registry.contains_key(name) {',
        '        if !self.registry.contains_key(name) { self.missing.push(name.to_owned()); }\n        if !is_func && !self.registry.contains_key(name) {');
});
edit('hle/gl.rs',(swap,cut)=>{
    swap('pub fn register(r:',`#[path = "compat_atc.rs"]
pub(crate) mod atc;

pub fn register(r:`);
    swap('    r.insert("glGetString", gl_get_string);',`    r.insert("glGetString", gl_get_string);
    r.insert("glBufferData", gl_buffer_store);
    r.insert("glBufferSubData", gl_buffer_store);
    r.insert("glDeleteBuffers", gl_delete_buffers);
    #[cfg(any(compat_probe,compat_test))]
    {
        r.insert("glReadPixels", gl_read_pixels);
        r.insert("glCopyTexImage2D", gl_copy_texture);
        r.insert("glCopyTexSubImage2D", gl_copy_texture);
        for name in ["glUseProgram","glShaderSource","glCompileShader","glAttachShader","glLinkProgram"] {
            r.insert(name,gl_program_command);
        }
        for &name in GL_FUNCS {
            if name.starts_with("glUniform") { r.insert(name,gl_uniform); }
        }
        for name in ["glGetActiveAttrib","glGetActiveUniform","glGetShaderInfoLog","glGetProgramInfoLog"] {
            r.insert(name,gl_sized_query);
        }
    }
    r.insert("glGetError", gl_get_error);`);
    swap('    mapped: Option<(u32, u32, u32)>, // (target, ptr, size)',
        '    mapped: HashMap<u32, (u32, u32)>, // buffer name -> guest pointer and size');
    swap('            mapped: None,','            mapped: HashMap::new(),');
    cut('fn gl_map_buffer(emu:', '/// Decode a compressed texture', 'include!("compat_gl_map.rs");\n\n');
    swap('pub struct GlState {',`pub struct GlState {
    bridge_error: u32,`);
    swap('        GlState {\n','        GlState {\n            bridge_error: 0,\n');
    swap('fn gl_compressed_tex_image(emu: &mut Emu) -> Flow {',`#[cfg(any(compat_probe,compat_test))]
fn gl_program_command(emu: &mut Emu) -> Flow {
    let id=func_id(emu);
    let args=[emu.arg(0),emu.arg(1),emu.arg(2),emu.arg(3)];
    emu.hle.gl.calls+=1;
    let error=emu.plat.gl(&mut emu.mem,id,&args);
    bridge_error(emu,error)
}

#[cfg(any(compat_probe,compat_test))]
fn gl_uniform(emu: &mut Emu) -> Flow {
    let id=func_id(emu);
    let name=GL_FUNCS[id as usize];
    let a: [u32;4]=std::array::from_fn(|i|emu.arg(i));
    emu.hle.gl.calls+=1;
    // Scalar uploads carry the value itself in a[1], including negative integers.
    let width=match name {
        "glUniform1f"|"glUniform1i"=>0,
        "glUniform1fv"|"glUniform1iv"=>1,
        "glUniform2fv"|"glUniform2iv"=>2,
        "glUniform3fv"|"glUniform3iv"=>3,
        "glUniform4fv"|"glUniform4iv"=>4,
        "glUniformMatrix4fv"=>16,
        _=>unreachable!("unknown uniform layout"),
    };
    if width!=0 {
        let count=a[1];
        if (count as i32)<0 || (width==16 && a[2] as u8!=0) {
            return bridge_error(emu,0x0501);
        }
        if count==0 { return bridge_error(emu,0); }
        if count>4096 { return bridge_error(emu,0x0505); }
        let p=if width==16 {a[3]}else{a[2]};
        if p<crate::mem::LIB_BASE || p%4!=0 ||
            p as u64 + (count*width*4) as u64 > crate::mem::GUEST_SIZE as u64 {
            return bridge_error(emu,0x0501);
        }
    }
    let error=emu.plat.gl(&mut emu.mem,id,&a);
    bridge_error(emu,error)
}

#[cfg(any(compat_probe,compat_test))]
fn gl_sized_query(emu: &mut Emu) -> Flow {
    let id=func_id(emu);
    let active=matches!(GL_FUNCS[id as usize],"glGetActiveAttrib"|"glGetActiveUniform");
    if (emu.arg(if active {2}else{1}) as i32)<0 {
        emu.hle.gl.calls+=1;
        return bridge_error(emu,0x0501);
    }
    gl_call(emu)
}

#[cfg(any(compat_probe,compat_test))]
fn gl_read_pixels(emu: &mut Emu) -> Flow {
    let args: [u32;7]=std::array::from_fn(|i|emu.arg(i));
    emu.hle.gl.calls+=1;
    let error=emu.plat.gl(&mut emu.mem,gl_id("glReadPixels").unwrap(),&args);
    bridge_error(emu,error)
}

#[cfg(any(compat_probe,compat_test))]
fn gl_copy_texture(emu: &mut Emu) -> Flow {
    let id=func_id(emu);
    let sub=GL_FUNCS[id as usize]=="glCopyTexSubImage2D";
    let a: [u32;8]=std::array::from_fn(|i|emu.arg(i));
    emu.hle.gl.calls+=1;
    if !matches!(a[0],0x0de1 | 0x8515..=0x851a) ||
        (!sub && !matches!(a[2],0x1906..=0x190a)) { return bridge_error(emu,0x0500); }
    let i=if sub {4}else{3};
    let (w,h)=(a[i+2],a[i+3]);
    if a[1]>12 || w>4096 || h>4096 || (!sub && a[7]!=0) ||
        (sub && (a[2]>4096-w || a[3]>4096-h)) ||
        (a[i] as i32).checked_add(w as i32).is_none() ||
        (a[i+1] as i32).checked_add(h as i32).is_none() {
        return bridge_error(emu,0x0501);
    }
    if w*h*4>16<<20 { return bridge_error(emu,0x0505); }
    let error=emu.plat.gl(&mut emu.mem,id,&a);
    bridge_error(emu,error)
}

fn gl_get_error(emu: &mut Emu) -> Flow {
    let error = std::mem::take(&mut emu.hle.gl.bridge_error);
    if error == 0 { return gl_call(emu); }
    emu.ret(error);
    Flow::Ret
}

fn bridge_error(emu: &mut Emu, error: u32) -> Flow {
    if emu.hle.gl.bridge_error == 0 { emu.hle.gl.bridge_error = error; }
    emu.ret(0);
    Flow::Ret
}

fn gl_atc_image(emu: &mut Emu, a: &[u32]) -> Flow {
    let [target, level, format, width, height, border, size, data] = a[..] else { unreachable!() };
    if !matches!(target, 0x0de1 | 0x8515..=0x851a) { return bridge_error(emu, 0x0500); }
    let Some(image) = atc::Image::new(format, width, height) else { return bridge_error(emu, 0x0501); };
    if level > 12 || border != 0 || image.encoded_len() != size as usize
        || data < 0x1000 || u64::from(data) + u64::from(size) > crate::mem::GUEST_SIZE as u64
    {
        return bridge_error(emu, 0x0501);
    }
    let row = width * 4;
    // RGBA rows are naturally aligned to 1, 2 and 4. Query the current
    // context only for odd-width images whose rows could require padding.
    let stride = if row % 8 != 0 && height > 1 {
        let scratch = emu.hle.heap.malloc(&mut emu.mem, 4);
        if scratch == 0 { return bridge_error(emu, 0x0505); }
        emu.mem.w32(scratch, 0);
        let id = gl_id("glGetIntegerv").unwrap();
        emu.plat.gl(&mut emu.mem, id, &[0x0cf5, scratch, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let alignment = emu.mem.r32(scratch);
        emu.hle.heap.free(&mut emu.mem, scratch);
        if alignment == 8 { row.next_multiple_of(8) } else { row }
    } else { row };
    let len = stride * (height - 1) + row;
    if len > 16 * 1024 * 1024 { return bridge_error(emu, 0x0505); }
    let mut rgba = Vec::new();
    if rgba.try_reserve_exact(len as usize).is_err() { return bridge_error(emu, 0x0505); }
    rgba.resize(len as usize, 0);
    image.decode(emu.mem.slice(data, size as usize), &mut rgba, stride as usize);
    let buffer = emu.hle.heap.malloc(&mut emu.mem, len);
    if buffer == 0 { return bridge_error(emu, 0x0505); }
    emu.mem.write_bytes(buffer, &rgba);
    let id = gl_id("glTexImage2D").unwrap();
    emu.plat.gl(&mut emu.mem, id, &[target, level, 0x1908, width, height, 0, 0x1908, 0x1401, buffer, 0, 0, 0]);
    emu.hle.heap.free(&mut emu.mem, buffer);
    emu.ret(0);
    Flow::Ret
}

fn gl_compressed_tex_image(emu: &mut Emu) -> Flow {`);
    swap('    if let Some(px) = decode_compressed(emu, a[2],',`    if atc::is_format(a[2]) { return gl_atc_image(emu, &a); }
    if let Some(px) = decode_compressed(emu, a[2],`);
    swap('    if let Some(px) = decode_compressed(emu, a[6],',`    // The ATC extension rejects compressed subimage updates.
    if atc::is_format(a[6]) { return bridge_error(emu, 0x0502); }
    if let Some(px) = decode_compressed(emu, a[6],`);
    swap('    let s = match name {',`    #[cfg(compat_probe)]
    let s = crate::probe::gl_string(name);
    #[cfg(art_loader)]
    let s = crate::art_loader::gl_string(name);
    #[cfg(not(any(compat_probe, art_loader)))]
    let s = match name {`);
    swap('    "glViewport",\n];','    "glViewport",\n    "glFlush",\n];');
});
for(const [from,to] of [['native/compat/direct.rs','direct.rs'],['native/compat/bionic.rs','bionic.rs'],
    ['native/compat/atc.rs','hle/compat_atc.rs'],
    ['native/compat/compat_gl_map.rs','hle/compat_gl_map.rs'],
    ['native/compat/compat_mutex.rs','hle/compat_mutex.rs'],
    ['native/compat/compat_guard.rs','hle/compat_guard.rs'],
    ['native/compat/compat_once.rs','hle/compat_once.rs'],
    ['native/compat/compat_exit.rs','hle/compat_exit.rs'],
    ['native/compat/compat_cond.rs','hle/compat_cond.rs'],
    ['native/compat/compat_tls.rs','hle/compat_tls.rs'],
    ['native/compat/compat_jni_vm.rs','hle/compat_jni_vm.rs'],
    ['native/compat/compat_jni_strings.rs','hle/compat_jni_strings.rs'],
    ['native/compat/compat_float.rs','hle/compat_float.rs'],
    ['native/compat/compat_print.rs','hle/compat_print.rs'],
    ['native/compat/compat_sort.rs','hle/compat_sort.rs'],
    ['native/compat/compat_jump.rs','hle/compat_jump.rs'],
    ['native/compat/compat_callback.rs','compat_callback.rs'],
    ['native/compat/compat_mapping.rs','hle/compat_mapping.rs'],
    ['native/compat/compat_read.rs','hle/compat_read.rs'],
    ['native/compat/compat_scan.rs','hle/compat_scan.rs'],
    ['native/compat/compat_stream.rs','hle/compat_stream.rs'],
    ['native/compat/heap_fields.rs','hle/heap_fields.rs'],
    ['native/compat/heap_writes.rs','heap_writes.rs'],
    ['native/compat/payload_history.rs','payload_history.rs'],
    ['native/compat/index_refs.rs','index_refs.rs'],
    ['native/compat/scan_callers.rs','scan_callers.rs'],
    ['native/compat/scan_io.rs','scan_io.rs'],
    ['native/compat/stack_slots.rs','stack_slots.rs'],
    ['native/compat/store_source.rs','cpu/store_source.rs'],
    ['native/compat/neon.rs','cpu/neon.rs'],
    ['native/compat/exclusive.rs','cpu/exclusive.rs'],
    ['native/compat/branch_path.rs','cpu/branch_path.rs'],
    ['tests/native/compat/store_source_cases.rs','store_source_cases.rs'],
    ['tests/native/compat/sort_cases.rs','sort_cases.rs'],
    ['tests/native/compat/jump_cases.rs','jump_cases.rs'],
    ['tests/native/compat/heap_write_cases.rs','heap_write_cases.rs'],
    ['tests/native/compat/heap_cases.rs','heap_cases.rs'],
    ['native/compat/bundle.rs','bundle.rs'],
    ['native/compat/storage.rs','storage.rs'],
    ['native/compat/probe_saves.rs','probe_saves.rs'],
    ['native/compat/amz.rs','amz.rs'],
    ['native/compat/pcm.rs','pcm.rs'],
    ['native/compat/track.rs','hle/track.rs'],
    ['native/compat/activity.rs','activity.rs'],
    ['tests/native/compat/storage.rs','storage_cases.rs'],
    ['tests/native/compat/probe.rs','probe.rs'],
    ['tests/native/compat/field_window.rs','field_window.rs'],
    ['tests/native/compat/field_ranges.rs','field_ranges.rs'],
    ['tests/native/compat/field_use.rs','field_use.rs'],
    ['tests/native/compat/guest_buffers.rs','guest_buffers.rs'],
    ['native/compat/dex.rs','dex.rs'],
    ['native/compat/dex_resources.rs','dex_resources.rs'],
    ['native/compat/java.rs','java.rs'],
    ['tests/native/compat/shader.rs','shader.rs'],
    ['tests/native/compat/activity.rs','activity_cases.rs'],
    ['tests/native/compat/test.frag','test.frag'],
    ['native/compat/compat_stdio.rs','hle/compat_stdio.rs'],['tests/native/compat/smoke.rs','smoke.rs']])
    fs.copyFileSync(from,path.join(src,to));
// Reuse the preview's GLES dispatcher in the desktop pbuffer diagnostic.
// Exclude the session driver and all game-specific initialization.
if(process.env.RD_COMPAT_GLES==='1'){
    const parts=fs.readFileSync('native/compat/gles-base.inc','utf8');
    const call='GL_DO(glClear,a[0])';
    const display='display=eglGetDisplay(EGL_DEFAULT_DISPLAY);';
    const driverError='        auto err=glGetError();';
    const dispatch='        const auto r=gl.call(fn,args);';
    const sourcePart='const char* part=counted?ptr<char>(addresses[i],sizes[i]):str(addresses[i]);';
    if([call,display,driverError,dispatch,sourcePart].some(marker=>parts.split(marker).length!==2))
        throw Error('Unexpected GL bridge layout');
    fs.writeFileSync(path.join(work,'staged_gl.h'),parts
        // The 1 MiB source budget excludes an implicit string's terminator.
        .replace(sourcePart,`const char* part=ptr<char>(addresses[i],counted?sizes[i]:1);
                if(!counted)ensure(std::memchr(part,0,std::min<uint64_t>(capacity-addresses[i],
                    1024*1024-source.size()+1))!=nullptr,"GLSL string");`)
        // Compile/link status belongs to the guest. An unsuccessful build
        // must allow querying the log and retrying on the same context.
        .replace(dispatch,`        if(fn=="glShaderSource" && !args[1]){
            const char* empty="";
            glShaderSource(args[0],1,&empty,nullptr);
            return glGetError();
        }
        if(fn=="glCompileShader"){glCompileShader(args[0]);return glGetError();}
        if(fn=="glLinkProgram"){glLinkProgram(args[0]);return glGetError();}
`+dispatch)
        .replace(driverError,driverError+`
        if(fn=="glCopyTexImage2D" || fn=="glCopyTexSubImage2D" || fn.substr(0,9)=="glUniform" ||
           fn=="glUseProgram" || fn=="glAttachShader" || fn=="glShaderSource")return err;`)
        .replace(call,call+'\n        GL_DO(glFlush)').replace(display,'display=displayForTest();'));
}
