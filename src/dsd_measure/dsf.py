"""Minimal DSF (DSD Stream File) reader and writer. Bits are int8 +1 / -1 arrays."""

import struct

import numpy as np

BLOCK = 4096


#: Blocks of ``BLOCK`` bytes per channel written or read in one step, so the working memory is a
#: few megabytes whatever the length of the file.
GROUP = 256


def write_dsf(path, bits, rate):
    """Write ``bits`` (channels x samples, or 1-D mono; +1 / -1) as DSF, LSB first."""
    b = np.atleast_2d(np.asarray(bits))
    ch, n = b.shape
    pad = (-n) % (BLOCK * 8)
    nblocks = (n + pad) // 8 // BLOCK
    size = nblocks * BLOCK * ch
    fmt = struct.pack("<4sQIIIIIIQI4x", b"fmt ", 52, 1, 0, ch if ch <= 6 else 7, ch, rate, 1, n, BLOCK)
    dsd = struct.pack("<4sQQQ", b"DSD ", 28, 28 + 52 + 12 + size, 0)
    dat = struct.pack("<4sQ", b"data", 12 + size)
    # Pad with the DSD idle pattern (0x69, a repeating 01101001), not zero bits: zero bits are
    # a burst of -100 % modulation that a decoder converting whole blocks turns into a transient
    # at the end of the file.
    idle = np.unpackbits(np.array([0x69], np.uint8), bitorder="little")
    with open(path, "wb") as f:
        f.write(dsd + fmt + dat)
        for k0 in range(0, nblocks, GROUP):
            k1 = min(nblocks, k0 + GROUP)
            lo, hi = k0 * BLOCK * 8, k1 * BLOCK * 8
            packed = np.empty((k1 - k0, ch, BLOCK), np.uint8)
            for c in range(ch):
                seg = np.empty(hi - lo, np.uint8)
                m = max(0, min(hi, n) - lo)
                seg[:m] = b[c, lo : lo + m] > 0
                seg[m:] = idle[(lo + m + np.arange(hi - lo - m)) % 8]
                packed[:, c, :] = np.packbits(seg, bitorder="little").reshape(k1 - k0, BLOCK)
            f.write(packed.tobytes())


class PackedBits:
    """DSD bits (channels x samples) kept packed, one bit per bit, and unpacked to int8 +1 / -1 a slice at a time.

    Behaves like the int8 array ``read_dsf`` returns for what the readers need: ``shape``, ``ndim``,
    ``len``, rows, ``[row, a:b]`` and ``[a:b]`` slices (each unpacked on demand), iteration over rows
    and ``np.asarray`` (the whole array, for code that wants it). Memory is 1/8 of the int8 array.
    """

    dtype = np.dtype(np.int8)

    def __init__(self, packed, n, bitorder="little", row=None):
        self._p, self.n, self._order = packed, int(n), bitorder  # packed: channels x bytes, uint8
        self._row = row  # None: 2-D; an int: one channel (1-D view)

    @property
    def shape(self):
        return (self.n,) if self._row is not None else (self._p.shape[0], self.n)

    @property
    def ndim(self):
        return len(self.shape)

    def __len__(self):
        return self.shape[0]

    def _slice(self, c, a, b):
        a, b, _ = slice(a, b).indices(self.n)
        if b <= a:
            return np.empty(0, np.int8)
        k0, k1 = a // 8, -(-b // 8)
        u = np.unpackbits(self._p[c, k0:k1], bitorder=self._order)[a - 8 * k0 : b - 8 * k0]
        return u.astype(np.int8) * 2 - 1

    def __getitem__(self, key):
        if self._row is not None:
            if isinstance(key, slice) and key.step in (None, 1):
                return self._slice(self._row, key.start, key.stop)
            return self._slice(self._row, None, None)[key]
        if isinstance(key, (int, np.integer)):
            return PackedBits(self._p, self.n, self._order, row=int(key) % self._p.shape[0])
        if (isinstance(key, tuple) and len(key) == 2 and isinstance(key[0], (int, np.integer))
                and isinstance(key[1], slice) and key[1].step in (None, 1)):
            return self._slice(int(key[0]) % self._p.shape[0], key[1].start, key[1].stop)
        return np.asarray(self)[key]

    def __iter__(self):
        if self._row is not None:
            yield from self._slice(self._row, None, None)
        else:
            for c in range(self._p.shape[0]):
                yield self[c]

    def __array__(self, dtype=None, copy=None):
        if self._row is not None:
            out = self._slice(self._row, None, None)
        else:
            out = np.empty(self.shape, np.int8)
            for c in range(self.shape[0]):
                out[c] = self._slice(c, None, None)
        return out if dtype is None else out.astype(dtype)

    def astype(self, dtype):
        return np.asarray(self).astype(dtype)


def read_dsf(path, packed=False):
    """Return (bits[channels, samples] int8 +-1, rate); with ``packed`` a ``PackedBits`` that holds 1 bit per bit."""
    mm = np.memmap(path, dtype=np.uint8, mode="r")
    buf = bytes(mm[: 28 + 52 + 12])
    if buf[:4] != b"DSD ":
        raise ValueError("not a DSF file")
    if len(buf) < 28 + 52 + 12:
        raise ValueError("truncated DSF header")
    fmt = struct.unpack("<4sQIIIIIIQI", buf[28:28 + 52 - 4])
    ch, rate, bps, n, block = fmt[5], fmt[6], fmt[7], fmt[8], fmt[9]
    # a header that would divide by zero or make no sense is a bad file, not a crash
    if ch < 1 or ch > 255 or block < 1 or rate < 1 or bps not in (1, 8):
        raise ValueError(f"not a usable DSF header: {ch} channels, block size {block}, rate {rate}, {bps} bits per sample")
    pos = 28 + 52
    if buf[pos : pos + 4] != b"data":
        raise ValueError("missing data chunk")
    size = struct.unpack("<Q", buf[pos + 4 : pos + 12])[0] - 12
    if size < 0:
        raise ValueError("corrupt DSF data chunk size")
    raw = mm[pos + 12 : pos + 12 + size]
    per = block * ch
    nblocks = len(raw) // per
    n = min(n, nblocks * block * 8)
    bitorder = "little" if bps == 1 else "big"
    if packed:
        # DSF blocks hold ``block`` bytes per channel in turn: gather each channel's bytes, no unpacking
        nb = -(-n // 8)
        pk = np.empty((ch, nb), np.uint8)
        for k0 in range(0, nblocks, GROUP):
            lo, hi = k0 * block, min(nb, min(nblocks, k0 + GROUP) * block)
            if hi <= lo:
                break
            grp = np.asarray(raw[k0 * per : min(nblocks, k0 + GROUP) * per]).reshape(-1, ch, block)
            for c in range(ch):
                pk[c, lo:hi] = grp[:, c, :].reshape(-1)[: hi - lo]
        del raw, mm
        return PackedBits(pk, n, bitorder), rate
    bits = np.empty((ch, n), np.int8)
    for k0 in range(0, nblocks, GROUP):
        k1 = min(nblocks, k0 + GROUP)
        lo, hi = k0 * block * 8, min(n, k1 * block * 8)
        if hi <= lo:
            break
        grp = np.asarray(raw[k0 * per : k1 * per]).reshape(k1 - k0, ch, block)
        for c in range(ch):
            u = np.unpackbits(grp[:, c, :].reshape(-1), bitorder=bitorder)[: hi - lo]
            bits[c, lo:hi] = u.astype(np.int8) * 2 - 1
    del raw, mm
    return bits, rate


def _chunk(cid, body):
    pad = b"\x00" if len(body) % 2 else b""
    return cid + struct.pack(">Q", len(body)) + body + pad


def write_dff(path, bits, rate):
    """Write ``bits`` (channels x samples, or 1-D mono; +1 / -1) as uncompressed DSDIFF (DFF), MSB first."""
    b = np.atleast_2d(np.asarray(bits))
    ch, n = b.shape
    pad = (-n) % 8
    idle = np.unpackbits(np.array([0x69], np.uint8))  # DSDIFF is MSB first
    bb = np.concatenate([(b > 0).astype(np.uint8), np.tile(idle[(n + np.arange(pad)) % 8], (ch, 1))], axis=1)
    packed = np.packbits(bb.reshape(ch, -1, 8), axis=2, bitorder="big").reshape(ch, -1)
    data = packed.T.reshape(-1).tobytes()  # one byte per channel in turn
    ids = {1: [b"SLFT"], 2: [b"SLFT", b"SRGT"]}.get(ch, [f"C{i:03d}".encode() for i in range(ch)])
    prop = (b"SND " + _chunk(b"FS  ", struct.pack(">I", rate))
            + _chunk(b"CHNL", struct.pack(">H", ch) + b"".join(ids))
            + _chunk(b"CMPR", b"DSD " + bytes([14]) + b"not compressed\x00"))
    body = b"DSD " + _chunk(b"FVER", struct.pack(">I", 0x01050000)) + _chunk(b"PROP", prop) + _chunk(b"DSD ", data)
    with open(path, "wb") as f:
        f.write(b"FRM8" + struct.pack(">Q", len(body)) + body)
