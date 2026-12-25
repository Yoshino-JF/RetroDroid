import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

const [core,driver]=process.argv.slice(2).map(p=>path.resolve(p));
const runDir=fs.mkdtempSync(path.join(core,'display-probe-'));
const runner=fileURLToPath(new URL('../../../native/compat/probe.mjs',import.meta.url));
const plan=['org.synthetic.display','/sdcard/synthetic/','libdisplayprobe.so',
    '@lifecycle 320 180 2 1 1 1 0',
    'libdisplayprobe.so demo/Display processInit ()I',
    'libdisplayprobe.so demo/Display init (II)I 400 240',
    'libdisplayprobe.so demo/Display resize (II)I 320 180',
    'libdisplayprobe.so demo/Display frame ()I'];
for(const [name,config] of [['default',undefined],['preferred','5,6,5,0,16,8']]){
    const cwd=path.join(runDir,name);
    fs.mkdirSync(cwd);
    fs.copyFileSync(path.join(core,'probe.wasm'),path.join(cwd,'probe.wasm'));
    fs.copyFileSync(path.join(core,'displayprobe.so'),path.join(cwd,'module0.bin'));
    fs.writeFileSync(path.join(cwd,'dex.txt'),'');
    fs.writeFileSync(path.join(cwd,'plan.txt'),plan.join('\n')+'\n');
    const env={...process.env,RD_PROBE_GL:path.join(core,'probe-gles.exe'),RD_PROBE_DRIVER:driver,RD_PROBE_SIZE:'320x180'};
    if(config===undefined)delete env.RD_PROBE_EGL_CONFIG;
    else env.RD_PROBE_EGL_CONFIG=config;
    const result=spawnSync(process.execPath,[runner],{cwd,env,encoding:'utf8',timeout:35000,windowsHide:true});
    const log=result.stdout+result.stderr;
    fs.writeFileSync(path.join(cwd,'probe.log'),log);
    assert.equal(result.status,0,log);
    assert.match(log,/calling demo\/Display\.init\(II\)I \[400, 240\]/,log);
    assert.match(log,/calling demo\/Display\.resize\(II\)I \[320, 180\]/,log);
    assert.deepEqual(log.match(/^returned .*$/gm),Array(5).fill('returned Some(0)'),log);
    if(config===undefined)assert.doesNotMatch(log,/^EGL config /m,log);
    else assert.match(log,/^EGL config red=\d+ green=\d+ blue=\d+ alpha=\d+ depth=\d+ stencil=\d+/m,log);
    const pixels=fs.readFileSync(path.join(cwd,'frame-1.rgba'));
    assert.equal(pixels.length,320*180*4);
    for(let i=0;i<320*180;i++){
        assert.equal(pixels.readUInt32LE(4*i),i%320<160 ? 0xff0000ff : 0xffff0000);
    }
    console.log('PASS WASM display 400x240, surface 320x180, byte-exact split frame '+name+' '+cwd);
}
