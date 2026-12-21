import assert from 'node:assert/strict';
import {openGL} from '../../../native/compat/probe-gles.mjs';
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
    const rgb=header(0x0de1,0,0x1907,3,2,0,0x1907,0x1401);
    // Two 9-byte rows with 4-byte alignment need just 21 bytes.
    assert.equal(gl.texture(54,rgb,Buffer.alloc(21,125)),0);
    assert.equal(gl.texture(55,header(0x0de1,0,1,0,2,2,0x1907,0x1401),Buffer.alloc(14,7)),0);
    assert.equal(gl.texture(54,rgb,Buffer.alloc(0)),0);
    assert.throws(()=>gl.texture(54,rgb.subarray(0,28),Buffer.alloc(0)),/invalid texture/);
    assert.throws(()=>gl.texture(54,header(0x0de1,0,0x1907,4097,1,0,0x1907,0x1401),Buffer.alloc(0)),/texture limit/);
    console.log('PASS GLES aligned RGB rows, subimage, null allocation, invalid texture requests');
    const shader=(...args)=>gl.shader(...args).readUInt32LE();
    const program=shader(61);
    for(const [type,src] of [[0x8b31,'attribute vec4 pos;void main(){gl_Position=pos;}'],
                           [0x8b30,'precision mediump float;uniform vec4 tint;void main(){gl_FragColor=tint;}']]){
        const id=shader(60,type);
        shader(62,id,0,Buffer.from(src));
        shader(63,id);
        assert.equal(shader(66,id,0x8b81),1);
        shader(64,program,id);
        shader(70,id);
    }
    shader(65,program);
    assert.equal(shader(67,program,0x8b82),1);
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
    assert.equal(gl.query(11,0,0,320,180).readUInt32LE(),0);
    assert.equal(gl.query(33,pos).readUInt32LE(),0);
    const vec=(...v)=>Buffer.from(new Float32Array(v).buffer);
    assert.equal(shader(79,tint,1,vec(0,1,0,1)),0);
    assert.equal(shader(86,pos,2,Buffer.concat([header(2,0x1406,0,8,0,0),vec(-1,-1,1,-1,0,1)])),0);
    assert.equal(shader(88,4,0x1401,Buffer.from([0,1,2])),0);
    const drawn=gl.pixels();
    assert.equal(drawn.readUInt32LE((90*320+160)*4),0xff00ff00);
    assert.equal(drawn.readUInt32LE((170*320+5)*4),0xff0000ff);
    shader(71,program);
    console.log('PASS GLES indexed triangle, pixel checks, deferred GL error');
    assert.throws(()=>gl.shader(62,1,0,Buffer.alloc(1048577)),/invalid shader/);
    console.log('PASS GLES shader compilation, link and reflection');
    assert.throws(()=>gl.query(5,4097),/invalid GLES/);
    assert.throws(()=>gl.query(100,0),/invalid GLES/);
    assert.throws(()=>gl.query(2,0xffffffff),/invalid GLES/);
    console.log('PASS GLES process: string, integer, float, changed viewport, rejected bad commands, renderer='+renderer.subarray(0,-1));
} finally {gl.close();}
