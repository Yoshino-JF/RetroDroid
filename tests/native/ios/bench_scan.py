"""Compare cold metadata parsing paths on the same local or pre-cached IPA."""
import gc
from pathlib import Path
import statistics
import sys
import time
import tracemalloc
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parents[3]/'native/ios'))
import inspect_image as rd


def measure(path, rounds=9):
    def full():
        with zipfile.ZipFile(path) as archive:
            return rd.summary(archive.read(rd.main_member(archive)))

    cases={'full':full}
    for kib in (64,128,256,512,1024,2048):
        cases[str(kib)]=lambda n=kib: rd.scan_ipa(path,block=n*1024)

    baseline=full()
    for scan in cases.values():
        rd.require(scan()==baseline,'warm-up mismatch')
    times={name:[] for name in cases}
    order=list(cases)
    for _ in range(rounds):
        for name in order:
            gc.collect()
            begin=time.perf_counter_ns()
            report=cases[name]()
            elapsed=time.perf_counter_ns()-begin
            rd.require(report==baseline,'inventory mismatch')
            times[name].append(elapsed/1e6)
        order.append(order.pop(0))
    print('window_KiB median_ms peak_python_bytes rounds')
    for name,scan in cases.items():
        gc.collect()
        tracemalloc.start()
        try:
            rd.require(scan()==baseline,'memory run mismatch')
            peak=tracemalloc.get_traced_memory()[1]
        finally:
            tracemalloc.stop()
        print(name,round(statistics.median(times[name]),2),peak,len(times[name]))
    return baseline


if __name__=='__main__':
    measure(sys.argv[1])
