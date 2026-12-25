import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

const [core,driver]=process.argv.slice(2).map(p=>path.resolve(p));
const runner=fileURLToPath(new URL('../../../native/compat/probe.mjs',import.meta.url));
const env={...process.env,RD_PROBE_GL:path.join(core,'probe-gles.exe'),RD_PROBE_DRIVER:driver,RD_PROBE_SIZE:'8x4'};
const root=fs.mkdtempSync(path.join(core,'buffer-probe-'));
console.log(root);
// Reuse the context for the valid sequence to exercise name recycling.
for(const invalid of [false,true]){
    const cwd=path.join(root,invalid?'stale':'draw');
    fs.mkdirSync(cwd);
    fs.copyFileSync(path.join(core,'probe.wasm'),path.join(cwd,'probe.wasm'));
    fs.copyFileSync(path.join(core,'bufferprobe.so'),path.join(cwd,'module0.bin'));
    fs.writeFileSync(path.join(cwd,'dex.txt'),'');
    const plan=['org.synthetic.buffer','/sdcard/synthetic/','libbuffer.so'];
    for(const op of invalid?[10]:[1,2,3,4,5,6,7,8,9]){
        plan.push('libbuffer.so demo/Buffer probe (I)I '+op,'@present');
    }
    fs.writeFileSync(path.join(cwd,'plan.txt'),plan.join('\n')+'\n');
    const result=spawnSync(process.execPath,[runner],{cwd,env,encoding:'utf8',timeout:20000,windowsHide:true});
    const log=result.stdout+result.stderr;
    fs.writeFileSync(path.join(cwd,'probe.log'),log);
    if(invalid){
        assert.equal(result.status,1,log);
        assert.match(log,/unset enabled vertex attribute/,log);
        assert.ok(!fs.existsSync(path.join(cwd,'frame-1.rgba')));
        console.log('PASS recycled buffer name cannot revive a deleted vertex attribute');
        continue;
    }
    assert.equal(result.status,0,log);
    assert.deepEqual(log.match(/^returned .*$/gm),Array(9).fill('returned Some(0)'),log);
    // The probe reports every frame but only saves the first one in this range.
    assert.deepEqual(log.match(/^frame=.*$/gm),Array.from({length:9},(_,i)=>'frame='+(i+1)+' differingRGB=16'),log);
    const pixels=fs.readFileSync(path.join(cwd,'frame-1.rgba'));
    assert.equal(pixels.length,128);
    for(let i=0;i<32;i++)
        assert.equal(pixels.readUInt32LE(i*4),i%8<4?0xff00ff00:0xffff0000,'buffer pixel '+i);
    console.log('PASS GLES array and element deletion, rebinding and indexed draws across nine frames');
}
