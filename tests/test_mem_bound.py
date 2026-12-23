"""Memory of the DSD paths is bounded by block size: no whole-signal copies beyond the bits themselves (issue 196)."""
import tracemalloc

import numpy as np
import pytest

from dsd_measure import adapters, stimcache


def test_reference_convert_stereo_matches_per_channel():
    rng = np.random.default_rng(1)
    bits = np.where(rng.random((2, 2822400 // 4)) > 0.5, 1, -1).astype(np.int8)
    both = adapters.RateConverter.reference_convert(bits, 2822400, 5644800)
    assert both.dtype == np.int8 and both.shape[0] == 2
    for c in range(2):
        assert np.array_equal(both[c], adapters.RateConverter.reference_convert(bits[c], 2822400, 5644800))


def test_stimcache_store_pack_roundtrip_and_no_whole_signal_boolean(tmp_path, monkeypatch):
    monkeypatch.setenv("DSD_MEASURE_CACHE", str(tmp_path))
    monkeypatch.setattr(stimcache, "directory", lambda: tmp_path)
    n = (1 << 24) * 2 + 12345  # more than two pieces, not a multiple of 8
    rng = np.random.default_rng(2)
    bits = np.where(rng.random(n) > 0.5, 1, -1).astype(np.int8)
    tracemalloc.start()
    assert stimcache.store("k" * 8, bits, {"a": 1})
    _, peak = tracemalloc.get_traced_memory()
    tracemalloc.stop()
    assert peak < n // 2  # a whole-signal boolean copy would be n bytes
    out, info = stimcache.load("k" * 8)
    assert info == {"a": 1} and np.array_equal(out, bits)


def test_packed_bits_equal_unpacked(tmp_path):
    """read_dsf(packed=True) holds 1 bit per bit and gives the same bits, slices and stability figures as the int8 array."""
    import numpy as np

    from dsd_measure import analyse as an
    from dsd_measure.dsf import PackedBits, read_dsf, write_dsf

    rng = np.random.default_rng(3)
    n = 100003  # not a whole number of bytes or blocks
    bits = np.where(rng.random((2, n)) > 0.5, 1, -1).astype(np.int8)
    write_dsf(tmp_path / "a.dsf", bits, 2822400)
    full, rate = read_dsf(tmp_path / "a.dsf")
    pk, rate2 = read_dsf(tmp_path / "a.dsf", packed=True)
    assert isinstance(pk, PackedBits) and rate == rate2 and pk.shape == full.shape and pk._p.nbytes * 8 < full.nbytes * 1.01 / 1
    assert np.array_equal(np.asarray(pk), full)
    assert np.array_equal(pk[1], full[1]) and len(pk[1]) == n
    assert np.array_equal(pk[1, 12345:67891], full[1, 12345:67891])
    assert np.array_equal(pk[0][-5000:], full[0][-5000:])
    assert np.array_equal(pk[0][3:-7], full[0][3:-7])
    a = an.stability_report(pk[0], rate, start=4001)
    b = an.stability_report(full[0][4001:], rate)
    assert a == b


@pytest.mark.slow
def test_dsd2048_five_seconds_decode_from_packed_bits_is_bounded():
    """5 s of DSD2048 held packed and decoded: the peak is the packed bits plus small blocks, not a float copy (about 3.6 GB)."""
    import sys

    resource = pytest.importorskip("resource", reason="Windows has no getrusage; the bound is checked on Linux and macOS")
    kib = 1024 if sys.platform == "darwin" else 1  # ru_maxrss is in bytes on macOS, in KiB on Linux

    from dsd_measure import decode as dec
    from dsd_measure.dsf import PackedBits

    rate = 2048 * 44100
    n = 5 * rate
    rng = np.random.default_rng(4)
    pk = np.empty((1, n // 8), np.uint8)
    for k in range(0, n // 8, 1 << 22):
        pk[0, k : k + (1 << 22)] = rng.integers(0, 256, min(1 << 22, n // 8 - k), dtype=np.uint8)
    base = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss // kib
    y = dec.decode(PackedBits(pk, n)[0], rate, 44100)
    peak = resource.getrusage(resource.RUSAGE_SELF).ru_maxrss // kib
    assert len(y) == 5 * 44100
    assert (peak - base) < 1_500_000  # kB: well under what a float64 or int8 copy of the 450 M bits would take
