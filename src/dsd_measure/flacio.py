"""FLAC reader in the tree (no external decoder): 8 to 24-bit integer PCM, 1 to 8 channels.

Handles constant, verbatim, fixed and LPC subframes, Rice and Rice2 residuals, the three stereo
decorrelation modes and wasted bits. Frame headers (CRC-8) and frames (CRC-16) are checked; when
STREAMINFO carries an MD5 of the audio it is checked too. Written from the FLAC format description
(RFC 9639), not from any implementation's code. Anything else raises ValueError.
"""

import hashlib
import struct

import numpy as np


def _crc_table(poly, width):
    top, mask = 1 << (width - 1), (1 << width) - 1
    out = []
    for i in range(256):
        c = i << (width - 8)
        for _ in range(8):
            c = ((c << 1) ^ poly) & mask if c & top else (c << 1) & mask
        out.append(c)
    return out


_CRC8 = _crc_table(0x07, 8)
_CRC16 = _crc_table(0x8005, 16)


def _crc8(b):
    c = 0
    for x in b:
        c = _CRC8[c ^ x]
    return c


def _crc16(b):
    c = 0
    for x in b:
        c = ((c << 8) & 0xFFFF) ^ _CRC16[(c >> 8) ^ x]
    return c


_BLOCK = {1: 192, 2: 576, 3: 1152, 4: 2304, 5: 4608, 8: 256, 9: 512, 10: 1024, 11: 2048, 12: 4096, 13: 8192, 14: 16384, 15: 32768}
_BITS = {1: 8, 2: 12, 4: 16, 5: 20, 6: 24}
_FIXED = ((), (1,), (2, -1), (3, -3, 1), (4, -6, 4, -1))


class _Bits:
    def __init__(self, buf, pos=0):
        self.buf, self.pos = buf, pos * 8  # pos in bits

    def bits(self, n):
        if n == 0:
            return 0
        p = self.pos
        end = p + n
        if end > len(self.buf) * 8:
            raise ValueError("truncated FLAC frame")
        a, b = p >> 3, (end + 7) >> 3
        v = int.from_bytes(self.buf[a:b], "big")
        self.pos = end
        return (v >> ((b << 3) - end)) & ((1 << n) - 1)

    def signed(self, n):
        v = self.bits(n)
        return v - (1 << n) if v >> (n - 1) else v

    def unary(self):
        buf, p, n = self.buf, self.pos, 0
        while True:
            i = p >> 3
            if i >= len(buf):
                raise ValueError("truncated FLAC frame")
            b = buf[i] & (0xFF >> (p & 7))
            if b:
                z = 8 - b.bit_length() - (p & 7)
                self.pos = p + z + 1
                return n + z
            n += 8 - (p & 7)
            p = (i + 1) << 3

    def align(self):
        self.pos = (self.pos + 7) & ~7


def _residual(br, blocksize, order):
    method = br.bits(2)
    if method > 1:
        raise ValueError("bad FLAC residual coding method")
    pbits, esc = (4, 15) if method == 0 else (5, 31)
    porder = br.bits(4)
    if blocksize >> porder < order or blocksize & ((1 << porder) - 1):
        raise ValueError("bad FLAC partition order")
    out = []
    for part in range(1 << porder):
        n = (blocksize >> porder) - (order if part == 0 else 0)
        k = br.bits(pbits)
        if k == esc:
            raw = br.bits(5)
            out.extend(br.signed(raw) for _ in range(n)) if raw else out.extend([0] * n)
            continue
        for _ in range(n):
            u = (br.unary() << k) | br.bits(k) if k else br.unary()
            out.append((u >> 1) ^ -(u & 1))
    return out


def _subframe(br, blocksize, bps):
    if br.bits(1):
        raise ValueError("bad FLAC subframe header")
    kind = br.bits(6)
    wasted = 0
    if br.bits(1):
        wasted = br.unary() + 1
    bps -= wasted
    if bps < 1:
        raise ValueError("bad FLAC wasted bits")
    if kind == 0:
        x = np.full(blocksize, br.signed(bps), np.int64)
    elif kind == 1:
        x = np.array([br.signed(bps) for _ in range(blocksize)], np.int64)
    elif 8 <= kind <= 12 or kind >= 32:
        if kind >= 32:
            order = kind - 31
        else:
            order = kind - 8
        if order > blocksize:
            raise ValueError("bad FLAC predictor order")
        warm = [br.signed(bps) for _ in range(order)]
        if kind >= 32:
            prec = br.bits(4) + 1
            if prec == 16:
                raise ValueError("bad FLAC coefficient precision")
            shift = br.signed(5)
            if shift < 0:
                raise ValueError("bad FLAC LPC shift")
            coefs = np.array([br.signed(prec) for _ in range(order)][::-1], np.int64)
        else:
            shift, coefs = 0, np.array(_FIXED[order][::-1], np.int64)
        res = _residual(br, blocksize, order)
        x = np.zeros(blocksize, np.int64)
        x[:order] = warm
        if order == 0:
            x[:] = res
        else:
            r = res
            for i in range(order, blocksize):
                x[i] = r[i - order] + (int(coefs @ x[i - order : i]) >> shift)
    else:
        raise ValueError("bad FLAC subframe type")
    return x << wasted if wasted else x


def _utf8_number(buf, pos):
    b = buf[pos]
    if b < 0x80:
        return b, pos + 1
    n = 0
    while n < 7 and b & (0x80 >> n):
        n += 1
    if n < 2 or n > 7:
        raise ValueError("bad FLAC frame number")
    v = b & (0x7F >> n)
    for i in range(1, n):
        if pos + i >= len(buf) or buf[pos + i] & 0xC0 != 0x80:
            raise ValueError("bad FLAC frame number")
        v = (v << 6) | (buf[pos + i] & 0x3F)
    return v, pos + n


def _frame(buf, pos, si):
    """Decode one frame at ``pos``; return (int64[channels, n], new position)."""
    start = pos
    if pos + 6 > len(buf) or buf[pos] != 0xFF or buf[pos + 1] & 0xFC != 0xF8:
        raise ValueError("lost FLAC frame sync")
    bs_code, rate_code = buf[pos + 2] >> 4, buf[pos + 2] & 15
    ch_code, bits_code = buf[pos + 3] >> 4, (buf[pos + 3] >> 1) & 7
    if buf[pos + 3] & 1:
        raise ValueError("bad FLAC frame header")
    _, pos = _utf8_number(buf, pos + 4)
    if bs_code == 6:
        blocksize, pos = buf[pos] + 1, pos + 1
    elif bs_code == 7:
        blocksize, pos = struct.unpack(">H", buf[pos : pos + 2])[0] + 1, pos + 2
    elif bs_code in _BLOCK:
        blocksize = _BLOCK[bs_code]
    else:
        raise ValueError("bad FLAC block size")
    if rate_code == 12:
        pos += 1
    elif rate_code in (13, 14):
        pos += 2
    elif rate_code == 15:
        raise ValueError("bad FLAC sample rate")
    if pos >= len(buf) or _crc8(buf[start:pos]) != buf[pos]:
        raise ValueError("FLAC frame header CRC mismatch")
    pos += 1
    bps = si["bits"] if bits_code == 0 else _BITS.get(bits_code)
    if bps is None:
        raise ValueError("bad FLAC sample size")
    if bps > 24:
        raise ValueError(f"{bps}-bit FLAC is not supported (up to 24)")
    if ch_code < 8:
        nch, mode = ch_code + 1, None
    elif ch_code <= 10:
        nch, mode = 2, ch_code
    else:
        raise ValueError("bad FLAC channel assignment")
    br = _Bits(buf, pos)
    chans = []
    for c in range(nch):
        extra = 1 if (mode == 8 and c == 1) or (mode == 9 and c == 0) or (mode == 10 and c == 1) else 0
        chans.append(_subframe(br, blocksize, bps + extra))
    br.align()
    end = br.pos >> 3
    if end + 2 > len(buf) or _crc16(buf[start:end]) != (buf[end] << 8 | buf[end + 1]):
        raise ValueError("FLAC frame CRC mismatch")
    if mode == 8:  # left, side
        chans[1] = chans[0] - chans[1]
    elif mode == 9:  # side, right
        chans[0] = chans[0] + chans[1]
    elif mode == 10:  # mid, side
        mid, side = chans
        mid = (mid << 1) | (side & 1)
        chans = [(mid + side) >> 1, (mid - side) >> 1]
    return np.vstack(chans), end + 2


def _streaminfo(body):
    if len(body) < 34:
        raise ValueError("truncated FLAC STREAMINFO")
    v = int.from_bytes(body[10:18], "big")
    return {
        "rate": v >> 44,
        "channels": ((v >> 41) & 7) + 1,
        "bits": ((v >> 36) & 0x1F) + 1,
        "samples": v & ((1 << 36) - 1),
        "md5": bytes(body[18:34]),
    }


def read_flac(path):
    """Return (data[channels, samples] float64 in -1..1, fs)."""
    with open(path, "rb") as f:
        buf = f.read()
    if buf[:4] != b"fLaC":
        raise ValueError("not a FLAC file")
    pos, si, last = 4, None, False
    while not last:
        if pos + 4 > len(buf):
            raise ValueError("truncated FLAC metadata")
        h = buf[pos]
        last, typ = bool(h & 0x80), h & 0x7F
        size = int.from_bytes(buf[pos + 1 : pos + 4], "big")
        if typ == 0:
            si = _streaminfo(buf[pos + 4 : pos + 4 + size])
        pos += 4 + size
    if si is None:
        raise ValueError("missing FLAC STREAMINFO")
    if si["rate"] < 1 or si["bits"] > 24:
        raise ValueError(f"unsupported FLAC stream: rate {si['rate']}, {si['bits']} bits (up to 24 are read)")
    blocks = []
    while pos < len(buf):
        x, pos = _frame(buf, pos, si)
        if x.shape[0] != si["channels"]:
            raise ValueError("FLAC channel count changes inside the stream")
        blocks.append(x)
    if not blocks:
        raise ValueError("FLAC file holds no audio frames")
    pcm = np.hstack(blocks)
    if si["samples"] and pcm.shape[1] != si["samples"]:
        raise ValueError(f"FLAC holds {pcm.shape[1]} samples per channel, STREAMINFO says {si['samples']}")
    if any(si["md5"]):
        width = (si["bits"] + 7) // 8
        raw = pcm.T.astype("<i4").tobytes()
        packed = np.frombuffer(raw, np.uint8).reshape(-1, 4)[:, :width].tobytes()
        if hashlib.md5(packed).digest() != si["md5"]:
            raise ValueError("FLAC audio does not match the MD5 in STREAMINFO")
    return pcm / float(1 << (si["bits"] - 1)), si["rate"]
