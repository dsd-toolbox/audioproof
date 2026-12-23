"""``dsd-measure modcheck``: the modulator check for DSD512 and DSD1024 (issue 49).

The fast tests cover the pieces (rates, limits, line and limit-cycle finders, the verdict); the
slow ones run the whole command on the reference modulator and on a stand-in modulator.
"""

import json
import sys
from pathlib import Path

import numpy as np
import pytest

from dsd_measure import analyse as an
from dsd_measure import cli
from dsd_measure import modcheck as mc
from dsd_measure.errors import UserError

STUB = f"{sys.executable} {Path(__file__).with_name('stubmod.py')} {{input}} {{output}} --rate {{rate}}"
DOC = Path(__file__).parents[1] / "docs" / "high-rates.md"


@pytest.mark.parametrize("tok,rate", [("512", 22579200), ("DSD1024", 45158400), ("512x48", 24576000), ("1024x48", 49152000),
                                      ("45158400", 45158400), ("64", 2822400)])
def test_parse_rate(tok, rate):
    assert mc.parse_rate(tok) == rate


@pytest.mark.parametrize("tok", ["2048", "abc", "44100", "512x96"])
def test_parse_rate_refuses(tok):
    with pytest.raises(UserError):
        mc.parse_rate(tok)


def test_names_and_sizes():
    assert mc.rate_label(45158400) == "DSD1024" and mc.rate_label(24576000) == "DSD512 (48 kHz family)"
    assert mc.analysis_rate(22579200) == 352800 and mc.analysis_rate(49152000) == 384000
    # plain stereo DSD: one bit per sample and channel
    assert round(mc.mib_per_minute(22579200), 1) == 323.0 and round(mc.mib_per_minute(45158400), 1) == 646.0


def test_gate_signals_are_short():
    s = mc.signal_set("gate", 88200)
    assert sum(len(x) for x in s.values()) / 88200 < 20 and "known" not in s and "hold" not in s
    own = mc.signal_set("gate", 88200, self_check=True)
    assert "known" in own and "overload" not in own and "overload" in s  # the reference modulator is not given the burst
    full = mc.signal_set("full", 88200)
    assert {"hold", "multitone", "level_m80", "tone_10k"} <= set(full)
    assert max(float(np.max(np.abs(x))) for x in full.values()) <= 1.0


def test_strongest_line_finds_a_tone_and_not_a_noise_peak():
    fs, n = 352800, 2**18
    rng = np.random.default_rng(3)
    noise = 1e-8 * rng.standard_normal(4 * n)
    assert mc.strongest_line(an.welch(noise, n, 4), fs, n, 20.0, 20000.0) is None
    f0 = 5000.3
    x = noise + 10 ** (-130 / 20) * np.sin(2 * np.pi * f0 * np.arange(4 * n) / fs)
    ln = mc.strongest_line(an.welch(x, n, 4), fs, n, 20.0, 20000.0)
    assert ln is not None and abs(ln["hz"] - f0) < 3 and abs(ln["dbfs"] + 130) < 0.5
    assert mc.strongest_line(an.welch(x, n, 4), fs, n, 20.0, 20000.0, skip=(an.tone_bin(f0, n, fs),)) is None
    assert mc.strongest_line(np.zeros(n // 2 + 1), fs, n, 20.0, 20000.0) is None  # an exactly silent band


def test_limit_cycle_period():
    assert mc.limit_cycle_period(np.tile(np.array([1, -1, -1, 1, -1, 1, 1, -1], np.int8), 5000)) == 8
    assert mc.limit_cycle_period(np.tile(np.array([1, -1], np.int8), 5000)) == 2
    assert mc.limit_cycle_period(np.where(np.random.default_rng(1).random(40000) > 0.5, 1, -1).astype(np.int8)) is None


def test_bitstream_spectrum_totals_the_power_of_the_stream():
    bits = np.where(np.random.default_rng(2).random(2**21) > 0.5, 1, -1).astype(np.int8)
    sp = mc.bitstream_spectrum(mc.ArrayStream([bits], 22579200), t0=0.0)
    assert abs(sp["total_dbfs"] - 3.01) < 0.2 and "5000-10000 kHz" in sp["bands_dbfs"] and "10000-11289.6 kHz" in sp["bands_dbfs"]
    # white bits: the power of a band is its share of half the rate
    want = 10 * np.log10(900e3 / (22579200 / 2)) + 3.01
    assert abs(sp["oob_100k_1m_dbfs"] - want) < 0.3


def test_array_stream_reads_like_a_file():
    s = mc.ArrayStream([np.ones(10, np.int8)], 2822400)
    assert s.bits(0, -2, 12).tolist() == [0, 0] + [1] * 10 + [0, 0]


def _figs(**over):
    F = {k: (True if kind == "true" else lim - 10 if kind == "max" else lim + 10 if kind == "min" else 0.0)
         for k, _, kind, lim, *_ in mc.LIMITS}
    F.update(over)
    return F


def test_judge_passes_and_fails_on_the_limit():
    assert all(r["pass"] for r in mc.judge(_figs(), "full"))
    bad = {r["key"] for r in mc.judge(_figs(noise_20k_dbfs=-139.9, dr_20k_db=133.9, deterministic=False,
                                            level_m60_error_db=-0.6), "gate") if not r["pass"]}
    assert bad == {"noise_20k_dbfs", "dr_20k_db", "deterministic", "level_m60_error_db"}
    # no line found is a pass; a figure that was not measured is not
    assert next(r for r in mc.judge(_figs(idle_line_20k_dbfs=None), "gate") if r["key"] == "idle_line_20k_dbfs")["pass"]
    F = _figs()
    del F["imd_ccif_db"]
    row = next(r for r in mc.judge(F, "gate") if r["key"] == "imd_ccif_db")
    assert not row["pass"] and row["note"] == "not measured"
    # the long form's rows are not asked of the gate form
    assert not {"multitone_dfr_db", "hold_stable"} & {r["key"] for r in mc.judge(_figs(), "gate")}


def test_a_dsd_source_moves_the_limit_by_what_the_source_carries():
    # a source at the limit itself: the device may add as much again (3 dB) plus the allowance
    assert abs(mc.effective_limit("max", -140.0, "sum", -140.0) - (-136.99 + mc.SOURCE_ALLOWANCE_DB)) < 0.01
    assert abs(mc.effective_limit("min", 134.0, "sum", 134.0) - (130.99 - mc.SOURCE_ALLOWANCE_DB)) < 0.01
    assert mc.effective_limit("max", -140.0, "sum", None) == -140.0 and mc.effective_limit("max", 3.0, None, 1.0) == 3.0
    rows = {r["key"]: r for r in mc.judge(_figs(noise_100k_dbfs=-60.0, level_m60_error_db=0.9), "gate",
                                          {"noise_100k_dbfs": -60.5, "level_m60_error_db": 0.8})}
    assert rows["noise_100k_dbfs"]["pass"] and rows["level_m60_error_db"]["pass"]


def test_meter_floor_is_marked():
    rows = {r["key"]: r for r in mc.judge(_figs(noise_20k_dbfs=-171.0, dr_20k_db=150.0), "gate",
                                          floor={"noise_20k_dbfs": -175.0, "dr_20k_db": 170.0})}
    assert rows["noise_20k_dbfs"]["at_meter_floor"] and not rows["dr_20k_db"]["at_meter_floor"]


def _result(machine, out, inp="i"):
    return {"platform": {"machine": machine}, "rates": [{"rate": 22579200, "hashes": {"tone_0": {"input": inp, "output": out}}}]}


def test_compare_hashes(tmp_path):
    for name, r in (("a", _result("x86_64", "h1")), ("b", _result("aarch64", "h1")), ("c", _result("aarch64", "h2")),
                    ("d", _result("aarch64", "h1", "other"))):
        (tmp_path / f"{name}.json").write_text(json.dumps(r), encoding="utf-8")
    said = []
    assert mc.compare_hashes(tmp_path / "a.json", tmp_path / "b.json", said.append) is True
    assert mc.compare_hashes(tmp_path / "a.json", tmp_path / "c.json", said.append) is False
    assert mc.compare_hashes(tmp_path / "a.json", tmp_path / "d.json", said.append) is None
    assert cli.main(["modcheck", "--compare", str(tmp_path / "a.json"), str(tmp_path / "c.json")]) == 1
    assert cli.main(["modcheck", "--compare", str(tmp_path / "a.json"), str(tmp_path / "d.json")]) == 2


def test_the_documented_limits_are_the_ones_in_the_code():
    text = DOC.read_text(encoding="utf-8")
    for key, label, kind, lim, unit, _form, _rule in mc.LIMITS + mc.SELF_LIMITS:
        want = "must hold" if kind == "true" else f"{lim:g} {unit}"
        row = next((ln for ln in text.splitlines() if ln.startswith(f"| {label} |")), None)
        assert row is not None, f"docs/high-rates.md has no row for {key}: {label}"
        assert want in row, f"docs/high-rates.md gives another limit for {label}: wants {want}"


def test_command_needs_its_placeholders():
    with pytest.raises(UserError):
        mc.Command("modulator in.wav out.dsf")


@pytest.mark.slow
def test_self_check_at_dsd64_reads_the_known_defects(tmp_path):
    res = mc.run(None, [2822400], out=tmp_path, log=lambda *_: None)
    r = res["rates"][0]
    assert not r["errors"] and not r["judged"] and res["pass"] is False  # a DSD64 row is a reference row
    F = r["figures"]
    assert abs(F["known_thd_error_db"]) < 0.5 and abs(F["known_noise_error_db"]) < 0.5
    assert F["thdn_0_db"] < -135 and F["dr_20k_db"] > 134 and abs(F["gain_db"]) < 0.01 and F["polarity_normal"]
    assert abs(F["delay_s"]) < 1e-4 and F["ripple_db"] < 0.01 and F["group_delay_var_us"] < 1.0
    # DSD64 keeps its shaped noise close above the band: the wide-band limits are what the high rates are for
    rows = {v["key"]: v for v in r["verdict"]}
    assert not rows["noise_100k_dbfs"]["pass"] and rows["thdn_0_db"]["pass"]
    assert not set(mc.REFERENCE_SKIPS) & set(rows) and res["rows_not_measured"] == list(mc.REFERENCE_SKIPS)
    saved = json.loads((tmp_path / "modcheck.json").read_text(encoding="utf-8"))
    assert saved["rates"][0]["figures"]["thdn_0_db"] == F["thdn_0_db"]
    assert "| THD+N, 1 kHz at 0 dB SACD | at most -130 dB |" in (tmp_path / "modcheck.md").read_text(encoding="utf-8")
    assert set(mc.floor_from(tmp_path / "modcheck.json")) == {"2822400"}


@pytest.mark.slow
@pytest.mark.parametrize("source", ["pcm", "dsd64"])
def test_a_command_is_measured_and_is_deterministic(tmp_path, source):
    res = mc.run(STUB, [2822400], source=source, out=tmp_path / "o", stimuli=tmp_path / "stim", log=lambda *_: None)
    r = res["rates"][0]
    assert not r["errors"], r["errors"]
    F = r["figures"]
    assert F["deterministic"] is True and F["thdn_0_db"] < -125 and abs(F["channel_gain_diff_db"]) < 1e-6
    assert r["tables"]["channels_bit_identical"] and r["output_mib"] > 5
    assert len(r["hashes"]["tone_0"]["input"]) == 64 and (tmp_path / "stim" / ("tone_0.wav" if source == "pcm" else "tone_0.dsf")).is_file()
    if source == "dsd64":
        # the device is held to what its source carries: a DSD64 source cannot be quiet to 100 kHz
        rows = {v["key"]: v for v in r["verdict"]}
        assert rows["noise_100k_dbfs"]["limit"] > -100 and "noise_20k_dbfs" in res["source_figures"]


@pytest.mark.slow
def test_a_worse_or_random_or_wrong_modulator_is_caught(tmp_path, monkeypatch):
    monkeypatch.setattr(mc, "JUDGED_FROM", 1)  # judge DSD64 here, so the test stays short
    quiet = lambda *_: None  # noqa: E731
    res = mc.run(STUB + " --noise-dbfs -110", [2822400], out=tmp_path / "a", log=quiet)
    bad = {v["key"] for v in res["rates"][0]["verdict"] if not v["pass"]}
    assert res["pass"] is False and {"noise_20k_dbfs", "dr_20k_db", "thdn_0_db"} <= bad and "deterministic" not in bad
    assert cli.main(["modcheck", "--command", STUB + " --random", "--rates", "64", "-o", str(tmp_path / "b")]) == 1
    rb = json.loads((tmp_path / "b" / "modcheck.json").read_text(encoding="utf-8"))
    assert rb["rates"][0]["figures"]["deterministic"] is False
    res = mc.run(STUB + " --wrong-rate", [5644800], out=tmp_path / "c", log=quiet)
    assert res["rates"][0]["errors"] and "2822400 Hz" in res["rates"][0]["errors"][0]


@pytest.mark.slow
def test_the_burst_rows_tell_a_stream_that_recovers_from_one_that_does_not():
    """The two rows a ``--reference`` run leaves out, read from made-up streams at DSD64."""
    from dsd_measure import encode as enc
    fs, rate = 88200, 2822400
    x = mc._overload(fs)
    n1, nb = int(mc.BURST_AT_S * fs), int(mc.BURST_S * fs)
    quiet = mc.ArrayStream([enc.encode(mc._tone(mc.QUIET_DBFS, fs), fs, rate)[0]], rate)

    def rows(bits):
        F = {}
        mc.analyse("tone_m60", quiet, 0.0, fs, F, {})
        extra = {}
        mc.analyse("overload", mc.ArrayStream([bits], rate), 0.0, fs, F, extra)
        return {r["key"]: r for r in mc.judge(mc.derive(F), "gate")}, extra

    # saturated for the whole burst, then modulating again: the parts before and after it are encoded apart
    good = np.concatenate([enc.encode(x[:n1], fs, rate)[0], np.ones(nb * (rate // fs), np.int8), enc.encode(x[n1 + nb :], fs, rate)[0]])
    r, extra = rows(good)
    assert extra["burst_saturated"] and r["overload_recovered"]["pass"] and r["overload_dr_loss_db"]["pass"]
    assert abs(r["overload_dr_loss_db"]["value"]) < 1.0
    # the reference modulator given the burst: its loop has no overload protection and stays saturated
    r, extra = rows(enc.encode(np.clip(x, -0.7147, 0.7147), fs, rate)[0])
    assert extra["burst_saturated"] and not r["overload_recovered"]["pass"] and not r["overload_dr_loss_db"]["pass"]


@pytest.mark.slow
def test_the_burst_rows_judge_the_device_and_not_the_dsd64_source(tmp_path, monkeypatch):
    """From DSD64 a device that passes its input through meets both rows, and one that breaks on the burst misses both."""
    all_signals = mc.signal_set
    monkeypatch.setattr(mc, "signal_set", lambda *a, **k: {t: x for t, x in all_signals(*a, **k).items()
                                                           if t in ("impulse", "tone_m60", "overload")})
    (tmp_path / "stim").mkdir()
    (tmp_path / "stim" / "overload.dsf").write_bytes(b"kept from an older version")  # not read
    copy = f"{sys.executable} -c 'import shutil, sys; shutil.copyfile(sys.argv[1], sys.argv[2])' {{input}} {{output}} {{rate}}"
    seen = {}
    for name, command in (("copy", copy), ("breaks", STUB)):
        res = mc.run(command, [mc.DSD64], source="dsd64", stimuli=tmp_path / "stim", log=lambda *_: None)
        r, src = res["rates"][0], res["source_figures"]
        assert not r["errors"], r["errors"]
        assert src["overload_recovered"] is True and abs(src["overload_dr_loss_db"]) < 1.0, src
        rows = {v["key"]: v for v in r["verdict"]}
        seen[name] = [rows[k]["pass"] for k in ("overload_dr_loss_db", "overload_recovered")]
        assert r["tables"]["burst_saturated"], name  # the source still carries a burst that saturates
    assert seen == {"copy": [True, True], "breaks": [False, False]}


@pytest.mark.slow
def test_the_reference_modulator_meets_every_limit_at_dsd512(tmp_path):
    """The meter's own floor at DSD512 is clear of every limit, so a limit that is missed is the converter's."""
    res = mc.run(None, [22579200], out=tmp_path, log=lambda *_: None)
    r = res["rates"][0]
    assert r["judged"] and not r["errors"]
    assert res["pass"], [v for v in r["verdict"] if not v["pass"]]
