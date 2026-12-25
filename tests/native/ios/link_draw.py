"""Link the closed, self-authored apple_draw.c object against Android GLES.

This build step only accepts our single function and known six-import contract.
No IPA input, runtime code generation, or dynamic symbol resolver.
"""
import json
from pathlib import Path
import re
import struct
import subprocess
import sys

CALLS = ('glDisable', 'glEnable', 'glScissor', 'glClearColor', 'glClear',
         'glDisable', 'glGetError')


def check(ok, reason):
    if not ok:
        raise ValueError(reason)


def decode(text, relocs):
    check(0 < len(text) <= 4096 and len(text) % 4 == 0, 'bad draw section')
    entries = []
    for line in relocs.splitlines():
        if not re.match(r'^\s*[0-9a-fA-F]{8}\s', line):
            continue
        fields = line.split()
        check(len(fields) == 7 and fields[1:6] == ['True','long','True','BR26','False'],
              'unexpected relocation kind')
        pos = int(fields[0], 16)
        check(fields[6].startswith('_gl') and pos % 4 == 0 and
              text[pos:pos+4] == struct.pack('<I',0x94000000), 'expected direct call')
        entries.append((pos, fields[6][1:]))
    entries.sort()
    check(tuple(name for _, name in entries) == CALLS and
          len({off for off, _ in entries}) == len(entries), 'draw ABI changed')
    return entries


def build(out, llvm):
    obj = out/'apple_draw.o'
    def run(tool, *args):
        return subprocess.check_output([llvm/(tool+'.exe'), *args], text=True, cwd=out)
    names = run('llvm-nm', '--defined-only', '--extern-only', obj).split()
    check(names == ['0000000000000000','T','_rd_apple_draw'], 'unexpected entry')
    sections = run('llvm-objdump','--macho','--section-headers',obj)
    check(re.findall(r'^\s*\d+\s+(\S+)\s+[a-fA-F0-9]+',sections,re.M) == ['__text'],
          'expected text only')
    run('llvm-objcopy','--dump-section','__TEXT,__text=draw.bin',obj,'inspection.o')
    text = (out/'draw.bin').read_bytes()
    relocs = run('llvm-objdump','--macho','--reloc',obj)
    entries = decode(text, relocs)
    lines = ['.section .text.rd_apple_draw,"ax",%progbits','.p2align 4',
             '.global rd_apple_draw','.hidden rd_apple_draw',
             '.type rd_apple_draw, %function','rd_apple_draw:']
    start = 0
    for offset, name in entries:
        if start < offset:
            lines.append(f'.incbin "draw.bin", {start}, {offset-start}')
        lines.append('bl '+name)
        start = offset+4
    if start < len(text):
        lines.append(f'.incbin "draw.bin", {start}, {len(text)-start}')
    lines.extend(['.size rd_apple_draw, .-rd_apple_draw','.section .note.GNU-stack,"",%progbits'])
    (out/'apple_draw.S').write_text('\n'.join(lines)+'\n',encoding='ascii')
    (out/'draw-links.json').write_text(json.dumps(entries),encoding='ascii')
    for bad in [relocs.replace('_glClearColor','_unknown'), relocs.replace('BR26','PAIR',1),
                relocs+relocs, '']:
        try:
            decode(text,bad)
        except ValueError:
            continue
        raise AssertionError('accepted changed draw contract')
    print(f'PASS arm64 iOS draw object: {len(text)} bytes, {len(entries)} direct calls, '
          f'{len(set(CALLS))} GLES imports; rejected 4 invalid contracts')


if __name__ == '__main__':
    build(Path(sys.argv[1]), Path(sys.argv[2]))
