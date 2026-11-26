"""Header-only inspection of DSF and DFF files (never loads the audio into memory)."""

import os
import struct


class NotDsd(ValueError):
    pass


def inspect(path):
    """Return ``{"format", "rate", "channels", "seconds"}`` or raise ``NotDsd``."""
    with open(path, "rb") as f:
        head = f.read(65536)
    try:
        if head[:4] == b"DSD ":
            info = _dsf(head)
        elif head[:4] == b"FRM8":
            info = _dff(head)
        else:
            raise NotDsd("not a DSF or DFF file")
    except struct.error:
        raise NotDsd("truncated DSD header") from None
    _complete(path, info)
    return info


def _complete(path, info):
    """The file must hold the audio its header claims (checked against the real size, in Python integers)."""
    ch, n = info["channels"], info["samples"]
    if info["format"] == "DSF":
        need = ch * 4096 * (-(-n // (4096 * 8)))
    else:
        need = ch * (-(-n // 8))
    if info["data_bytes"] < need or os.path.getsize(path) - info["data_offset"] < need:
        raise NotDsd("the file is shorter than its header says")


#: DSD64 to DSD1024 (multiples of 44.1 kHz by powers of two): any other ratio would make the decoder design a huge filter
DSD_RATIOS = (64, 128, 256, 512, 1024)


def _check(rate, ch, n_bits):
    if rate % 44100 or rate // 44100 not in DSD_RATIOS or not 1 <= ch <= 8 or n_bits <= 0:
        raise NotDsd("unsupported or corrupt DSD header")
    return {"rate": rate, "channels": ch, "seconds": round(n_bits / rate, 2)}


def _dsf(b):
    if len(b) < 76 or b[28:32] != b"fmt ":
        raise NotDsd("not a valid DSF file")
    _id, _size, _ver, _fmt, _chtype, ch, rate, bps, n, block = struct.unpack("<4sQIIIIIIQI", b[28:76])
    if len(b) < 92 or b[80:84] != b"data" or block != 4096 or bps not in (1, 8):
        raise NotDsd("unsupported DSF layout")
    size = struct.unpack("<Q", b[84:92])[0] - 12
    return {"format": "DSF", **_check(rate, ch, n), "data_offset": 92, "data_bytes": size, "samples": n,
            "lsb_first": bps == 1}


def _dff(b):
    if b[12:16] != b"DSD ":
        raise NotDsd("not a valid DFF file")
    pos, rate, ch, data, data_off = 16, None, None, None, None
    while pos + 12 <= len(b):
        cid, size = b[pos:pos + 4], struct.unpack(">Q", b[pos + 4:pos + 12])[0]
        body = pos + 12
        if cid == b"PROP" and b[body:body + 4] == b"SND ":
            q = body + 4
            while q + 12 <= min(len(b), body + size):
                sid, ssize = b[q:q + 4], struct.unpack(">Q", b[q + 4:q + 12])[0]
                if sid == b"FS  ":
                    rate = struct.unpack(">I", b[q + 12:q + 16])[0]
                elif sid == b"CHNL":
                    ch = struct.unpack(">H", b[q + 12:q + 14])[0]
                q += 12 + ssize + (ssize & 1)
        elif cid == b"DSD ":
            data, data_off = size, body
            break
        elif cid == b"DST ":
            raise NotDsd("compressed (DST) DFF files are not supported")
        pos = body + size + (size & 1)
    if not (rate and ch and data):
        raise NotDsd("not a valid DFF file")
    n = data * 8 // ch
    return {"format": "DFF", **_check(rate, ch, n), "data_offset": data_off, "data_bytes": data, "samples": n,
            "lsb_first": False}
