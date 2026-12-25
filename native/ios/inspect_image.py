"""Read-only ARM64 Mach-O inventory. Never loads or launches a target."""
import argparse
import json
import plistlib
import struct
import zipfile
from collections import Counter
from pathlib import Path

MAX_IMAGE = 128 << 20
SCAN_WINDOW = 128 << 10
SEGMENT, MAIN, BUILD, ENCRYPT = 0x19, 0x80000028, 0x32, 0x2C
DYLIBS = (0x0C, 0x80000018, 0x8000001F, 0x80000023, 0x20)
DYLD = 0x80000022
DYSYMTAB = 0xB


def require(test, message):
    if not test:
        raise ValueError(message)


def name(raw):
    return raw.split(b'\0', 1)[0].decode('utf-8', 'strict')


def inventory(data, image_size=None):
    if image_size is None:
        image_size = len(data)
    require(32 <= len(data) <= image_size <= MAX_IMAGE, 'image size')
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
            require(72 + 80*n == size and n <= 4096 and off+length <= image_size, 'segment bounds')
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
            require(table+total*16 <= image_size and strings+length <= image_size, 'symbol bounds')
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


def main_member(archive):
    def one(key, limit):
        matches = [item for item in archive.infolist() if item.filename == key]
        require(len(matches) == 1, 'expected exactly one ' + key)
        require(0 < matches[0].file_size <= limit, 'member size')
        return matches[0]
    roots = [p for p in archive.namelist() if p.startswith('Payload/') and
             p.endswith('.app/Info.plist') and p.count('/') == 2]
    require(len(roots) == 1, 'ambiguous application')
    info = plistlib.loads(archive.read(one(roots[0], 1 << 20)))
    exe = info.get('CFBundleExecutable') if isinstance(info, dict) else None
    require(isinstance(exe, str) and exe and exe not in ('.','..') and
            not any(c in exe for c in '/\\\0'), 'invalid executable name')
    return one(roots[0].rsplit('/', 1)[0] + '/' + exe, MAX_IMAGE)


def read_image(path):
    path = Path(path)
    if path.suffix.lower() != '.ipa':
        require(path.stat().st_size <= MAX_IMAGE, 'image too large')
        return path.read_bytes()
    with zipfile.ZipFile(path) as archive:
        return archive.read(main_member(archive))


def arm64_bounds(data, total):
    if data[:4] not in (b'\xca\xfe\xba\xbe', b'\xca\xfe\xba\xbf'):
        return 0,total
    require(len(data)>=8, 'short universal header')
    count = struct.unpack_from('>I',data,4)[0]
    fmt = '>IIQQII' if data[3]==0xbf else '>IIIII'
    stride = struct.calcsize(fmt)
    end = 8+stride*count
    require(0<count<=32 and end<=len(data), 'universal header')
    slices = []
    for i in range(count):
        cpu, subtype, start, length, *_ = struct.unpack_from(fmt,data,8+stride*i)
        require(end<=start and 0<length<=total-start, 'universal bounds')
        if cpu==0x100000c and subtype & 0xffffff == 0:
            slices.append((start,length))
    require(len(slices)==1, 'expected one generic ARM64 slice')
    return slices[0]


def arm64_slice(data):
    start,length = arm64_bounds(data,len(data))
    return data[start:start+length]


def dependency_groups(read_at, m, gl_names):
    # Aggregate only. A name match is a workload estimate, not an implemented API.
    if m['encrypted'] or m['symbols'] is None or m['undefined'] is None:
        return None
    table, _, strings, size = m['symbols']
    require(m['undefined'] <= 100000, 'too many imports')
    groups = Counter()
    records = read_at(table + 16*m['undef_start'],16*m['undefined'])
    # Import names need not follow symbol order. Sort offsets once to avoid
    # repeatedly rewinding the DEFLATE stream on large universal executables.
    for off in sorted(item[0] for item in struct.iter_unpack('<I12x',records)):
        require(off<size, 'string offset')
        chunk = read_at(strings+off,min(size-off,4096))
        stop = chunk.find(b'\0')
        require(stop>=0, 'unterminated symbol')
        sym = chunk[:stop]
        if sym.startswith((b'_objc_', b'_OBJC_', b'__objc_')):
            group = 'Objective-C'
        elif sym.startswith(b'_UI'):
            group = 'UIKit'
        elif sym.startswith((b'_CF', b'_NS')):
            group = 'Foundation/CF'
        elif sym.startswith(b'_gl') and sym[3:4].isupper():
            group = 'GLES'
            gl_names.add(sym[1:].decode('ascii','replace'))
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


def describe(m, size, read_at):
    gl_names = set()
    groups = dependency_groups(read_at,m,gl_names)
    return dict(architecture='arm64', size=size, encrypted=m['encrypted'],
                import_groups=groups, gles_names=sorted(gl_names),
                class_slots=sum(s[3]//8 for s in m['sections'] if s[1]=='__objc_classlist'),
                initializer_slots=sum(s[3]//8 for s in m['sections'] if s[1]=='__mod_init_func'),
                selector_slots=sum(s[3]//8 for s in m['sections'] if s[1]=='__objc_selrefs'),
                has_main=m['entry'] is not None, dynamic_fixups=m['dynamic'],
                undefined_symbols=m['undefined'], libraries=sorted(set(m['libraries'])),
                sections=dict(Counter(section[1] for section in m['sections'])))


def summary(data):
    data = arm64_slice(data)
    return describe(inventory(data),len(data),lambda off,n:data[off:off+n])


def stream_summary(source, total, *, block=SCAN_WINDOW):
    """Read metadata with a bounded window, consuming the ZIP member to check CRC."""
    require(32 <= total <= MAX_IMAGE, 'image size')
    require(4096 <= block <= 4194304, 'scan window')
    base, window = 0, source.read(min(total,block))
    start, length = arm64_bounds(window,total)

    def advance(pos):
        while source.tell() < pos:
            require(source.read(min(block,pos-source.tell())), 'truncated image')

    def read_at(pos,n):
        nonlocal base, window
        require(0<=pos<=length and 0<=n<=length-pos, 'read bounds')
        absolute = start+pos
        if not (base<=absolute and absolute+n<=base+len(window)):
            if base<=absolute<base+len(window):
                prefix=window[absolute-base:]
            else:
                if absolute < source.tell():
                    source.seek(absolute)
                advance(absolute)
                prefix=b''
            base=absolute
            window=prefix+source.read(min(total-base,max(block,n))-len(prefix))
        data=window[absolute-base:absolute-base+n]
        require(len(data)==n,'short read')
        return data

    area=struct.unpack_from('<I', read_at(0,32),20)[0]
    require(area<=4<<20,'load command budget')
    result=describe(inventory(read_at(0,32+area),length),length,read_at)
    advance(total)
    return result


def scan_ipa(path, *, block=SCAN_WINDOW):
    with zipfile.ZipFile(path) as archive:
        item=main_member(archive)
        with archive.open(item) as source:
            return stream_summary(source,item.file_size,block=block)


def scan_file(path):
    path=Path(path)
    if path.suffix.lower()=='.ipa':
        return scan_ipa(path)
    with path.open('rb') as source:
        return stream_summary(source,path.stat().st_size)


def compare_gles(names, v2, v3):
    """Name-level candidates, never authorization to call an unsupported extension."""
    known=set(names)
    lookup={n:n[:-3] for n in sorted(known-v2) if n.endswith('EXT') and n[:-3] in v3}
    return dict(same_name=sorted(known&v2),
                query_core_candidates=lookup,
                requires_adapter=sorted(known-v2-set(lookup)))


def exports(path):
    rows=path.read_text(encoding='utf-8-sig').splitlines()
    return {fields[2].split('@')[0] for line in rows
            if len(fields:=line.split())>=3 and fields[1] in ('T','W')}


if __name__ == '__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('image',type=Path)
    parser.add_argument('--gles-exports', type=Path, nargs=2, metavar=('V2','V3'),
                        help='llvm-nm -D --defined-only reports for the two Android libraries')
    args=parser.parse_args()
    result=scan_file(args.image)
    if args.gles_exports:
        result['gles_audit']=compare_gles(result['gles_names'],*map(exports,args.gles_exports))
    print(json.dumps(result,indent=2))
