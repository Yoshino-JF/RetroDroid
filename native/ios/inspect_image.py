"""Read-only ARM64 Mach-O inventory. Never loads or launches a target."""
import json
import plistlib
import struct
import sys
import zipfile
from collections import Counter
from pathlib import Path

MAX_IMAGE = 128 << 20
SEGMENT, MAIN, BUILD, ENCRYPT = 0x19, 0x80000028, 0x32, 0x2C
DYLIBS = (0x0C, 0x80000018, 0x8000001F, 0x80000023, 0x20)
DYLD = 0x80000022
DYSYMTAB = 0xB


def require(test, message):
    if not test:
        raise ValueError(message)


def name(raw):
    return raw.split(b'\0', 1)[0].decode('utf-8', 'strict')


def inventory(data):
    require(32 <= len(data) <= MAX_IMAGE, 'image size')
    magic, cpu, subtype, kind, count, area, flags, _ = struct.unpack_from('<8I', data)
    require((magic, cpu, kind) == (0xfeedfacf, 0x100000c, 2), 'expected thin ARM64 MH_EXECUTE')
    end = 32 + area
    require(0 < count <= 4096 and end <= len(data), 'load command area')
    segments, sections, libraries, commands = [], [], [], []
    entry = platform = undefined = symbols = undef_start = None
    encrypted = dynamic = False
    cursor = 32
    for _ in range(count):
        require(cursor + 8 <= end, 'short command')
        op, size = struct.unpack_from('<II', data, cursor)
        require(size >= 8 and size % 8 == 0 and cursor + size <= end, 'command size')
        block = memoryview(data)[cursor:cursor+size]
        commands.append(op)
        if op == SEGMENT:
            require(size >= 72, 'short segment')
            raw, va, vm, off, length, _, prot, n, _ = struct.unpack_from('<16s4Q4I', block, 8)
            require(72 + 80*n == size and n <= 4096 and off+length <= len(data), 'segment bounds')
            seg = name(raw)
            segments.append((seg, va, vm, off, length, prot))
            for i in range(n):
                raw, owner, addr, sz, pos, _, _, rel, attrs = struct.unpack_from(
                    '<16s16sQQ5I', block, 72 + 80*i)
                require(name(owner) == seg and va <= addr and addr+sz <= va+vm, 'section bounds')
                if attrs & 0xff not in (1, 0x0c, 0x12) and sz:
                    require(off <= pos and pos+sz <= off+length, 'section file range')
                sections.append((seg, name(raw), pos, sz, addr, rel, attrs))
        elif op == MAIN:
            require(size == 24 and entry is None, 'ambiguous entry')
            entry = struct.unpack_from('<Q', block, 8)[0]
        elif op == BUILD:
            require(size >= 24, 'build version')
            platform = struct.unpack_from('<I', block, 8)[0]
        elif op == ENCRYPT:
            require(size == 24, 'invalid encryption header')
            encrypted |= bool(struct.unpack_from('<I', block, 16)[0])
        elif op in DYLIBS:
            require(size >= 24, 'library header')
            pos = struct.unpack_from('<I', block, 8)[0]
            require(24 <= pos < size and size-pos <= 4096, 'library name')
            libraries.append(name(bytes(block[pos:])).rsplit('/', 1)[-1])
        elif op == 2:
            require(size == 24 and symbols is None, 'symbol table')
            symbols = struct.unpack_from('<4I', block, 8)
            table, total, strings, length = symbols
            require(table+total*16 <= len(data) and strings+length <= len(data), 'symbol bounds')
        elif op == DYSYMTAB:
            require(size == 80 and undefined is None, 'dynamic symbol table')
            undef_start, undefined = struct.unpack_from('<II', block, 24)
        elif op in (DYLD, 0x22):
            require(size == 48, 'dyld info')
            dynamic |= any(struct.unpack_from('<8I', block, 8)[1::2])
        elif op == 0x80000034:
            dynamic = True
        cursor += size
    require(cursor == end, 'load command count')
    if symbols and undefined is not None:
        require(undef_start+undefined <= symbols[1], 'import range')
    return dict(entry=entry, platform=platform, subtype=subtype, commands=commands,
                symbols=symbols, undef_start=undef_start,
                command_end=end, segments=segments, sections=sections, libraries=libraries,
                undefined=undefined, dynamic=dynamic, encrypted=encrypted)


def read_image(path):
    path = Path(path)
    if path.suffix.lower() != '.ipa':
        require(path.stat().st_size <= MAX_IMAGE, 'image too large')
        return path.read_bytes()
    with zipfile.ZipFile(path) as archive:
        def read_one(key, limit):
            matches = [item for item in archive.infolist() if item.filename == key]
            require(len(matches) == 1, 'expected exactly one ' + key)
            require(0 < matches[0].file_size <= limit, 'member size')
            return archive.read(matches[0])
        roots = [p for p in archive.namelist() if p.startswith('Payload/') and
                 p.endswith('.app/Info.plist') and p.count('/') == 2]
        require(len(roots) == 1, 'ambiguous application')
        info = plistlib.loads(read_one(roots[0], 1 << 20))
        exe = info.get('CFBundleExecutable') if isinstance(info, dict) else None
        require(isinstance(exe, str) and exe and exe not in ('.','..') and
                not any(c in exe for c in '/\\\0'), 'invalid executable name')
        return read_one(roots[0].rsplit('/', 1)[0] + '/' + exe, MAX_IMAGE)


def arm64_slice(data):
    if data[:4] not in (b'\xca\xfe\xba\xbe', b'\xca\xfe\xba\xbf'):
        return data
    require(len(data)>=8, 'short universal header')
    count = struct.unpack_from('>I',data,4)[0]
    fmt = '>IIQQII' if data[3]==0xbf else '>IIIII'
    stride = struct.calcsize(fmt)
    end = 8+stride*count
    require(0<count<=32 and end<=len(data), 'universal header')
    slices = []
    for i in range(count):
        cpu, subtype, start, length, *_ = struct.unpack_from(fmt,data,8+stride*i)
        require(end<=start and 0<length<=len(data)-start, 'universal bounds')
        if cpu==0x100000c and subtype & 0xffffff == 0:
            slices.append((start,length))
    require(len(slices)==1, 'expected one generic ARM64 slice')
    start,length = slices[0]
    return data[start:start+length]


def dependency_groups(data, m):
    # Aggregate only. A name match is a workload estimate, not an implemented API.
    if m['encrypted'] or m['symbols'] is None or m['undefined'] is None:
        return None
    table, _, strings, size = m['symbols']
    require(m['undefined'] <= 100000, 'too many imports')
    groups = Counter()
    for index in range(m['undef_start'],m['undef_start']+m['undefined']):
        off = struct.unpack_from('<I', data, table+16*index)[0]
        require(off<size, 'string offset')
        start = strings+off
        stop = data.find(b'\0', start, min(strings+size,start+4096))
        require(stop>=start, 'unterminated symbol')
        sym = data[start:stop]
        if sym.startswith((b'_objc_', b'_OBJC_', b'__objc_')):
            group = 'Objective-C'
        elif sym.startswith(b'_UI'):
            group = 'UIKit'
        elif sym.startswith((b'_CF', b'_NS')):
            group = 'Foundation/CF'
        elif sym.startswith(b'_gl') and sym[3:4].isupper():
            group = 'GLES'
        elif sym.startswith((b'_Audio', b'_alSource', b'_alc', b'_AV')):
            group = 'Audio/AV'
        elif sym.startswith((b'_pthread_', b'_dispatch_')):
            group = 'Threads'
        elif sym == b'dyld_stub_binder':
            group = 'dyld'
        else:
            group = 'Other'
        groups[group] += 1
    return dict(sorted(groups.items()))


def summary(data):
    data = arm64_slice(data)
    m = inventory(data)
    return dict(architecture='arm64', size=len(data), encrypted=m['encrypted'],
                import_groups=dependency_groups(data,m),
                selector_slots=sum(s[3]//8 for s in m['sections'] if s[1]=='__objc_selrefs'),
                has_main=m['entry'] is not None, dynamic_fixups=m['dynamic'],
                undefined_symbols=m['undefined'], libraries=sorted(set(m['libraries'])),
                sections=dict(Counter(section[1] for section in m['sections'])))


if __name__ == '__main__':
    if len(sys.argv) != 2:
        raise SystemExit('usage: python inspect_image.py path-to-ipa-or-thin-executable')
    print(json.dumps(summary(read_image(sys.argv[1])), indent=2))
