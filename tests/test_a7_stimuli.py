"""A7: the table of test-signal hashes, its check, and the pins."""

import re
import tomllib
from pathlib import Path

from dsd_measure import cli, stimuli

ROOT = Path(__file__).resolve().parent.parent


def test_compare_and_verdict_rules():
    want = {"A/x.dsf": "1", "A/y.dsf": "2", "B/p.wav": "3", "B/q.wav": "4"}
    got = {"A/x.dsf": "1", "A/y.dsf": "9", "B/p.wav": "3", "B/q.wav": "4"}
    r = stimuli.compare(want, got)
    assert r["different"] == ["A/y.dsf"]
    ok, lines = stimuli.verdict(r)
    assert ok and any("informational" in ln for ln in lines)  # a DSD difference alone is reported
    assert not stimuli.verdict(r, strict_dsd=True)[0]
    got["B/q.wav"] = "8"
    ok, lines = stimuli.verdict(stimuli.compare(want, got))
    assert not ok and any(ln.startswith("DIFFERENT pcm: B/q.wav") for ln in lines)
    ok, _ = stimuli.verdict(stimuli.compare(want, {"A/x.dsf": "1"}))
    assert not ok  # a missing signal is a failure


def test_render_and_parse_round_trip():
    t = {"A/x.dsf": "a" * 64, "B/p.wav": "b" * 64}
    back, env = stimuli.parse(stimuli.render(t, stimuli.environment()))
    assert back == t and env["numpy"] and env["machine"]


def test_the_committed_table_is_well_formed_and_covers_both_classes():
    table, env = stimuli.parse((ROOT / "stimuli.sha256").read_text(encoding="utf-8"))
    assert len(table) > 50 and all(re.fullmatch(r"[0-9a-f]{64}", h) for h in table.values())
    assert {n.split("/")[0] for n in table} == {"A", "B"}
    assert {stimuli.kind_of(n) for n in table} == {"pcm", "dsd"} and env["dsd-measure"]


def test_the_lock_pins_every_requirement_with_hashes():
    text = (ROOT / "requirements.lock").read_text(encoding="utf-8")
    reqs = [ln for ln in text.splitlines() if re.match(r"^[A-Za-z0-9_.-]+==", ln)]
    assert {"numpy", "scipy", "matplotlib"} <= {r.split("==")[0] for r in reqs}
    blocks = re.split(r"\n(?=[A-Za-z0-9_.-]+==)", text)[1:]
    assert all("--hash=sha256:" in b for b in blocks)
    deps = tomllib.loads((ROOT / "pyproject.toml").read_text(encoding="utf-8"))["project"]["dependencies"]
    names = {re.match(r"[A-Za-z0-9_.-]+", d).group(0).lower() for d in deps}
    assert names <= {r.split("==")[0].lower() for r in reqs}


def test_the_container_and_the_workflow_use_the_pins():
    cf = (ROOT / "containers" / "dsd-measure" / "Containerfile").read_text(encoding="utf-8")
    assert re.search(r"fedora@sha256:[0-9a-f]{64}", cf) and "--require-hashes -r requirements.lock" in cf
    wf = (ROOT / ".github" / "workflows" / "stimuli.yml").read_text(encoding="utf-8")
    assert "--require-hashes" in wf and "stimuli --check stimuli.sha256" in wf and "-arm" not in wf  # no ARM cell until the ARM test machine exists


def test_the_command_is_registered(capsys):
    try:
        cli.main(["stimuli"])
    except SystemExit as e:
        assert e.code == 2
