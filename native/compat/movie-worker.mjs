// Standalone, no WASI. Feed one MP4 on stdin, use only the decoder's memory FS.
import fs from 'node:fs';
import {createRequire} from 'node:module';
import {fileURLToPath} from 'node:url';

try{
    const input=fs.readFileSync(0);
    if(input.length<16||input.length>(64<<20)||input.toString('ascii',4,8)!=='ftyp')throw Error('invalid MP4');
    // Some demuxers tolerate a partial final moov when the video index is
    // present but the audio tables are incomplete. Require complete boxes.
    let hasMedia=false,hasIndex=false;
    for(let p=0;p<input.length;){
        if(p+8>input.length)throw Error('truncated MP4 header');
        const type=input.toString('ascii',p+4,p+8);
        const size=input.readUInt32BE(p);
        if(size<8||size>input.length-p)throw Error('unsupported or truncated MP4 box');
        if(type==='mdat')hasMedia=true;
        if(type==='moov')hasIndex=true;
        p+=size;
    }
    if(!hasMedia||!hasIndex)throw Error('missing MP4 data or index');
    globalThis.self={location:{href:'file:///ffmpeg-core.js'}};
    const base=fileURLToPath(new URL('../../.tools/ffmpeg-core-0.12.10/package/dist/umd/ffmpeg-core',import.meta.url));
    const create=createRequire(import.meta.url)(base+'.js');
    const core=await create({wasmBinary:fs.readFileSync(base+'.wasm')});
    core.setLogger(()=>{});
    core.FS.writeFile('input.mp4',input);
    const args=['-v','error','-protocol_whitelist','file','-f','mov'];
    core.setTimeout(2500);
    core.ffprobe(...args,'-select_streams','v:0','-show_entries','stream=width,height,nb_frames','-of','json','-o','info.json','input.mp4');
    // This ffprobe wrapper may leave ret unset (-1). Require complete metadata
    // below and an independent successful decode with the same frame count.
    if(core.ret!==0 && core.ret!==-1)throw Error('invalid video container');
    const [stream]=JSON.parse(core.FS.readFile('info.json',{encoding:'utf8'})).streams;
    const {width,height}=stream,frames=Number(stream.nb_frames);
    if(![width,height,frames].every(x=>Number.isSafeInteger(x)&&x>0)||
       width>1920||height>1080||frames>7200||frames*width*height>1.5e9)throw Error('unsupported stream extent '+[width,height,frames]);
    core.reset();
    core.setTimeout(15000);
    core.exec('-xerror','-progress','progress.txt','-nostats',...args,'-i','input.mp4',
        '-map','0:v:0','-map','0:a:0?','-vsync','0','-f','null','-');
    if(core.ret!==0)throw Error('decode failed, exit '+core.ret);
    const progress=core.FS.readFile('progress.txt',{encoding:'utf8'}).trim();
    const count=Number([...progress.matchAll(/^frame=(\d+)$/gm)].at(-1)?.[1]);
    if(!progress.endsWith('progress=end')||count!==frames)throw Error('incomplete video '+count+'/'+frames);
    console.log(JSON.stringify({width,height,frames:count}));
}catch(err){
    console.error('video worker: '+String(err.message).slice(0,160));process.exitCode=1;
}
