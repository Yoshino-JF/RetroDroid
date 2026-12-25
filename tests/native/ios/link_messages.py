"""Validate the seven locally compiled Apple message sites before emitting ELF slots."""
from pathlib import Path
import json
import re
import struct
import subprocess
import sys

sys.path.insert(0,str(Path(__file__).resolve().parents[3]/'native/ios'))
from objc_slots import Site, resolve, emit, require
from objc_declarations import extract


def check_object(out, llvm, sites):
    def tool(name, *args):
        return subprocess.check_output([llvm/(name+'.exe'), *args], cwd=out,text=True)
    nm = tool('llvm-nm','-n','messages.o')
    require(re.findall(r'\bU\s+(\S+)',nm)==['_objc_msgSend'], 'unexpected import')
    symbols = {name:int(a,16) for a,name in re.findall(r'^([0-9a-f]+)\s+\w\s+(\S+)',nm,re.M)}
    exported = re.findall(r'\bT\s+_(\w+)',nm)
    require(exported==[s.symbol for s in sites], 'unexpected send functions')
    tool('llvm-objcopy','--dump-section','__TEXT,__text=objc_calls.bin',
         '--dump-section','__TEXT,__objc_methname=objc_names.bin',
         '--dump-section','__DATA,__objc_selrefs=objc_refs.bin','messages.o','messages-check.o')
    text=(out/'objc_calls.bin').read_bytes()
    names=(out/'objc_names.bin').read_bytes()
    refs=(out/'objc_refs.bin').read_bytes()
    require(refs==bytes(8*len(sites)), 'nonzero selector addend')
    listing=tool('llvm-objdump','--macho','--reloc','--section-headers','messages.o')
    sections={name:int(base,16) for name,base in re.findall(
        r'^\s*\d+\s+(__\w+)\s+\w+\s+([a-f0-9]+)\s+',listing,re.M)}
    rel={}
    for line in listing.splitlines():
        if line.startswith('Relocation information'):
            area=line.split(',')[1].split(')')[0]
        elif re.match(r'^[0-9a-f]{8}\s',line):
            parts=line.split()
            key=(area,int(parts[0],16))
            require(key not in rel, 'duplicate relocation')
            rel[key]=tuple(parts[-3:])
    def ref(area, offset, kind):
        actual, scattered, symbol=rel.pop((area,offset))
        require((actual,scattered)==(kind,'False'), 'unknown relocation')
        return symbol
    cursor=0
    for site in sites:
        require(symbols['_'+site.symbol]==cursor,'non-leaf send')
        # Only the exact clang leaf patterns produced by messages.m are supported.
        moves=([0xaa0203e3] if site.args=='pp' else []) + ([0xaa0103e2] if site.args else [])
        seq=moves+[0x90000008,0xf9400101,0x14000000]
        require(list(struct.unpack_from('<%dI'%len(seq),text,cursor))==seq,'unexpected call ABI')
        cursor+=4*len(seq)
        slot=ref('__text',cursor-12,'PAGE21')
        require(ref('__text',cursor-8,'PAGOF12')==slot,'split selector reference')
        require(ref('__text',cursor-4,'BR26')=='_objc_msgSend','unexpected branch')
        off=symbols[slot]-sections['__objc_selrefs']
        require(0<=off<len(refs) and off%8==0,'bad selector slot')
        label=ref('__objc_selrefs',off,'UNSIGND')
        index=symbols[label]-sections['__objc_methname']
        require(0<=index<len(names) and names.startswith(site.selector.encode()+b'\0',index),
                'selector/signature mismatch')
    require(cursor==len(text) and not any(k[0] in ('__text','__objc_selrefs') for k in rel),
            'extra code or references')


def guest_methods(out,llvm,sites,tables):
    """Only the three known, relocation-free leaf methods of our own test."""
    def tool(name,*args):
        return subprocess.check_output([llvm/(name+'.exe'),*args],cwd=out,text=True)
    details=tool('llvm-objdump','--macho','--objc-meta-data','methods.o')
    reloc=tool('llvm-objdump','--macho','--reloc','methods.o')
    require('(__TEXT,__text)' not in reloc,'unexpected code references')
    tool('llvm-objcopy','--dump-section','__TEXT,__text=objc_leaf.bin','methods.o','leaf-check.o')
    code=(out/'objc_leaf.bin').read_bytes()
    names=tool('llvm-nm','-n','methods.o')
    targets=[(int(off,16),cls,sel) for off,cls,sel in re.findall(
        r'^([a-f0-9]+)\s+t -\[(\w+) (\S+)\]$',names,re.M)]
    encodings={(cls,sel):enc for enc,cls,sel in re.findall(
        r'^\s*types\s+\S+ (\S+)\s+imp -\[(\w+) (\S+)\]$',details,re.M)}
    # Only register-local arithmetic and return. This guard is fixture-specific.
    words=(0x52800020,0xd65f03c0,0x1e620042,0x1f410800,0xd65f03c0,0x52800040,0xd65f03c0)
    require(code==struct.pack('<7I',*words),'leaf code changed, review the fixture')
    require(targets==[(0,'Responder','identity'),(8,'Responder','mix:with:bias:'),
                      (20,'Delegate','identity')],'unexpected leaf methods')
    abi={('i',''):'i16@0:8',('d','ddi'):'d36@0:8d16d24i32'}
    lines=['.section .text.rd_leaf,"ax",%progbits','.p2align 2']
    for i,(offset,cls,sel) in enumerate(targets):
        site=next(s for s in sites if s.selector==sel)
        require(encodings[cls,sel]==abi[site.result,site.args],'method encoding mismatch')
        size=(targets[i+1][0] if i+1<len(targets) else len(code))-offset
        imp=tables[cls][sel]
        lines.extend([f'.hidden {imp}',f'.global {imp}',f'.type {imp}, %function',
                      f'{imp}:',f'.incbin "objc_leaf.bin", {offset}, {size}',
                      f'.size {imp}, .-{imp}'])
    return '\n'.join(lines)+'\n'


def reject(call):
    try:
        call()
    except ValueError:
        return
    raise AssertionError('negative contract accepted')


def build(out,llvm):
    tree=json.loads((out/'calls.json').read_text(encoding='utf-8-sig'))
    sites,classes,prototypes=extract(tree,'Delegate')
    check_object(out,llvm,sites)
    tables=resolve(sites,classes)
    concrete=('Responder','Delegate')
    assembly,header=emit(sites,tables,concrete)
    assembly+=guest_methods(out,llvm,sites,tables)
    reject(lambda:resolve(sites+sites[:1],classes))
    reject(lambda:resolve(sites,[classes[1]]))
    reject(lambda:resolve(sites,classes+[('Bad','Delegate',{'identity':'imp_Responder_mix'})]))
    reject(lambda:emit(sites,{'Empty':{}},['Empty']))
    reject(lambda:resolve([Site('bad','value:','pp')],classes))
    reject(lambda:emit(sites,tables,['Delegate','Delegate']))
    # Prove that a declaration drift fails even if it still fits in a register.
    override=next(n for n in tree['inner'] if n.get('name')=='Delegate' and n['kind']=='ObjCInterfaceDecl')
    override['inner'][0]['returnType']['qualType']='double'
    reject(lambda:extract(tree,'Delegate'))
    # A partially implemented optional selector must still dispatch by receiver.
    amended=resolve(sites,classes+[('WithAction','Delegate',{'optionalAction':'imp_action'})])
    variant,_=emit(sites,amended,['Delegate','WithAction'])
    require('.word .Lrd_unbound - rd_slots_Delegate' in variant and
            '.word imp_action - rd_slots_WithAction' in variant,'partial optional override')
    require('ldrsw' not in emit(sites,tables,['Delegate'])[0], 'single receiver dispatch')
    (out/'slots.S').write_text(assembly,encoding='ascii')
    (out/'selectors.h').write_text(header+prototypes,encoding='ascii')
    print(f'PASS {len(sites)} Apple Objective-C sends, {len(classes)} classes from Clang, partial optional, 7 rejected contracts')


if __name__=='__main__':
    build(Path(sys.argv[1]),Path(sys.argv[2]))
