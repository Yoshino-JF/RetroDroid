import assert from 'node:assert/strict';
import {JavaAudit} from '../../../native/compat/java-audit.mjs';

const audit=new JavaAudit();
assert.equal(audit.record('other PRIVATE'),false);
const emit=s=>audit.record('JAVA_AUDIT '+s);
for(const event of [
    'lookup org/example/App read (I)[B',
    'lookup org/example/App read (I)[B',
    'lookup org/example/App read (Ljava/lang/String;)[B',
    'call org/example/App read (Ljava/lang/String;)[B',
    'call org/example/App read (Ljava/lang/String;)[B',
    'return org/example/App read (Ljava/lang/String;)[B',
    'call org/example/App$Nested <init> ([[ZJ[Ljava/lang/String;)V',
    'return org/example/App$Nested <init> ([[ZJ[Ljava/lang/String;)V',
    'lookup org/example/App <clinit> ()V'
])assert.equal(emit(event),true);
const {methods,...totals}=audit.summary();
assert.deepEqual(totals,{incomplete:false,invalid:0,limited:false,fallbacks:{},lookup:4,call:3,returned:2,lookupOnly:2,unreturned:1});
assert.equal(methods.length,4);
assert.deepEqual(methods[0],{class:'org/example/App',method:'read',sig:'(I)[B',lookup:2,call:0,returned:0,unreturned:0,lookupOnly:true});
assert.equal(methods[1].unreturned,1);
methods[0].lookup=99;
assert.equal(audit.summary().methods[0].lookup,2);

for(const slot of ['0','14','232','bad-method','0','bad-method'])assert(emit('fallback '+slot));
const fallbacks={'0':2,'14':1,'232':1,'bad-method':2};
assert.deepEqual(audit.summary().fallbacks,fallbacks);
assert.equal(audit.summary().incomplete,false);
const bad=[
    'fallback','fallback 00','fallback -1','fallback +2','fallback 233','fallback 2.1',
    'fallback 0x10','fallback __proto__','fallback bad-method PRIVATE','fallback 13 ',
    'invalid','lookup x y ()V PRIVATE','lookup x y ()V ','call x y ()V\n','call  x y ()V',
    'ret x y ()V','call x//y z ()I','lookup /x y ()V','call x y (V)V','call x y ()[V',
    'call x y ()','call x y (Lpkg/X)V','lookup x y (L;)V','lookup x y ()Iextra',
    'call x <other> ()V','call x <init> ()I','call x <clinit> (I)V','call x 非 ()V',
    'call x y (I)V\0PRIVATE','call x y ()'+'['.repeat(256)+'Z',
    'call '+'a'.repeat(193)+' y ()V','call x '+'a'.repeat(97)+' ()V',
    'call x y (L'+'a'.repeat(380)+';)V', 'call '+'a'.repeat(2048)
];
for(const s of bad)assert.equal(emit(s),false);
assert.equal(audit.summary().incomplete,true);
assert.equal(audit.summary().invalid,bad.length);
assert.deepEqual(audit.summary().fallbacks,fallbacks);
assert.equal(audit.summary().methods.length,4);
assert(!JSON.stringify(audit.summary()).includes('PRIVATE'));
const orphan=new JavaAudit();
orphan.record('JAVA_AUDIT return C a ()V');
orphan.record('JAVA_AUDIT call C a ()V');
assert.equal(orphan.summary().incomplete,true);
assert.equal(orphan.summary().unreturned,1);

for(const [n,unique] of [[16384,false],[256,true]]){
    const limited=new JavaAudit();
    for(let i=0;i<n;i++)assert(limited.record('JAVA_AUDIT lookup C f'+(unique?i:0)+' ()V'));
    assert.equal(limited.summary().incomplete,false);
    assert(!limited.record('JAVA_AUDIT lookup C over ()V'));
    assert.equal(limited.summary().lookup,n);
    assert(limited.summary().limited && limited.summary().incomplete);
}
const mixed=new JavaAudit();
for(let i=0;i<16383;i++)assert(mixed.record('JAVA_AUDIT fallback 0'));
assert(mixed.record('JAVA_AUDIT call C f ()V'));
assert(!mixed.record('JAVA_AUDIT fallback 0'));
assert.deepEqual(mixed.summary().fallbacks,{'0':16383});
assert(mixed.summary().limited && mixed.summary().incomplete);
console.log('PASS JavaAudit: descriptors, overloads, pending calls, fallbacks, invalid inputs and limits');
