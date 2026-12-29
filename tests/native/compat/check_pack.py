"""Round-trip synthetic resources through the actual Rust reader."""
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "native/compat/templates"))
from pack import pack

with tempfile.TemporaryDirectory() as scratch:
    work = Path(scratch)
    src = work / "assets"
    src.mkdir()
    target = work / "packed"
    for bad in [target, src / "nested"]:
        try:
            pack(src, bad)
        except ValueError:
            pass
        else:
            raise AssertionError("accepted empty or nested output")
    (src / "app").mkdir()
    (src / "app/empty").touch()
    data = bytes(range(256)) * 513
    (src / "app/地图").write_bytes(data)
    (src / "other").write_bytes(b"end")
    if pack(src, target) != 3:
        raise AssertionError("file count")
    try:
        pack(src, target)
    except FileExistsError:
        pass
    else:
        raise AssertionError("overwrote an existing pack")
    payload = target / "payload.bin"
    if payload.read_bytes() != data + b"end":
        raise AssertionError("payload order")
    subprocess.run([sys.argv[1], "--mount", target / "ranges.tsv", payload], check=True)
