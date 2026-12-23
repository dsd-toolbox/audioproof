"""Measured mode: absolute thresholds on one result."""

import json

import pytest

from dsd_measure import thresholds as th

M = {"tone_0dbsacd": {"sinad_db": 105.0, "thd_db": -110.0}, "gain_error_db": -0.02}


def _file(tmp_path, body):
    p = tmp_path / "t.toml"
    p.write_text(body, encoding="utf-8")
    return p


def test_pass_and_fail():
    rows = th.check(M, {"tone_0dbsacd.sinad_db": {"min": 100.0}, "gain_error_db": {"abs_max": 0.01}})
    assert [r["verdict"] for r in rows] == ["fail", "pass"]
    assert not th.passed(rows)
    assert th.passed(th.check(M, {"tone_0dbsacd.thd_db": {"max": -100.0}}))


def test_not_measured_fails():
    rows = th.check(M, {"noise.a_weighted_dbfs": {"max": -100.0}})
    assert rows[0]["verdict"] == "not measured" and not th.passed(rows)


def test_nan_is_not_measured():
    assert th.check({"x": float("nan")}, {"x": {"min": 0}})[0]["verdict"] == "not measured"


def test_load_preset_and_override(tmp_path):
    p = _file(tmp_path, 'preset = "resampler"\n[limits."gain_error_db"]\nabs_max = 0.5\n')
    lim = th.load_thresholds(p)
    assert lim["gain_error_db"] == {"abs_max": 0.5}
    assert "alias_tones.worst_image_db" in lim


@pytest.mark.parametrize("body", ['preset = "nope"\n', '[limits."a"]\nfoo = 1\n', '[limits."a"]\nmin = "x"\n', "", "x = 1\n", "[[["])
def test_bad_files(tmp_path, body):
    with pytest.raises(ValueError):
        th.load_thresholds(_file(tmp_path, body))


def test_run_end_to_end(tmp_path):
    r = tmp_path / "results.json"
    r.write_text(json.dumps({"metrics": M}), encoding="utf-8")
    p = _file(tmp_path, '[limits."tone_0dbsacd.sinad_db"]\nmin = 100\n')
    out = tmp_path / "o.json"
    lines = []
    assert th.run(r, p, out, lines.append)
    assert json.loads(out.read_text(encoding="utf-8"))["passed"] is True
    assert "PASS" in lines[0]
    p2 = _file(tmp_path, '[limits."tone_0dbsacd.sinad_db"]\nmin = 110\n')
    assert not th.run(r, p2, None, lines.append)
