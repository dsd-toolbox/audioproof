"""F3: a header with zero channels, block size or rate is a bad file, not a ZeroDivisionError."""
import struct

import numpy as np
import pytest

from dsd_measure import dsf, wavio
from dsd_measure.dsdstream import DsdFile
from dsd_measure.nulltest.tracks import WavTrack


def _dsf(tmp_path, **kw):
    p = tmp_path / "x.dsf"
    dsf.write_dsf(p, np.ones((1, 4096), np.int8), 2822400)
    raw = bytearray(p.read_bytes())
    off = {"ch": 28 + 24, "rate": 28 + 28, "block": 28 + 44}
    for k, v in kw.items():
        raw[off[k]:off[k] + 4] = struct.pack("<I", v)
    p.write_bytes(bytes(raw))
    return p


@pytest.mark.parametrize("kw", [{"ch": 0}, {"block": 0}, {"rate": 0}, {"ch": 4000}])
def test_bad_dsf_header(tmp_path, kw):
    p = _dsf(tmp_path, **kw)
    with pytest.raises(ValueError, match="usable"):
        dsf.read_dsf(p)
    with pytest.raises(ValueError, match="usable"):
        DsdFile(p)


def test_good_dsf_still_reads(tmp_path):
    bits, rate = dsf.read_dsf(_dsf(tmp_path))
    assert rate == 2822400 and bits.shape[0] == 1


def _wav(tmp_path, ch, rate):
    p = tmp_path / "x.wav"
    wavio.write_wav(p, np.zeros(100), 44100, "pcm16")
    raw = bytearray(p.read_bytes())
    raw[22:24] = struct.pack("<H", ch)
    raw[24:28] = struct.pack("<I", rate)
    p.write_bytes(bytes(raw))
    return p


@pytest.mark.parametrize("ch,rate", [(0, 44100), (1, 0)])
def test_bad_wav_header(tmp_path, ch, rate):
    p = _wav(tmp_path, ch, rate)
    with pytest.raises(ValueError, match="usable"):
        wavio.read_wav(p)
    with pytest.raises(ValueError, match="usable"):
        WavTrack(p)


def test_read_dsf_short_header_is_valueerror(tmp_path):
    for n in (4, 30, 80, 91):
        p = tmp_path / f"s{n}.dsf"
        p.write_bytes((b"DSD " + b"\x00" * 100)[:n])
        with pytest.raises(ValueError):
            dsf.read_dsf(str(p))

def test_short_wav_fmt_chunk(tmp_path):
    p = tmp_path / "short.wav"
    body = b"fmt " + struct.pack("<I", 8) + b"\0" * 8
    p.write_bytes(b"RIFF" + struct.pack("<I", 4 + len(body)) + b"WAVE" + body)
    with pytest.raises(ValueError, match="truncated"):
        wavio.read_wav(p)


def test_short_headers_raise_valueerror(tmp_path):
    import pytest
    for name, data in (("a.dsf", b"DSD " + b"\0" * 20), ("b.dsf", b"DSD " + b"\0" * 60),
                       ("c.dff", b"FRM8" + b"\0" * 3), ("d.dff", b"FRM8" + b"\0" * 8 + b"DSD " + b"\0" * 4 + b"PROP")):
        p = tmp_path / name
        p.write_bytes(data)
        with pytest.raises(ValueError):
            DsdFile(p)
