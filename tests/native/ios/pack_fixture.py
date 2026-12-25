"""Stage only the freestanding fixture just built by build.ps1. No end-user inputs."""
import plistlib
from pathlib import Path
import sys
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / 'native/ios'))
from inspect_image import inventory, read_image, require


def fixture_text(data):
    m = inventory(data)
    require(not m['encrypted'] and not m['dynamic'] and m['undefined'] == 0 and
            not m['libraries'], 'fixture cannot depend on a loader')
    require(m['platform'] == 2 and m['subtype'] == 0, 'expected iOS arm64')
    require(m['commands'] == [25,25,25,0x80000022,2,11,44,14,50,0x80000028,38,41],
            'fixture toolchain changed')
    require([s[0] for s in m['segments']] == ['__PAGEZERO','__TEXT','__LINKEDIT']
            and len(m['sections']) == 1, 'expected one code section')
    _, va, _, off, _, prot = m['segments'][1]
    seg, sec, pos, size, addr, rel, flags = m['sections'][0]
    require((seg,sec,prot,rel) == ('__TEXT','__text',5,0) and flags & 0x80000000,
            'unexpected code layout')
    require(off == 0 and m['command_end'] <= pos == m['entry'] and pos % 4 == 0 and
            addr == va+pos and 0 < size <= 16384 and size % 4 == 0, 'unexpected entry')
    return data[pos:pos+size]


def make_ipa(out):
    image = (out/'fixture').read_bytes()
    ipa = out/'test.ipa'
    with zipfile.ZipFile(ipa, 'x', zipfile.ZIP_DEFLATED) as z:
        prefix = 'Payload/Probe.app/'
        z.writestr(prefix+'Info.plist', plistlib.dumps({'CFBundleExecutable':'DisplayProbe'},
                                                        fmt=plistlib.FMT_BINARY))
        z.writestr(prefix+'DisplayProbe', image)
    source = read_image(ipa)
    require(source == image, 'IPA round trip')
    code = fixture_text(source)
    (out/'frame.bin').write_bytes(code)
    print(f'PASS self-built IPA to closed arm64 frame, {len(code)} bytes')


if __name__ == '__main__':
    make_ipa(Path(sys.argv[1]))
