import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {openGL} from '../../../native/compat/probe-gles.mjs';

// Ask the backend directly so the selection report and exit code can be
// verified independently of the WASM protocol forwarding.
const configBitNames=[0x0d52,0x0d53,0x0d54,0x0d55,0x0d56,0x0d57];
function profileResult(preference) {
    const env={...process.env};
    if(preference===undefined)delete env.RD_PROBE_EGL_CONFIG;
    else env.RD_PROBE_EGL_CONFIG=preference;
    const commands=Buffer.alloc(20*configBitNames.length);
    configBitNames.forEach((name,i)=>{
        commands.writeUInt32LE(2,i*20);
        commands.writeUInt32LE(name,i*20+4);
    });
    return spawnSync(process.argv[2],['8','4'],{env,input:commands,windowsHide:true,timeout:10000});
}
function reportedBits(result) {
    assert.equal(result.stdout.length,8*configBitNames.length);
    return configBitNames.map((_,i)=>{
        assert.equal(result.stdout.readUInt32LE(i*8),4);
        return result.stdout.readUInt32LE(i*8+4);
    });
}
const baseline=profileResult();
assert.equal(baseline.status,0,baseline.stderr.toString());
assert.doesNotMatch(baseline.stderr.toString(),/^EGL config /m);
const defaultBits=reportedBits(baseline);
const preferred=profileResult('5,6,5,0,16,8');
assert.equal(preferred.status,0,preferred.stderr.toString());
const visual=/^EGL config red=(\d+) green=(\d+) blue=(\d+) alpha=(\d+) depth=(\d+) stencil=(\d+)$/m
    .exec(preferred.stderr.toString().replaceAll('\r',''));
assert.ok(visual,preferred.stderr.toString());
const bits=visual.slice(1).map(Number);
assert.ok(bits.slice(0,3).every(n=>n>0) && bits[4]>=16 && bits[5]>=8,visual[0]);
assert.deepEqual(reportedBits(preferred),bits);
for(const bad of ['5,6,5,0,16','5,6,5,0,16,+8','5,6,5,0,99,99']){
    const rejected=profileResult(bad);
    assert.equal(rejected.status,1,rejected.stderr.toString());
    assert.equal(rejected.stdout.length,0);
}
console.log('PASS EGL preference, chosen channel bits and bounded invalid profiles. default='+defaultBits.join(',')+' '+visual[0]);

const gl=openGL(process.argv[2],320,180);
try {
    const ints=(name)=> {
        const b=gl.query(2,name);
        return Array.from({length:b.length/4},(_,i)=>b.readInt32LE(i*4));
    };
    const renderer=gl.query(1,0x1f01);
    assert.equal(renderer.at(-1),0);
    assert.ok(renderer.length>1);
    assert.deepEqual(ints(0x0ba2),[0,0,320,180]);
    assert.equal(gl.query(11,3,4,111,99).readUInt32LE(),0);
    assert.deepEqual(ints(0x0ba2),[3,4,111,99]);
    assert.equal(ints(0x0d3a).length,2);
    const bits=ints(0x0d57);
    assert.equal(bits.length,1);
    assert.equal(gl.query(3,0x0d57).readFloatLE(),bits[0]);
    assert.equal(gl.query(4,0).readUInt32LE(),0);
    assert.equal(gl.query(24,0x3f800000,0,0,0x3f800000).readUInt32LE(),0);
    assert.equal(gl.query(23,0x4000).readUInt32LE(),0);
    const pixels=gl.pixels();
    assert.equal(pixels.length,320*180*4);
    for(let i=0;i<pixels.length;i+=4)assert.equal(pixels.readUInt32LE(i),0xff0000ff);
    console.log('PASS complete pbuffer readback with known clear color');
    assert.equal(gl.query(22,0x0d05,8).readUInt32LE(),0);
    const rect=gl.query(59,1,7,3,2);
    assert.equal(rect.readUInt32LE(),0);
    assert.deepEqual(rect.subarray(4),pixels.subarray(0,24));
    assert.deepEqual(ints(0x0d05),[8]);
    assert.equal(gl.query(22,0x0d05,4).readUInt32LE(),0);
    for(const a of [[0,0,128,128],[0,0,0,1],[0,0,1,4097],[0,0x7fffffff,1,2],[0,0,1]])
        assert.throws(()=>gl.query(59,...a),/invalid pixel readback/);
    console.log('PASS bounded RGBA readback and pack alignment restoration');
    const binaryCount=ints(0x8df9)[0];
    assert.equal(ints(0x8df8).length,binaryCount);
    assert.equal(gl.query(3,0x8df8).length,4*binaryCount);
    const readType=ints(0x8b9a)[0],readFormat=ints(0x8b9b)[0];
    assert.ok(readType && readFormat);
    console.log('PASS driver shader formats='+binaryCount+' readback type='+readType+' format='+readFormat);
    const ids=gl.query(5,2);
    assert.equal(ids.length,8);
    assert.ok(ids.readUInt32LE(0)>0 && ids.readUInt32LE(4)!==ids.readUInt32LE(0));
    assert.equal(gl.query(29,0x8892,ids.readUInt32LE(0)).readUInt32LE(),0);
    assert.deepEqual(ints(0x8894),[ids.readUInt32LE(0)]);
    const target=0x8892;
    const fixture=Buffer.alloc(131077);
    for(let i=0;i<fixture.length;i++)fixture[i]=(i*23+7)&255;
    assert.equal(gl.buffer(50,target,fixture.length,0x88e4,fixture).readUInt32LE(),fixture.length);
    assert.equal(gl.buffer(52,target).readUInt32LE(),fixture.length);
    assert.deepEqual(gl.buffer(53,target,65536,65534),fixture.subarray(65534,131070));
    const fragment=Buffer.from([0,13,10,26,255]);
    assert.equal(gl.buffer(51,target,5,65535,fragment).readUInt32LE(),fixture.length);
    fragment.copy(fixture,65535);
    assert.deepEqual(gl.buffer(53,target,24,65530),fixture.subarray(65530,65554));
    assert.equal(gl.buffer(50,target,19,0x88e8).readUInt32LE(),19);
    gl.buffer(51,target,5,14,fragment);
    assert.deepEqual(gl.buffer(53,target,5,14),fragment);
    for(const invalid of [[51,target,5,1],[50,target,-1,0x88e4],[50,target,16777217,0x88e4],
            [50,target,6,0x88e4,fragment],[51,target,5,-1,fragment],[53,target,65537,0]])
        assert.throws(()=>gl.buffer(...invalid),/invalid buffer/);
    console.log('PASS GLES upload, partial update, allocation, byte-exact readback, invalid lengths');
    const texture=gl.query(6,1).readUInt32LE();
    assert.equal(gl.query(30,0x0de1,texture).readUInt32LE(),0);
    const header=(...args)=>Buffer.from(new Uint32Array(args).buffer);
    const array=ids.readUInt32LE(),element=ids.readUInt32LE(4);
    assert.equal(gl.query(29,0x8893,element).readUInt32LE(),0);
    assert.equal(gl.deleteObjects(3,0xffffffff,null),0);
    assert.equal(gl.query(4,0).readUInt32LE(),0x0501);
    assert.equal(gl.query(4,0).readUInt32LE(),0);
    assert.equal(gl.deleteObjects(3,3,header(0,0xffffffff,array)),0);
    assert.deepEqual(ints(0x8894),[0]);
    assert.deepEqual(ints(0x8895),[element]);
    assert.equal(gl.query(29,0x8892,element).readUInt32LE(),0);
    assert.equal(gl.deleteObjects(3,2,header(element,element)),0);
    assert.deepEqual(ints(0x8894),[0]);
    assert.deepEqual(ints(0x8895),[0]);
    assert.deepEqual(ints(0x8069),[texture]);
    console.log('PASS GLES buffer deletion unbinds matching targets only and preserves textures');
    const rgb=header(0x0de1,0,0x1907,3,2,0,0x1907,0x1401);
    // Two 9-byte rows with 4-byte alignment need just 21 bytes.
    assert.equal(gl.texture(54,rgb,Buffer.alloc(21,125)),0);
    assert.equal(gl.texture(55,header(0x0de1,0,1,0,2,2,0x1907,0x1401),Buffer.alloc(14,7)),0);
    assert.equal(gl.texture(54,rgb,Buffer.alloc(0)),0);
    assert.throws(()=>gl.texture(54,rgb.subarray(0,28),Buffer.alloc(0)),/invalid texture/);
    assert.throws(()=>gl.texture(54,header(0x0de1,0,0x1907,4097,1,0,0x1907,0x1401),Buffer.alloc(0)),/texture limit/);
    console.log('PASS GLES aligned RGB rows, subimage, null allocation, invalid texture requests');
    const full=header(0x0de1,0,0x1908,0,0,2,2,0);
    const sub=header(0x0de1,0,1,1,0,0,1,1);
    assert.equal(gl.texture(89,full,Buffer.alloc(0)),0);
    assert.equal(gl.texture(90,sub,Buffer.alloc(0)),0);
    assert.equal(gl.texture(90,header(0x0de1,0,2,1,0,0,1,1),Buffer.alloc(0)),0x0501);
    assert.throws(()=>gl.texture(89,full,Buffer.alloc(1)),/invalid texture/);
    assert.throws(()=>gl.texture(89,header(0x0de1,0,0x1908,0,0,4096,1025,0),Buffer.alloc(0)),/texture limit/);
    assert.throws(()=>gl.texture(90,header(0x0de1,0,0,0,0,0,4097,1),Buffer.alloc(0)),/texture limit/);
    console.log('PASS GLES framebuffer copies, destination bounds and allocation limits');
    const secondTexture=gl.query(6,1).readUInt32LE();
    gl.query(21,0x84c1);
    gl.query(30,0x0de1,secondTexture);
    assert.equal(gl.deleteObjects(0,0,null),0);
    assert.equal(gl.deleteObjects(0,0xffffffff,null),0);
    assert.equal(gl.query(4,0).readUInt32LE(),0x0501);
    assert.equal(gl.query(4,0).readUInt32LE(),0);
    assert.deepEqual(ints(0x8069),[secondTexture]);
    assert.throws(()=>gl.deleteObjects(0,4097,Buffer.alloc(0)),/invalid object name array/);
    assert.throws(()=>gl.deleteObjects(0,2,header(texture)),/invalid object name array/);
    assert.equal(gl.deleteObjects(0,4,header(texture,secondTexture,0,0xffffffff)),0);
    assert.deepEqual(ints(0x8069),[0]);
    gl.query(21,0x84c0);
    assert.deepEqual(ints(0x8069),[0]);
    console.log('PASS GLES texture deletion unbinds names on each unit and validates array length');
    const framebuffer=gl.query(7,1).readUInt32LE();
    const renderbuffer=gl.query(8,1).readUInt32LE();
    assert.equal(gl.query(10,0x8d40,framebuffer).readUInt32LE(),0);
    assert.equal(gl.query(31,0x8d41,renderbuffer).readUInt32LE(),0);
    assert.equal(gl.query(48,0x8d41,0x8056,4,4).readUInt32LE(),0);
    assert.equal(gl.query(47,0x8d40,0x8ce0,0x8d41,renderbuffer).readUInt32LE(),0);
    assert.equal(gl.query(49,0x8d40).readUInt32LE(),0x8cd5);
    assert.throws(()=>gl.deleteObjects(4,0,null),/unknown deletion object type/);
    assert.equal(gl.deleteObjects(2,1,header(renderbuffer)),0);
    assert.deepEqual(ints(0x8ca7),[0]);
    assert.equal(gl.query(49,0x8d40).readUInt32LE(),0x8cd7);
    assert.equal(gl.deleteObjects(1,1,header(framebuffer)),0);
    assert.deepEqual(ints(0x8ca6),[0]);
    console.log('PASS GLES framebuffer and renderbuffer deletion unbinds and detaches');
    const shader=(...args)=>gl.shader(...args).readUInt32LE();
    const program=shader(61);
    for(const op of [68,69]){
        assert.equal(shader(op,program,0,Buffer.from('unlinked')),0xffffffff);
        assert.equal(gl.query(4,0).readUInt32LE(),0x0502);
    }
    assert.deepEqual(gl.shader(66,program,0x8b81),Buffer.from([255]));
    assert.equal(shader(67,program,0x8b82),0);
    assert.equal(gl.query(4,0).readUInt32LE(),0x0502);
    assert.deepEqual(gl.shader(67,program,0xbeef),Buffer.from([255]));
    assert.equal(gl.query(4,0).readUInt32LE(),0x0500);
    for(const [type,src] of [[0x8b31,'attribute vec4 pos;void main(){gl_Position=pos;}'],
                           [0x8b30,'precision mediump float;uniform vec4 tint;void main(){gl_FragColor=tint;}']]){
        const id=shader(60,type);
        shader(62,id,0,Buffer.from(src));
        shader(63,id);
        assert.equal(shader(66,id,0x8b81),1);
        assert.deepEqual(gl.shader(73,id),Buffer.from([255]));
        assert.equal(shader(66,id,0x8b81),1);
        assert.equal(gl.query(4,0).readUInt32LE(),0x0502);
        assert.equal(gl.query(4,0).readUInt32LE(),0);
        shader(64,program,id);
        shader(70,id);
        assert.equal(shader(66,id,0x8b80),1); // GL_DELETE_STATUS while attached
    }
    shader(65,program);
    assert.equal(shader(67,program,0x8b82),1);
    for(const op of [74,75]){
        assert.deepEqual(gl.shader(op,program,1),Buffer.from([255]));
        assert.equal(gl.query(4,0).readUInt32LE(),0x0501);
        assert.equal(gl.query(4,0).readUInt32LE(),0);
    }
    console.log('PASS recoverable shader, program, location and reflection query errors');
    assert.equal(gl.shader(74,program,0).subarray(8,-1).toString(),'pos');
    assert.equal(gl.shader(75,program,0).subarray(8,-1).toString(),'tint');
    assert.notEqual(shader(69,program,0,Buffer.from('tint')),0xffffffff);
    assert.equal(shader(69,program,0,Buffer.from('absent')),0xffffffff);
    assert.deepEqual(gl.shader(72,program),Buffer.from([255]));
    assert.equal(gl.query(4,0).readUInt32LE(),0x0502);
    assert.equal(gl.query(4,0).readUInt32LE(),0);
    const pos=shader(68,program,0,Buffer.from('pos'));
    const tint=shader(69,program,0,Buffer.from('tint'));
    assert.equal(gl.query(32,program).readUInt32LE(),0);
    shader(71,program);
    assert.equal(shader(67,program,0x8b80),1);
    assert.equal(gl.query(4,0).readUInt32LE(),0);
    assert.equal(gl.query(11,0,0,320,180).readUInt32LE(),0);
    assert.equal(gl.query(33,pos).readUInt32LE(),0);
    const vec=(...v)=>Buffer.from(new Float32Array(v).buffer);
    assert.equal(shader(79,tint,1,vec(0,1,0,1)),0);
    assert.equal(shader(86,pos,2,Buffer.concat([header(2,0x1406,0,8,0,0),vec(-1,-1,1,-1,0,1)])),0);
    assert.equal(shader(88,4,0x1401,Buffer.from([0,1,2])),0);
    const drawn=gl.pixels();
    assert.equal(drawn.readUInt32LE((90*320+160)*4),0xff00ff00);
    assert.equal(drawn.readUInt32LE((170*320+5)*4),0xff0000ff);
    assert.equal(gl.query(32,0).readUInt32LE(),0);
    assert.deepEqual(gl.shader(67,program,0x8b80),Buffer.from([255]));
    assert.equal(gl.query(4,0).readUInt32LE(),0x0501);
    assert.equal(gl.query(4,0).readUInt32LE(),0);
    console.log('PASS GLES indexed triangle, pixel checks, deferred deletion and GL error');
    assert.throws(()=>gl.shader(62,1,0,Buffer.alloc(1048577)),/invalid shader/);
    console.log('PASS GLES shader compilation, link and reflection');
    assert.throws(()=>gl.query(5,4097),/invalid GLES/);
    assert.throws(()=>gl.query(100,0),/invalid GLES/);
    assert.throws(()=>gl.query(2,0xffffffff),/invalid GLES/);
    console.log('PASS GLES process: string, integer, float, changed viewport, rejected bad commands, renderer='+renderer.subarray(0,-1));
} finally {gl.close();}
