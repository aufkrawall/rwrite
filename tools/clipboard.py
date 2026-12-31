"""Checks that HTML and text of another program are read from the clipboard.

python tools/clipboard.py

It makes a clipboard of its own, in a window station that nobody sees, so the one of the user stays
as it is.
"""

import ctypes
import ctypes.wintypes as w
import json
import msvcrt
import os
import pathlib
import subprocess
import tempfile

TOOLCHAIN = "+stable-x86_64-pc-windows-gnullvm"
TEST = "html_of_another_program_is_read"
HTML = "<p>ä <b>b</b> €</p>"

user = ctypes.WinDLL("user32", use_last_error=True)
kernel = ctypes.WinDLL("kernel32", use_last_error=True)
for function in (user.CreateWindowStationW, user.CreateDesktopW, kernel.GlobalAlloc, kernel.GlobalLock):
    function.restype = ctypes.c_void_p
user.CreateWindowStationW.argtypes = [w.LPCWSTR, w.DWORD, w.DWORD, ctypes.c_void_p]
user.CreateDesktopW.argtypes = [w.LPCWSTR, ctypes.c_void_p, ctypes.c_void_p, w.DWORD, w.DWORD, ctypes.c_void_p]
user.SetProcessWindowStation.argtypes = [ctypes.c_void_p]
user.SetClipboardData.argtypes = [w.UINT, ctypes.c_void_p]
kernel.GlobalAlloc.argtypes = [w.UINT, ctypes.c_size_t]
kernel.GlobalLock.argtypes = kernel.GlobalUnlock.argtypes = [ctypes.c_void_p]


class Startup(ctypes.Structure):
    _fields_ = (
        [("size", w.DWORD), ("a", w.LPWSTR), ("desktop", w.LPWSTR), ("title", w.LPWSTR)]
        + [(name, w.DWORD) for name in ("x", "y", "width", "height", "columns", "rows", "fill", "flags")]
        + [("show", w.WORD), ("b", w.WORD), ("c", ctypes.c_void_p)]
        + [(name, w.HANDLE) for name in ("input", "output", "error")]
    )


class Process(ctypes.Structure):
    _fields_ = [("process", w.HANDLE), ("thread", w.HANDLE), ("id", w.DWORD), ("thread_id", w.DWORD)]


def run(command, desktop):
    """Runs a program on another desktop, which `subprocess` cannot. Returns its result and output."""
    with tempfile.TemporaryFile() as file:
        os.set_inheritable(file.fileno(), True)
        output = msvcrt.get_osfhandle(file.fileno())
        startup = Startup(size=ctypes.sizeof(Startup), desktop=desktop, flags=0x100, output=output, error=output)
        process = Process()
        line = ctypes.create_unicode_buffer(subprocess.list2cmdline(command))
        no_window = 0x08000000
        started = kernel.CreateProcessW(
            None, line, None, None, True, no_window, None, None, ctypes.byref(startup), ctypes.byref(process)
        )
        check(started)
        code = w.DWORD(1)
        if kernel.WaitForSingleObject(w.HANDLE(process.process), 60_000):
            kernel.TerminateProcess(w.HANDLE(process.process), 1)
        kernel.GetExitCodeProcess(w.HANDLE(process.process), ctypes.byref(code))
        file.seek(0)
        return code.value, file.read().decode(errors="replace")


def check(result):
    if not result:
        raise ctypes.WinError(ctypes.get_last_error())
    return result


def html_format(html):
    head = "Version:0.9\r\nStartHTML:{:010}\r\nEndHTML:{:010}\r\nStartFragment:{:010}\r\nEndFragment:{:010}\r\n"
    before, after = "<html><body>\r\n<!--StartFragment-->", "<!--EndFragment-->\r\n</body></html>"
    start = len(head.format(0, 0, 0, 0))
    first = start + len(before)
    last = first + len(html.encode())
    return (head.format(start, last + len(after), first, last) + before + html + after).encode() + b"\0"


def put(kind, data):
    memory = check(kernel.GlobalAlloc(2, len(data)))
    ctypes.memmove(check(kernel.GlobalLock(memory)), data, len(data))
    kernel.GlobalUnlock(memory)
    check(user.SetClipboardData(kind, memory))


def main():
    root = pathlib.Path(__file__).resolve().parent.parent
    build = ["cargo", TOOLCHAIN, "test", "--locked", "--no-run", "--message-format=json"]
    lines = subprocess.run(build, cwd=root, capture_output=True, text=True, check=True).stdout.splitlines()
    program = [found for found in (json.loads(line).get("executable") for line in lines) if found][-1]

    everything = 0x37F
    station = check(user.CreateWindowStationW(None, 0, everything, None))
    check(user.SetProcessWindowStation(station))
    check(user.CreateDesktopW("Default", None, None, 0, 0x1FF, None))
    check(user.OpenClipboard(None))
    check(user.EmptyClipboard())
    put(user.RegisterClipboardFormatW("HTML Format"), html_format(HTML))
    put(13, (HTML + "\0").encode("utf-16-le"))
    check(user.CloseClipboard())

    name = ctypes.create_unicode_buffer(200)
    check(user.GetUserObjectInformationW(ctypes.c_void_p(station), 2, name, 400, None))
    os.environ["RWRITE_CLIPBOARD"] = HTML
    code, output = run([program, TEST], f"{name.value}\\Default")
    print(output)
    if code or "1 passed" not in output:
        raise SystemExit("failed")


if __name__ == "__main__":
    main()
