"""Select observed code locations only, never guest bytes or native code."""
from hashlib import sha256
from pathlib import Path
import sys

trace, output = map(Path, sys.argv[1:])
raw = trace.read_bytes()
if sha256(raw).hexdigest() != 'f96bd7d3b30597535b093144021f65e9aa63fac913536b35de2dfc5fe0bb81dc':
    raise ValueError('Expected pinned cold trace from the verified second mission replay')
keys = []
for row in raw.splitlines():
    tick, desc = row.split()
    if not 3801 <= int(tick) <= 4160:
        continue
    key = int(desc, 16)
    pc, flags = key & 0xffffffff, key >> 32
    if 0x10000 <= pc < 0x1f000:
        continue  # Import thunks are not game instructions.
    if not 0x100000 <= pc < 0x60a5a8 or flags & ~0xff01 or pc & (1 if flags & 1 else 3):
        raise ValueError('Unexpected code location or translation mode')
    keys.append(key)
if len(keys) != 3435 or len(set(keys)) != len(keys):
    raise ValueError('Unexpected warm plan')
output.write_text(''.join(f'0x{k:016x}ULL,\n' for k in keys), encoding='ascii')
