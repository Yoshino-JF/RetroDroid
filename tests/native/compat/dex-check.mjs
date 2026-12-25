import fs from 'node:fs';
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import path from 'node:path';
import assert from 'node:assert/strict';

if(process.argv[2]!=='--worker'){
    const result=spawnSync(process.execPath,[fileURLToPath(import.meta.url),'--worker',...process.argv.slice(2)],{
        encoding:'utf8',timeout:8000,maxBuffer:1<<16,env:{}
    });
    if(result.error)throw result.error;
    process.stdout.write(result.stdout);
    process.stderr.write(result.stderr);
    process.exit(result.status??1);
}
const [, , ,wasm,dir,profileFile]=process.argv;
const module=new WebAssembly.Module(fs.readFileSync(wasm));
assert.deepEqual(WebAssembly.Module.imports(module),[]);
const api=new WebAssembly.Instance(module).exports;
function run(name){
    try{return api[name]();}
    catch(err){
        const at=api.failure_line();
        const file=['Rust runtime','dex-check.rs','dex-replay.rs'][Math.floor(at/100000)];
        if(at)console.error('Failed check at '+file+':'+at%100000);
        throw err;
    }
}
assert.equal(run('check'),1);
console.log('PASS isolated DEX fixture, calls, exceptions, resource dispatch and bounds');
if(dir){
    const profile=JSON.parse(fs.readFileSync(profileFile,'utf8'));
    assert(/^[a-zA-Z0-9_-]+\.json$/.test(profile.plan),'expected adjacent plan filename');
    const plan=JSON.parse(fs.readFileSync(path.join(path.dirname(profileFile),profile.plan),'utf8'));
    const {resourceCheck,resourceLifecycle,indexedResource}=plan;
    const allowed=new Set([...plan.dexCallbacks,...plan.surfaceDexCallbacks]);
    const rows=[plan.package.replaceAll('.','/'),profile.owner];
    for(const [name,offset,value] of profile.getters){
        assert(allowed.has(profile.owner+'.'+name+'()[B'));
        rows.push([name,offset??'-',value].join(' '));
    }
    const {renderer,view,init,native,reader}=resourceLifecycle;
    rows.push('--',...resourceCheck.method.split('.'),resourceCheck.id.slice(2),renderer,view,init,native,reader,
        indexedResource.bytes,indexedResource.length);
    function checked(file,digest){
        const p=path.join(dir,file),st=fs.lstatSync(p);
        assert(st.isFile() && st.size>0 && st.size<=4<<20,'unexpected sample file');
        const data=fs.readFileSync(p);
        assert(createHash('sha256').update(data).digest('hex')===digest,'unrecognized replay input '+file);
        return data;
    }
    const inputs=[checked('callback.dex',profile.dex),checked('check.ogg',profile.audio),Buffer.from(rows.join('\n'))];
    for(const [slot,data] of inputs.entries()){
        const ptr=api.reserve_input(slot,data.length);
        new Uint8Array(api.memory.buffer,ptr,data.length).set(data);
    }
    const total=run('replay');
    assert.equal(total,profile.getters.length+4);
    console.log('PASS '+total+' audited DEX callback checks, zero WebAssembly imports');
}
