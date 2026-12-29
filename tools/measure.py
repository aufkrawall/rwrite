"""Measures how long the program takes to open, idle and with all cores busy, and its memory.

python tools/measure.py <rwrite.exe> [file]

It runs a copy with its own settings and ends only the processes it has started.
"""

import ctypes
import ctypes.wintypes as w
import os
import pathlib
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

RUNS = 7


class Counters(ctypes.Structure):
    _fields_ = [("cb", w.DWORD), ("faults", w.DWORD)] + [
        (name, ctypes.c_size_t)
        for name in ("peak", "working", "a", "b", "c", "d", "pagefile", "peak_pagefile", "private")
    ]


def memory(process):
    counters = Counters(cb=ctypes.sizeof(Counters))
    query = ctypes.windll.kernel32.K32GetProcessMemoryInfo
    query(w.HANDLE(int(process._handle)), ctypes.byref(counters), counters.cb)
    return counters.working / 1024**2, counters.private / 1024**2


def start(folder, arguments):
    trace = folder / "trace.log"
    trace.unlink(missing_ok=True)
    environment = os.environ | {"RWRITE_TRACE": str(trace)}
    process = subprocess.Popen([folder / "rwrite.exe", "--new-window", *arguments], env=environment)
    deadline = time.time() + 15
    while time.time() < deadline:
        lines = trace.read_text().splitlines() if trace.exists() else []
        if lines and "window shown" in lines[-1]:
            return process, float(lines[-1].split()[0]), lines
        time.sleep(0.01)
    process.kill()
    raise SystemExit("the window did not open")


def series(name, folder, arguments):
    times = []
    for _ in range(RUNS):
        process, shown, _ = start(folder, arguments)
        times.append(shown)
        process.kill()
        process.wait()
        time.sleep(0.15)
    print(f"{name}: {statistics.median(times):.0f} ms, from {min(times):.0f} to {max(times):.0f}")


def main():
    exe = pathlib.Path(sys.argv[1]).resolve()
    arguments = [str(pathlib.Path(path).resolve()) for path in sys.argv[2:]]
    with tempfile.TemporaryDirectory() as temporary:
        folder = pathlib.Path(temporary)
        shutil.copy2(exe, folder)
        (folder / "portable.txt").write_text("for measuring")
        start(folder, [])[0].kill()  # the first start reads everything from the disk
        time.sleep(0.5)
        series("idle", folder, arguments)
        busy = [subprocess.Popen([sys.executable, "-c", "while True: pass"]) for _ in range(os.cpu_count())]
        try:
            time.sleep(1)
            series(f"with {len(busy)} busy processes", folder, arguments)
        finally:
            for process in busy:
                process.kill()
        time.sleep(1)
        process, _, lines = start(folder, arguments)
        for wait in (0.2, 3):
            time.sleep(wait)
            working, private = memory(process)
            print(f"memory after {wait} s: {working:.1f} MB, {private:.1f} MB of it private")
        process.kill()
        process.wait()
        print("\n".join(lines))
        time.sleep(0.3)


if __name__ == "__main__":
    main()
