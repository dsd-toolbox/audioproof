"""PackedBits and the packed branch of read_dsf: edge cases the memory-bound tests do not reach."""

import struct

import numpy as np
import pytest

from dsd_measure import dsf
from dsd_measure.dsf import PackedBits, read_dsf, write_dsf


def _bits(ch, n, seed=5):
    rng = np.random.default_rng(seed)
    return np.where(rng.random((ch, n)) > 0.5, 1, -1).astype(np.int8)


@pytest.mark.parametrize("ch", [1, 3])
def test_packed_matches_plain_across_groups(tmp_path, monkeypatch, ch):
    """Several GROUP steps (forced small), odd length, mono and three channels: packed equals plain."""
    monkeypatch.setattr(dsf, "GROUP", 2)
    n = dsf.BLOCK * 8 * 5 + 77  # six blocks per channel, three groups
    bits = _bits(ch, n)
    write_dsf(tmp_path / "a.dsf", bits, 2822400)
    full, _ = read_dsf(tmp_path / "a.dsf")
    pk, _ = read_dsf(tmp_path / "a.dsf", packed=True)
    assert pk.shape == full.shape == (ch, n) and pk.ndim == 2 and len(pk) == ch
    assert np.array_equal(np.asarray(pk), full)
    assert np.array_equal(np.asarray(pk), bits)


def test_packed_msb_first_file(tmp_path):
    """A DSF with 8 bits per sample (MSB first) reads the same packed and plain."""
    p = tmp_path / "m.dsf"
    write_dsf(p, _bits(2, 20000), 2822400)
    raw = bytearray(p.read_bytes())
    # flip the format's bits-per-sample field to 8 and bit-reverse the data bytes
    off = 28 + 4 + 8 + 4 + 4 + 4 + 4 + 4  # fmt chunk id, size, version, id, channel type, channels, rate
    assert struct.unpack_from("<I", raw, off)[0] == 1
    struct.pack_into("<I", raw, off, 8)
    rev = np.unpackbits(np.frombuffer(bytes(raw[92:]), np.uint8)[:, None], axis=1, bitorder="little")
    raw[92:] = np.packbits(rev, axis=1, bitorder="big").tobytes()
    p.write_bytes(bytes(raw))
    full, _ = read_dsf(p)
    pk, _ = read_dsf(p, packed=True)
    assert np.array_equal(np.asarray(pk), full)


def test_packed_row_view_and_slices(tmp_path):
    bits = _bits(2, 30001)
    write_dsf(tmp_path / "a.dsf", bits, 2822400)
    pk, _ = read_dsf(tmp_path / "a.dsf", packed=True)
    row = pk[-1]  # a negative index wraps like an array row
    assert row.shape == (30001,) and row.ndim == 1 and len(row) == 30001
    assert np.array_equal(np.asarray(row), bits[1])
    assert np.array_equal(row[5:13], bits[1, 5:13])
    assert np.array_equal(row[7:], bits[1, 7:])
    assert np.array_equal(row[::3], bits[1, ::3])  # a step falls back to the whole row
    assert np.array_equal(row[100], bits[1, 100])
    assert row[20:20].size == 0 and row[500:100].size == 0
    assert row[29990:99999].shape == (11,)  # a stop past the end is clamped
    assert np.array_equal(pk[1, 8:16], bits[1, 8:16])
    assert np.array_equal(pk[:, 9:20], bits[:, 9:20])  # other keys go through the whole array
    assert [r.shape for r in pk] == [(30001,)] * 2
    assert np.array_equal(np.concatenate([np.asarray(r) for r in pk]).reshape(2, -1), bits)
    assert np.array_equal(np.fromiter(iter(row), np.int8), bits[1])


def test_packed_dtype_and_astype():
    bits = np.array([[1, -1, -1, 1, 1, 1, -1, 1, -1, -1]], np.int8)
    pk = PackedBits(np.packbits(bits > 0, axis=1, bitorder="little"), bits.shape[1])
    assert pk.dtype == np.int8
    assert pk.astype(np.float64).dtype == np.float64
    assert np.array_equal(pk.astype(np.float64), bits.astype(np.float64))
    assert np.asarray(pk, dtype=np.float32).dtype == np.float32
