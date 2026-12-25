// Run each synthetic guest plan in a fresh instance of the real WASM host.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import {crc32} from 'node:zlib';

const core=path.resolve(process.argv[2]);
const cwd=fs.mkdtempSync(path.join(core,'scratch-'));
const runner=fileURLToPath(new URL('../../../native/compat/probe.mjs',import.meta.url));
fs.copyFileSync(path.join(core,'probe.wasm'),path.join(cwd,'probe.wasm'));
fs.copyFileSync(path.join(core,'libsaveprobe.so'),path.join(cwd,'module0.bin'));
fs.writeFileSync(path.join(cwd,'dex.txt'),'');
function probe(ops,label,archive,traceJava=false,expectedFailure=null,ranges=[]) {
    const plan=['org.synthetic.save','/sdcard/synthetic/','libsaveprobe.so',
        ...(traceJava?['@trace-java']:[]),
        ...ranges.map(range=>'@watch-asset '+range),
        ...(archive?['@trace-heap 1','@trace-heap-init']:[]),
        ...ops.map(op=>'libsaveprobe.so demo/Save probe (I)I '+op)];
    // Audit output is create-only. Each traced run owns an isolated directory.
    const work=traceJava?fs.mkdtempSync(path.join(cwd,label+'-')):cwd;
    if(traceJava) for(const f of ['probe.wasm','module0.bin','dex.txt']) {
        fs.copyFileSync(path.join(cwd,f),path.join(work,f));
    }
    fs.writeFileSync(path.join(work,'plan.txt'),plan.join('\n')+'\n');
    const run=spawnSync(process.execPath,archive?[runner,archive]:[runner],{cwd:work,encoding:'utf8',timeout:35000});
    const log=run.stdout+run.stderr;
    fs.writeFileSync(path.join(cwd,'run-'+label+'.log'),log);
    if (expectedFailure) {
        assert.equal(run.status,1,log);
        assert.match(log,expectedFailure,log);
        assert.doesNotMatch(log,/PASS guest probe returned|^returned /m,log);
        return log;
    }
    assert.equal(run.status,0,log);
    assert.match(log,/PASS guest probe returned/);
    assert.deepEqual(log.split(/\r?\n/).filter(l=>l.startsWith('returned ')),ops.map(()=>'returned Some(0)'),log);
    return log;
}
for (const ops of [[0,1,2],[0,1,2,3,0]]) {
    const log=probe(ops,ops.length);
    assert.match(log,/Guest root request root=app source=fopen form=exact write=false /);
    assert.match(log,/Guest root request root=data source=open form=normalized write=false directory=true /);
    assert.match(log,ops.length===3 ? /write=1 create=1 root_queries=2 root_reads=1 root_writes=1 / :
        /write=1 create=1 root_queries=4 root_reads=2 root_writes=2 /,log);
    assert.match(log,ops.length===3 ? /files=1 bytes=4 checkpoints=1 committed=1 dirty=false staging_fault=false/ :
        /files=0 bytes=0 checkpoints=1 committed=1 dirty=false staging_fault=false/,log);
}
console.log('PASS WASM private saves: reopen, binary data, rename, unlink and fresh instance');

// Stored ZIP members. No external tools, APK, assets or profile needed.
function rangeMember(size,file,first,offset) {
    const name=Buffer.from('synthetic/'+file);
    const data=Buffer.alloc(size);
    data[0]=first;
    data[4096]=0x42;
    data[data.length-1]=0xa9;
    const local=Buffer.alloc(30), central=Buffer.alloc(46);
    local.writeUInt32LE(0x04034b50);
    local.writeUInt16LE(20,4);
    local.writeUInt32LE(crc32(data),14);
    local.writeUInt32LE(data.length,18);
    local.writeUInt32LE(data.length,22);
    local.writeUInt16LE(name.length,26);
    central.writeUInt32LE(0x02014b50);
    central.writeUInt16LE(20,4);
    local.copy(central,6,4);
    central.writeUInt32LE(offset,42);
    return {body:Buffer.concat([local,name,data]),entry:Buffer.concat([central,name])};
}
function rangeZip(size=8192,withPeer=false) {
    const members=[rangeMember(size,'range.bin',0x37,0)];
    if (withPeer) members.push(rangeMember(size,'peer.bin',0x63,members[0].body.length));
    const body=Buffer.concat(members.map(m=>m.body));
    const directory=Buffer.concat(members.map(m=>m.entry));
    const end=Buffer.alloc(22);
    end.writeUInt32LE(0x06054b50);
    end.writeUInt16LE(members.length,8);
    end.writeUInt16LE(members.length,10);
    end.writeUInt32LE(directory.length,12);
    end.writeUInt32LE(body.length,16);
    return Buffer.concat([body,directory,end]);
}
const archive=path.join(cwd,'range.zip');
fs.writeFileSync(archive,rangeZip());
for (const op of [4,5,6,7,8,9,10]) {
    const log=probe([op],'range-'+op,archive);
    const load=Number(op===4||op===10), copy=Number(op===6);
    const summary=log.split(/\r?\n/).find(l=>l.startsWith('Guest ranges '));
    assert.ok(summary?.includes('calls=1 bytes=8192 files=1 shown=1 '),log);
    assert.ok(summary.includes('live=0 retired=8192 '),log);
    assert.ok(summary.includes(`large=1 large_bytes=8192 loaded=${load} deep=${load} tail=${load} copied=${copy} full_copy=${copy}`),log);
    assert.ok(summary.includes(`borrowed=0 stop_free_or_resize=1 stop_write=0 stop_next=0 unobserved=${Number([5,8,9].includes(op))}`),log);
    const raw=Number(op===7);
    assert.ok(summary.includes(`raw=${load+raw} raw_only=${raw} hle_raw=${raw} strlen=${raw}`),log);
    const resize=Number(op===9), fd=Number(op===10);
    assert.ok(summary.includes(`fread=${1-fd} read=${fd} mmap=0 free=${1-resize} munmap=0 realloc=${resize} in_place=${resize} release_next_call=${Number(op===8)}`),log);
    const handoff=log.split(/\r?\n/).find(l=>l.startsWith('Guest handoff window '));
    assert.ok(handoff?.includes(`release_second=${Number(op!==8&&op!==6&&op!==7)} release_third=${Number(op===6||op===7)} release_later=0`),log);
    assert.ok(handoff?.includes(`full_items=${1-fd} byte_items=${Number(op!==8&&!fd)} next_${op===8?'free':'close'}=1`),log);
    assert.match(log,/files=0 bytes=0 checkpoints=1 committed=0 dirty=false staging_fault=false/,log);
}
console.log('PASS WASM synthetic ZIP: endpoint loads, unread free, copy, strlen, item count, resize and fd read');

const partial=path.join(cwd,'partial.zip');
fs.writeFileSync(partial,rangeZip(4096+3));
for (const op of [11,12,13,14,15,16,17,18]) {
    const log=probe([op],'mapping-'+op,op===13?partial:archive);
    const summary=log.split(/\r?\n/).find(l=>l.startsWith('Guest ranges '));
    if (op===11||op===12) {
        assert.ok(summary?.includes('mmap=1 free=0 munmap=1 '),log);
    } else if (op===13) {
        assert.ok(summary?.includes('calls=1 bytes=3 files=1 shown=1 '),log);
    } else {
        assert.ok(summary?.includes('calls=0 bytes=0 files=0 shown=0'),log);
    }
    assert.match(log,/files=0 bytes=0 checkpoints=1 committed=0 dirty=false staging_fault=false/,log);
}
console.log('PASS WASM mmap: offset, ungetc, EOF, partial page, closed fd, invalid requests, anonymous pages and whole unmap');
const sequence=probe([19],'ordered-reads',archive);
assert.match(sequence,/transitions=1 switches=0 identical=1 equal_len=1 adjacent=0 overlap=1 min_small=1 max_small=1 stack_small=2 watched=2 loaded_small=2 raw_small=2 free_to_free=1/,sequence);
assert.match(sequence,/free_to_free=1 same_range=1 same_size=1 no_small=0 small=1 small_loads=1 small_raw=1/,sequence);
assert.ok(sequence.includes('leading_small=1/2/1/1 trailing_small=0/0/0/0'),sequence);
console.log('PASS WASM ordered reads: two stack loads before repeated large heap deliveries');
const multi=path.join(cwd,'multi.zip');
fs.writeFileSync(multi,rangeZip(128*1024+3));
const isolated=probe([20],'mapping-20',multi);
assert.match(isolated,/Guest ranges calls=4 bytes=131079 files=1 shown=1 /,isolated);
assert.match(isolated,/files=0 bytes=0 checkpoints=1 committed=0 dirty=false staging_fault=false/,isolated);
console.log('PASS WASM multi-chunk mapping, private writes and independent remap');
probe([21],'page-size',archive);
console.log('PASS WASM Bionic sysconf page size aliases');
for(const op of [22,23,24,25]) {
    const log=probe([op],'stdio-'+op,archive);
    assert.match(log,op===24?/files=1 bytes=4 checkpoints=1 committed=1 dirty=false staging_fault=false/:
        /files=0 bytes=0 checkpoints=1 committed=0 dirty=false staging_fault=false/,log);
}
console.log('PASS WASM stdio: descriptor reuse, errno, rewind, save limits and item overflow');
const flushed=probe([26],'flush-all',archive);
assert.match(flushed,/files=2 bytes=2 checkpoints=1 committed=1 dirty=false staging_fault=false/,flushed);
console.log('PASS WASM fflush all: independent streams, single isolated checkpoint');
// A fresh host per case also checks that detached streams cannot add a
// checkpoint entry or extend the file recreated under their old path.
for (const [op,files,bytes] of [[27,1,4],[32,1,4],[28,1,4],[29,1,2],[30,2,5],[31,1,3],[33,1,3],[34,1,4]]) {
    const log=probe([op],'shared-'+op);
    assert.ok(log.includes(`files=${files} bytes=${bytes} checkpoints=1 committed=1 dirty=false staging_fault=false`),log);
    if(op===34) assert.match(log,/stores=1 deletes=0 /,log);
}
console.log('PASS WASM shared saves: independent offsets and flags, both close orders, append, truncate, replace, unlink and exclusive creation');
const rejectedTime=probe([35,36,37,38,39],'time-invalid',undefined,true);
assert.match(rejectedTime,/Guest idle advances=0 added_ms=0\.000/,rejectedTime);
const acceptedTime=probe([40],'time-valid',undefined,true);
assert.match(acceptedTime,/Guest idle advances=2 /,acceptedTime);
console.log('PASS WASM time bounds, invalid requests never advance idle clock, valid sleep advances twice');
probe([41,42,43],'calendar');
console.log('PASS WASM UTC calendar rollover, signed time_t limits and struct bounds');
probe([44],'neon');
console.log('PASS WASM NEON immediate fill and consecutive load/store writeback');
probe([45],'vfp');
for(let op=46;op<=53;++op) {
    const log=probe([op],'cpu-load-'+op,archive);
    const row=log.split(/\r?\n/).find(l=>l.startsWith('Guest handoff window '));
    const read=Number(op!==53);
    assert.ok(row?.includes(`large=1 large_bytes=8192 loaded=${read} deep=${read} tail=${read}`),log);
    assert.ok(row.includes(`stop_write=${Number(op>=52)}`),log);
    assert.ok(row.includes(`raw=${read} raw_only=0`),log);
}
console.log('PASS WASM VFP ranges and explicit CPU loads, exclusive, swap and store-only control');
probe([54],'exclusive');
console.log('PASS WASM A32 exclusive byte, halfword, word, doubleword, CLREX, changed values and adjacent stores');
const paired=path.join(cwd,'paired.zip');
fs.writeFileSync(paired,rangeZip(8192,true));
for (const op of [55,56,57,58]) {
    const split=op>=57, delayed=op===56||op===58;
    const log=probe([op],'stack-window-'+op,split?paired:archive);
    const rows=log.split(/\r?\n/).filter(s=>s.startsWith('Guest handoff window '));
    assert.equal(rows.length,split?2:1,log);
    for (let slot=1;slot<=rows.length;slot++) {
        const row=rows.find(s=>s.includes(` slot=${slot} `));
        const small=split?1:2;
        const observed=small-Number(delayed&&slot===1);
        assert.ok(row?.includes(' large=1 large_bytes=4096 '),log);
        assert.ok(row.includes(`stack_small=${small} watched=${small} loaded_small=${observed} raw_small=${observed}`),log);
        assert.ok(row.includes(`leading_small=${small}/${small*2}/${observed}/${observed} trailing_small=0/0/0/0`),log);
        if (observed<small) assert.ok(row.includes('small_no_load_next=1 overwritten=0 released=0 open=0'),log);
        else assert.ok(!row.includes('small_no_load_next='),log);
    }
}
console.log('PASS WASM stack read windows: immediate versus delayed consumption across one and two slots');
for (const op of [59,60,61,62]) {
    const log=probe([op],'stack-write-'+op,archive);
    const rows=log.split(/\r?\n/).filter(s=>s.startsWith('Guest handoff window '));
    assert.equal(rows.length,1,log);
    // All four guests consume the untouched middle byte. Only the two
    // non-overlapping writes allow that access to fall inside the window.
    const observed=Number(op===59||op===60);
    assert.ok(rows[0].includes(' large=1 large_bytes=4096 '),log);
    assert.ok(rows[0].includes(`stack_small=1 watched=1 loaded_small=${observed} raw_small=${observed}`),log);
    assert.ok(rows[0].includes(`leading_small=1/4/${observed}/${observed} trailing_small=0/0/0/0`),log);
    if (!observed) assert.ok(rows[0].includes('small_no_load_next=0 overwritten=1 released=0 open=0 stack_full_write=0 stack_partial_write=1 stack_exposed=0'),log);
    else assert.ok(!rows[0].includes('small_no_load_next='),log);
    if (op===61||op===62) {
        assert.ok(rows[0].includes('residual_hit=1 residual_gone=0 residual_cancel=0 residual_skip=0 residual_open=0'),log);
    } else assert.ok(!rows[0].includes('residual_hit='),log);
}
console.log('PASS WASM stack write boundaries: adjacent stores preserve observation, endpoint stores stop it');
probe([63],'multiple');
console.log('PASS WASM A32 integer LDM/STM: IA, IB, DA, DB, writeback, register order and guard words');
for (const op of [64,65]) {
    const log=probe([op],'stack-write-'+op,archive);
    const row=log.split(/\r?\n/).find(s=>s.startsWith('Guest handoff window '));
    assert.ok(row?.includes('stack_small=1 watched=1 loaded_small=0 raw_small=0'),log);
    assert.ok(row.includes(`overwritten=1 released=0 open=0 stack_full_write=${Number(op===64)} stack_partial_write=${Number(op===65)} stack_exposed=0`),log);
    if (op===65) {
        assert.ok(row.includes('residual_hit=0 residual_gone=1 residual_cancel=0 residual_skip=0 residual_open=0'),log);
    } else assert.ok(!row.includes('residual_hit='),log);
}
console.log('PASS WASM stack first overlapping write: one word versus four byte stores');
probe([66],'scalar');
console.log('PASS WASM A32 scalar loads and stores: signed extension, unaligned access, writeback and guards');
probe([67],'thumb-it');
console.log('PASS WASM Thumb ITT preserves the predicate after a skipped UDF');
probe([68],'integer-div');
console.log('PASS WASM A32 SDIV and UDIV including overlapping operands');
probe([69],'aeabi-div');
console.log('PASS WASM six AEABI division imports, quotient and remainder in R0 through R3');
probe([70],'long-range');
console.log('PASS WASM 32-bit signed and unsigned long conversion, range and end pointer');
const floatTrace=probe([71],'float-prefix',undefined,true);
assert.match(floatTrace,/HLE observed .*\bstrtod=22 atof=1 sscanf=3\b/,floatTrace);
console.log('PASS WASM strtod, atof and sscanf range, rounding and consumed bytes');
probe([72],'stream-scan');
console.log('PASS WASM fscanf assignments, positions, pushback, mismatch, EOF and bad streams');
const printTrace=probe([73],'format-output',undefined,true);
assert.match(printTrace,/HLE observed .*\bsnprintf=23 vsnprintf=22\b/,printTrace);
console.log('PASS WASM snprintf and vsnprintf truncation, variadic alignment and numeric formatting');
probe([74],'format-limits');
console.log('PASS WASM formatted output limits, guest spans, wide buffers and file errors');
probe([75],'format-roundtrip');
console.log('PASS WASM 4094 bit-exact hex and decimal print/parse round trips');
const sortTrace=probe([76],'qsort',undefined,true);
assert.match(sortTrace,/HLE observed .*\bqsort=7\b/,sortTrace);
console.log('PASS WASM qsort live pointers, odd stride, duplicate keys and nested ARM/Thumb callbacks');
const sortLimit=probe([77],'qsort-limit',undefined,true,
    /^FAIL thread 1: qsort: .*guest callback nesting limit\b/m);
assert.match(sortLimit,/HLE observed .*\bqsort=9\b/,sortLimit);
console.log('PASS WASM qsort nested callback failure reaches the outer caller');
const jumps=probe([78,79,80,81],'jump-context',undefined,true);
assert.match(jumps,/HLE observed .*\bsetjmp=([67]) _setjmp=1 longjmp=\1 _longjmp=1\b/,jumps);
console.log('PASS WASM setjmp, longjmp and exits across one or two sort callbacks');
probe([82],'jump-registers');
console.log('PASS WASM jump restores SP, R4-R11, D8-D15 and FPSCR rounding controls');
const tlsExit=probe([83],'tls-exit',undefined,true);
for (const field of ['pthread_key_create=10','pthread_key_delete=10','pthread_exit=1','tls_destructor=10'])
    assert.ok(tlsExit.split(/\s+/).includes(field),tlsExit);
console.log('PASS WASM TLS destructors, explicit exit, key deletion, yield and four-pass limit');
const tlsPair=probe([84],'tls-pair',undefined,true);
assert.match(tlsPair,/HLE observed .*\btls_destructor=4\b/,tlsPair);
console.log('PASS WASM interleaved TLS cleanup on two workers with independent return values');
const tlsFailure=probe([85],'tls-fault',undefined,true,
    /^FAIL thread [2-9]\d*: qsort: .*guest callback nesting limit\b/m);
assert.match(tlsFailure,/HLE observed .*\btls_destructor=1\b/,tlsFailure);
console.log('PASS WASM TLS destructor failure propagates before join can succeed');
probe([86],'mutex-types');
console.log('PASS WASM mutex attributes, owner checks, recursion limits and busy destroy');
const guard=probe([87,88,89,90],'static-guards',undefined,true);
assert.match(guard,/HLE observed .*\bguard_init=7 .*\bguard_wait=[4-9]\d* guard_abort=2\b/,guard);
probe([91],'static-guard-recursion',undefined,true,
    /^FAIL thread 1: recursive C\+\+ static initialization\b/m);
console.log('PASS WASM C++ guard ownership, wait/release, abort/retry and recursion rejection');
const overlap=probe([92],'asset-overlap',archive,false,null,
    ['range.bin 4096 4098','range.bin 4100 4101','range.bin 8191 8194','peer.bin 4096 4098']);
for(const row of [
    'key=range.bin start=4096 end=4098 cold_hits=1 cold_bytes=2 delivered_hits=2 delivered_bytes=3',
    'key=range.bin start=4100 end=4101 cold_hits=1 cold_bytes=1 delivered_hits=0 delivered_bytes=0',
    'key=range.bin start=8191 end=8194 cold_hits=1 cold_bytes=1 delivered_hits=0 delivered_bytes=0',
    'key=peer.bin start=4096 end=4098 cold_hits=0 cold_bytes=0 delivered_hits=0 delivered_bytes=0',
]) assert.ok(overlap.includes('Guest asset overlap '+row),overlap);
console.log('PASS WASM independent cold and delivered asset range overlap, warm reads and EOF');
const once=probe([93],'pthread-once',undefined,true);
assert.match(once,/HLE observed .*\bonce_init=2 once_wait=1 once_done=2\b/,once);
const onceExit=probe([94],'pthread-once-exit',undefined,true);
assert.match(onceExit,/HLE observed .*\bonce_init=5 once_wait=1 once_done=4 once_abort=2\b/,onceExit);
probe([95],'pthread-once-recursion',undefined,true,/^FAIL thread 1: recursive pthread_once\b/m);
console.log('PASS WASM pthread_once nested callbacks, wait, owner exit and recursion rejection');
probe([96],'byte-bit-reversal');
console.log('PASS WASM A32 REV, REV16, REVSH and RBIT with flags and conditional execution');
probe([97],'stdio-seek-failure');
console.log('PASS WASM fseek, fsetpos and lseek errors, offset overflow and retained stream state');
const filteredExit=probe([98],'finalize-dso',undefined,true);
assert.match(filteredExit,/HLE observed .*\b__aeabi_atexit=1 __cxa_atexit=3 atexit=1 __cxa_finalize=5 .*\bfinalizer_run=5\b/,filteredExit);
const concurrentExit=probe([99],'finalize-interleaving',undefined,true);
assert.match(concurrentExit,/HLE observed .*\b__aeabi_atexit=1 __cxa_atexit=1 __cxa_finalize=3 .*\bfinalizer_run=2\b/,concurrentExit);
console.log('PASS WASM filtered C++ finalization, registration during callbacks, yield and concurrent finalization');
probe([100],'calloc-size');
console.log('PASS WASM calloc zeroing, multiplication overflow and guest ENOMEM');
probe([101],'alloc-errno');
console.log('PASS WASM allocation errno, retained data and posix_memalign return contract');
