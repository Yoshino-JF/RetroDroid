"""Build a deterministic read-only RetroDroid index from a directory."""
import argparse
from pathlib import Path
import shutil
import tempfile


def entries(folder):
    for path in sorted(folder.iterdir()):
        if path.is_symlink() or path.is_junction():
            raise ValueError(f"linked asset: {path}")
        if path.is_dir():
            yield from entries(path)
        elif path.is_file():
            yield path
        else:
            raise ValueError(f"unsupported asset: {path}")


def pack(source, output):
    root = source.resolve(strict=True)
    if not root.is_dir() or output.resolve().is_relative_to(root):
        raise ValueError("use an input directory and a separate output directory")
    if output.exists() or output.is_symlink():
        raise FileExistsError(output)
    count = 0
    with tempfile.TemporaryDirectory(dir=output.parent) as stage:
        tmp = Path(stage) / "pack"
        tmp.mkdir()
        with (tmp / "ranges.tsv").open("xb") as index, (tmp / "payload.bin").open("xb") as payload:
            for path in entries(root):
                key = path.relative_to(root).as_posix()
                if (len(key.encode()) > 4096 or any(c in key for c in "\\:") or
                        any(ord(c) < 32 or 127 <= ord(c) <= 159 for c in key)):
                    raise ValueError(f"invalid asset key: {key!r}")
                offset = payload.tell()
                with path.open("rb") as stream:
                    shutil.copyfileobj(stream, payload, 1024 * 1024)
                size = payload.tell() - offset
                index.write(f"{key}\t{size}\t0\t{size}\t{offset}\n".encode())
                count += 1
                if count > 262144 or index.tell() > 16 << 20:
                    raise ValueError("index exceeds mount limits")
        if not count:
            raise ValueError("empty resource directory")
        tmp.rename(output)
    return count


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    print("Packed files", pack(args.source, args.output))
