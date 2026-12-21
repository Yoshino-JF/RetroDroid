// Static observations only. A quiet report is never permission to execute an APK.
const defaultApp='android.app.Application';
function qualify(pkg,name){
    if(!name || !/^[\w.$]+$/.test(name))return null;
    return name.startsWith('.')?pkg+name:name.includes('.')?name:pkg+'.'+name;
}

export function entryReport(pkg,xml){
    const lines=xml.split(/\r?\n/);
    const apps=lines.flatMap((line,i)=>/^\s*E: application(?:\s|$)/.test(line)?[i]:[]);
    if(apps.length!==1)throw Error('ambiguous application element');
    let app=defaultApp,seen=false;
    // aapt emits element attributes before its children. Never borrow a child name.
    for(let i=apps[0]+1;i<lines.length;i++){
        const line=lines[i].trim();
        if(!line)continue;
        if(!line.startsWith('A:'))break;
        if(!/^A:\s+android:name(?:\(|\s|=)/.test(line))continue;
        if(seen)throw Error('duplicate application class');
        seen=true;
        app=qualify(pkg.package,line.match(/=\s*"([^"]+)"/)?.[1]);
    }
    const launchers=pkg.launch.filter(x=>x.startsWith('launchable-activity:'));
    const launcher=launchers.length===1?qualify(pkg.package,launchers[0].match(/name='([^']+)'/)?.[1]):null;
    return {staticOnly:true,package:pkg.package,apkSha256:pkg.apkSha256,
        application:app,launcher,extraDex:pkg.extraDex,observations:[],incomplete:[],
        customApplication:app===null?null:app!==defaultApp};
}

const methods=new Map([
    ['attachBaseContext','(Landroid/content/Context;)V'],
    ['onCreate','()V'],['onResume','()V'],['onPause','()V'],['onDestroy','()V']
]);

export function observeEntry(report,dex,dump){
    let current;
    for(const line of dump.split('\n')){
        const method=line.match(/^[\da-f]+:\s*\|\[[\da-f]+\]\s+([\w.$]+)\.(\w+):(\S+)\s*$/i);
        if(method){
            current=null;
            const [,cls,name,sig]=method;
            const app=cls===report.application;
            if(!app && cls!==report.launcher)continue;
            if(app && name!=='attachBaseContext' && name!=='onCreate')continue;
            const descriptor=!app && name==='onCreate'?'(Landroid/os/Bundle;)V':methods.get(name);
            if(sig!==descriptor)continue;
            current={dex,cls,name,descriptor,firstInvoke:null,referencedDex:[]};
            report.observations.push(current);
            continue;
        }
        if(!current)continue;
        if(/^\s*(?:catches\s*:|#\d+\s*:|Class #)/.test(line)){current=null;continue;}
        const instruction=line.match(/^[\da-f]+:[^|]*\|([\da-f]+): (.+)/i);
        if(!instruction)continue;
        const [,offset,op]=instruction;
        if(!current.firstInvoke && op.startsWith('invoke-')){
            const target=op.match(/^\S+ \{[^}]*\}, L([\w$/]+);\.([\w$<>]+):/);
            current.firstInvoke={offset:parseInt(offset,16),target:target?target[1].replaceAll('/','.')+'.'+target[2]:null};
        }
        const literal=op.match(/^const-string(?:\/jumbo)? v\d+, "([^"]{1,512}\.dex)"/i)?.[1];
        if(literal && report.extraDex.includes(literal) && !current.referencedDex.includes(literal))
            current.referencedDex.push(literal);
    }
}

export function finishEntry(report){
    if(!report.application)report.incomplete.push('unresolved Application');
    if(!report.launcher)report.incomplete.push('unresolved launcher');
    else if(!report.observations.some(x=>x.cls===report.launcher && x.name==='onCreate'))
        report.incomplete.push('launcher onCreate not observed');
    if(report.customApplication && !report.observations.some(x=>x.cls===report.application))
        report.incomplete.push('Application lifecycle not observed');
    return report;
}
