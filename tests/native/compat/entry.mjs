import assert from 'node:assert/strict';
import {entryReport,observeEntry,finishEntry} from '../../../native/compat/entry.mjs';
const pkg={package:'org.sample',launch:["launchable-activity: name='.Home' label='demo'"],
    extraDex:['assets/module.dex'],apkSha256:'local-test'};
const app='    E: application (line=20)\n';
const child='      E: activity (line=25)\n        A: android:name(0x01010003)=".Home"';
const plain=entryReport(pkg,app+child);
assert.equal(plain.application,'android.app.Application');
assert.equal(plain.launcher,'org.sample.Home');
assert.equal(plain.customApplication,false);
assert.deepEqual(finishEntry(plain).incomplete,['launcher onCreate not observed']);
assert.throws(()=>entryReport(pkg,app+app),/ambiguous/);
const unknown=entryReport(pkg,app+'      A: android:name(0x01010003)=@0x7f030001\n'+child);
assert.equal(unknown.application,null);
assert.equal(unknown.customApplication,null);
const custom=entryReport(pkg,app+'      A: android:name(0x01010003)=".Loader"\n'+child);
assert.equal(custom.application,'org.sample.Loader');
observeEntry(custom,'classes.dex',[
    '001a:   |[001a] org.sample.Loader.attachBaseContext:(Landroid/content/Context;)V',
    '002a: 1a03 0100 |0000: const-string v3, "assets/module.dex" // string@0001',
    '002e: 1a03 0100 |0002: const-string v3, "not-packaged.dex" // string@0002',
    '   catches       : (none)',
    '0030:   |[0030] org.sample.Unrelated.onCreate:()V',
    '0034: 0011 |0000: invoke-direct {v2}, Ltest/Ignore;.start:()V'
].join('\r\n'));
observeEntry(custom,'classes2.dex',[
    '00ab:   |[00ab] org.sample.Home.onCreate:(Landroid/os/Bundle;)V',
    '00b0: 0011 |0000: invoke-static/range {v1}, Ltest/Service;.init:()V',
    '00b6: 0022 |0003: invoke-super {v1, v2}, Landroid/app/Activity;.onCreate:(Landroid/os/Bundle;)V',
    '00bc:   |[00bc] org.sample.Home.onCreate:()V',
    '00c0: 1a03 0100 |0000: const-string v3, "assets/module.dex" // string@0001'
].join('\n'));
assert.deepEqual(finishEntry(custom).incomplete,[]);
assert.equal(custom.observations.length,2);
const [loader,home]=custom.observations;
assert.deepEqual(loader.referencedDex,['assets/module.dex']);
assert.equal(loader.firstInvoke,null);
assert.equal(home.dex,'classes2.dex');
assert.deepEqual(home.firstInvoke,{offset:0,target:'test.Service.init'});
assert.deepEqual(home.referencedDex,[]);
console.log('PASS static Application, launcher, extra DEX references, invoke order and ambiguous manifests');
