"""A small FLAC writer that produces the built-in corpus.

It writes every subframe kind (constant, verbatim, fixed 0 to 4, LPC), Rice residuals, the four channel
layouts, wasted bits, 8/16/24-bit samples and several frames. It is written from the format description
(RFC 9639), is not an optimised encoder, and exists so that the check needs no encoder and no download.
"""

import hashlib

import numpy as np

from dsd_measure.flacio import _CRC8, _CRC16

FIXED = ((), (1,), (2, -1), (3, -3, 1), (4, -6, 4, -1))


class _W:
    def __init__(self):
        self.v, self.n = 0, 0

    def put(self, val, n):
        self.v = (self.v << n) | (val & ((1 << n) - 1))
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


def _rice(w, res):
    k = min(14, max(0, int(np.mean(np.abs(res))).bit_length() - 1 if len(res) else 0))
    w.put(0, 2)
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
    code = {"const": 0, "verbatim": 1}.get(kind if isinstance(kind, str) else "", None)
    if code is None:
        code = 8 + kind[1] if kind[0] == "fixed" else 31 + kind[1]
    w.put(code, 6)
    w.put(1 if wasted else 0, 1)
    if wasted:
        w.unary(wasted - 1)
    if kind == "const":
        w.put(x[0], bps)
    elif kind == "verbatim":
        for v in x:
            w.put(v, bps)
    elif kind[0] == "fixed":
        order = kind[1]
        for v in x[:order]:
            w.put(v, bps)
        _rice(
            w,
            [
                x[i] - sum(c * x[i - 1 - j] for j, c in enumerate(FIXED[order]))
                for i in range(order, len(x))
            ],
        )
    else:
        order, coefs, shift = kind[1], kind[2], kind[3]
        for v in x[:order]:
            w.put(v, bps)
        w.put(11, 4)  # precision 12
        w.put(shift, 5)
        for c in coefs:
            w.put(c, 12)
        _rice(
            w,
            [
                x[i] - (sum(c * x[i - 1 - j] for j, c in enumerate(coefs)) >> shift)
                for i in range(order, len(x))
            ],
        )


_BPS_CODE = {8: 1, 12: 2, 16: 4, 20: 5, 24: 6}


def _frame(num, chans, bps, kind, layout, wasted):
    """layout: "indep", "left-side", "side-right" or "mid-side"."""
    n = len(chans[0])
    ch = len(chans)
    if layout == "indep":
        code, parts, widths = ch - 1, list(chans), [bps] * ch
    else:
        left, right = chans
        side = left - right
        code = {"left-side": 8, "side-right": 9, "mid-side": 10}[layout]
        parts = {
            "left-side": [left, side],
            "side-right": [side, right],
            "mid-side": [(left + right) >> 1, side],
        }[layout]
        widths = {
            "left-side": [bps, bps + 1],
            "side-right": [bps + 1, bps],
            "mid-side": [bps, bps + 1],
        }[layout]
    hdr = bytes([0xFF, 0xF8, 0x70, (code << 4) | (_BPS_CODE[bps] << 1), num]) + (n - 1).to_bytes(
        2, "big"
    )
    hdr += bytes([_crc8(hdr)])
    w = _W()
    for part, width in zip(parts, widths, strict=True):
        _subframe(w, part, width, kind, wasted if width == bps else 0)
    body = hdr + w.bytes()
    return body + _crc16(body).to_bytes(2, "big")


def _md5(pcm, bps):
    width = (bps + 7) // 8
    raw = pcm.T.astype("<i4").tobytes()
    return hashlib.md5(np.frombuffer(raw, np.uint8).reshape(-1, 4)[:, :width].tobytes()).digest()


def make_flac(pcm, rate, bps, kind="verbatim", layout="indep", wasted=0, block=1024):
    """pcm: int array [channels, samples] (values already shifted so the low `wasted` bits are zero)."""
    ch, total = pcm.shape
    frames = []
    for num, start in enumerate(range(0, total, block)):
        chunk = pcm[:, start : start + block]
        frames.append(_frame(num, [c.astype(np.int64) for c in chunk], bps, kind, layout, wasted))
    si = (block).to_bytes(2, "big") * 2 + b"\0" * 6
    si += ((rate << 44) | ((ch - 1) << 41) | ((bps - 1) << 36) | total).to_bytes(8, "big") + _md5(
        pcm, bps
    )
    return b"fLaC" + bytes([0x80, 0, 0, 34]) + si + b"".join(frames)


def _signal(n, bps, seed):
    rng = np.random.default_rng(seed)
    t = np.arange(n)
    x = 0.5 * np.sin(t * 0.05) + 0.2 * np.sin(t * 0.31) + 0.01 * rng.standard_normal(n)
    return np.round(x * (2 ** (bps - 1) - 1)).astype(np.int64)


def builtin_corpus():
    """Return [(name, bytes)]: deterministic, small, covers every subframe kind and channel layout."""
    out = []
    for bps in (8, 16, 24):
        x = _signal(3000, bps, bps)
        mono = x[None, :]
        stereo = np.vstack([x, _signal(3000, bps, bps + 100)])
        for name, kind in (
            ("verbatim", "verbatim"),
            ("fixed0", ("fixed", 0)),
            ("fixed1", ("fixed", 1)),
            ("fixed2", ("fixed", 2)),
            ("fixed3", ("fixed", 3)),
            ("fixed4", ("fixed", 4)),
            ("lpc2", ("lpc", 2, [1800, -800], 10)),
        ):
            out.append((f"mono-{bps}bit-{name}", make_flac(mono, 44100, bps, kind)))
            out.append((f"stereo-{bps}bit-{name}", make_flac(stereo, 48000, bps, kind)))
        for layout in ("left-side", "side-right", "mid-side"):
            out.append(
                (f"stereo-{bps}bit-{layout}", make_flac(stereo, 44100, bps, ("fixed", 2), layout))
            )
        out.append(
            (
                f"mono-{bps}bit-constant",
                make_flac(np.full((1, 2500), 5 << 2, np.int64), 44100, bps, "const"),
            )
        )
        wasted = (stereo >> 3) << 3
        out.append(
            (f"stereo-{bps}bit-wasted", make_flac(wasted, 44100, bps, ("fixed", 1), "indep", 3))
        )
    six = np.vstack([_signal(2000, 16, 7 + i) for i in range(6)])
    out.append(("six-channels-16bit", make_flac(six, 48000, 16, ("fixed", 2))))
    out.append(("short-one-frame", make_flac(_signal(5, 16, 3)[None, :], 8000, 16)))
    return out
