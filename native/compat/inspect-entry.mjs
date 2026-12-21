import {readFileSync,writeFileSync} from 'node:fs';
import {execFileSync} from 'node:child_process';
import {entryReport,observeEntry,finishEntry} from './entry.mjs';

const [aapt,dexdump,dir,apk,...dex]=process.argv.slice(2);
const pkg=JSON.parse(readFileSync(dir+'/package.json','utf8'));
const options={encoding:'utf8',timeout:15000,windowsHide:true,stdio:['ignore','pipe','pipe']};
const xml=execFileSync(aapt,['dump','xmltree',apk,'AndroidManifest.xml'],{...options,maxBuffer:4<<20});
const report=entryReport(pkg,xml);
for(const file of dex){
    if(!/^classes(?:[2-9]|[1-9]\d+)?\.dex$/.test(file))throw Error('unexpected DEX path');
    let dump;
    try{
        dump=execFileSync(dexdump,['-d',dir+'/'+file],{...options,maxBuffer:64<<20});
    }catch(err){
        report.incomplete.push(file+' disassembly failed '+(err.code??err.status??err.signal));
        continue;
    }
    observeEntry(report,file,dump);
}
finishEntry(report);
writeFileSync(dir+'/entry.json',JSON.stringify(report,null,2)+'\n',{flag:'wx'});
console.log('Static entry Application='+report.application+' launcher='+report.launcher+
    ' nonstandardDex='+report.extraDex.length+' observed='+report.observations.length+
    ' incomplete='+report.incomplete.length);
