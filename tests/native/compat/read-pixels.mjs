import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

const [core,driver]=process.argv.slice(2).map(p=>path.resolve(p));
const runner=fileURLToPath(new URL('../../../native/compat/probe.mjs',import.meta.url));
const env={...process.env,RD_PROBE_GL:path.join(core,'probe-gles.exe'),RD_PROBE_DRIVER:driver,RD_PROBE_SIZE:'8x4'};
const root=fs.mkdtempSync(path.join(core,'read-pixels-'));
console.log(root);
for(const op of [0,11,12,13]){
    const cwd=path.join(root,'case-'+op);
    fs.mkdirSync(cwd);
    fs.copyFileSync(path.join(core,'probe.wasm'),path.join(cwd,'probe.wasm'));
    fs.copyFileSync(path.join(core,'readpixels.so'),path.join(cwd,'module0.bin'));
    fs.writeFileSync(path.join(cwd,'dex.txt'),'');
    const plan=['org.synthetic.read','/sdcard/synthetic/','libreadcase.so'];
    for(const id of op?[op]:[1,2,3,4,5,6,7,8,9,10])
        plan.push('libreadcase.so demo/Read probe (I)I '+id);
    if(!op)for(let id=1;id<=10;id++)
        plan.push('libreadcase.so demo/Copy probe (I)I '+id);
    plan.push('@present');
    fs.writeFileSync(path.join(cwd,'plan.txt'),plan.join('\n')+'\n');
    const result=spawnSync(process.execPath,[runner],{cwd,env,encoding:'utf8',timeout:25000,windowsHide:true});
    const log=result.stdout+result.stderr;
    fs.writeFileSync(path.join(cwd,'probe.log'),log);
    assert.equal(result.status,op?1:0,log);
    if(op){
        assert.match(log,/invalid pixel readback range/,log);
        assert.ok(!fs.existsSync(path.join(cwd,'frame-1.rgba')));
    }else{
        assert.deepEqual(log.match(/^returned .*$/gm),Array(20).fill('returned Some(0)'),log);
        const data=fs.readFileSync(path.join(cwd,'frame-1.rgba'));
        assert.equal(data.length,128);
        for(let i=0;i<32;i++)assert.equal(data.readUInt32LE(4*i),i%8<4?0xff00ff00:0xff0000ff);
    }
}
console.log('PASS guest FBO readback, texture copies, alignment, errors, sentinels and memory bounds');
