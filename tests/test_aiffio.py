"""Direct tests of the AIFF / AIFF-C reader: sample formats, chunk handling and bad headers."""

import struct

import numpy as np
import pytest

from dsd_measure.aiffio import read_aiff


def _ext(fs):
    e = int(fs).bit_length() - 1
    return struct.pack(">HQ", 16383 + e, int(fs) << (63 - e))


def _chunk(cid, body):
    return cid + struct.pack(">I", len(body)) + body + (b"\0" if len(body) & 1 else b"")


def _comm(ch, frames, bits, fs=44100, comp=None, ext=None):
    body = struct.pack(">HIH", ch, frames, bits) + (ext if ext is not None else _ext(fs))
    if comp is not None:
        body += comp + b"\x00\x00"
    return _chunk(b"COMM", body)


def _ssnd(raw, offset=0):
    return _chunk(b"SSND", struct.pack(">II", offset, 0) + b"\xee" * offset + raw)


def _file(path, *chunks, form=b"AIFF"):
    body = form + b"".join(chunks)
    path.write_bytes(b"FORM" + struct.pack(">I", len(body)) + body)
    return path


def test_pcm8_is_signed_and_scaled(tmp_path):
    p = _file(tmp_path / "a.aiff", _comm(1, 3, 8), _ssnd(bytes([0x00, 0x40, 0x80])))
    x, fs = read_aiff(p)
    assert fs == 44100
    assert x.tolist() == [[0.0, 0.5, -1.0]]


def test_pcm32_big_endian(tmp_path):
    raw = struct.pack(">ii", 1 << 30, -(1 << 31))
    x, _ = read_aiff(_file(tmp_path / "a.aiff", _comm(1, 2, 32), _ssnd(raw)))
    assert x.tolist() == [[0.5, -1.0]]


def test_left_justified_odd_bit_depth(tmp_path):
    # 12 bits are stored in 2 bytes, left-justified: 0x4000 is half scale
    raw = struct.pack(">hh", 0x4000, -0x8000)
    x, _ = read_aiff(_file(tmp_path / "a.aiff", _comm(1, 2, 12), _ssnd(raw)))
    assert x.tolist() == [[0.5, -1.0]]


def test_sowt_is_little_endian(tmp_path):
    raw = struct.pack("<hh", 0x2000, -0x4000)
    p = _file(tmp_path / "a.aifc", _comm(1, 2, 16, comp=b"sowt"), _ssnd(raw), form=b"AIFC")
    x, _ = read_aiff(p)
    assert x.tolist() == [[0.25, -0.5]]


@pytest.mark.parametrize("comp,bits,fmt", [(b"fl32", 32, ">f4"), (b"FL64", 64, ">f8")])
def test_float_formats(tmp_path, comp, bits, fmt):
    v = np.array([0.25, -0.75, 1.5])
    p = _file(
        tmp_path / "a.aifc",
        _comm(1, 3, bits, comp=comp),
        _ssnd(v.astype(fmt).tobytes()),
        form=b"AIFC",
    )
    x, _ = read_aiff(p)
    assert x.tolist() == [v.tolist()]


def test_channels_are_deinterleaved(tmp_path):
    raw = struct.pack(">hhhh", 100, -100, 200, -200)
    x, _ = read_aiff(_file(tmp_path / "a.aiff", _comm(2, 2, 16), _ssnd(raw)))
    assert x.shape == (2, 2)
    assert (x * 32768).round().tolist() == [[100, 200], [-100, -200]]


def test_ssnd_offset_is_skipped(tmp_path):
    raw = struct.pack(">hh", 1000, 2000)
    x, _ = read_aiff(_file(tmp_path / "a.aiff", _comm(1, 2, 16), _ssnd(raw, offset=4)))
    assert (x * 32768).round().tolist() == [[1000, 2000]]


def test_comm_frame_count_limits_samples(tmp_path):
    raw = struct.pack(">hhhh", 1, 2, 3, 4)
    x, _ = read_aiff(_file(tmp_path / "a.aiff", _comm(1, 2, 16), _ssnd(raw)))
    assert x.shape == (1, 2)


def test_partial_trailing_frame_is_dropped(tmp_path):
    raw = struct.pack(">hhh", 1, 2, 3)  # 3 samples, 2 channels: one whole frame
    x, _ = read_aiff(_file(tmp_path / "a.aiff", _comm(2, 0, 16), _ssnd(raw)))
    assert x.shape == (2, 1)


def test_unknown_and_odd_sized_chunks_are_skipped(tmp_path):
    raw = struct.pack(">h", 16384)
    p = _file(
        tmp_path / "a.aiff",
        _chunk(b"NAME", b"odd"),
        _comm(1, 1, 16),
        _chunk(b"ANNO", b"xyzzy"),
        _ssnd(raw),
    )
    x, _ = read_aiff(p)
    assert x.tolist() == [[0.5]]


def test_ssnd_before_comm(tmp_path):
    raw = struct.pack(">h", 16384)
    x, fs = read_aiff(_file(tmp_path / "a.aiff", _ssnd(raw), _comm(1, 1, 16, fs=96000)))
    assert fs == 96000 and x.tolist() == [[0.5]]


def test_not_aiff(tmp_path):
    p = tmp_path / "a.aiff"
    p.write_bytes(b"RIFF\0\0\0\0WAVE")
    with pytest.raises(ValueError, match="not an AIFF"):
        read_aiff(p)


def test_missing_chunks(tmp_path):
    with pytest.raises(ValueError, match="missing COMM or SSND"):
        read_aiff(_file(tmp_path / "a.aiff", _comm(1, 1, 16)))
    with pytest.raises(ValueError, match="missing COMM or SSND"):
        read_aiff(_file(tmp_path / "b.aiff", _ssnd(b"\0\0")))


def test_truncated_chunks(tmp_path):
    with pytest.raises(ValueError, match="truncated AIFF COMM"):
        read_aiff(_file(tmp_path / "a.aiff", _chunk(b"COMM", b"\0" * 10), _ssnd(b"")))
    # AIFF-C needs the compression type as well
    short = _chunk(b"COMM", struct.pack(">HIH", 1, 1, 16) + _ext(44100))
    with pytest.raises(ValueError, match="truncated AIFF COMM"):
        read_aiff(_file(tmp_path / "b.aifc", short, _ssnd(b""), form=b"AIFC"))
    with pytest.raises(ValueError, match="truncated AIFF SSND"):
        read_aiff(_file(tmp_path / "c.aiff", _comm(1, 1, 16), _chunk(b"SSND", b"\0\0")))


@pytest.mark.parametrize(
    "ch,bits,ext", [(0, 16, None), (1, 0, None), (1, 16, struct.pack(">HQ", 0, 0))]
)
def test_unusable_header(tmp_path, ch, bits, ext):
    p = _file(tmp_path / "a.aiff", _comm(ch, 1, bits, ext=ext), _ssnd(b"\0\0"))
    with pytest.raises(ValueError, match="not a usable AIFF header"):
        read_aiff(p)


def test_infinite_rate_rejected(tmp_path):
    p = _file(
        tmp_path / "a.aiff",
        _comm(1, 1, 16, ext=struct.pack(">HQ", 0x7FFF, 1 << 63)),
        _ssnd(b"\0\0"),
    )
    with pytest.raises(ValueError, match="bad AIFF sample rate"):
        read_aiff(p)


def test_unsupported_compression_and_depth(tmp_path):
    p = _file(tmp_path / "a.aifc", _comm(1, 1, 16, comp=b"ima4"), _ssnd(b"\0\0"), form=b"AIFC")
    with pytest.raises(ValueError, match="unsupported AIFF format"):
        read_aiff(p)
    p = _file(tmp_path / "b.aiff", _comm(1, 1, 40), _ssnd(b"\0" * 5))
    with pytest.raises(ValueError, match="unsupported AIFF format"):
        read_aiff(p)


@pytest.mark.parametrize("se", [0x43FF, 0x7FFE, 0x4400, 0x4019])
def test_huge_rate_exponent_is_a_value_error(tmp_path, se):
    p = tmp_path / "a.aif"
    ext = struct.pack(">HQ", se, 1 << 63)
    body = b"AIFF" + _comm(1, 1, 16, ext=ext) + _ssnd(b"\0\0")
    p.write_bytes(b"FORM" + struct.pack(">I", len(body)) + body)
    with pytest.raises(ValueError, match="bad AIFF sample rate"):
        read_aiff(p)
