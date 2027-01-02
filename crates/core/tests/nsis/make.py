"""Makes the small setup files that `nsis.rs` is tested with. They can't run."""

import lzma
import struct
import zlib
from pathlib import Path

HERE = Path(__file__).parent
FILES = [
    ("\x03\u809a\\System.dll", b"MZ helper"),
    ("garden.exe", b"MZ water the garden " * 20),
    ("roses.txt", b"Roses like the sun."),
]


def squeeze(data):
    filters = [{"id": lzma.FILTER_LZMA1, "dict_size": 65536, "lc": 3, "lp": 0, "pb": 2}]
    out = lzma.compress(data, lzma.FORMAT_ALONE, filters=filters)
    return out[:5] + out[13:]  # without the size


def deflate(data):
    packer = zlib.compressobj(9, zlib.DEFLATED, -15)
    return packer.compress(data) + packer.flush()


def old(text):
    """The same text in version 2: one byte for a letter, other codes for places."""
    codes = {"\x03\u8095": "\xfd\x95\x80", "\x03\u809a": "\xfd\x9a\x80"}
    return codes.get(text[:2], text[:2]) + text[2:]


def header(offsets, width, is_old=False, place="I"):
    texts, places = [""], {"": 0}
    for text in ["\x03\u8095", "\x03\u8095\\help", *(n for n, _ in FILES)]:
        places[text] = sum(len(t) + 1 for t in texts)
        texts.append(old(text) if is_old else text)

    def step(*values):
        return struct.pack(f"<{width}I", *values, *[0] * (width - len(values)))

    steps = [
        step(20, 0, places[FILES[0][0]], offsets[0]),
        step(11, places["\x03\u8095"], 1),
        step(20, 0, places["garden.exe"], offsets[1]),
        step(20, 0, places["garden.exe"], offsets[1]),
        step(11, places["\x03\u8095\\help"], 1),
        step(20, 0, places["roses.txt"], offsets[2]),
    ]
    table = "".join(t + "\0" for t in texts)
    table = table.encode("latin-1" if is_old else "utf-16le")
    start = 4 + 8 * struct.calcsize(f"<{place}I")
    body = b"".join(steps)
    end = start + len(body) + len(table)
    at = [(start, 0), (start, 0), (start, len(steps)), (start + len(body), 0)] + [(end, 0)] * 4
    return struct.pack("<I", 0) + b"".join(struct.pack(f"<{place}I", *a) for a in at) + body + table


def blocks(pack, size):
    out, offsets = b"", []
    for _, data in FILES:
        offsets.append(len(out))
        out += pack(data) if size == 0 else struct.pack("<Q" if size == 8 else "<I", len(data)) + data
    return out, offsets


def save(name, head, rest, flags=0):
    first = struct.pack("<I", flags) + b"\xef\xbe\xad\xdeNullsoftInst"
    first += struct.pack("<2I", len(head), 28 + len(rest))
    (HERE / f"{name}.bin").write_bytes(b"MZ stub " * 64 + first + rest)


def part(data):
    packed = squeeze(data)
    return struct.pack("<I", len(packed) | 1 << 31) + packed


body, offsets = blocks(None, 8)
head = header(offsets, 9)
stream = struct.pack("<Q", len(head)) + head
rest = struct.pack("<Q", len(body))
for data in (stream, body[:200], body[200:]):
    packed = squeeze(data)
    rest += struct.pack("<I", len(packed))[:3] + packed
save("pieces", head, rest + b"\0\0\0" + b"checksum", 0x70)

body, offsets = blocks(None, 4)
head = header(offsets, 7)
stream = struct.pack("<I", len(head)) + head + body
save("stream", head, squeeze(stream))
save("deflate", head, deflate(stream))

body, offsets = blocks(part, 0)
head = header(offsets, 7)
save("parts", head, part(head) + body)

head = header(offsets, 7, place="Q")
save("wide", head, part(head) + body)

head = header(offsets, 7, is_old=True)
save("old", head, part(head) + body)
