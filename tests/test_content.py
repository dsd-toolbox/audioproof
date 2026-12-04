import json
import math

import numpy as np
import pytest

from dsd_measure import content
from dsd_measure.cli import main
from dsd_measure.errors import UserError
from dsd_measure.wavio import write_wav

FS = 48000


def sine(db, secs=20, f=997.0, fs=FS):
    t = np.arange(int(secs * fs)) / fs
    return 10 ** (db / 20) * np.sin(2 * np.pi * f * t)


def test_loudness_reference_sine():
    # BS.1770: a mono 997 Hz sine at 0 dBFS reads -3.01 LUFS, so -20 dBFS reads -23.01
    lu = content.integrated_loudness(sine(-20)[None, :], FS)
    assert lu == pytest.approx(-23.01, abs=0.1)


def test_loudness_stereo_is_3db_louder_than_mono():
    x = sine(-20)
    m = content.integrated_loudness(x[None, :], FS)
    s = content.integrated_loudness(np.vstack([x, x]), FS)
    assert s - m == pytest.approx(3.01, abs=0.02)


def test_silence_has_no_loudness():
    assert content.integrated_loudness(np.zeros((1, FS * 5)), FS) is None


def test_dr_of_full_scale_sine_is_zero():
    dr, _ = content.dr_value(sine(0, 30)[None, :], FS)
    assert dr == 0


def test_dr_of_compressed_vs_dynamic():
    # the sine alone has DR 0; the same sine with a short peak in every block has a clearly higher DR
    loud = sine(-6, 30)
    dyn = sine(-20, 30)
    dyn[FS // 2 :: 3 * FS] = 0.9
    dr_dyn = content.dr_value(dyn[None, :], FS)[0]
    dr_loud = content.dr_value(loud[None, :], FS)[0]
    assert dr_loud == 0
    assert dr_dyn >= 10
def test_dr_short_track_is_none():
    assert content.dr_value(sine(-6, 4)[None, :], FS)[0] is None


def test_true_peak_exceeds_sample_peak_between_samples():
    # a sine at fs/4 with 45 degree phase: samples at +-0.707 of the true peak
    n = np.arange(4800)
    x = np.sin(np.pi / 2 * n + np.pi / 4)[None, :]
    assert np.max(np.abs(x)) == pytest.approx(0.7071, abs=1e-3)
    assert content.true_peak(x, FS) == pytest.approx(1.0, abs=0.02)


def test_clipped_runs():
    x = np.zeros((1, 1000))
    x[0, 10:15] = 1.0
    x[0, 100:102] = 1.0  # too short
    x[0, 500:510] = -1.0
    assert content.clipped_runs(x) == 2


def test_cli_wav_and_json(tmp_path, capsys):
    p = tmp_path / "t.wav"
    write_wav(p, np.vstack([sine(-12, 20), sine(-12, 20)]), FS)
    out = tmp_path / "r.json"
    assert main(["dr", str(p), "--json", str(out)]) == 0
    text = capsys.readouterr().out
    assert "DR " in text and "LUFS" in text
    r = json.loads(out.read_text())
    assert r["dr"] == 0  # a steady sine has no dynamic range
    assert math.isclose(r["sample_peak_dbfs"], -12.0, abs_tol=0.1)


def test_unsupported_and_missing(tmp_path):
    with pytest.raises(UserError):
        content.load(tmp_path / "none.wav")
    f = tmp_path / "a.mp3"
    f.write_bytes(b"x")
    with pytest.raises(UserError):
        content.load(f)
