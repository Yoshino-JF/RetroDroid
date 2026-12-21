// Offline report only. Never load a downloaded library into the host process.
import {readFileSync,writeFileSync} from 'node:fs';
import {execFileSync} from 'node:child_process';
const [readelf,file,core,output]=process.argv.slice(2);
const registry=new Set(readFileSync(core+'/registry.txt','utf8').trim().split(/\r?\n/));
const layout=readFileSync(core+'/stage/out/rd-lab/src/mem.rs','utf8');
function address(source,key){
    const literal=source.match(new RegExp('pub const '+key+': u32 = (0x[0-9a-fA-F_]+);'))?.[1];
    if(!literal)throw Error('Unknown layout: '+key);
    return Number(literal.replaceAll('_',''));
}
const base=address(layout,'LIB_BASE'),limit=address(layout,'STATIC_BASE');
const old=address(readFileSync(core+'/stage/.tools/reference/mc2-runtime/engine/src/mem.rs','utf8'),'STATIC_BASE');
const report=execFileSync(readelf,['-h','-d','-l','--dyn-syms','-r','-W',file],{encoding:'utf8',maxBuffer:128<<20});
const compatible=/Class:\s+ELF32/.test(report)&&/Data:.*little endian/.test(report)&&
                   /Type:\s+DYN\b/.test(report)&&/Machine:\s+ARM\b/.test(report);
const loads=[],dependencies=[],jni=[],imports=new Map(),kinds=new Set(),refs=new Set(),formats=[];
let dynamic=false;
for(const line of report.split('\n')){
    let m;
    if((m=line.match(/^\s+LOAD\s+(\S+)\s+(\S+)\s+\S+\s+(\S+)\s+(\S+)/))){
        loads.push({offset:Number(m[1]),address:Number(m[2]),filesz:Number(m[3]),memsz:Number(m[4])});
    }else if((m=line.match(/\(NEEDED\).*\[(.+)\]/)))dependencies.push(m[1]);
    else if((m=line.match(/^\s*0x\w+\s+\((ANDROID_REL\w*|RELA|RELR)\)/)))formats.push(m[1]);
    else if((m=line.match(/^Relocation section '([^']+)'/)))dynamic=/^\.rel(a)?\.(dyn|plt)$/.test(m[1]);
    else if(dynamic&&(m=line.match(/^\s*\w+\s+([0-9a-f]+)\s+(R_ARM_\w+)/i))){
        kinds.add(m[2]);refs.add(parseInt(m[1],16)>>>8);
    }else if((m=line.match(/^\s*(\d+):\s+\w+\s+\d+\s+(\S+)\s+(\S+)\s+\S+\s+(\S+)\s+([^\s@]+)/))){
        const [,idx,type,bind,section,name]=m;
        if(section==='UND')imports.set(Number(idx),{name,type,bind});
        else if(/^(Java_|JNI_OnLoad$)/.test(name))jni.push(name);
    }
}
if(!loads.length||loads.some(l=>!Number.isSafeInteger(l.address+l.memsz)||l.filesz>l.memsz))throw Error('Invalid load segments');
const end=base+Math.max(...loads.map(l=>l.address+l.memsz));
const imported=[...imports].filter(([n])=>refs.has(n)).map(([,s])=>s).sort((a,b)=>a.name.localeCompare(b.name));
const missing=imported.filter(s=>!registry.has(s.name));
const allowed=['R_ARM_NONE','R_ARM_ABS32','R_ARM_REL32','R_ARM_GLOB_DAT','R_ARM_JUMP_SLOT','R_ARM_RELATIVE'];
const unsupported=[...kinds].filter(k=>!allowed.includes(k));
const blockers=[];
if(!compatible)blockers.push('not ARM32 LE ET_DYN');
if(end>limit)blockers.push('PT_LOAD overlaps HLE');
if(formats.length||unsupported.length)blockers.push('relocation format');
if(missing.length)blockers.push('unregistered imports');
if(!kinds.size)blockers.push('dynamic relocation coverage unknown');
const hex=n=>'0x'+n.toString(16);
const result={compatible,loads,base:hex(base),endExclusive:hex(end),oldLimit:hex(old),oldOverlap:Math.max(0,end-old),
    limit:hex(limit),headroom:limit-end,dependencies,relocations:[...kinds],unsupported,formats,
    imported:imported.map(x=>x.name),missing,gl:imported.filter(x=>/^gl[A-Z]/.test(x.name)).map(x=>x.name),
    jni:jni.sort(),blockers};
writeFileSync(output,JSON.stringify(result,null,2)+'\n',{flag:'wx'});
