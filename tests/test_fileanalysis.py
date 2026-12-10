"""Known-answer tests for the file analysis (docs/design/webui.md, "File analysis")."""

import numpy as np
import pytest

from dsd_measure import decode, encode
from dsd_measure import signals as sg
from dsd_measure.dsdstream import DsdFile
from dsd_measure.dsf import write_dff, write_dsf
from dsd_measure.fileanalysis import (
    BANDS,
    album_dr,
    analyse_file,
    band_levels,
    decode_chunked,
    dr_pmf,
    half_up,
    read_bits,
    spectrum,
)
from dsd_measure.levels import REF_DBFS
from dsd_measure.webui import dsdinfo

FS = 44100


def sine(a, seconds, f=1000.0, fs=FS):
    t = np.arange(int(seconds * fs)) / fs
    return a * np.sin(2 * np.pi * f * t)


def test_dr_constant_sine_is_zero():
    r = dr_pmf(np.array([sine(0.3, 30)]), FS)
    assert r["dr_db"] == pytest.approx(0.0, abs=0.01) and r["dr"] == 0 and r["blocks"] == 10


def test_dr_known_answer_12_04_db():
    # 10 blocks: two loud sine blocks (amplitude 0.2), eight quiet (0.01), a 0.8 click in two quiet blocks.
    n = 3 * FS
    x = np.concatenate([sine(0.2, 3)] * 2 + [sine(0.01, 3)] * 8)
    x[5 * n + 100] = 0.8
    x[7 * n + 100] = 0.8
    st = np.array([x, x])
    r = dr_pmf(st, FS)
    assert r["dr_db"] == pytest.approx(20 * np.log10(0.8 / 0.2), abs=0.02)  # 12.04 dB
    assert r["dr"] == 12 and len(r["channels"]) == 2


def test_dr_second_highest_peak_is_used():
    n = 3 * FS
    x = np.concatenate([sine(0.2, 3)] * 2 + [sine(0.01, 3)] * 8)
    x[5 * n + 100] = 0.9  # one click only: the second-highest peak is the loud sine's 0.2
    assert dr_pmf(x, FS)["dr_db"] == pytest.approx(0.0, abs=0.02)


def test_dr_mean_over_channels_and_short_tail_dropped():
    a, b = sine(0.2, 30), sine(0.2, 30) * 0.5  # same DR (a level change does not change DR)
    r = dr_pmf(np.array([np.append(a, 1.0), np.append(b, 1.0)]), FS)  # one extra sample: tail dropped
    assert r["blocks"] == 10 and r["dr_db"] == pytest.approx(0.0, abs=0.02)


def test_dr_too_short():
    with pytest.raises(ValueError):
        dr_pmf(sine(0.1, 2), FS)


def test_rounding_and_album():
    assert half_up(10.5) == 11 and half_up(10.49) == 10 and half_up(0.0) == 0
    assert album_dr([10, 11]) == 11 and album_dr([10, 10, 11]) == 10 and album_dr([14]) == 14


# ---- reading --------------------------------------------------------------------------------
@pytest.mark.parametrize("fmt", ["dsf", "dff"])
def test_reader_random_access_matches_bits(tmp_path, fmt):
    rng = np.random.default_rng(3)
    bits = np.where(rng.random((2, 200_003)) > 0.5, 1, -1).astype(np.int8)
    p = tmp_path / f"x.{fmt}"
    (write_dsf if fmt == "dsf" else write_dff)(p, bits, 2822400)
    f = DsdFile(p)
    # DFF stores whole bytes, so its length is the sample count rounded up to a multiple of 8
    assert (f.channels, f.rate, f.samples) == (2, 2822400, 200_003 if fmt == "dsf" else 200_008)
    for start, count in ((0, 100), (12345, 5000), (32768 - 3, 10), (199_000, 5000), (0, 200_003)):
        got = read_bits(f, start, count)
        want = bits[:, start:start + count]
        assert np.array_equal(got[:, :want.shape[1]], want), (start, count)  # DFF may add padding bits at the end


def test_truncated_file_is_refused(tmp_path):
    from dsd_measure.webui.dsdinfo import NotDsd
    bits = np.ones((2, 400_000), np.int8)
    p = tmp_path / "x.dsf"
    write_dsf(p, bits, 2822400)
    p.write_bytes(p.read_bytes()[:-20000])
    with pytest.raises(NotDsd):
        dsdinfo.inspect(p)  # refused before the engine reader or the analysis sees it
    with pytest.raises(NotDsd):
        analyse_file(p, with_spectrum=False)


def _append_dff_chunks(path, extra):
    """Add chunks after the audio, inside the FRM8 length (the engine reader walks to the end of the form)."""
    import struct
    raw = bytearray(path.read_bytes())
    raw += extra
    raw[4:12] = struct.pack(">Q", len(raw) - 12)
    path.write_bytes(bytes(raw))


def _chunk(cid, body):
    import struct
    return cid + struct.pack(">Q", len(body)) + body + (b"\0" if len(body) & 1 else b"")


def test_dff_chunks_after_the_audio_cannot_replace_the_checked_header(tmp_path):
    import struct

    from dsd_measure.webui.dsdinfo import NotDsd
    bits = np.ones((2, 400_000), np.int8)
    late_prop = _chunk(b"PROP", b"SND " + _chunk(b"FS  ", struct.pack(">I", 44100 * 1021))
                       + _chunk(b"CHNL", struct.pack(">H", 65535)))
    for extra in (late_prop, _chunk(b"DSD ", b"\x69" * 64)):
        p = tmp_path / "x.dff"
        write_dff(p, bits, 2822400)
        dsdinfo.inspect(p)
        _append_dff_chunks(p, extra)
        with pytest.raises(NotDsd):
            analyse_file(p, with_spectrum=False)


def test_chunked_decode_equals_whole_decode(tmp_path):
    x = sg.sine(sg.coherent_freq(1000, 352800, 2**18), -20, 88200, int(2.9 * 88200))
    bits, _ = encode.encode(x, 88200, 2822400)
    p = tmp_path / "x.dsf"
    write_dsf(p, bits, 2822400)
    f = DsdFile(p)
    whole = decode.decode(bits, 2822400, 44100)
    for chunk_s in (0.5, 1.0, 5.0):
        got = decode_chunked(f, chunk_s=chunk_s)[0]
        assert got.shape == whole.shape
        assert np.max(np.abs(got - whole)) < 1e-9


# ---- whole file -----------------------------------------------------------------------------
@pytest.fixture(scope="module")
def tone_files(tmp_path_factory):
    d = tmp_path_factory.mktemp("tone")
    f = sg.coherent_freq(1000, 352800, 2**18)
    x = sg.sine(f, -20.0, 88200, 88200 * 13)  # -20 dBFS sine, 13 s
    ramp = np.minimum(1.0, np.arange(len(x)) / 8820)  # 0.1 s fade in and out: no start or stop transient
    x = x * ramp * ramp[::-1]
    bits, _ = encode.encode(x, 88200, 2822400)
    write_dsf(d / "t.dsf", bits, 2822400)
    write_dff(d / "t.dff", bits, 2822400)
    ref = sg.sine(f, REF_DBFS, 88200, 88200 * 6)  # 0 dB SACD sine
    rb, _ = encode.encode(ref, 88200, 2822400)
    write_dsf(d / "ref.dsf", rb, 2822400)
    return d


def test_known_tone_levels_and_dr(tone_files):
    r = analyse_file(tone_files / "t.dsf", with_spectrum=False)
    lv = r["levels"][0]
    assert lv["peak_dbfs"] == pytest.approx(-20.0, abs=0.05)
    assert lv["rms_dbfs"] == pytest.approx(-20.0 - 3.0103, abs=0.05)
    assert lv["peak_db_sacd"] == pytest.approx(-20.0 - REF_DBFS, abs=0.05)
    assert r["dr"]["dr"] == 0 and abs(r["dr"]["dr_db"]) < 0.1
    assert r["file"] == {"format": "DSF", "rate": 2822400, "channels": 1, "seconds": 13.0}
    assert len(r["sha256"]) == 64


def test_dsf_and_dff_give_the_same_numbers(tone_files):
    a = analyse_file(tone_files / "t.dsf", with_spectrum=False)
    b = analyse_file(tone_files / "t.dff", with_spectrum=False)
    assert a["levels"] == b["levels"] and a["dr"] == b["dr"] and a["file"]["format"] != b["file"]["format"]


def test_spectrum_bands_of_a_reference_sine(tone_files):
    r = analyse_file(tone_files / "ref.dsf")
    b = {x["band"]: x["db"][0] for x in r["bands"]}
    assert b["20 Hz to 20 kHz"] == pytest.approx(0.0, abs=0.3)  # a 0 dB SACD sine is the reference
    # noise shaping pushes the quantisation noise up in frequency
    assert b["20 to 50 kHz"] < b["50 to 100 kHz"] < b["above 100 kHz"]
    assert b["20 to 50 kHz"] < -20
    assert [x["band"] for x in r["bands"]] == [x[0] for x in BANDS]
    assert len(r["spectrum"]["f"]) == len(r["spectrum"]["db"][0]) > 50


def test_short_file_reports_dr_not_run(tmp_path):
    bits, _ = encode.encode(sine(0.1, 1.0, fs=88200), 88200, 2822400)
    write_dsf(tmp_path / "s.dsf", bits, 2822400)
    r = analyse_file(tmp_path / "s.dsf", with_spectrum=False)
    assert r["dr"] is None and "shorter" in r["not_run"]["dr"]


def test_band_levels_known_answer():
    f = np.arange(0, 1_000_001, 100.0)
    psd = np.zeros((1, len(f)))
    psd[0, (f >= 20) & (f < 20000)] = 0.125 / 20000  # integrates to a 0 dB SACD sine's power (0.125)
    b = band_levels(f, psd)
    assert b[0]["db"][0] == pytest.approx(0.0, abs=0.1) and b[3]["db"][0] < -200


def test_spectrum_function_shapes(tone_files):
    f = DsdFile(tone_files / "ref.dsf")
    fr, p = spectrum(f, max_s=10, window_s=2)
    assert p.shape[0] == 1 and fr[-1] == pytest.approx(1411200)


def test_chunks_are_bounded_by_samples_whatever_the_rate(tmp_path, monkeypatch):
    from dsd_measure import fileanalysis as fa
    assert fa.MAX_CHUNK * 8 // 8 <= 2**26 and fa.MAX_WINDOW <= 2**25
    x = sg.sine(sg.coherent_freq(1000, 352800, 2**18), -20, 88200, int(1.5 * 88200))
    bits, _ = encode.encode(x, 88200, 2822400)
    write_dsf(tmp_path / "c.dsf", bits, 2822400)
    f = DsdFile(tmp_path / "c.dsf")
    seen = []
    real_read = fa.read_bits
    monkeypatch.setattr(fa, "read_bits", lambda f_, s, n: (seen.append(n), real_read(f_, s, n))[1])
    monkeypatch.setattr(fa, "MAX_CHUNK", 2**19)  # far below the 20 s default: the cap, not the seconds, sets the chunk
    got = fa.decode_chunked(f, chunk_s=20.0)[0]
    margin = fa.MARGIN_OUT * (f.rate // 44100)
    assert max(seen) <= 2**19 + 2 * margin and len(seen) > 4
    assert np.max(np.abs(got - decode.decode(bits, 2822400, 44100))) < 1e-9


def test_a_name_with_dollar_signs_does_not_break_the_plot():
    from dsd_measure.fileanalysis import plot_spectra
    sp = {"f": [20.0, 1000.0, 20000.0], "db": [[-100.0, -90.0, -80.0]]}
    assert "<svg" in plot_spectra([{"name": r"$\frac{$ x $", "spectrum": sp}])


def test_streaming_statistics_equal_the_whole_signal_statistics():
    from dsd_measure.fileanalysis import StreamStats, level_overall, level_stats
    rng = np.random.default_rng(5)
    x = rng.standard_normal((2, 44100 * 10 + 777)) * 0.1
    x[0, 50000] = 0.9
    whole_dr, whole_lv, whole_ov = dr_pmf(x, FS), level_stats(x), level_overall(x)
    for pieces in ((len(x[0]),), (1000, 132300, 5), (44100,) * 11):
        st = StreamStats(2, FS)
        pos = 0
        for n in pieces:
            st.update(x[:, pos:pos + n])
            pos += n
        st.update(x[:, pos:])
        assert st.dr() == whole_dr
        assert st.levels() == whole_lv and st.overall() == whole_ov


def test_analyse_file_does_not_hold_the_decoded_file(tmp_path, monkeypatch):
    from dsd_measure import fileanalysis as fa
    bits, _ = encode.encode(sine(0.1, 3.5, fs=88200), 88200, 2822400)
    write_dsf(tmp_path / "s.dsf", bits, 2822400)
    monkeypatch.setattr(fa, "MAX_CHUNK", 2**20)
    sizes = []
    real = fa.StreamStats.update
    monkeypatch.setattr(fa.StreamStats, "update", lambda self, c: (sizes.append(c.shape[1]), real(self, c))[1])
    r = fa.analyse_file(tmp_path / "s.dsf", with_spectrum=False)
    assert len(sizes) > 5 and max(sizes) <= 2**20 // 64 + 1  # decoded pieces of at most 2^20 bits (16384 samples)
    assert r["dr"]["blocks"] == 1 and abs(r["levels"][0]["peak_dbfs"] + 20) < 0.2
