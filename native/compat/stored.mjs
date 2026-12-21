// Index a single-root, single-volume ZIP with stored members in place.
import fs from 'node:fs';
import {crc32} from 'node:zlib';

export function stored(fd,root){
    const check=(ok,why)=>{if(!ok)throw Error('ZIP '+why)};
    const get=(pos,n)=>{
        const b=Buffer.alloc(n);
        check(fs.readSync(fd,b,0,n,pos)===n,'short read');
        return b;
    };
    const end=fs.fstatSync(fd).size-22;
    const e=get(end,22);
    let p=e.readUInt32LE(16), next=0;
    const count=e.readUInt16LE(10);
    check(e.readUInt32LE()===0x06054b50 && !e.readUInt32LE(4) && !e.readUInt16LE(20) &&
        count && count<65535 && count===e.readUInt16LE(8) && p+e.readUInt32LE(12)===end,'directory');
    const cd=p,files=new Map();
    for(let i=0;i<count;i++){
        const c=get(p,46),n=c.readUInt16LE(28),size=c.readUInt32LE(24),start=c.readUInt32LE(42);
        check(c.readUInt32LE()===0x02014b50 && start===next && n<=4096 && size<=0x7fffffff &&
            c.readUInt32LE(20)===size && !(c.readUInt16LE(8)&~0x800) && !c.readUInt16LE(10) && !c.readUInt16LE(34),'expected contiguous stored entries');
        const raw=get(p+46,n);
        const name=new TextDecoder('utf-8',{fatal:true}).decode(raw);
        p+=46+n+c.readUInt16LE(30)+c.readUInt16LE(32);
        const h=get(start,30);
        check(h.readUInt32LE()===0x04034b50 && h.subarray(6,28).equals(c.subarray(8,30)) &&
            get(start+30,n).equals(raw) && name.startsWith(root+'/'),'member header or root');
        const offset=start+30+n+h.readUInt16LE(28);
        next=offset+size;
        check(next<=cd,'bounds');
        const key=name.slice(root.length+1);
        if(!key && !size)continue;
        check(!files.has(key)&&!/[\\:\x00-\x1f]/.test(key)&&key.split('/').every(x=>x&&x!=='.'&&x!=='..'),'name');
        let crc=0;
        for(let a=offset;a<next;a+=1<<20)crc=crc32(get(a,Math.min(next-a,1<<20)),crc);
        check(crc===c.readUInt32LE(16),'CRC '+key);
        files.set(key,{offset,size});
    }
    check(next===cd && p===end && files.size,'directory length');
    return files;
}
