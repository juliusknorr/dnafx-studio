#!/usr/bin/env python3
"""Turns a hid-logger log into framed messages.

Usage: tools/hid-logger/decode.py dnafx-hid.log
Prints one line per message: time, direction, command, args (hex).
"""
import sys

MAGIC = b"\xaa\x55"


def split_frames(buf):
    """Returns (complete frames as cmd+args, unconsumed rest)."""
    out = []
    while True:
        start = buf.find(MAGIC)
        if start < 0 or len(buf) < start + 4:
            return out, buf
        buf = buf[start:]
        n = int.from_bytes(buf[2:4], "little")
        if len(buf) < 4 + n + 2:
            return out, buf
        out.append(buf[4 : 4 + n])
        buf = buf[4 + n + 2 :]


def main(path):
    bufs = {"->": b"", "<-": b""}
    for line in open(path):
        parts = line.split()
        if len(parts) < 3 or line.startswith("#"):
            continue
        ts, direction, data = parts[0], parts[1], bytes.fromhex("".join(parts[2:]))
        # Reports may carry a leading zero report id from the app side.
        if direction == "->" and len(data) == 65:
            data = data[1:]
        bufs[direction] += data[1 : 1 + data[0]]
        done, bufs[direction] = split_frames(bufs[direction])
        for f in done:
            print(f"{ts} {direction} {f[0]:02x} {f[1:].hex(' ')}")


main(sys.argv[1])
