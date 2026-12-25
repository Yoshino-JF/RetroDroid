import assert from 'node:assert/strict';
import fs from 'node:fs';
import {extractMedia} from '../../../native/compat/extract-media.mjs';

// Only test-owned files, in a new directory. No library or game code is run.
const root=fs.mkdtempSync('out/extract-test-');
const file=root+'/input';
const input=Buffer.alloc((1<<20)+32,83);
input[0]=0;
input[input.length-1]=90;
fs.writeFileSync(file,input,{flag:'wx'});
const fd=fs.openSync(file,'r');
const span={offset:1,size:input.length-1};
try{
    const files=extractMedia(fd,new Map([
        ['a.gla',span],['b.glza',{offset:0,size:1}],['intro.mp4',{offset:1,size:0}],
        ['saves.dat',span],['lib.so',span],['hook.dex',span],['private.save',span]
    ]),root+'/media');
    try{
        assert.deepEqual([...files.keys()],['a.gla','b.glza','intro.mp4']);
        assert.deepEqual(fs.readdirSync(root+'/media').sort(),['a.gla','b.glza','index.json','intro.mp4']);
        assert.deepEqual(fs.readFileSync(files.get('a.gla').fd),input.subarray(1));
        assert.deepEqual(fs.readFileSync(files.get('b.glza').fd),input.subarray(0,1));
        assert.throws(()=>fs.writeSync(files.get('a.gla').fd,Buffer.from('X')));
        assert.throws(()=>extractMedia(fd,new Map([['a.gla',span]]),root+'/media'),{code:'EEXIST'});
    }finally{for(const {fd} of files.values())fs.closeSync(fd);}
    for(const name of ['../x.gla','C:x.mp4','NUL.gla','a/b.glza','A.GLA']){
        assert.throws(()=>extractMedia(fd,new Map([['a.gla',span],[name,span]]),root+'/bad'),/unsafe/);
    }
    assert.throws(()=>extractMedia(fd,new Map([['a.gla',{offset:32,size:input.length}]]),root+'/short'),/short/);
    assert.throws(()=>extractMedia(fd,new Map([['a.gla',{offset:0,size:2**31+1}]]),root+'/large'),/budget/);
    assert.throws(()=>extractMedia(fd,new Map([['a.so',span]]),root+'/none'),/no supported/);
    console.log('PASS media extraction',root);
}finally{fs.closeSync(fd);}
