"""A small FLAC writer for the built-in conformance corpus.

It writes every subframe kind (constant, verbatim, fixed 0-4, LPC), the three stereo decorrelation
modes and wasted bits, so a decoder meets each path. It is not an encoder for general use: it makes
valid streams from known PCM, written from the format description (RFC 9639).
"""

import hashlib

import numpy as np

from ..flacio import _CRC8, _CRC16

FIXED = ((), (1,), (2, -1), (3, -3, 1), (4, -6, 4, -1))
_BPS_CODE = {8: 1, 12: 2, 16: 4, 20: 5, 24: 6}


class _Writer:
    def __init__(self):
        self.v, self.n = 0, 0

    def put(self, val, n):
        self.v = (self.v << n) | (int(val) & ((1 << n) - 1))
        self.n += n

    def unary(self, q):
        self.put(1, q + 1)

    def bytes(self):
        self.put(0, -self.n % 8)
        return self.v.to_bytes(self.n // 8, "big")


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


def _utf8_number(n):
    if n < 0x80:
        return bytes([n])
    for extra in range(1, 6):
        if n < (1 << (6 * extra + 5 - extra)):
            lead = (0xFF00 >> (extra + 1)) & 0xFF
            out = [lead | (n >> (6 * extra))]
            out += [0x80 | ((n >> (6 * i)) & 0x3F) for i in range(extra - 1, -1, -1)]
            return bytes(out)
    raise ValueError("frame number too large")


def _rice(w, res):
    mean = int(np.mean(np.abs(res))) if len(res) else 0
    k = min(14, max(0, mean.bit_length() - 1))
    w.put(0, 2)  # partition order 0, 4-bit parameters
    w.put(0, 4)
    w.put(k, 4)
    for r in res:
        u = (r << 1) if r >= 0 else ((-r << 1) - 1)
        w.unary(u >> k)
        w.put(u, k)


def _subframe(w, x, bps, kind, wasted):
    x = [int(v) >> wasted for v in x]
    bps -= wasted
    w.put(0, 1)

    def head(code):
        w.put(code, 6)
        w.put(1 if wasted else 0, 1)
        if wasted:
            w.unary(wasted - 1)

    if kind == "const":
        head(0)
        w.put(x[0], bps)
    elif kind == "verbatim":
        head(1)
        for v in x:
            w.put(v, bps)
    elif kind[0] == "fixed":
        order = kind[1]
        head(8 + order)
        for v in x[:order]:
            w.put(v, bps)
        _rice(w, [x[i] - sum(c * x[i - 1 - j] for j, c in enumerate(FIXED[order])) for i in range(order, len(x))])
    else:
        _, coefs, shift = kind
        order = len(coefs)
        head(31 + order)
        for v in x[:order]:
            w.put(v, bps)
        w.put(11, 4)  # precision 12 bits
        w.put(shift, 5)
        for c in coefs:
            w.put(c, 12)
        _rice(w, [x[i] - (sum(c * x[i - 1 - j] for j, c in enumerate(coefs)) >> shift) for i in range(order, len(x))])


def _frame(num, parts, bps, kind, ch_code, wide, wasted):
    n = len(parts[0])
    hdr = bytes([0xFF, 0xF8, 0x70, (ch_code << 4) | (_BPS_CODE[bps] << 1)]) + _utf8_number(num)
    hdr += (n - 1).to_bytes(2, "big")
    hdr += bytes([_crc8(hdr)])
    w = _Writer()
    for i, part in enumerate(parts):
        _subframe(w, part, bps + 1 if i in wide else bps, kind, wasted)
    body = hdr + w.bytes()
    return body + _crc16(body).to_bytes(2, "big")


def _md5(pcm, bps):
    width = (bps + 7) // 8
    raw = pcm.T.astype("<i4").tobytes()
    return hashlib.md5(np.frombuffer(raw, np.uint8).reshape(-1, 4)[:, :width].tobytes()).digest()


def write_flac(pcm, rate, bps, kind="verbatim", stereo="independent", block=1024, wasted=0):
    """Return FLAC bytes for ``pcm`` (int array, channels x samples) at ``bps`` bits (8 to 24).

    ``kind``: "const", "verbatim", ("fixed", order) or ("lpc", coefs, shift). ``stereo``: "independent",
    "left-side", "side-right" or "mid-side" (two channels only).
    """
    pcm = np.asarray(pcm, dtype=np.int64)
    chans, total = pcm.shape
    frames = []
    for num, start in enumerate(range(0, total, block)):
        seg = pcm[:, start : start + block]
        if stereo == "independent":
            parts, code, wide = list(seg), chans - 1, ()
        else:
            left, right = seg
            side = left - right
            parts, code, wide = {
                "left-side": ([left, side], 8, (1,)),
                "side-right": ([side, right], 9, (0,)),
                "mid-side": ([(left + right) >> 1, side], 10, (1,)),
            }[stereo]
        frames.append(_frame(num, parts, bps, kind, code, wide, wasted))
    si = (4096).to_bytes(2, "big") * 2 + b"\0" * 6
    si += ((rate << 44) | ((chans - 1) << 41) | ((bps - 1) << 36) | total).to_bytes(8, "big") + _md5(pcm, bps)
    return b"fLaC" + bytes([0x80, 0, 0, 34]) + si + b"".join(frames)
