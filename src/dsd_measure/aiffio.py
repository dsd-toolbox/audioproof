"""Minimal AIFF / AIFF-C reader: 8 to 32-bit integer PCM (big endian, or little endian as AIFF-C "sowt") and float."""

import struct

import numpy as np


MAX_RATE = float(2**24)  # far above any real sample rate; keeps hostile headers from overflowing


def _ext80(b):
    """An IEEE 754 80-bit extended number, big endian, as a float."""
    se, mant = struct.unpack(">HQ", b)
    exp = se & 0x7FFF
    if exp == 0 and mant == 0:
        return 0.0
    if exp == 0x7FFF:
        raise ValueError("bad AIFF sample rate")
    try:
        v = mant * 2.0 ** (exp - 16383 - 63)
    except OverflowError:
        raise ValueError("bad AIFF sample rate") from None
    if v > MAX_RATE:
        raise ValueError("bad AIFF sample rate")
    return -v if se & 0x8000 else v


def read_aiff(path):
    """Return (data[channels, samples] float64 in -1..1, fs)."""
    with open(path, "rb") as f:
        buf = f.read()
    if buf[:4] != b"FORM" or buf[8:12] not in (b"AIFF", b"AIFC"):
        raise ValueError("not an AIFF file")
    aifc = buf[8:12] == b"AIFC"
    pos, comm, sound, comp = 12, None, None, b"NONE"
    while pos + 8 <= len(buf):
        cid, size = buf[pos : pos + 4], struct.unpack(">I", buf[pos + 4 : pos + 8])[0]
        body = buf[pos + 8 : pos + 8 + size]
        if cid == b"COMM":
            if len(body) < 18 or (aifc and len(body) < 22):
                raise ValueError("truncated AIFF COMM chunk")
            ch, frames, bits = struct.unpack(">HIH", body[:8])
            comm = (ch, frames, bits, _ext80(body[8:18]))
            if aifc:
                comp = body[18:22]
        elif cid == b"SSND":
            if len(body) < 8:
                raise ValueError("truncated AIFF SSND chunk")
            offset = struct.unpack(">I", body[:4])[0]
            sound = body[8 + offset :]
        pos += 8 + size + (size & 1)
    if comm is None or sound is None:
        raise ValueError("missing COMM or SSND chunk")
    ch, frames, bits, fs = comm
    if ch < 1 or fs < 1 or bits < 1:
        raise ValueError(f"not a usable AIFF header: {ch} channels, rate {fs:g}, {bits} bits")
    if comp in (b"fl32", b"FL32") and bits == 32:
        x = np.frombuffer(sound[: len(sound) // 4 * 4], ">f4").astype(np.float64)
    elif comp in (b"fl64", b"FL64") and bits == 64:
        x = np.frombuffer(sound[: len(sound) // 8 * 8], ">f8").astype(np.float64)
    elif comp in (b"NONE", b"sowt", b"twos") and bits <= 32:
        width = (bits + 7) // 8
        little = comp == b"sowt"
        raw = np.frombuffer(sound, np.uint8)[: len(sound) // width * width].reshape(-1, width).astype(np.int64)
        v = np.zeros(len(raw), np.int64)
        order = range(width) if little else range(width - 1, -1, -1)
        for k, i in enumerate(order):
            v |= raw[:, i] << (8 * k)
        sign = 1 << (8 * width - 1)
        v = np.where(v & sign, v - (sign << 1), v)
        x = v / float(sign)  # samples are left-justified in their container
    else:
        raise ValueError(f"unsupported AIFF format: compression {comp.decode('latin-1')!r}, {bits} bits")
    n = len(x) // ch
    if frames:
        n = min(n, frames)
    return x[: n * ch].reshape(n, ch).T.copy(), round(fs)
