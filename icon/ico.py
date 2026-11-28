"""Packs PNG pictures into one Windows .ico (PNG entries, as Windows Vista and later read them).
   python3 icon/ico.py OUT.ico IN-16.png IN-24.png ...   (each PNG square; 256 px is written as size 0)"""
import struct, sys

def size(png):
    assert png[:8] == b'\x89PNG\r\n\x1a\n', 'not a PNG'
    return struct.unpack('>II', png[16:24])

out, files = sys.argv[1], sys.argv[2:]
pngs = [open(f, 'rb').read() for f in files]
head = struct.pack('<HHH', 0, 1, len(pngs))
offset = 6 + 16 * len(pngs)
entries, data = b'', b''
for png in pngs:
    w, h = size(png)
    assert w == h and w <= 256, f'{w}x{h}'
    entries += struct.pack('<BBBBHHII', w % 256, h % 256, 0, 0, 1, 32, len(png), offset + len(data))
    data += png
open(out, 'wb').write(head + entries + data)
