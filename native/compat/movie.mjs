import fs from 'node:fs';
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';

export function decodeMovie(fd,entry){
    if(!entry||entry.size<16||entry.size>(64<<20))throw Error('missing or oversized movie');
    const input=Buffer.alloc(entry.size);
    if(fs.readSync(fd,input,0,input.length,entry.offset)!==input.length)throw Error('short movie');
    const worker=fileURLToPath(new URL('./movie-worker.mjs',import.meta.url));
    const tool=fileURLToPath(new URL('../../.tools/ffmpeg-core-0.12.10/package/',import.meta.url));
    const r=spawnSync(process.execPath,['--permission','--allow-fs-read='+tool,worker],
        {input,env:{SystemRoot:process.env.SystemRoot},timeout:19000,maxBuffer:16384,windowsHide:true,encoding:'utf8'});
    if(r.error||r.status!==0)throw Error('movie decoder '+(r.error?.message??r.stderr.slice(-320)));
    const info=JSON.parse(r.stdout);
    if(![info.width,info.height,info.frames].every(x=>Number.isSafeInteger(x)&&x>0))throw Error('bad video result');
    return info;
}
