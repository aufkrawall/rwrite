"""Draws all parts of the program without a window, as PNG files.

python tools/pictures.py <folder> [cargo arguments]
"""

import os
import pathlib
import struct
import subprocess
import sys
import zlib


def png(path):
    data = path.read_bytes()
    _, size, _, pixels = data.split(b"\n", 3)
    width, height = map(int, size.split())
    rows = b"".join(
        b"\0" + pixels[y * width * 3 : (y + 1) * width * 3] for y in range(height)
    )

    def chunk(kind, content):
        checksum = zlib.crc32(kind + content)
        return struct.pack(">I", len(content)) + kind + content + struct.pack(">I", checksum)

    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    path.with_suffix(".png").write_bytes(
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(rows, 9))
        + chunk(b"IEND", b"")
    )
    path.unlink()


def main():
    folder = pathlib.Path(sys.argv[1]).resolve()
    folder.mkdir(parents=True, exist_ok=True)
    root = pathlib.Path(__file__).resolve().parent.parent
    command = ["cargo", *sys.argv[2:], "test", "--locked", "--quiet", "pictures"]
    environment = os.environ | {"RWRITE_PICTURES": str(folder)}
    subprocess.run(command, cwd=root, env=environment, check=True)
    for path in folder.glob("*.ppm"):
        png(path)


if __name__ == "__main__":
    main()
