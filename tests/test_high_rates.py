"""DSD512 / DSD1024 (and the 48 kHz family) at the file and decode layers (issue 49, part 1).

Small records only: the readers and writers carry the rate as a header number, and the decode
plan is checked for whole stages and a usable keep edge. Timing and memory at full length are
measured by a runner job, not here.
"""

import numpy as np
import pytest

from dsd_measure import decode
from dsd_measure.dsdstream import DsdFile, convert
from dsd_measure.dsf import read_dsf, write_dff, write_dsf

RATES = [2822400, 5644800, 11289600, 22579200, 45158400, 24576000, 49152000]


def _bits(n=40000, ch=2):
    return np.where(np.random.default_rng(7).random((ch, n)) > 0.5, 1, -1).astype(np.int8)


@pytest.mark.parametrize("rate", RATES)
def test_dsf_roundtrip_header_rate(rate, tmp_path):
    b = _bits()
    p = tmp_path / "a.dsf"
    write_dsf(p, b, rate)
    x, r = read_dsf(p)
    assert r == rate and np.array_equal(x[:, : b.shape[1]], b)
    assert DsdFile(p).rate == rate


@pytest.mark.parametrize("rate", RATES)
def test_dff_roundtrip_and_convert(rate, tmp_path):
    b = _bits()
    p = tmp_path / "a.dff"
    write_dff(p, b, rate)
    f = DsdFile(p)
    assert f.rate == rate and f.channels == 2
    assert np.array_equal(f.bits(1, 0, b.shape[1]), b[1])
    q = tmp_path / "b.dsf"
    convert(p, q, "dsf")
    assert DsdFile(q).rate == rate


@pytest.mark.parametrize("rate,out", [(22579200, 352800), (45158400, 352800), (24576000, 384000), (49152000, 384000),
                                      (22579200, 44100), (45158400, 44100), (24576000, 48000), (49152000, 48000)])
def test_decode_plan_whole_stages(rate, out):
    plan = decode.stage_plan(rate, out)
    assert int(np.prod(plan)) == rate // out
    fs = rate
    keep = decode.keep_edge(out)
    for q in plan:
        taps, fs = decode.decimator(fs, q, keep if fs // q > 2 * keep else 20000.0)
        assert len(taps) % 2 == 1
    assert fs == out


def test_decode_runs_at_dsd512_short():
    # a short record: the output length and a silent-input level are sane at the new rate
    n = 22579200 // 100
    y = decode.decode(np.tile(np.array([1, -1], np.int8), n // 2), 22579200, 352800)
    assert len(y) == n // 64 and np.max(np.abs(y[len(y) // 4 : -len(y) // 4])) < 1e-3
