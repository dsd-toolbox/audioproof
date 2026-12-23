"""The growth check (scripts/repeat-growth.py, candidate gate row 11j) decides pass or fail from its readings.

The measurement run and the memory readings are replaced, so the bounds and the steady-climb rule are tested alone.
"""

import importlib.util
import json
from pathlib import Path

import pytest

import dsd_measure.run as run_mod

SCRIPT = Path(__file__).resolve().parents[1] / "scripts" / "repeat-growth.py"
MIB = 2**20


@pytest.fixture
def rg(monkeypatch):
    spec = importlib.util.spec_from_file_location("repeat_growth", SCRIPT)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    monkeypatch.setattr(run_mod, "run_suite", lambda *a, **k: None)
    return mod


def feed(monkeypatch, rg, rss, traced):
    """Make run i read rss[i] resident bytes and traced[i] traced bytes."""
    state = {"r": -1, "t": -1}

    def next_rss():
        state["r"] += 1
        return rss[state["r"]]

    def next_traced():
        state["t"] += 1
        return (traced[state["t"]], 0)

    monkeypatch.setattr(rg, "rss_bytes", next_rss)
    monkeypatch.setattr(rg.tracemalloc, "get_traced_memory", next_traced)


def test_flat_readings_pass(rg, monkeypatch, capsys):
    feed(monkeypatch, rg, [100 * MIB] * 5, [1000] * 5)
    assert rg.main(["--runs", "5"]) == 0
    assert "growth check: passed" in capsys.readouterr().out


def test_resident_growth_past_the_bound_fails(rg, monkeypatch, capsys):
    feed(monkeypatch, rg, [100 * MIB, 100 * MIB, 150 * MIB], [1000] * 3)
    assert rg.main(["--runs", "3"]) == 1
    out = capsys.readouterr().out
    assert "run 3: resident memory grew 50.0 MiB" in out
    assert "FAILED" in out


def test_heap_growth_past_the_bound_fails(rg, monkeypatch, capsys):
    feed(monkeypatch, rg, [100 * MIB] * 3, [1000, 1000, 1000 + 600 * 1024])
    assert rg.main(["--runs", "3"]) == 1
    assert "traced memory grew" in capsys.readouterr().out


def test_growth_at_the_bound_passes(rg, monkeypatch):
    # exactly at both bounds after run 1, then level: the bound itself passes (a rise on the last run alone would
    # also trip the steady-climb rule, which is tested separately)
    feed(monkeypatch, rg, [100 * MIB, 148 * MIB, 148 * MIB, 148 * MIB], [0, 512 * 1024, 512 * 1024, 512 * 1024])
    assert rg.main(["--runs", "4"]) == 0


def test_warm_up_growth_is_not_counted(rg, monkeypatch):
    # run 1 is lower than later runs only by the warm-up; later runs are level
    feed(monkeypatch, rg, [50 * MIB, 90 * MIB, 90 * MIB, 90 * MIB], [0, 400 * 1024, 400 * 1024, 400 * 1024])
    assert rg.main(["--runs", "4"]) == 0


def test_steady_climb_fails_within_the_bounds(rg, monkeypatch, capsys):
    step = 40 * 1024
    feed(
        monkeypatch, rg,
        [100 * MIB + i * MIB for i in range(5)],
        [i * step for i in range(5)],
    )
    # growth after run 1 stays under 512 KiB and 48 MiB, but both climb on every later run
    assert rg.main(["--runs", "5"]) == 1
    assert "steady climb" in capsys.readouterr().out


def test_small_monotone_rise_is_noise(rg, monkeypatch):
    feed(monkeypatch, rg, [100 * MIB + i * 4096 for i in range(5)], [i * 1024 for i in range(5)])
    assert rg.main(["--runs", "5"]) == 0


def test_json_report_carries_bounds_runs_and_failures(rg, monkeypatch, tmp_path):
    feed(monkeypatch, rg, [100 * MIB, 100 * MIB, 200 * MIB], [0, 0, 0])
    out = tmp_path / "g.json"
    assert rg.main(["--runs", "3", "--json", str(out), "--rss-mib", "10"]) == 1
    data = json.loads(out.read_text(encoding="utf-8"))
    assert data["bounds"] == {"rss_mib": 10.0, "heap_kib": 512.0}
    assert [r["run"] for r in data["runs"]] == [1, 2, 3]
    assert data["runs"][2]["rss_growth"] == 100 * MIB
    assert len(data["failures"]) == 1


def test_fewer_than_three_runs_is_refused(rg):
    with pytest.raises(SystemExit):
        rg.main(["--runs", "2"])
