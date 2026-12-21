import {readFileSync, writeFileSync} from 'node:fs';
import {execFileSync} from 'node:child_process';
import {declarations, matchJni} from './jni.mjs';

const [tool, dir, ...files] = process.argv.slice(2);
const get = file => JSON.parse(readFileSync(dir + '/' + file,'utf8'));
const pkg = get('package.json');
const libs = pkg.libraries.filter(l=>l.elf).map(l=>({path:l.path, jni:get(l.elf).jni}));
const methods = files.flatMap(file => {
    const dump = execFileSync(tool,[dir+'/'+file],{encoding:'utf8',maxBuffer:64<<20});
    return declarations(dump,file);
});
const report = {package:pkg.package, apkSha256:pkg.apkSha256, dexCount:files.length,
    publisherMatched:pkg.publisherMatched, staticOnly:true, ...matchJni(methods, libs)};
writeFileSync(dir+'/jni.json',JSON.stringify(report,null,2)+'\n',{flag:'wx'});
console.log('JNI DEX='+files.length+' declarations='+report.declared+' matched='+report.matched+
    ' ambiguous='+report.ambiguous+' unmatchedExports='+report.unmatchedExports.length);
