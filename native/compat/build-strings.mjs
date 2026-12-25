// Recognize straight-line static Build string getters. The guest describes
// the isolated virtual device. Do not read host identity or network settings.
const build=Object.freeze({MANUFACTURER:'RDCompat',DEVICE:'wasm-armv7',MODEL:'WebAssembly ARMv7'});
const stdout=Symbol('stdout');
function getter(ops){
    const regs=new Map();
    let result=null,used=false;
    for(const [i,line] of ops.entries()){
        if(result!==null){
            const move=/^move-result-object (v\d+)$/.exec(line);
            if(!move)return;
            regs.set(move[1],result);
            result=null;
            continue;
        }
        let m;
        if((m=/^sget-object (v\d+), Landroid\/os\/Build;\.(MANUFACTURER|DEVICE|MODEL):Ljava\/lang\/String;$/.exec(line))){
            regs.set(m[1],build[m[2]]);
            used=true;
        }else if((m=/^sget-object (v\d+), Ljava\/lang\/System;\.out:Ljava\/io\/PrintStream;$/.exec(line))){
            regs.set(m[1],stdout);
        }else if((m=/^const-string (v\d+), "([a-zA-Z0-9_ .:=+-]{0,128})"$/.exec(line))){
            regs.set(m[1],m[2]);
        }else if((m=/^new-instance (v\d+), Ljava\/lang\/StringBuilder;$/.exec(line))){
            regs.set(m[1],{text:null});
        }else if((m=/^invoke-direct \{(v\d+)\}, Ljava\/lang\/StringBuilder;\.<init>:\(\)V$/.exec(line))){
            const builder=regs.get(m[1]);
            if(builder?.text!==null)return;
            builder.text='';
        }else if((m=/^invoke-virtual \{(v\d+), (v\d+)\}, Ljava\/lang\/StringBuilder;\.append:\(Ljava\/lang\/String;\)Ljava\/lang\/StringBuilder;$/.exec(line))){
            const b=regs.get(m[1]),s=regs.get(m[2]);
            if(typeof b?.text!=='string'||typeof s!=='string'||b.text.length+s.length>1024)return;
            b.text+=s;
            result=b;
        }else if((m=/^invoke-virtual \{(v\d+)\}, Ljava\/lang\/StringBuilder;\.toString:\(\)Ljava\/lang\/String;$/.exec(line))){
            const s=regs.get(m[1])?.text;
            if(typeof s!=='string')return;
            result=s;
        }else if((m=/^invoke-virtual \{(v\d+), (v\d+)\}, Ljava\/io\/PrintStream;\.println:\(Ljava\/lang\/String;\)V$/.exec(line))){
            if(regs.get(m[1])!==stdout||typeof regs.get(m[2])!=='string')return;
        }else if((m=/^invoke-virtual \{(v\d+)\}, Ljava\/lang\/String;\.getBytes:\(\)\[B$/.exec(line))){
            const s=regs.get(m[1]);
            if(typeof s!=='string')return;
            result=Buffer.from(s);
        }else if(i===ops.length-1&&used&&(m=/^return-object (v\d+)$/.exec(line))){
            const b=regs.get(m[1]);
            if(Buffer.isBuffer(b)&&b.length)return b;
        }else return;
    }
}
// Some renderers assign a static string during the straight-line start of
// onSurfaceCreated. Only accept a literal store after GL extension lookups
// whose results are unused. Do not infer support for the named format.
function surfaceFields(blocks){
    const fields=new Map();
    for(const block of blocks){
        const at=block.indexOf('.onSurfaceCreated:(Ljavax/microedition/khronos/opengles/GL10;Ljavax/microedition/khronos/egl/EGLConfig;)V\n');
        if(at<0)continue;
        const rows=block.slice(at).split('\n').slice(1,45);
        const ops=rows.map(s=>s.split('|')[1]?.replace(/^[\da-f]+: /,'').split(' // ')[0]);
        if(!/^const\/16 v0, #int 7939$/.test(ops[0])||
           !/^invoke-interface \{v\d+, v0\}, Ljavax\/microedition\/khronos\/opengles\/GL10;\.glGetString:\(I\)Ljava\/lang\/String;$/.test(ops[1])||
           ops[2]!=='move-result-object v0')continue;
        let i=3;
        while(/^const-string v1, "GL_\w+"$/.test(ops[i])&&
              ops[i+1]==='invoke-virtual {v0, v1}, Ljava/lang/String;.indexOf:(Ljava/lang/String;)I'&&
              ops[i+2]==='move-result v1')i+=3;
        const value=/^const-string v0, "([\w.-]+)"$/.exec(ops[i]);
        const key=/^sput-object v0, (L[\w/$]+;\.\w+:Ljava\/lang\/String;)$/.exec(ops[i+1]);
        if(value&&key){
            const offset=Number.parseInt(/^([\da-f]+):/.exec(rows[i])?.[1],16);
            fields.set(key[1],fields.has(key[1])?null:{value:value[1],offset});
        }
    }
    return fields;
}
export function buildStrings(dex,surface=false,sites=null){
    const found=new Map();
    const blocks=dex.split(/(?=^ +#\d+ +: \(in L)/m);
    const fields=surface?surfaceFields(blocks):new Map();
    for(const block of blocks){
        if(!block.includes('Landroid/os/Build;.')&&!(fields.size&&block.includes('sget-object')))continue;
        const head=/access\s*:\s*0x[0-9a-f]+ \([^)\n]*\bSTATIC\b[^)\n]*\)\n\s*code\s*-\n\s*registers\s*:\s*\d+\n\s*ins\s*:\s*0\n\s*outs\s*:\s*\d+\n\s*insns size\s*:\s*\d+ 16-bit code units\n[^\n]*\|[^\n]*\] ([\w$.]+)\.(\w+):\(\)\[B\n/.exec(block);
        if(!head)continue;
        const body=block.slice(head.index+head[0].length).split(/\n\s*catches\s*:\s*\(none\)/,2);
        if(body.length!==2)continue;
        const ops=body[0].split('\n');
        if(ops.length>128)continue;
        const code=ops.map(s=>s.match(/^[\da-f]+: [\da-f ]+\|[\da-f]+: (.*?)(?: \/\/ \w+@[\da-f]+)?\s*$/)?.[1]);
        if(code.some(s=>!s))continue;
        if(code.length===4&&code[1]==='invoke-virtual {v0}, Ljava/lang/String;.getBytes:()[B'&&
           code[2]==='move-result-object v0'&&code[3]==='return-object v0'){
            const key=/^sget-object v0, (L[\w/$]+;\.\w+:Ljava\/lang\/String;)$/.exec(code[0]);
            const assignment=key&&fields.get(key[1]);
            if(assignment){
                const method=head[1].replaceAll('.','/')+'.'+head[2]+'()[B';
                found.set(method,Buffer.from(assignment.value));
                if(Number.isSafeInteger(assignment.offset))sites?.set(method,assignment.offset);
            }
        }
        const bytes=getter(code);
        if(bytes)found.set(head[1].replaceAll('.','/')+'.'+head[2]+'()[B',bytes);
    }
    return found;
}
