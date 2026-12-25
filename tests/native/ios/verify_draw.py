"""Run only the linked apple_draw.c fixture. Observe the six public GL call boundaries."""
import json
import re
import struct
from unicorn import Uc, UC_ARCH_ARM64, UC_MODE_ARM, UC_PROT_READ, UC_PROT_EXEC, UC_PROT_WRITE, UC_HOOK_CODE
from unicorn.arm64_const import (UC_ARM64_REG_X0, UC_ARM64_REG_X1, UC_ARM64_REG_X2, UC_ARM64_REG_X3,
                                 UC_ARM64_REG_S0, UC_ARM64_REG_S1, UC_ARM64_REG_S2, UC_ARM64_REG_S3,
                                 UC_ARM64_REG_SP, UC_ARM64_REG_PC, UC_ARM64_REG_LR, UC_ARM64_REG_X18)
from link_draw import check, CALLS


class DrawProof:
    def __init__(self, directory, so, loads, *, control=False):
        self.total = 0
        self.frames = 0
        self.counts = []
        code = (directory/'draw.bin').read_bytes()
        if control:
            report=(directory/'relocations.txt').read_text(encoding='ascii')
            entries=[(int(offset,16),name) for offset,name in re.findall(
                r'^(\w+)\s+R_AARCH64_CALL26\s+(gl\w+)',report,re.M)]
        else:
            entries = json.loads((directory/'draw-links.json').read_text())
        check(tuple(name for _,name in entries)==CALLS,'draw calls')
        # No non-call bytes may change between the iOS compiler output and final APK.
        prefix = code[:entries[0][0]]
        check(len(prefix)>=16 and so.count(prefix)==1,'draw entry')
        start = so.index(prefix)
        addresses = [va+start-off for kind,flags,off,va,_,size in loads
                     if kind==1 and flags==5 and off<=start and start+len(code)<=off+size]
        check(len(addresses)==1,'ELF draw segment')
        self.base = addresses[0]
        self.text = so[start:start+len(code)]
        disasm = (directory/'elf-disassembly.txt').read_text(encoding='ascii')
        self.targets = {int(addr,16):name for addr,name in
                        re.findall(r'^([a-fA-F0-9]+) <(gl\w+)@plt>:',disasm,re.M)}
        normalized = bytearray(self.text)
        for off,name in entries:
            ins, = struct.unpack_from('<I', self.text, off)
            check(ins>>26 == 0b100101,'expected BL')
            delta = (ins & 0x3ffffff)
            if delta & 0x2000000:
                delta -= 0x4000000
            check(self.targets.get(self.base+off+4*delta)==name,'wrong public GL target')
            struct.pack_into('<I',normalized,off,0x94000000)
        check(normalized==code,'compiler instructions changed')
        check(set(self.targets.values())==set(CALLS),'unexpected GLES binding')
        label='NDK' if control else 'iOS'
        print(f'PASS {label} to ELF: {len(code)//4-len(entries)} instructions unchanged, {len(entries)} linked calls')

    def run(self, rects, height, error=0):
        vm = Uc(UC_ARCH_ARM64,UC_MODE_ARM)
        low = min(self.base,min(self.targets)) & ~4095
        high = (max(self.base+len(self.text),max(self.targets)+4)+4095)&~4095
        check(high-low<=65536,'draw range')
        vm.mem_map(low,high-low,UC_PROT_READ|UC_PROT_EXEC)
        vm.mem_write(self.base,self.text)
        stack, data, stop = 0x310000,0x400000,high-4
        check(stop not in self.targets and self.base+len(self.text)<=stop,'test stop address')
        vm.mem_map(stack-8192,8192,UC_PROT_READ|UC_PROT_WRITE)
        vm.mem_map(data,4096,UC_PROT_READ)
        vm.mem_write(data,b''.join(struct.pack('<5I',*r) for r in rects))
        read,write = vm.reg_read,vm.reg_write
        for reg,value in [(UC_ARM64_REG_SP,stack),(UC_ARM64_REG_LR,stop),(UC_ARM64_REG_X18,0x1234),
                          (UC_ARM64_REG_X0,data),(UC_ARM64_REG_X1,len(rects)),(UC_ARM64_REG_X2,height)]:
            write(reg,value)
        calls=[]
        instructions=0
        def count_instruction(machine, addr, size, user):
            nonlocal instructions
            instructions+=1
        vm.hook_add(UC_HOOK_CODE,count_instruction,begin=self.base,end=self.base+len(self.text)-1)
        def gl(machine, addr, size, user):
            name = self.targets[addr]
            if name=='glClearColor':
                words=[read(reg) for reg in (UC_ARM64_REG_S0,UC_ARM64_REG_S1,UC_ARM64_REG_S2,UC_ARM64_REG_S3)]
                color=struct.unpack('<4f',struct.pack('<4I',*words))
                check(all(0<=v<=1 for v in color),'invalid float ABI')
                args=tuple(round(v*255) for v in color)
            elif name=='glGetError':
                write(UC_ARM64_REG_X0,error)
                args=()
            else:
                regs=(UC_ARM64_REG_X0,UC_ARM64_REG_X1,UC_ARM64_REG_X2,UC_ARM64_REG_X3)
                args=tuple(read(r)&0xffffffff for r in regs[:4 if name=='glScissor' else 1])
            calls.append((name,args))
            write(UC_ARM64_REG_PC,read(UC_ARM64_REG_LR))
        for pc in self.targets:
            vm.hook_add(UC_HOOK_CODE,gl,begin=pc,end=pc)
        vm.emu_start(self.base,stop,count=8192)
        check(read(UC_ARM64_REG_PC)==stop and read(UC_ARM64_REG_SP)==stack and
              read(UC_ARM64_REG_X18)==0x1234,'draw return ABI')
        check(read(UC_ARM64_REG_X0)&0xffffffff==(0xfffffffb if error else len(rects)),'GL error return')
        expected=[('glDisable',(0xbd0,)),('glEnable',(0xc11,))]
        for x,y,w,h,c in rects:
            expected.extend([('glScissor',(x,height-y-h,w,h)),
                             ('glClearColor',(c>>16,(c>>8)&255,c&255,255)),
                             ('glClear',(0x4000,))])
        expected.extend([('glDisable',(0xc11,)),('glGetError',())])
        check(calls==expected,'GL draw trace mismatch')
        if not error:
            self.total+=len(calls)
            self.frames+=1
            self.counts.append(instructions)
        # Forward the observed GL values to the WARP backend in its top-left convention.
        captured=[]
        for i in range(2,len(calls)-2,3):
            x,y,w,h=calls[i][1]
            r,g,b,_=calls[i+1][1]
            captured.append((x,height-y-h,w,h,(r<<16)|(g<<8)|b))
        return captured
