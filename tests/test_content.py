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
    r = json.loads(out.read_text(encoding="utf-8"))
    assert r["dr"] == 0  # a steady sine has no dynamic range
    assert math.isclose(r["sample_peak_dbfs"], -12.0, abs_tol=0.1)


def test_unsupported_and_missing(tmp_path):
    with pytest.raises(UserError):
        content.load(tmp_path / "none.wav")
    f = tmp_path / "a.mp3"
    f.write_bytes(b"x")
    with pytest.raises(UserError):
        content.load(f)


def _write_aiff(path, x, fs, bits=16, comp=None):
    """A small AIFF (comp None) or AIFF-C writer for the tests: x is channels x samples in -1..1."""
    import struct
    ch, n = x.shape
    width = bits // 8
    q = np.round(x.T * (1 << (bits - 1))).astype(np.int64).clip(-(1 << (bits - 1)), (1 << (bits - 1)) - 1)
    order = "little" if comp == b"sowt" else "big"
    raw = b"".join(int(v).to_bytes(width, order, signed=True) for v in q.reshape(-1))
    e = fs.bit_length() - 1  # 80-bit extended: fs = mant * 2**(e - 63)
    mant = fs << (63 - e)
    ext = struct.pack(">HQ", 16383 + e, mant)
    comm = struct.pack(">HIH", ch, n, bits) + ext + ((comp + b"\x0enot compressed\x00") if comp else b"")
    body = (b"AIFC" if comp else b"AIFF") + b"COMM" + struct.pack(">I", len(comm)) + comm
    body += b"SSND" + struct.pack(">III", 8 + len(raw), 0, 0) + raw
    path.write_bytes(b"FORM" + struct.pack(">I", len(body)) + body)


@pytest.mark.parametrize("bits,comp,ext", [(16, None, ".aiff"), (24, None, ".aif"), (16, b"sowt", ".aifc")])
def test_aiff_matches_wav(tmp_path, bits, comp, ext):
    x = np.vstack([sine(-12, 5, fs=FS), sine(-18, 5, f=440.0, fs=FS)])
    a = tmp_path / f"t{ext}"
    _write_aiff(a, x, 32768, bits, comp)  # 32768 Hz keeps the 80-bit rate helper exact
    data, fs, info = content.load(a)
    assert fs == 32768 and info["format"] == "AIFF"
    assert data.shape == x.shape
    assert np.max(np.abs(data - x)) < 2.0 ** -(bits - 2)


def test_aiff_bad_file(tmp_path):
    f = tmp_path / "bad.aiff"
    f.write_bytes(b"FORM\0\0\0\4AIFF")
    with pytest.raises(UserError):
        content.load(f)


def test_dff_reads_like_dsf(tmp_path):
    from dsd_measure.dsf import write_dff, write_dsf
    rng = np.random.default_rng(1)
    bits = np.where(rng.random((2, 2822400 // 4)) > 0.5, 1, -1).astype(np.int8)
    write_dsf(tmp_path / "t.dsf", bits, 2822400)
    write_dff(tmp_path / "t.dff", bits, 2822400)
    a, fa, ia = content.load(tmp_path / "t.dsf")
    b, fb, ib = content.load(tmp_path / "t.dff")
    assert fa == fb == 44100 and a.shape == b.shape
    assert np.array_equal(a, b)
    assert ia["format"].startswith("DSF") and ib["format"] == "DFF 2822400 Hz"


def test_flac_is_named_as_unsupported(tmp_path):
    f = tmp_path / "a.flac"
    f.write_bytes(b"fLaC")
    with pytest.raises(UserError, match="FLAC"):
        content.load(f)


def test_album_folder(tmp_path, capsys):
    for name, db in (("02.wav", -20), ("01.wav", -6)):
        x = sine(db, 8)
        x[::FS] *= 0.5
        write_wav(tmp_path / name, np.vstack([x, x]), FS)
    (tmp_path / "notes.txt").write_text("x", encoding="utf-8")
    r = content.analyse_album(tmp_path)
    assert [t["file"] for t in r["tracks"]] == ["01.wav", "02.wav"]
    drs = [t["dr"] for t in r["tracks"]]
    assert r["album_dr"] == int(math.floor(sum(drs) / 2 + 0.5))
    assert main(["dr", str(tmp_path)]) == 0
    assert "album DR" in capsys.readouterr().out


def test_album_folder_without_audio(tmp_path):
    with pytest.raises(UserError):
        content.analyse_album(tmp_path)


def _track(name, dr, lufs=-20.0, tp=-1.0):
    return {"file": name, "dr": dr, "integrated_lufs": lufs, "true_peak_dbtp": tp, "duration_s": 180.0}


def _fake_album(tmp_path, monkeypatch, tracks):
    for t in tracks:
        (tmp_path / t["file"]).write_bytes(b"")
    by_name = {t["file"]: t for t in tracks}
    monkeypatch.setattr(content, "analyse", lambda p: by_name[p.name])


def test_album_dr_rounds_half_up_and_skips_short_tracks(tmp_path, monkeypatch):
    _fake_album(tmp_path, monkeypatch, [_track("01.wav", 7), _track("02.wav", 8), _track("03.wav", None)])
    r = content.analyse_album(tmp_path)
    assert r["tracks_with_dr"] == 2  # the short track is listed but not averaged
    assert len(r["tracks"]) == 3
    assert r["album_dr"] == 8  # mean 7.5 rounds half up


def test_album_without_any_dr_value(tmp_path, monkeypatch):
    _fake_album(tmp_path, monkeypatch, [_track("01.wav", None, lufs=None, tp=None)])
    r = content.analyse_album(tmp_path)
    assert r["album_dr"] is None
    text = content.format_album_report(r)
    assert "album DR n/a (mean of 0 rounded track values)" in text
    assert "n/a" in text.splitlines()[2]


def test_album_ignores_subfolders_and_upper_case_suffix(tmp_path, monkeypatch):
    _fake_album(tmp_path, monkeypatch, [_track("A.WAV", 10)])
    (tmp_path / "sub.wav").mkdir()  # a folder named like a track is not a track
    r = content.analyse_album(tmp_path)
    assert [t["file"] for t in r["tracks"]] == ["A.WAV"]
    assert r["album"] == tmp_path.name


def test_cli_album_json_and_listing(tmp_path, monkeypatch, capsys):
    _fake_album(tmp_path, monkeypatch, [_track("b.AIFF", 9), _track("a.dff", 6), _track("c.txt", 1)])
    out = tmp_path / "album.json"
    assert main(["dr", str(tmp_path), "--json", str(out)]) == 0
    text = capsys.readouterr().out
    assert text.index("a.dff") < text.index("b.AIFF")  # sorted by name, any supported suffix
    assert "c.txt" not in text
    r = json.loads(out.read_text(encoding="utf-8"))
    assert [t["file"] for t in r["tracks"]] == ["a.dff", "b.AIFF"]
    assert r["album_dr"] == 8 and r["tracks_with_dr"] == 2  # mean 7.5 rounds half up


def test_cli_album_without_audio_is_a_user_error(tmp_path, capsys):
    (tmp_path / "notes.txt").write_text("x", encoding="utf-8")
    assert main(["dr", str(tmp_path)]) != 0
    assert "no WAV, AIFF, FLAC, DSF or DFF files" in capsys.readouterr().err


def _rel(name, tracks):
    return {"album": name, "tracks": tracks, "album_dr": 8, "tracks_with_dr": len(tracks)}


def test_compare_albums_by_title_and_flags_different_master():
    a = _rel("old", [_track("01 Intro.wav", 12, lufs=-14.0), _track("02 Song.wav", 11, lufs=-15.0)])
    b = _rel("remaster", [_track("2 - song.flac", 7, lufs=-9.0), _track("1. Intro.wav", 12, lufs=-14.2)])
    r = content.compare_albums(a, b)
    intro, song = r["pairs"]
    assert intro["b"] == "1. Intro.wav" and intro["matched_by"] == "title" and not intro["different_master"]
    assert song["b"] == "2 - song.flac" and song["dr_change"] == -4 and song["different_master"]
    assert "1 of 2" in r["result"] and "different masters" in r["result"]


def test_compare_albums_by_position_and_unmatched():
    a = _rel("a", [_track("x.wav", 10), _track("y.wav", 10)])
    b = _rel("b", [_track("p.wav", 10), _track("q.wav", 10)])
    r = content.compare_albums(a, b)
    assert [p["matched_by"] for p in r["pairs"]] == ["position", "position"]
    assert "alike" in r["result"]
    c = _rel("c", [_track("p.wav", 10)])
    r = content.compare_albums(a, c)  # different track counts: no position match
    assert all(p["b"] is None for p in r["pairs"]) and r["only_in_b"] == ["p.wav"]
    assert "no tracks could be matched" in r["result"]
    assert "(no match in the second release)" in content.format_album_comparison(r)


def test_cli_dr_against(tmp_path, monkeypatch, capsys):
    one, two = tmp_path / "one", tmp_path / "two"
    for d in (one, two):
        d.mkdir()
        (d / "t.wav").write_bytes(b"")
    monkeypatch.setattr(content, "analyse", lambda p: _track("t.wav", 12 if p.parent.name == "one" else 6))
    out = tmp_path / "c.json"
    assert main(["dr", str(one), "--against", str(two), "--json", str(out)]) == 0
    assert "differs" in capsys.readouterr().out
    assert json.loads(out.read_text(encoding="utf-8"))["pairs"][0]["dr_change"] == -6
    assert main(["dr", str(one / "t.wav"), "--against", str(two)]) != 0


def _wav(path, x):
    write_wav(path, np.vstack([x, x]), FS, "pcm24")


def test_aligned_null_same_recording_with_offset_and_gain(tmp_path):
    rng = np.random.default_rng(1)
    x = rng.standard_normal(FS * 4) * 0.1
    _wav(tmp_path / "a.wav", x)
    _wav(tmp_path / "b.wav", np.concatenate([np.zeros(300), x * 0.5])[: len(x)])
    n = content.aligned_null(tmp_path / "a.wav", tmp_path / "b.wav")
    assert n["offset_samples"] == -300  # b[i] lines up with a[i - 300]: b starts 300 samples late
    assert n["gain_db"] == pytest.approx(6.02, abs=0.05)
    assert n["same_recording"] and n["null"] < -60


def test_aligned_null_different_masters(tmp_path):
    rng = np.random.default_rng(2)
    _wav(tmp_path / "a.wav", rng.standard_normal(FS * 3) * 0.1)
    _wav(tmp_path / "b.wav", rng.standard_normal(FS * 3) * 0.1)
    n = content.aligned_null(tmp_path / "a.wav", tmp_path / "b.wav")
    assert not n["same_recording"] and n["null"] > -10


def test_cli_dr_null_needs_against(tmp_path):
    assert main(["dr", str(tmp_path), "--null"]) != 0


def test_dr_reads_flac(tmp_path):
    import numpy as np

    from dsd_measure import content
    from test_flacio import _flac, _frame, _signal

    x = _signal(4096, 16)
    p = tmp_path / "t.flac"
    p.write_bytes(_flac([_frame(0, [x], 16, ["verbatim"], 0)], 44100, 1, 16, 4096))
    data, fs, info = content.load(p)
    assert fs == 44100 and info["format"] == "FLAC" and data.shape == (1, 4096)
    assert np.allclose(data[0], x / 32768)


# ---- plots -------------------------------------------------------------------------------------

def test_short_term_loudness_follows_the_level():
    from dsd_measure import contentplot
    x = np.concatenate([sine(-20, 10), sine(-40, 10)])
    t, v = contentplot.short_term_loudness(np.vstack([x, x]), FS)
    assert t[0] == 3.0 and len(t) == 18
    assert v[t <= 10] == pytest.approx(-20.0, abs=0.1)  # a stereo 997 Hz sine at -20 dBFS reads -20 LUFS
    assert v[t >= 13] == pytest.approx(-40.0, abs=0.1)


@pytest.mark.parametrize("fs", [44100, 96000])
def test_third_octave_levels_of_a_tone_and_of_white_noise(fs):
    from dsd_measure import contentplot
    from dsd_measure.analyse import SINE_REF_DB
    x = sine(-20, 10, 1000.0, fs)
    lv = 10 * np.log10(contentplot.band_power(np.vstack([x, x]), fs) + 1e-30) + SINE_REF_DB
    k = int(np.argmin(np.abs(contentplot.BANDS_HZ - 1000)))
    assert lv[k] == pytest.approx(-20.0, abs=0.01)
    assert np.nanmax(np.delete(lv, k)) < -60
    # white noise: the power of a band is its share of the whole width
    n = 0.1 * np.random.default_rng(1).standard_normal((2, 60 * fs))
    p = contentplot.band_power(n, fs)
    width = contentplot.BANDS_HZ * (2 ** (1 / 6) - 2 ** (-1 / 6))
    err = 10 * np.log10(p[12:30] / (0.01 * width[12:30] / (fs / 2)))
    assert np.max(np.abs(err)) < 0.3


def test_bands_above_half_the_rate_are_left_out():
    from dsd_measure import contentplot
    x = sine(-20, 5, 1000.0, 32000)
    p = contentplot.band_power(np.vstack([x, x]), 32000)
    assert np.isnan(p[contentplot.BANDS_HZ * 2 ** (1 / 6) > 16000]).all() and np.isfinite(p[:-3]).all()


def test_cli_dr_plots(tmp_path, capsys):
    for name, db in (("one $1", -20), ("two", -14)):
        (tmp_path / name).mkdir()
        for t in ("01 a.wav", "02 b.wav"):
            _wav(tmp_path / name / t, sine(db, 8))
    out = tmp_path / "p"
    assert main(["dr", str(tmp_path / "one $1"), "--against", str(tmp_path / "two"), "--plot", str(out)]) == 0
    assert sorted(p.name for p in out.iterdir()) == ["loudness-a.svg", "loudness-b.svg", "spectrum.svg"]
    text = (out / "spectrum.svg").read_text(encoding="utf-8")
    assert "one $1" in text and "Second minus first" in text and "Measured with dsd-measure" in text
    assert "spectrum.svg" in capsys.readouterr().out
    first = (out / "loudness-a.svg").read_bytes()
    assert main(["dr", str(tmp_path / "one $1"), "--plot", str(tmp_path / "q")]) == 0
    assert (tmp_path / "q" / "loudness.svg").read_bytes() == first  # the same input gives the same file
    assert main(["dr", str(tmp_path / "two" / "01 a.wav"), "--plot", str(tmp_path / "r")]) == 0
    assert "track starts" not in (tmp_path / "r" / "loudness.svg").read_text(encoding="utf-8")


def test_a_disc_image_says_what_to_do(tmp_path):
    (tmp_path / "disc.iso").write_bytes(b"x")
    with pytest.raises(UserError, match="Extract its tracks to DSF first"):
        content.load(tmp_path / "disc.iso")
