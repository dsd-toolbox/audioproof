"""The stored coefficients of the reference modulator, and the range its figures have without them (issue 506)."""

import hashlib
import json
import math
from pathlib import Path

import numpy as np
import pytest

from dsd_measure import REFERENCE_CHAIN_VERSION, conclusions, encode, floor

ROOT = Path(__file__).resolve().parents[1]
#: The set behind the published figures. A new set is a new reference: change this only with REFERENCE_CHAIN_VERSION.
SHA256 = "dd0de56a75496d0cc41b0edb715a3f351dc6ea290312f9e95c380e4680964413"


def test_the_stored_set_is_the_published_one():
    raw = encode.NTF_FILE.read_bytes().replace(b"\r\n", b"\n")
    assert (REFERENCE_CHAIN_VERSION, hashlib.sha256(raw).hexdigest()) == ("3", SHA256)
    assert SHA256[:16] in (ROOT / "docs" / "accuracy.md").read_text(encoding="utf-8")


def test_every_design_of_the_ladders_is_stored_at_every_rate():
    stored = encode._stored_ntfs()
    for fs in (base * m for base in (2822400, 3072000) for m in (1, 2, 4, 8, 16)):
        for order, hinf in encode.LADDERS.get(max(1, fs // encode.DSD_BASE), encode.LADDERS[4]):
            b, a = encode.design_ntf(order, hinf, fs)
            assert (order, hinf, fs) in stored and len(b) == len(a) == order + 1 and b[0] == a[0] == 1.0
            assert not b.flags.writeable


def test_this_machine_computes_the_same_design_but_for_the_last_places():
    """The set was computed, not tuned: any machine gets it again within rounding. The exact bits are not asked for."""
    for (order, hinf, fs), stored in encode._stored_ntfs().items():
        if fs in (2822400, 11289600, 45158400):
            for mine, kept in zip(encode.compute_ntf(order, hinf, fs), stored, strict=True):
                assert np.max(np.abs(mine - kept) / np.spacing(np.abs(kept))) < 1000, (order, hinf, fs)


def test_a_design_outside_the_ladders_is_computed():
    b, a = encode.design_ntf(3, 1.35)
    assert (3, 1.35, encode.DSD_BASE) not in encode._stored_ntfs() and len(b) == 4
    assert np.array_equal(b, encode.compute_ntf(3, 1.35)[0]) and np.array_equal(a, encode.compute_ntf(3, 1.35)[1])


def test_the_range_file_covers_the_audio_rates():
    d = json.loads(floor.RANGE_FILE.read_text(encoding="utf-8"))
    assert d["runs"] == 33 and set(d["rates"]) == {"2822400", "5644800", "11289600"}
    lo, hi = d["rates"]["2822400"]["thd_db"]
    assert hi - lo > 5  # the finding of issue 506: several dB from the last bits alone
    assert floor.chain_range(45158400) is None


def _metrics(thd=-160.0, thdn=-140.0, dr=140.0, noise=-150.0, klass="A"):
    chain = {"thdn_db": -147.05, "thd_db": -164.35, "thdn_a_db": -150.5, "sinad_db": 147.05, "noise_dbfs": -159.1,
             "noise_a_dbfs": -162.45, "dr_db": 148.5, "dr_a_db": 151.67}
    return {"device_class": klass, "analysis_version": 3,
            "reference_floor": {"dsd_rate": 2822400, "margin_db": 6.0, "ntf": "order 8", "chain": chain,
                                "decoder_alone": {k: -280.0 if "thd" in k or "noise" in k else 280.0 for k in chain},
                                "chain_range": floor.chain_range(2822400)},
            "tone_0dbsacd": {"thd_db": thd, "thdn_db": thdn, "thdn_a_db": thdn - 3, "sinad_db": -thdn, "thdn_percent": 1e-5, "thd_percent": 1e-6},
            "dynamic_range": {"dr_a_db": dr}, "noise": {"a_weighted_dbfs": noise, "unweighted_dbfs": noise + 3, "bands": {"20000-40000": -90.0}}}


def test_a_figure_inside_the_chains_range_is_named_as_not_told_apart():
    """-160 dB is 4 dB worse than the chain's own -164.35 dB, yet the same chain with other last bits reads it too."""
    M = _metrics(thd=-160.0)
    assert set(floor.not_apart("A", M)) == {"thd"}
    text = conclusions._limits(M)["text"]
    assert "this device's THD lies within it or beyond" in text and "cannot tell the device from the chain" in text
    assert floor.not_apart("B", _metrics(klass="B")) == {}  # a modulator is read by the decoder alone


def test_the_mark_at_the_floor_uses_the_least_good_end_of_the_range():
    hi = floor.chain_range(2822400)["thd_db"][1]
    assert "thd" in floor.flags("A", _metrics(thd=hi + 5.9)) and "thd" not in floor.flags("A", _metrics(thd=hi + 6.1))
    assert "thd" not in floor.flags("B", _metrics(thd=-160.0, klass="B"))
    M = _metrics(thd=hi + 5.9)
    M["reference_floor"]["chain_range"] = None  # a rate without a measured range: the chain's own figure, as before
    assert "thd" not in floor.flags("A", M)


def test_the_floor_sentence_gives_the_range():
    lo, hi = floor.chain_range(2822400)["thd_db"]
    text = conclusions._floor(_metrics())["text"]
    assert f"THD {lo:.1f} to {hi:.1f} dB" in text


@pytest.mark.slow
def test_the_chain_of_this_machine_lies_in_the_range():
    c = floor.reference_floor(2822400)["chain"]
    for k in ("thd_db", "thdn_db", "dr_a_db", "noise_a_dbfs"):
        lo, hi = floor.chain_range(2822400)[k]
        assert lo - 1.0 <= c[k] <= hi + 1.0 and math.isfinite(c[k]), k
