"""Materialize a Unity 4 host into a disposable, already prepared port."""
import argparse
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parent


def read(path):
    return path.read_text(encoding="utf-8")


def between(text, start, end):
    if text.count(start) != 1 or text.count(end) != 1:
        raise ValueError("unexpected Unity/Mono profile boundaries")
    i = text.index(start)
    return text[i:text.index(end, i)]


def stage(work, width, height, package, notifications):
    src = work / "window-src"
    if not (1 <= width <= 16384 and 1 <= height <= 16384):
        raise ValueError("invalid surface dimensions")
    for value, sep in ((package, "."), (notifications, "/")):
        if not all(re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", part) for part in value.split(sep)):
            raise ValueError("invalid Android name")
    files = {}
    for name in read(ROOT / "modules.txt").splitlines():
        text = read(ROOT / name)
        if name == "hle/guest-reflection.rs":
            text = text.replace("@PACKAGE@", package).replace("@NOTIFICATIONS@", notifications)
        files[src / name] = text

    mono = read(src / "mono-probe.rs")
    checks = between(mono, "    pub(crate) fn probe_assemblies(", "    fn mono_step(")
    files[src / "mono-probe.rs"] = read(ROOT / "mono.rs.in").replace("@ASSEMBLY_CHECKS@", checks)
    unity = read(src / "unity-probe.rs")
    old = between(unity, "    fn unity_call(", "    pub(crate) fn probe_unity(")
    call = read(ROOT / "unity-call.rs.in").replace("@WIDTH@", str(width)).replace("@HEIGHT@", str(height))
    files[src / "unity-probe.rs"] = unity.replace(old, call)

    # Validate every anchor before writing. Preserve the accepted port's line
    # endings because debug locations enter the Rust library fingerprint.
    for path, text in files.items():
        if not path.resolve().is_relative_to(work.resolve()) or path.is_symlink():
            raise ValueError(f"external port source: {path.name}")
        if path.exists() and read(path) != text:
            raise ValueError(f"review source drift before sharing {path.name}")
    for path, text in files.items():
        path.parent.mkdir(exist_ok=True)
        newline = "\r\n" if path.exists() and b"\r\n" in path.read_bytes() else "\n"
        path.write_text(text, encoding="utf-8", newline=newline)
    return len(files)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("work", type=Path)
    parser.add_argument("width", type=int)
    parser.add_argument("height", type=int)
    parser.add_argument("package")
    parser.add_argument("notifications")
    print("PASS Unity 4 shared sources", stage(**vars(parser.parse_args())))
