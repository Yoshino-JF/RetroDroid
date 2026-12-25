"""Differential frame and package tests for the local source fixture only."""
from pathlib import Path
import struct
import sys
import zipfile
from unicorn import Uc, UC_ARCH_ARM64, UC_MODE_ARM, UC_PROT_READ, UC_PROT_EXEC, UC_PROT_WRITE
from unicorn.arm64_const import (UC_ARM64_REG_X0, UC_ARM64_REG_X1, UC_ARM64_REG_SP,
                                 UC_ARM64_REG_PC, UC_ARM64_REG_LR, UC_ARM64_REG_X18)
from pack_fixture import fixture_text, inventory, read_image, require
from inspect_image import summary, stream_summary, scan_ipa, compare_gles, exports
from io import BytesIO
from verify_draw import DrawProof
from verify_messages import MessageProof
from link_draw import CALLS


def rejects(f, data):
    try:
        f(data)
    except ValueError:
        return
    raise AssertionError('accepted invalid fixture')


def test_format(directory):
    names=Path(__file__).with_name('ib2-gles.txt').read_text(encoding='ascii').splitlines()
    match=compare_gles(names,exports(directory/'gles2.txt'),exports(directory/'gles3.txt'))
    require(len(set(names))==77 and len(match['same_name'])==70 and
            len(match['query_core_candidates'])==5 and match['requires_adapter']==[
            'glRenderbufferStorageMultisampleAPPLE','glResolveMultisampleFramebufferAPPLE'],
            'recheck GLES name matches for this NDK')
    require(set(CALLS)<=set(match['same_name']),'draw fixture imports')
    print('PASS NDK API 29: 70/77 GLES2 names, 5 GLES3 candidates, 2 Apple-only names')
    image = read_image(directory/'test.ipa')
    require(scan_ipa(directory/'test.ipa') == summary(image), 'IPA streaming mismatch')
    m = inventory(image)
    for n in (0, 31, 32, m['command_end']-1, len(image)-1):
        rejects(fixture_text, image[:n])
    cursor = 32
    offsets = {}
    for op in m['commands']:
        offsets[op] = cursor
        cursor += struct.unpack_from('<I', image, cursor+4)[0]
    for offset, value in [(0,0), (4,7), (16,0xffffffff), (36,7),
                          (offsets[44]+16,1), (offsets[0x80000028]+8,0),
                          (offsets[11]+28,1), (offsets[0x80000022]+20,8)]:
        copy = bytearray(image)
        struct.pack_into('<I', copy, offset, value)
        rejects(fixture_text, copy)
    with zipfile.ZipFile(directory/'ambiguous.ipa', 'x') as z:
        for root in ['One', 'Two']:
            z.writestr('Payload/'+root+'.app/Info.plist', b'')
    rejects(read_image, directory/'ambiguous.ipa')
    print('PASS 14 format, truncation, unsupported dependency and ambiguous bundle cases')
    objc=(directory/'meta').read_bytes()
    report=summary(objc)
    require(report['gles_names']==['glViewport'],'import name')
    audit=compare_gles(['glViewport','glBeginQueryEXT','glResolveMultisampleFramebufferAPPLE'],
                       {'glViewport'},{'glBeginQuery'})
    require(audit==dict(same_name=['glViewport'],query_core_candidates={'glBeginQueryEXT':'glBeginQuery'},
                        requires_adapter=['glResolveMultisampleFramebufferAPPLE']),'GLES name audit')
    require(report['import_groups']==dict.fromkeys(
        ('UIKit','Objective-C','GLES','Foundation/CF','dyld'),1) and
        report['selector_slots']==1 and report['dynamic_fixups'],'import groups')
    rejects(fixture_text,objc)
    for fmt,magic in [('>IIIII',0xcafebabe),('>IIQQII',0xcafebabf)]:
        values=[0x100000c,0,16384,len(objc),14]
        if magic==0xcafebabf:
            values.append(0)
        header=struct.pack('>II',magic,1)+struct.pack(fmt,*values)
        fat=header.ljust(16384,b'\0')+objc
        require(summary(fat)==report,'universal slice mismatch')
        require(stream_summary(BytesIO(fat),len(fat))==report,'streamed universal report')
        rejects(summary,fat[:-1])
    print('PASS Objective-C metadata, five import groups, two universal formats, closed entry declined')
    # Force a second ARM64 slice behind an ARMv7 region, with a final CRC-checked tail.
    offset=2*1024*1024
    head=struct.pack('>12I',0xcafebabe,2,12,9,16384,offset-16384,14,
                     0x100000c,0,offset,len(objc),14)
    universal=head.ljust(offset,b'\0')+objc+bytes(310000)
    with zipfile.ZipFile(directory/'fat.ipa','x',zipfile.ZIP_DEFLATED) as bundle:
        with zipfile.ZipFile(directory/'test.ipa') as sample:
            plist='Payload/Probe.app/Info.plist'
            bundle.writestr(plist,sample.read(plist))
        bundle.writestr('Payload/Probe.app/DisplayProbe',universal)
    require(scan_ipa(directory/'fat.ipa')==report,'deflated multi-slice stream')
    rejects(lambda blob:stream_summary(BytesIO(blob),len(universal)),universal[:-1])
    print('PASS IPA single-pass inventory, late ARM64 slice, short tail and GLES name audit')
    return fixture_text(image)


def expected(w,h,x,y):
    r=min(w,h)//18
    x,y=max(r,min(w-r,x)),max(r,min(h-r,y))
    d=1+r//18
    n=r//2
    items=[(0,0,w,h,0x091421)]
    items.extend((i*w//16,0,1,h,0x142d40) for i in range(1,16))
    items.extend((0,i*h//10,w,1,0x142d40) for i in range(1,10))
    items.extend([(0,y,w,1,0x287d80),(x,0,1,h,0x287d80)])
    for top in [True,False]:
        for left in [True,False]:
            items.extend([(x-r if left else x+r-n,y-r if top else y+r-d,n,d,0x62f6d5),
                          (x-r if left else x+r-d,y-r if top else y+r-n,d,n,0x62f6d5)])
    return items+[(x-d,y-d,2*d,2*d,0xffffff)]


def emulate(text, base, w, h, x, y, abi=1):
    # Only the freshly compiled frame. No Mach-O loader or Android OS in the test.
    vm=Uc(UC_ARCH_ARM64, UC_MODE_ARM)
    scratch, stack=0x200000,0x308000
    callback, done=base+0x5000,base+0x5004
    vm.mem_map(base & ~4095,0x7000,UC_PROT_READ|UC_PROT_EXEC)
    vm.mem_write(base,text)
    vm.mem_map(scratch,0x1000,UC_PROT_READ|UC_PROT_WRITE)
    vm.mem_map(stack-0x8000,0x8000,UC_PROT_READ|UC_PROT_WRITE)
    vm.mem_write(scratch,struct.pack('<5I4xQ',abi,w,h,x,y,callback))
    read,write=vm.reg_read,vm.reg_write
    write(UC_ARM64_REG_X0,scratch)
    write(UC_ARM64_REG_SP,stack)
    write(UC_ARM64_REG_LR,done)
    write(UC_ARM64_REG_X18,0x1234)
    received=[]
    def intercept(machine, addr, size, user):
        ptr,count=read(UC_ARM64_REG_X0),read(UC_ARM64_REG_X1)&0xffffffff
        require(not received and 0<count<=64 and stack-8192<=ptr<=stack-20*count,'callback range')
        received.extend(struct.iter_unpack('<5I',vm.mem_read(ptr,count*20)))
        write(UC_ARM64_REG_X0,count)
        write(UC_ARM64_REG_PC,read(UC_ARM64_REG_LR))
    from unicorn import UC_HOOK_CODE
    vm.hook_add(UC_HOOK_CODE,intercept,begin=callback,end=callback)
    vm.emu_start(base,done,count=3000)
    require(read(UC_ARM64_REG_PC)==done and read(UC_ARM64_REG_SP)==stack and
            read(UC_ARM64_REG_X18)==0x1234, 'return ABI')
    ret=read(UC_ARM64_REG_X0)&0xffffffff
    if abi!=1 or min(w,h)<128 or max(w,h)>16384 or x>=w or y>=h:
        require(not received and ret==(0xffffffff if abi!=1 else 0xfffffffe),'error path')
    else:
        require(received==expected(w,h,x,y) and ret==len(received),'draw list mismatch')
    return received


def elf_loads(so):
    phoff = struct.unpack_from('<Q',so,32)[0]
    stride, count = struct.unpack_from('<HH',so,54)
    return [struct.unpack_from('<II4Q',so,phoff+i*stride) for i in range(count)]


def check_package(directory, apk):
    code=test_format(directory)
    lib='lib/arm64-v8a/librdprobe.so'
    with zipfile.ZipFile(apk) as z:
        names=z.namelist()
        require(len(names)==len(set(names)) and set(names)==
                {'AndroidManifest.xml','resources.arsc','classes.dex',lib},'unexpected APK files')
        so=z.read(lib)
    require(so.count(code)==1, 'guest did not survive link unchanged')
    start=so.index(code)
    require(start%4==0, 'guest alignment')
    text=so[start:start+len(code)]
    loads = elf_loads(so)
    addresses = [va+start-off for kind,flags,off,va,_,size in loads
                 if kind==1 and flags==5 and off<=start and start+len(code)<=off+size]
    require(len(addresses)==1,'guest outside ELF read-execute segment')
    proof=DrawProof(directory,so,loads)
    native=(directory/'control/native.so').read_bytes()
    control=DrawProof(directory/'control',native,elf_loads(native),control=True)
    draws=bytearray()
    for base in (0x100004000,0x70000000+addresses[0]):
        messages=MessageProof(directory,so,loads,base-addresses[0] if base<0x100000000 else 0x100000000)
        for w,h in [(128,128),(854,480),(1920,1080),(2624,1280),(1280,2624),(16384,16384)]:
            for x,y in [(0,0),(w//2,h//2),(w-1,h-1),(w//4,3*h//4)]:
                rects=emulate(text,base,w,h,x,y)
                rects=messages.draw(w,h,x,y,rects)
                reference=control.run(rects,h)
                rects=proof.run(rects,h)
                require(rects==reference,'NDK output mismatch')
                if base!=0x100004000 and max(w,h)<=2624:
                    draws.extend(struct.pack('<3I',w,h,len(rects)))
                    for rect in rects:
                        draws.extend(struct.pack('<5I',*rect))
        messages.finish()
        for case in [(0,720,0,0),(1280,720,1280,719),(1280,720,0,0,2),(16385,720,0,0)]:
            emulate(text,base,*case)
    print('PASS 3 original iOS method bodies, nil, inheritance, overrides, mixed ABI and launch/pause/resume')
    print('PASS 48 delegate frames, send 7 vs direct 3 instructions; resume 4, two 8-byte class tables')
    proof.run([(1,2,3,4,0x123456)],128,error=0x0505)
    control.run([(1,2,3,4,0x123456)],128,error=0x0505)
    require(len(proof.counts)==len(control.counts)==48 and min(proof.counts+control.counts)>0,
            'instruction counts')
    for route,version in [('iOS',proof),('NDK',control)]:
        print(f'PASS {route} draw instructions: {sum(version.counts)} total; '
              f'{min(version.counts)}..{max(version.counts)} per frame, excluding GLES')
    print(f'PASS {proof.frames} arm64 draws, {proof.total} GLES calls, error propagation')
    (directory/'frames.bin').write_bytes(draws)
    print(f'PASS APK exact code match, {len(text)} bytes guest, {len(so)} bytes library')
    print('PASS AArch64 48 frames x 36 rects, 8 rejected calls, 2 bases')


def verify_signed(directory, signed):
    with zipfile.ZipFile(directory/'unsigned.apk') as source, zipfile.ZipFile(signed) as target:
        require(len(target.namelist())==len(set(target.namelist())),'duplicate APK entry')
        require(set(source.namelist())=={n for n in target.namelist() if not n.startswith('META-INF/')},
                'signed payload changed')
        for key in source.namelist():
            require(source.read(key)==target.read(key),'signing changed '+key)
    print('PASS signed APK matches tested payload, bytes',signed.stat().st_size)


if __name__=='__main__':
    directory=Path(sys.argv[1])
    if len(sys.argv)==3:
        verify_signed(directory,Path(sys.argv[2]))
        sys.exit(0)
    apk=directory/'unsigned.apk'
    with zipfile.ZipFile(apk,'a') as z:
        z.write(directory/'dex/classes.dex','classes.dex',compress_type=zipfile.ZIP_DEFLATED)
        lib='lib/arm64-v8a/librdprobe.so'
        z.write(directory/lib,lib,compress_type=zipfile.ZIP_STORED)
    check_package(directory,apk)
