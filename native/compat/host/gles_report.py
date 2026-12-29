"""Summarize RDGLES samples captured with adb logcat -v threadtime."""
import re
import sys
from collections import Counter, defaultdict

PREFIX = re.compile(r'\b(\d+)\s+(\d+)\s+I\s+RDGLES\s*:\s*(.*)$')
SUBMIT = re.compile(r'(guestFrame|batch)=(\d+) calls=(\d+) draws=(\d+) uploads=(\d+) submitMs=(\d+\.\d+)')
PRESENT = re.compile(r'present=(\d+) swapMs=(\d+\.\d+) maxSwapMs=(\d+\.\d+) failed=(\d+)')


def summarize(lines):
    groups = defaultdict(Counter)
    for line in lines:
        header = PREFIX.search(line.strip())
        if not header:
            continue
        pid, tid, payload = header.groups()
        if match := SUBMIT.fullmatch(payload):
            unit, n, calls, draws, uploads, ms = match.groups()
            if int(n):
                groups[pid, tid, unit].update(n=int(n), calls=int(calls), draws=int(draws),
                                              uploads=int(uploads), ms=float(ms))
        elif match := PRESENT.fullmatch(payload):
            n, ms, peak, failed = match.groups()
            if int(n):
                row = groups[pid, tid, 'present']
                row.update(n=int(n), ms=float(ms), failed=int(failed))
                row['peak'] = max(row['peak'], float(peak))
    for (pid, tid, unit), row in sorted(groups.items()):
        n = row['n']
        line = f"pid={pid} tid={tid} {unit}={n} meanMs={row['ms']/n:.3f}"
        if unit == 'present':
            yield line + f" maxSwapMs={row['peak']:.3f} failed={row['failed']}"
        else:
            yield line + ''.join(f" {k}/unit={row[k]/n:.2f}" for k in ('calls', 'draws', 'uploads'))


if __name__ == '__main__':
    if len(sys.argv) != 2:
        sys.exit('Usage: python gles_report.py threadtime.log')
    with open(sys.argv[1], encoding='utf-8-sig', errors='replace') as log:
        rows = list(summarize(log))
    if not rows:
        sys.exit('No complete RDGLES samples in threadtime format')
    print(*rows, sep='\n')
