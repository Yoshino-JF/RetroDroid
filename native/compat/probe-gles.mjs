import {Worker,workerData,isMainThread,parentPort} from 'node:worker_threads';
import {spawn} from 'node:child_process';

// Keep the GL context on a separate process. The synchronous wasm import
// waits only on this worker, which services one bounded reply at a time.
const limit=65536;
if(!isMainThread){
    const {exe,width,height,shared}=workerData;
    const status=new Int32Array(shared,0,1);
    const out=new Uint8Array(shared,4);
    const child=spawn(exe,[String(width),String(height)],{
        windowsHide:true,stdio:['pipe','pipe','inherit'],timeout:30000
    });
    function finish(n){
        Atomics.store(status,0,n);
        Atomics.notify(status,0);
    }
    function failed(){
        finish(-1);
        parentPort.close();
        child.kill();
    }
    child.once('error',failed);
    child.stdin.on('error',failed);
    child.once('exit',()=>{finish(-1);parentPort.close();});
    let pending=Buffer.alloc(0);
    child.stdout.on('data',chunk=>{
        pending=Buffer.concat([pending,chunk]);
        if(pending.length<4)return;
        const n=pending.readUInt32LE(0);
        if(!n||n>limit||pending.length>n+4)return failed();
        if(pending.length===n+4){
            out.set(pending.subarray(4));
            pending=Buffer.alloc(0);
            finish(n);
        }
    });
    parentPort.on('message',msg=>{
        if(msg===null){child.stdin.end();return;}
        const cmd=Buffer.alloc(20);
        cmd.writeUInt32LE(msg.op,0);
        msg.args.forEach((v,i)=>cmd.writeUInt32LE(v,4+i*4));
        child.stdin.write(cmd);
        if(msg.bytes?.length)child.stdin.write(msg.bytes);
    });
}
export function openGL(exe,width,height){
    if(![width,height].every(v=>Number.isInteger(v)&&v>=1&&v<=4096))throw Error('invalid surface');
    const shared=new SharedArrayBuffer(limit+4);
    const status=new Int32Array(shared,0,1);
    const worker=new Worker(new URL(import.meta.url),{workerData:{exe,width,height,shared}});
    let budget=128<<20;
    function exchange(op,args,bytes){
        if(Atomics.exchange(status,0,0)<0)throw Error('GLES closed');
        // A view may point into the entire wasm heap. Only copy this range.
        const owned=bytes?new Uint8Array(bytes):null;
        worker.postMessage({op,args,bytes:owned},owned?[owned.buffer]:[]);
        const waited=Atomics.wait(status,0,0,5000);
        const n=Atomics.load(status,0);
        if(waited==='timed-out'||n<1||n>limit)throw Error('GLES failed or timed out: '+op+' '+args[0].toString(16));
        return Buffer.from(new Uint8Array(shared,4,n));
    }
    return {
        shader(op,id=0,param=0,bytes=new Uint8Array()){
            if(![op,id,param].every(v=>Number.isInteger(v)&&v>=0&&v<=0xffffffff)||
               op<60||op>88||!(bytes instanceof Uint8Array)||bytes.length>(op>=86?(16<<20)+24:1048576)||
               (op<76&&op!==62&&op!==68&&op!==69&&bytes.length))throw Error('invalid shader request');
            return exchange(op,[id,param,bytes.length],bytes);
        },
        pixels(){
            const rgba=Buffer.alloc(width*height*4);
            const step=Math.floor(limit/(width*4));
            for(let y=0;y<height;y+=step){
                const rows=Math.min(step,height-y);
                const b=exchange(56,[y,rows]);
                if(b.length!==rows*width*4)throw Error('short readback');
                b.copy(rgba,y*width*4);
            }
            return rgba;
        },
        deleteObjects(kind,count,bytes){
            if(!Number.isInteger(kind)||kind<0||kind>3)throw Error('unknown deletion object type');
            const signed=count|0;
            if(!Number.isInteger(count)||count<0||count>0xffffffff||signed>4096||
               (signed>0?!(bytes instanceof Uint8Array)||bytes.length!==signed*4:bytes!==null))
                throw Error('invalid object name array');
            const reply=exchange(57,[count,bytes?.length??0,kind],bytes);
            if(reply.length!==4)throw Error('invalid object deletion reply');
            return reply.readUInt32LE();
        },
        texture(op,words,bytes){
            const copy=op===89 || op===90;
            if((!copy && op!==54 && op!==55)||!(words instanceof Uint8Array)||words.length!==32 ||
               !(bytes instanceof Uint8Array)||bytes.length>(16<<20)||(copy && bytes.length))
                throw Error('invalid texture request');
            const header=Buffer.from(words.buffer,words.byteOffset,32);
            const k=op===90?24:op===89?20:op===55?16:12;
            const width=header.readUInt32LE(k),height=header.readUInt32LE(k+4);
            if(width>4096||height>4096||width*height*4>budget||
               (copy && width*height*4>(16<<20)))throw Error('texture limit');
            budget-=width*height*4;
            const reply=exchange(op,[bytes.length],Buffer.concat([words,bytes]));
            if(reply.length!==4)throw Error('invalid texture reply');
            return reply.readUInt32LE();
        },
        buffer(op,target,n=0,param=0,bytes=null){
            if(![50,51,52,53].includes(op)||![0x8892,0x8893].includes(target)||
               !Number.isInteger(n)||n<0||n>(16<<20)||n>budget||
               !Number.isInteger(param)||param<0||param>(16<<20)||
               (bytes!==null&&(!(bytes instanceof Uint8Array)||bytes.length!==n))||
               (op===50&&![0x88e0,0x88e4,0x88e8].includes(param))||
               (op===51&&n&&!bytes)||(op===52&&(n||param))||
               (op>=52&&bytes)||(op===53&&(!n||n>limit))||
               ((op===51||op===53)&&param+n>(16<<20)))throw Error('invalid buffer request');
            budget-=n;
            const answer=exchange(op,[target,n,param,bytes?.length??0],bytes);
            if(answer.length!==(op===53?n:4))throw Error('bad buffer response');
            return answer;
        },
        query(op,name,...rest){
            const args=[name,...rest];
            if(!Number.isInteger(op)||!((op>=1&&op<=8)||(op>=10&&op<=49)||op===58||op===59)||
               (op>=5&&op<=8&&(name===0||name>4096))||
               args.length>4 || (op<10 && name>65535) ||
               !args.every(v=>Number.isInteger(v)&&v>=0&&v<=0xffffffff))
                throw Error('invalid GLES request');
            // Zero-length packets are not valid on the pipe. An empty GL
            // format list, however, is valid and writes no destination words.
            if((op===2 || op===3) && (name===0x8df8 || name===0x86a3)){
                const count=exchange(2,[name===0x8df8?0x8df9:0x86a2]);
                if(count.length!==4)throw Error('bad format count');
                if(count.readUInt32LE()===0)return Buffer.alloc(0);
            }
            if(op===59){
                const [x,y,w,h]=args;
                const n=4*w*h;
                if(args.length!==4 || !w || !h || w>4096 || h>4096 ||
                   (x|0)+w>0x7fffffff || (y|0)+h>0x7fffffff || n>limit-4 || n>budget)
                    throw Error('invalid pixel readback');
                budget-=n;
                const packet=exchange(op,args);
                if(packet.length<4 || packet.length!==(packet.readUInt32LE()?4:n+4))
                    throw Error('bad pixel readback reply');
                return packet;
            }
            return exchange(op,args);
        },
        close(){worker.postMessage(null);}
    };
}
