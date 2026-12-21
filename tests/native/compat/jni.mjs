import {declarations,matchJni} from '../../../native/compat/jni.mjs';
import assert from 'node:assert/strict';
const dump = [
    "  Class descriptor  : 'Lsample/Foo_1;'",
    "    #5              : (in Lsample/Foo_1;)",
    "      name          : 'do_it'",
    "      type          : '([ILjava/lang/String;)Z'",
    "      access        : 0x010a (PRIVATE STATIC NATIVE)",
].join('\r\n');
const rows = declarations(dump,'classes2.dex');
assert.equal(rows.length,1);
assert.equal(rows[0].static,true);
assert.throws(()=>declarations(dump.replace('type','unknown'),'broken.dex'));
const short = 'Java_sample_Foo_11_do_1it';
const long = short+'___3ILjava_lang_String_2';
const lib = (path,...jni)=>({path,jni});
const a = lib('a.so',long,'JNI_OnLoad');
const b = lib('b.so',short);
assert.equal(matchJni(rows,[a]).matched,1);
assert.equal(matchJni(rows,[a,b]).rows[0].symbol,short);
assert.equal(matchJni(rows,[b,lib('c.so',short)]).ambiguous,1);
assert.equal(matchJni([...rows,{...rows[0],descriptor:'()V'}],[b]).ambiguous,2);
assert.equal(matchJni([{...rows[0],cls:'another/Foo_1'}],[a]).matched,0);
assert.deepEqual(matchJni([],[a]).unmatchedExports,[long]);
console.log('PASS JNI descriptor, native flags, array/object escapes, overloads, package and library separation');
