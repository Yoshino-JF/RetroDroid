// Load only our local interpreter as WebAssembly, never an APK or guest library.
// No WASI, dynamic loader, network, host paths, guest-controlled syscalls or JIT bridge.
import fs from 'node:fs';
import {stored} from './stored.mjs';
import {extractMedia} from './extract-media.mjs';
import {decodeMovie} from './movie.mjs';
import {openGL} from './probe-gles.mjs';
import {buildStrings} from './build-strings.mjs';
import {JavaAudit} from './java-audit.mjs';
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';

if(process.argv[2]!=='--worker'){
    const result=spawnSync(process.execPath,[fileURLToPath(import.meta.url),'--worker',...process.argv.slice(2)],{
        timeout:30000,maxBuffer:1024*1024,encoding:'utf8',env:process.env.RD_PROBE_GL?{
            RD_PROBE_GL:process.env.RD_PROBE_GL,RD_PROBE_SIZE:process.env.RD_PROBE_SIZE,
            PATH:process.env.RD_PROBE_DRIVER,SystemRoot:process.env.SystemRoot,
            ...(process.env.RD_PROBE_EGL_CONFIG?{RD_PROBE_EGL_CONFIG:process.env.RD_PROBE_EGL_CONFIG}:{}),
            ...(process.env.RD_PROBE_ATC_CAPS==='1'?{RD_PROBE_ATC_CAPS:'1'}:{}),
            ...(process.env.RD_WARP?{RD_WARP:'1'}:{})
        }:{}
    });
    process.stdout.write(result.stdout??'');
    process.stderr.write(result.stderr??'');
    if(result.error)console.error(result.error.message);
    process.exit(result.status??124);
}
const wasm=new WebAssembly.Module(fs.readFileSync('probe.wasm'));
const expected=['input','report','resource','gpu','transfer','texture','elapsed_ms','present','shader'];
const imports=WebAssembly.Module.imports(wasm);
if(imports.some(x=>x.name==='movie'))expected.push('movie');
if(imports.some(x=>x.name==='display'))expected.push('display');
if(imports.length!==expected.length || imports.some(x=>x.module!=='probe'||x.kind!=='function'||!expected.includes(x.name)))throw Error('unexpected wasm import');
const slots=[fs.readFileSync('plan.txt')];
const callbackDex=fs.existsSync('callback.dex')?fs.readFileSync('callback.dex'):null;
const plan=slots[0].toString('utf8').split(/\r?\n/);
const names=plan[2].trim().split(/\s+/);
if(names.length>16)throw Error('too many inputs');
for(let i=0;i<names.length;i++) slots.push(fs.readFileSync('module'+i+'.bin'));
// Only accept complete, two-code-unit static methods returning a literal.
const dex=fs.readFileSync('dex.txt','utf8').replaceAll('\r','');
const constants=[];
let checkResource;
if(fs.existsSync('resource-check.txt')){
    const check=fs.readFileSync('resource-check.txt','utf8').trim();
    if(!callbackDex || !/^[\w/]+\.\w+ 7f[\da-f]{6}$/.test(check))throw Error('invalid resource check');
    constants.push('@resource '+check);
    checkResource=fs.readFileSync('check.ogg');
    if(fs.existsSync('resource-lifecycle.txt')){
        const lifecycle=fs.readFileSync('resource-lifecycle.txt','utf8').trim();
        if(!/^[\w/]+ [\w/]+ \w+ \w+ \w+(?: \w+ \w+)?$/.test(lifecycle))throw Error('invalid resource lifecycle');
        constants.push('@resource-lifecycle '+lifecycle);
    }
}
const constant=/access\s*:\s*0x[0-9a-f]+ \([^)\n]*\bSTATIC\b[^)\n]*\)\n\s*code\s*-\n\s*registers\s*:\s*1\n\s*ins\s*:\s*0\n\s*outs\s*:\s*0\n\s*insns size\s*:\s*2 16-bit code units\n[^\n]*\|[^\n]*\] ([\w$.]+)\.(\w+):\(\)([IZ])\n[^\n]*\|0000: const\/4 v0, #int (-?\d+) [^\n]*\n[^\n]*\|0001: return v0\s*\n\s*catches\s*:\s*\(none\)/g;
for(const [,cls,method,type,val] of dex.matchAll(constant))
    constants.push(cls.replaceAll('.','/')+'.'+method+'()'+type+' '+val);
if(fs.existsSync('raw.txt')){
    for(const row of fs.readFileSync('raw.txt','utf8').split(/\r?\n/).filter(Boolean)){
        const [key,slot]=row.split(' ');
        if(!key.endsWith('()[B')||!/^\d+$/.test(slot)||+slot!==slots.filter((_,i)=>i>=18).length+18)throw Error('bad raw binding');
        slots[+slot]=fs.readFileSync('raw'+slot+'.bin');
        constants.push(key+' '+slot);
    }
}
// Match only a complete static no-arg ASCII literal -> String.getBytes() body.
const literal=/access\s*:\s*0x[0-9a-f]+ \([^)\n]*\bSTATIC\b[^)\n]*\)\n\s*code\s*-\n\s*registers\s*:\s*1\n\s*ins\s*:\s*0\n\s*outs\s*:\s*1\n\s*insns size\s*:\s*7 16-bit code units\n[^\n]*\|[^\n]*\] ([\w$.]+)\.(\w+):\(\)\[B\n[^\n]*\|0000: const-string v0, "([a-zA-Z0-9_ .-]{1,128})" [^\n]*\n[^\n]*\|0002: invoke-virtual \{v0\}, Ljava\/lang\/String;.getBytes:\(\)\[B [^\n]*\n[^\n]*\|0005: move-result-object v0\s*\n[^\n]*\|0006: return-object v0\s*\n\s*catches\s*:\s*\(none\)/g;
let slot=Math.max(slots.length,18);
for(const [,cls,method,val] of dex.matchAll(literal)){
    constants.push(cls.replaceAll('.','/')+'.'+method+'()[B '+slot);
    slots[slot++]=Buffer.from(val);
}
const surfaceSites=new Map();
const approved=new Set(plan.filter(x=>x.startsWith('@dex ')).map(x=>x.slice(5)));
for(const [key,bytes] of buildStrings(dex,!!process.env.RD_PROBE_GL,surfaceSites)){
    const site=approved.has(key)?surfaceSites.get(key):undefined;
    constants.push(key+' '+slot+(site===undefined?'':' '+site));
    slots[slot++]=bytes;
}
const activity=fs.existsSync('activity.txt')?fs.readFileSync('activity.txt','utf8').trim():'';
if(fs.existsSync('display.txt')){
    const modes=fs.readFileSync('display.txt','utf8').trim().split(/\r?\n/);
    if(modes.length!==2||modes[0]===modes[1]||modes.some(x=>!/^\w[\w/]*\.\w+\(\)V$/.test(x)))
        throw Error('invalid display methods');
    modes.forEach((binding,i)=>constants.push(binding+' '+i));
}
if(checkResource){
    if(slot>=65534)throw Error('reserved resource slot');
    slots[65534]=checkResource;
}
slots[17]=Buffer.from(activity+'\n'+constants.join('\n')+'\n');
const args=process.argv.slice(3);
const extract=args[0]==='--extract-media';
if(extract)args.shift();
let movieSource,comparison;
if(args.at(-2)==='--movie'){
    if(extract && (args.length!==3 || args[0]!==args[2]))throw Error('media inputs differ');
    if(!expected.includes('movie'))throw Error('rebuild probe with movie support');
    const {root,entry,compare}=JSON.parse(fs.readFileSync('movie.json','utf8'));
    const fd=fs.openSync(args.pop(),'r');
    args.pop();
    const index=stored(fd,root);
    movieSource={fd,entry:index.get(entry),name:root+'/'+entry};
    if(compare===true){
        if(args.length)throw Error('cannot overlay comparison on game cache');
        // Isolated A/B only. Do not expose configuration, saves or executable code.
        comparison=new Map([...index].filter(([k])=>/^[a-zA-Z0-9_]+\.(gla|glza)$/.test(k)));
        fs.writeSync(1,'Cross-version resource experiment source='+root+' archives='+comparison.size+'\n');
    }
}
if(args.length>1)throw Error('unexpected resource arguments');
const payload=comparison?movieSource.fd:args.length?fs.openSync(args[0],'r'):undefined;
const root=plan[1].split('/').at(-2);
const original=comparison??(payload===undefined?new Map():stored(payload,root));
const extracted=extract?extractMedia(payload,original,'media'):null;
// Keep the exact same read-only namespace as the matched archive.
// Only media gets a different backing file.
const files=extract?new Map([...original,...extracted]):original;
if(extract){
    if(movieSource){
        const {entry}=JSON.parse(fs.readFileSync('movie.json','utf8'));
        const local=extracted.get(entry);
        if(!local || movieSource.name!==root+'/'+entry)throw Error('movie not in matched media');
        movieSource={fd:local.fd,entry:local,name:movieSource.name};
    }
    fs.writeSync(1,'Verified extracted media='+extracted.size+' in-place='+ (original.size-extracted.size)+'\n');
}
const mediaReads=new Map();
const misses=new Map();
const resourceRanges={reads:0,expectedBytes:0,actualBytes:0,shortReads:0,clipped:0,atOrPastEof:0,errors:0};
const reportLimit=500, reportBytesLimit=256*1024;
const recentReportLimit=32, recentReportBytesLimit=64*1024;
let reports=0, reportBytes=0, overflowReports=0, recentReportBytes=0;
const recentReports=[];
function writeReport(line){
    const output=line.replace(/[\x00-\x1f\x7f]/g,' ')+'\n';
    const bytes=Buffer.byteLength(output);
    if(!overflowReports && reports<reportLimit && reportBytes+bytes<=reportBytesLimit){
        reports++;
        reportBytes+=bytes;
        fs.writeSync(1,output);
        return;
    }
    overflowReports++;
    while(recentReports.length && (recentReports.length>=recentReportLimit || recentReportBytes+bytes>recentReportBytesLimit)){
        recentReportBytes-=recentReports.shift().bytes;
    }
    recentReports.push({output,bytes});
    recentReportBytes+=bytes;
}
function flushReports(){
    const omitted=overflowReports-recentReports.length;
    if(omitted)fs.writeSync(1,'Diagnostic reports omitted='+omitted+'\n');
    for(const {output} of recentReports)fs.writeSync(1,output);
}
const view=(p,n)=>new Uint8Array(instance.exports.memory.buffer,p>>>0,n>>>0);
const text=(p,n)=>Buffer.from(view(p,n)).toString('utf8');
const gl=process.env.RD_PROBE_GL?openGL(process.env.RD_PROBE_GL,...process.env.RD_PROBE_SIZE.split('x').map(Number)):null;
const advertiseAtc=process.env.RD_PROBE_ATC_CAPS==='1';
const atcFormats=[0x8c92,0x8c93,0x87ee];
let compressedFormats;
function queryGpu(op,name,b,c,d){
    if((op===2 || op===3) && (name===0x8b9a || name===0x8b9b)){
        // The bounded guest readback path accepts this pair even when
        // the driver has a different preferred format for the current FBO.
        const value=name===0x8b9a?0x1401:0x1908;
        const out=Buffer.alloc(4);
        if(op===2)out.writeUInt32LE(value);
        else out.writeFloatLE(value);
        return out;
    }
    if(advertiseAtc && (op===2 || op===3) && (name===0x86a2 || name===0x86a3)){
        if(!compressedFormats){
            const count=gl.query(2,0x86a2).readUInt32LE();
            if(count>4096)throw Error('bad compressed format count');
            const source=count?gl.query(2,0x86a3):Buffer.alloc(0);
            if(source.length!==count*4)throw Error('bad compressed format list');
            compressedFormats=Array.from({length:count},(_,i)=>source.readUInt32LE(i*4));
            for(const format of atcFormats){
                if(!compressedFormats.includes(format))compressedFormats.push(format);
            }
        }
        const values=name===0x86a2?[compressedFormats.length]:compressedFormats;
        const reply=Buffer.alloc(values.length*4);
        values.forEach((value,i)=>{
            if(op===2)reply.writeUInt32LE(value,i*4);
            else reply.writeFloatLE(value,i*4);
        });
        return reply;
    }
    const reply=gl.query(op,name,b,c,d);
    if(advertiseAtc && op===1 && name===0x1f03){
        const extension='GL_AMD_compressed_ATC_texture';
        const extensions=reply.subarray(0,-1).toString('ascii').split(' ');
        // Keep the added token away from the end for legacy space-delimited readers.
        if(!extensions.includes(extension))return Buffer.concat([Buffer.from(extension+' '),reply]);
        if(extensions[extensions.length-1]===extension)return Buffer.concat([reply.subarray(0,-1),Buffer.from(' \0')]);
    }
    return reply;
}
const origin=performance.now();
let frame=0,saved=0,stereoRequested=false;
const trace=plan[3]==='@trace-graphics';
const audit=plan[trace?4:3]==='@trace-java'?new JavaAudit():null;
let traces=0,draws=0,clears=0,lastTime=0;
const detail=line=>{
    if(++traces>2048)throw Error('graphics trace limit');
    fs.writeSync(1,'trace '+line+'\n');
};
function rgbDifference(rgba){
    let different=0;
    for(let i=4;i<rgba.length;i+=4)
        if(rgba[i]!==rgba[0]||rgba[i+1]!==rgba[1]||rgba[i+2]!==rgba[2])different++;
    return different;
}
function shaderTrace(op,id,param,bytes){
    if(op>=76 && op<=86 && (draws<2 || op===86)){
        const b=Buffer.from(bytes.buffer,bytes.byteOffset,bytes.byteLength);
        if(op===86){
            const [size,type,norm,stride,offset,buffer]=[0,4,8,12,16,20].map(i=>b.readUInt32LE(i));
            let line='attr frame='+(frame+1)+' index='+id+' size='+size+' type='+type+' norm='+norm+' stride='+stride+' offset='+offset+' buffer='+buffer;
            if(!buffer && type===0x1401 && size===4 && param<256){
                let rgb=0,alpha=0,opaque=0;
                for(let i=0;i<=param;i++){
                    const p=24+i*(stride||4);
                    if(b[p]||b[p+1]||b[p+2])rgb++;
                    if(b[p+3])alpha++;
                    if(b[p+3]===255)opaque++;
                }
                line+=' count='+(param+1)+' rgbNonzero='+rgb+' alphaNonzero='+alpha+' opaque='+opaque;
            }
            detail(line);
        }else detail('uniform op='+op+' location='+(id|0)+' bytes='+b.length+' zero='+b.every(x=>!x));
    }
    if(op===62){
        const length=gl.shader(66,id,0x8b88).readUInt32LE();
        const type=gl.shader(66,id,0x8b4f).readUInt32LE();
        detail('source shader='+id+' type='+type+' bytes='+bytes.length+' driverLength='+length+' nul='+bytes.indexOf(0));
    }
    if(op===64)detail('attach program='+id+' shader='+param);
    if(op===65){
        const success=gl.shader(67,id,0x8b82).readUInt32LE();
        let line='link program='+id+' status='+success;
        if(success){
            const count=gl.shader(67,id,0x8b86).readUInt32LE();
            line+=' uniformCount='+count;
            if(count<=16){
                const types=[];
                for(let i=0;i<count;i++)types.push(gl.shader(75,id,i).readUInt32LE(4));
                line+=' uniformTypes='+types.join(',');
            }
        }
        detail(line);
    }
    if(op!==87&&op!==88)return;
    draws++;
    const state=p=>gl.query(2,p).readUInt32LE();
    const fbo=state(0x8ca6),program=state(0x8b8d);
    const viewport=gl.query(2,0x0ba2);
    let line='draw frame='+(frame+1)+' program='+program+' fbo='+fbo+' activeUnit='+(state(0x84e0)-0x84c0)+' texture='+state(0x8069)+
        ' viewport='+[0,4,8,12].map(i=>viewport.readInt32LE(i)).join(',');
    if(!fbo && draws<=8)line+=' differingRGB='+rgbDifference(gl.pixels());
    detail(line);
}
const instance=new WebAssembly.Instance(wasm,{probe:{
    display(mode){
        if(!gl || (mode!==0 && mode!==1))throw Error('unexpected presentation mode');
        stereoRequested=mode===1;
        fs.writeSync(1,'Surface requested stereo='+stereoRequested+' output=raw-pbuffer\n');
    },
    movie(){
        if(!movieSource)throw Error('no movie archive');
        const {fd,entry,name}=movieSource;
        const info=decodeMovie(fd,entry);
        fs.writeSync(1,'Offline video comparison '+name+' '+JSON.stringify(info)+'\n');
        return info.frames;
    },
    present(){
        if(!gl||++frame>120)throw Error('unexpected frame completion');
        const rgba=gl.pixels();
        const different=rgbDifference(rgba);
        if(trace){
            const t=performance.now()-origin;
            detail('end frame='+frame+' stereoRequest='+stereoRequested+' ms='+t.toFixed(2)+' delta='+(t-lastTime).toFixed(2)+
                ' rgb='+rgba.subarray(0,3).toString('hex')+' draws='+draws+' clears='+clears);
            lastTime=t;
        }
        fs.writeSync(1,'frame='+frame+' differingRGB='+different+'\n');
        if(different && (!saved||frame%20===0) && saved<4){
            fs.writeFileSync('frame-'+frame+'.rgba',rgba,{flag:'wx'});
            saved++;
        }
    },
    elapsed_ms(){return performance.now()-origin;},
    shader(op,id,param,p,n,dest,capacity){
        if(!gl)throw Error('GLES requires -Surface');
        const bytes=view(p,n);
        const data=gl.shader(op,id>>>0,param>>>0,bytes);
        if(trace){
            // An invalid object cannot be queried for link status. Issuing
            // that query would also inject a second error into guest state.
            const error=op>=62 && op<=65 ? data.readUInt32LE() : 0;
            if(error)detail('shader command='+op+' id='+(id>>>0)+' error='+error);
            else shaderTrace(op,id>>>0,param>>>0,bytes);
        }
        if(data.length>capacity)throw Error('shader response length');
        view(dest,data.length).set(data);
        return data.length;
    },
    texture(op,words,p,n){
        if(!gl)throw Error('GLES requires -Surface');
        const header=view(words,32),bytes=view(p,n);
        const result=gl.texture(op,header,bytes);
        if(op===89 || op===90){
            if(trace){
                const words=Buffer.from(header),k=op===89?20:24;
                detail('copyTexture op='+op+' size='+words.readUInt32LE(k)+'x'+words.readUInt32LE(k+4)+
                    ' fbo='+gl.query(2,0x8ca6).readUInt32LE()+' error='+result);
            }
            return result;
        }
        if(trace){
            const b=Buffer.from(header);
            const w=b.readUInt32LE(op===55?16:12),h=b.readUInt32LE(op===55?20:16);
            const type=b.readUInt32LE(28);
            let line='texture op='+op+' target='+b.readUInt32LE()+' level='+b.readUInt32LE(4)+' size='+w+'x'+h+
                ' type='+type+' bytes='+bytes.length+' bound2D='+gl.query(2,0x8069).readUInt32LE();
            if(type===0x8034 && bytes.length===w*h*2){
                let rgb=0,alpha=0;
                for(let i=0;i<bytes.length;i+=2){
                    if(bytes[i]&254||bytes[i+1])rgb++;
                    alpha+=bytes[i]&1;
                }
                line+=' rgbNonzero='+rgb+' alphaNonzero='+alpha;
            }
            detail(line);
        }
        return result;
    },
    transfer(op,target,n,param,p){
        if(!gl)throw Error('GLES requires -Surface');
        const bytes=p?view(p,n):null;
        if(op===57)return gl.deleteObjects(param,target>>>0,bytes);
        const response=gl.buffer(op,target,n,param,op<52?bytes:null);
        if(op===53){bytes.set(response);return response.length;}
        return response.readUInt32LE();
    },
    gpu(op,name,p,capacity,b,c,d){
        if(!gl)throw Error('GLES requires -Surface');
        const answer=queryGpu(op,name>>>0,b>>>0,c>>>0,d>>>0);
        if(trace && (op===10||op===23||op===46||op===47)){
            if(op===23)clears++;
            detail('state frame='+(frame+1)+' op='+op+' arg='+(name>>>0)+' fbo='+gl.query(2,0x8ca6).readUInt32LE());
        }
        if(answer.length>capacity)throw Error('oversized reply');
        if(op===1)console.log('glGetString',name.toString(16),name===0x1f03?
            answer.length+' bytes':answer.subarray(0,-1).toString().slice(0,180));
        view(p,answer.length).set(answer);
        return answer.length;
    },
    report(p,n){
        if(n>>>0>4096)throw Error('report limit');
        const line=text(p,n);
        if(audit && line.startsWith('JAVA_AUDIT ')){
            audit.record(line);return;
        }
        if(trace && line.startsWith('segments shader=')){
            detail(line.replace(/[\x00-\x1f\x7f]/g,' '));return;
        }
        writeReport(line);
    },
    input(id,p,n){
        const b=id===65535?callbackDex:slots[id];
        if(!b)return 0;
        if(n===b.length)view(p,n).set(b);
        return b.length;
    },
    resource(key,len,offset,p,n){
        if(len>>>0>4096)return -1;
        const name=text(key,len);
        const entry=files.get(name);
        if(!entry){
            if(!p && misses.size<128 && /^[a-zA-Z0-9_.-]{1,160}$/.test(name))
                misses.set(name,(misses.get(name)??0)+1);
            return -1;
        }
        if(!p)return entry.size;
        const off=offset>>>0;
        const count=Math.min(n>>>0,Math.max(0,entry.size-off));
        resourceRanges.reads++;
        resourceRanges.expectedBytes+=count;
        if((n>>>0)>count){
            if(count)resourceRanges.clipped++;
            else resourceRanges.atOrPastEof++;
        }
        let got;
        try {
            got=count?fs.readSync(entry.fd??payload,view(p,count),0,count,entry.offset+off):0;
        } catch(err) {
            resourceRanges.errors++;
            throw err;
        }
        resourceRanges.actualBytes+=got;
        if(got<count)resourceRanges.shortReads++;
        if(got && /^[a-zA-Z0-9_-]{1,151}\.(gla|glza|mp4)$/i.test(name))
            mediaReads.set(name,(mediaReads.get(name)??0)+got);
        return got;
    }
}});
console.log('wasm imports='+expected.join(',')+' assets='+files.size);
try {process.exitCode=instance.exports.probe();}
catch(err){console.error('Wasm probe stopped:',err.message);process.exitCode=1;}
finally{
    flushReports();
    if(extracted)for(const {fd} of extracted.values())fs.closeSync(fd);
    if(misses.size)fs.writeSync(1,'Unresolved asset sizes '+JSON.stringify(Object.fromEntries(misses))+'\n');
    if(files.size)fs.writeSync(1,'Guest media bytes '+JSON.stringify(Object.fromEntries(mediaReads))+'\n');
    fs.writeSync(1,'Guest resource ranges '+JSON.stringify(resourceRanges)+'\n');
    gl?.close();
    // Preserve partial counts even when a call stops the guest.
    if(audit){
        const summary=audit.summary();
        fs.writeFileSync('java-audit.json',JSON.stringify(summary,null,2)+'\n',{flag:'wx'});
        console.log('JNI audit lookups=%d calls=%d returned=%d incomplete=%s',
            summary.lookup,summary.call,summary.returned,summary.incomplete);
    }
}
