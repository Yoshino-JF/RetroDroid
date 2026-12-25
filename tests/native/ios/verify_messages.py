"""Exercise the closed test APK's own linked message sites and both receiver types."""
import struct
from unicorn import Uc, UC_ARCH_ARM64, UC_MODE_ARM, UC_HOOK_CODE
from unicorn import UC_PROT_READ, UC_PROT_WRITE, UC_PROT_EXEC
from unicorn.arm64_const import (UC_ARM64_REG_X0, UC_ARM64_REG_X1, UC_ARM64_REG_X2,
                                UC_ARM64_REG_X18, UC_ARM64_REG_X19, UC_ARM64_REG_SP,
                                UC_ARM64_REG_D0, UC_ARM64_REG_D1, UC_ARM64_REG_LR,
                                UC_ARM64_REG_PC)
from inspect_image import require


def bits(number):
    return struct.unpack('<Q',struct.pack('<d',number))[0]


class MessageProof:
    # Deliberately use high addresses to catch accidental 32-bit truncation.
    app, control, base_class, frame = (0x100200000+i*128 for i in range(4))
    present, done, stack = 0x180000,0x180004,0x310000

    def __init__(self,directory,so,loads,base):
        self.vm=vm=Uc(UC_ARCH_ARM64,UC_MODE_ARM)
        self.symbols={}
        self.sizes={}
        for line in (directory/'symbols.txt').read_text(encoding='ascii').splitlines():
            parts=line.split()
            if len(parts)==4 and parts[-1].startswith(('rd_','imp_')):
                self.symbols[parts[-1]]=base+int(parts[0],16)
                self.sizes[parts[-1]]=int(parts[1],16)
        # Only read-only test constants and code. No dynamic linker, Android or OS calls.
        for kind,flags,offset,address,_,size in loads:
            if kind!=1 or flags not in (4,5): continue
            require(address+size<0x10000,'unexpected lab segment')
            low=address&~4095
            vm.mem_map(base+low,((address+size-low+4095)//4096)*4096,
                       UC_PROT_READ|(UC_PROT_EXEC if flags==5 else 0))
            vm.mem_write(base+address,so[offset:offset+size])
        leaf=(directory/'objc_leaf.bin').read_bytes()
        require(so.count(leaf)==1 and vm.mem_read(self.symbols['imp_Responder_identity'],len(leaf))==leaf,
                'iOS implementation body changed')
        vm.mem_map(self.app,4096,UC_PROT_READ|UC_PROT_WRITE)
        vm.mem_map(self.stack-8192,8192,UC_PROT_READ|UC_PROT_WRITE)
        vm.mem_map(self.present,4096,UC_PROT_READ|UC_PROT_EXEC)
        vm.hook_add(UC_HOOK_CODE,self.capture,begin=self.present,end=self.present)
        for cls in ('Responder','Delegate'):
            require(self.sizes['rd_slots_'+cls]==8,'unexpected dynamic slot count')
        self.counts={'rd_display':0,'rd_direct_control':0,'rd_resume':0,
                     'rd_identity':0,'rd_mix':0}
        for method in self.counts:
            start=self.symbols[method]
            vm.hook_add(UC_HOOK_CODE,self.count_site,method,begin=start,end=start+self.sizes[method]-1)
        self.check_lifecycle()
        self.counts=dict.fromkeys(self.counts,0)
        self.frames=0

    def count_site(self,vm,pc,size,method):
        self.counts[method]+=1

    def capture(self,vm,pc,size,user):
        pos=vm.reg_read(UC_ARM64_REG_X0)
        n=vm.reg_read(UC_ARM64_REG_X1)&0xffffffff
        require(not self.received and 0<n<=64 and self.stack-8192<=pos<=self.stack-20*n,
                'invalid delegate callback')
        self.received.extend(struct.iter_unpack('<5I',vm.mem_read(pos,n*20)))
        vm.reg_write(UC_ARM64_REG_X0,n)
        vm.reg_write(UC_ARM64_REG_PC,vm.reg_read(UC_ARM64_REG_LR))

    def call(self,symbol,receiver,arg=0,extra=0):
        self.received=[]
        vm=self.vm
        for reg,value in [(UC_ARM64_REG_SP,self.stack),(UC_ARM64_REG_LR,self.done),
                          (UC_ARM64_REG_X18,0x1234),(UC_ARM64_REG_X19,0x5678),
                          (UC_ARM64_REG_X0,receiver),(UC_ARM64_REG_X1,arg&0xffffffffffffffff),
                          (UC_ARM64_REG_X2,extra),(UC_ARM64_REG_D0,bits(2.5)),
                          (UC_ARM64_REG_D1,bits(3.25))]:
            vm.reg_write(reg,value)
        vm.emu_start(self.symbols[symbol],self.done,count=4000)
        require(vm.reg_read(UC_ARM64_REG_PC)==self.done and vm.reg_read(UC_ARM64_REG_SP)==self.stack
                and vm.reg_read(UC_ARM64_REG_X18)==0x1234 and vm.reg_read(UC_ARM64_REG_X19)==0x5678,
                'delegate return ABI')
        if symbol=='rd_mix':
            return vm.reg_read(UC_ARM64_REG_D0)
        n=vm.reg_read(UC_ARM64_REG_X0)&0xffffffff
        return n if n<0x80000000 else n-0x100000000

    def state(self,receiver):
        return struct.unpack('<Q5I',self.vm.mem_read(receiver,28))

    def check_lifecycle(self):
        call=self.call
        a,b=self.app,self.control
        parent=self.base_class
        self.vm.mem_write(parent,struct.pack('<Q',self.symbols['rd_slots_Responder']))
        require(call('rd_transition',0)==-17 and call('rd_transition',a,1)==-18,'resume before create')
        require(call('rd_transition',a,0)==1 and call('rd_transition',a,0)==0,'launch once')
        require(self.counts['rd_identity']==12 and self.counts['rd_mix']==4,
                'creation must exercise each iOS method exactly once')
        require(call('rd_transition',a,99)==-19,'invalid transition')
        require(call('rd_launch',a,a,123)==-10 and call('rd_launch',a,b)==-10,'launch argument order')
        require(call('rd_identity',a)==2 and call('rd_identity',parent)==1,'override')
        for bias in (-2147483648,-3,0,7,2147483647):
            require(call('rd_mix',a,bias)==bits(8.125+bias) and
                    call('rd_mix',parent,bias)==bits(8.125+bias),'inherited floating-point method')
        require(call('rd_optional',a)==-700 and call('rd_optional',parent)==-700,'optional missing')
        require(call('rd_mix',0,7)==bits(0.0) and call('rd_identity',0)==0 and
                call('rd_optional',0)==0,'nil scalar returns')
        require(call('rd_display',parent,0)==-13 and call('rd_display',a,0)==-16,'base and inactive draw')
        require(call('rd_transition',a,1)==1 and call('rd_transition',a,1)==0,'resume once')
        require(self.counts['rd_resume']==8,'single-implementation fast path')
        require(call('rd_transition',b,0)==1 and call('rd_transition',b,1)==1,'independent delegate')
        require(call('rd_transition',a,2)==1 and call('rd_transition',a,2)==0,'pause once')
        require(call('rd_display',a,0)==-16 and not self.received,'paused dispatch')
        require(self.state(b)[1:]==(2,1,1,0,0),'cross-instance state')
        require(call('rd_transition',a,1)==1 and call('rd_display',a,0)==-1,'invalid frame propagation')
        require(self.state(a)==(self.symbols['rd_slots_Delegate'],2,1,2,1,0),'restore state')

    def draw(self,w,h,x,y,expected):
        self.vm.mem_write(self.frame,struct.pack('<5I4xQ',1,w,h,x,y,self.present))
        for route,receiver in [('rd_direct_control',self.control),('rd_display',self.app)]:
            result=self.call(route,receiver,self.frame)
            require(result==len(expected) and self.received==expected,'delegate draw mismatch')
        self.frames+=1
        require(self.state(self.app)[-1]==self.state(self.control)[-1]==self.frames,'frame accounting')
        return self.received

    def finish(self):
        require(self.frames and self.counts=={'rd_display':self.frames*7,'rd_direct_control':self.frames*3,
                                              'rd_resume':0,'rd_identity':0,'rd_mix':0},
                f'entry instruction regression {self.counts}')
        require(self.call('rd_transition',self.app,2)==1 and
                self.call('rd_display',self.app,self.frame)==-16 and not self.received,
                'late frame accepted')
        require(self.state(self.app)[1:]==(3,1,2,2,self.frames),'unexpected session state')
