// Only the host's verified ZIP index supplies file names. Guest opens are
// lookups into an immutable set of already-open read-only descriptors.
import fs from 'node:fs';
import {createHash} from 'node:crypto';

function digest(fd,offset,size,out){
    const hash=createHash('sha256'), buf=Buffer.alloc(1<<20);
    for(let pos=0;pos<size;pos+=buf.length){
        const n=Math.min(size-pos,buf.length);
        if(fs.readSync(fd,buf,0,n,offset+pos)!==n)throw Error('short media read');
        if(out!==undefined && fs.writeSync(out,buf,0,n,pos)!==n)throw Error('short media write');
        hash.update(buf.subarray(0,n));
    }
    return hash.digest('hex');
}

export function extractMedia(source,index,directory){
    const entries=[],names=new Set();
    let bytes=0;
    for(const [name,entry] of index){
        if(!/\.(gla|glza|mp4)$/i.test(name))continue;
        const folded=name.toLowerCase();
        if(!/^[a-z0-9_][a-z0-9_-]{0,150}\.(gla|glza|mp4)$/i.test(name) ||
           /^(con|prn|aux|nul|com\d|lpt\d)\./i.test(name) || names.has(folded))
            throw Error('unsafe or duplicate media name');
        if(entries.length>=128 || (bytes+=entry.size)>2**31)throw Error('media budget exceeded');
        names.add(folded);
        entries.push([name,entry]);
    }
    if(!entries.length)throw Error('no supported media');
    fs.mkdirSync(directory);
    const files=new Map(),manifest=[];
    try{
        for(const [name,{size,offset}] of entries){
            const path=directory+'/'+name;
            const out=fs.openSync(path,'wx');
            let sha256;
            try{sha256=digest(source,offset,size,out);}finally{fs.closeSync(out);}
            const fd=fs.openSync(path,'r');
            files.set(name,{fd,offset:0,size});
            if(fs.fstatSync(fd).size!==size || digest(fd,0,size)!==sha256)
                throw Error('media copy mismatch');
            manifest.push({name,size,sha256});
        }
        fs.writeFileSync(directory+'/index.json',JSON.stringify(manifest,null,2)+'\n',{flag:'wx'});
        return files;
    }catch(error){
        for(const {fd} of files.values())fs.closeSync(fd);
        throw error;
    }
}
