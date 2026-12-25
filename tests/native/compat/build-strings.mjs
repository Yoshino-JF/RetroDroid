import assert from 'node:assert/strict';
import {buildStrings} from '../../../native/compat/build-strings.mjs';
const body=methods=>methods.map((s,i)=>'00ab: 0000    |'+i.toString(16).padStart(4,'0')+': '+s).join('\n');
const getter=(name,code)=>'    #1 : (in Lsample/Guest;)\n      access : 0x0009 (PUBLIC STATIC)\n      code -\n      registers : 1\n      ins : 0\n      outs : 1\n      insns size : 7 16-bit code units\n00aa:   |[00aa] sample.Guest.'+name+':()[B\n'+body([
    code,'invoke-virtual {v0}, Ljava/lang/String;.getBytes:()[B','move-result-object v0','return-object v0'
])+'\n      catches : (none)\n';
const device=getter('device','sget-object v0, Landroid/os/Build;.DEVICE:Ljava/lang/String;');
const field='Lsample/Guest;.type:Ljava/lang/String;';
const surface='    #2 : (in Lsample/Surface;)\n00aa:   |[00aa] sample.Surface.onSurfaceCreated:(Ljavax/microedition/khronos/opengles/GL10;Ljavax/microedition/khronos/egl/EGLConfig;)V\n'+body([
    'const/16 v0, #int 7939','invoke-interface {v6, v0}, Ljavax/microedition/khronos/opengles/GL10;.glGetString:(I)Ljava/lang/String;',
    'move-result-object v0','const-string v0, "demo"','sput-object v0, '+field
])+'\n';
const full=device+surface+getter('read','sget-object v0, '+field);
const key='sample/Guest.read()[B';
assert.equal(buildStrings(full).get('sample/Guest.device()[B').toString(),'wasm-armv7');
assert.equal(buildStrings(full).has(key),false);
assert.equal(buildStrings(full,true).get(key).toString(),'demo');
const sites=new Map();
buildStrings(full.replace('00ab: 0000    |0003: const-string','025abc: 0000    |0003: const-string'),true,sites);
assert.equal(sites.get(key),0x25abc);
const ambiguous=new Map();
buildStrings(full+surface,true,ambiguous);
assert.equal(ambiguous.size,0);
assert.equal(buildStrings(full.replace('const-string v0, "demo"','if-eqz v0, 0032'),true).has(key),false);
assert.equal(buildStrings(full+surface,true).has(key),false);
assert.equal(buildStrings(device.replace('.DEVICE:','.SERIAL:')).size,0);
assert.equal(buildStrings(device.replace('return-object v0','return-object v2')).size,0);
console.log('PASS restricted DEX Build strings, lifecycle and ambiguous field rejection');
