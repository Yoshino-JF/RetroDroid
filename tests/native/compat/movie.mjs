// Optional offline integration test. Needs the local comparison cache, no APK.
import fs from 'node:fs';
import assert from 'node:assert/strict';
import {stored} from '../../../native/compat/stored.mjs';
import {decodeMovie} from '../../../native/compat/movie.mjs';
const fd=fs.openSync(process.argv[2],'r');
try {
    const entry=stored(fd,'GloftN2HP').get('GLVideo.mp4');
    assert(entry);
    assert.throws(()=>decodeMovie(fd,null),/missing/);
    assert.throws(()=>decodeMovie(fd,{...entry,size:(64<<20)+1}),/oversized/);
    assert.throws(()=>decodeMovie(fd,{...entry,size:entry.size-4096}),/movie decoder/);
    const info=decodeMovie(fd,entry);
    assert.deepEqual(info,{width:640,height:360,frames:5544});
    console.log('PASS missing, oversized, truncated and full offline movie',info);
}finally{fs.closeSync(fd);}
