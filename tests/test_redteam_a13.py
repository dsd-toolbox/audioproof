"""Red-team A13: rows that said more than they measured, and a preset that was not a converter."""

import numpy as np
import pytest

from dsd_measure import adapters, cli
from dsd_measure import analyse as an
from dsd_measure import signals as sg
from dsd_measure.errors import UserError
from dsd_measure.report import takeaway

FS, NFFT = 352800, 2**18


def _tone_record(spur_db=None, noise_db=-150.0, seed=3):
    x, f0 = sg.tone_15k(FS, NFFT, NFFT)
    t = np.arange(NFFT) / FS
    rng = np.random.default_rng(seed)
    x = x + rng.standard_normal(NFFT) * 10 ** (noise_db / 20)
    if spur_db is not None:
        fsp = sg.coherent_freq(7000, FS, NFFT)
        x = x + 10 ** ((-12 + spur_db) / 20) * np.sin(2 * np.pi * fsp * t)
    return x, f0


def test_spur_report_calls_a_line_a_tone():
    x, f0 = _tone_record(spur_db=-110.0)
    r = an.spur_report(x, FS, f0, NFFT)["audio_band"]
    assert r["line"] is True and r["over_median_db"] > 15
    assert "strongest unwanted tone" in takeaway("tone_15k", {"tone_15k": {"audio_band": r}})


@pytest.mark.parametrize("seed", range(6))
def test_spur_report_does_not_call_a_noise_maximum_a_tone(seed):
    x, f0 = _tone_record(spur_db=None, noise_db=-120.0, seed=seed)
    r = an.spur_report(x, FS, f0, NFFT)["audio_band"]
    assert r["line"] is False, r
    text = takeaway("tone_15k", {"tone_15k": {"audio_band": r}})
    assert "no unwanted tone stands out" in text and "noise peak" in text and "strongest unwanted tone" not in text


def test_old_results_without_the_line_key_read_as_before():
    old = {"tone_15k": {"audio_band": {"db": -90.0, "hz": 7000.0}}}
    assert "strongest unwanted tone below 20 kHz is -90 dB" in takeaway("tone_15k", old)


def test_sacd_extract_is_not_offered_as_a_converter(tmp_path, capsys):
    assert "sacd_extract" not in adapters.PRESETS
    with pytest.raises(UserError, match="disc image"):
        adapters.make_adapter({"adapter": "sacd_extract", "name": "x"})
    assert cli.main(["quick", "sacd_extract", "--plan"]) == 2
    assert "disc image" in capsys.readouterr().err
    from dsd_measure.nulltest.devices import parse_device
    with pytest.raises(UserError, match="disc image"):
        parse_device("sacd_extract")


def test_sacd_extract_with_an_explicit_command_is_still_the_users_call():
    a = adapters.make_adapter({"adapter": "cli", "name": "my extractor", "command": "true {input} {output}"})
    assert a.kind == "cli"
