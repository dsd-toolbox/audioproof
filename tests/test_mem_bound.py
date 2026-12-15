"""Memory of the DSD paths is bounded by block size: no whole-signal copies beyond the bits themselves (issue 196)."""
import tracemalloc

import numpy as np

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
