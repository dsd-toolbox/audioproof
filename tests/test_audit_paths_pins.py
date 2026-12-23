"""Security Auditor, 0.1.3 release check: no absolute paths in reports by default, and the gate action installs locked dependencies."""

import os
import re
import tomllib
from pathlib import Path

from dsd_measure import adapters

ROOT = Path(__file__).resolve().parent.parent


def _script(tmp_path):
    p = tmp_path / "home" / "alice" / "bin" / "mytool"
    p.parent.mkdir(parents=True)
    p.write_text("#!/bin/sh\necho mytool 1.2.3\n", encoding="utf-8")
    p.chmod(0o755)
    return p


def test_the_program_is_recorded_by_name_and_version_without_a_path(tmp_path, monkeypatch):
    monkeypatch.delenv(adapters.RECORD_PATHS_ENV, raising=False)
    p = _script(tmp_path)
    rec = adapters.program_identity(f"{p} {{input}} {{output}}")
    assert rec["program"] == "mytool" and rec["version"] == "mytool 1.2.3" and rec["sha256"]
    assert rec["path"] is None
    assert "alice" not in repr(rec) and str(tmp_path) not in repr(rec)


def test_the_path_is_recorded_only_when_asked(tmp_path, monkeypatch):
    p = _script(tmp_path)
    monkeypatch.setenv(adapters.RECORD_PATHS_ENV, "1")
    rec = adapters.program_identity(str(p))
    assert rec["path"] == str(p.resolve()) and rec["program"] == str(p)


def test_an_imported_set_is_named_by_its_folder(tmp_path, monkeypatch):
    monkeypatch.delenv(adapters.RECORD_PATHS_ENV, raising=False)
    d = tmp_path / "home" / "alice" / "outputs"
    d.mkdir(parents=True)
    t = adapters.Import("x", d).tool_versions()
    assert t["directory"] == "outputs" and "alice" not in repr(t)
    monkeypatch.setenv(adapters.RECORD_PATHS_ENV, "1")
    assert adapters.Import("x", d).tool_versions()["directory"] == str(d)


def test_a_suite_can_ask_for_paths(tmp_path, monkeypatch):
    from dsd_measure.run import run_suite
    monkeypatch.delenv(adapters.RECORD_PATHS_ENV, raising=False)
    s = tmp_path / "s.toml"
    s.write_text('[suite]\nname = "t"\nrecord_paths = true\n[[device]]\nname = "d"\nadapter = "reference"\nclass = "A"\nout_rate = 44100\n', encoding="utf-8")
    run_suite(s, tmp_path / "o", only=["polarity"], log=lambda *_a, **_k: None, jobs=1, cache=False)
    assert os.environ.get(adapters.RECORD_PATHS_ENV) == "1"
    monkeypatch.delenv(adapters.RECORD_PATHS_ENV)


def test_the_gate_action_installs_from_the_lock_with_hashes():
    act = (ROOT / ".github" / "actions" / "gate" / "action.yml").read_text(encoding="utf-8")
    assert "--require-hashes" in act and "requirements.lock" in act and "--no-deps" in act
    lock = (ROOT / "requirements.lock").read_text(encoding="utf-8")
    reqs = [ln for ln in lock.splitlines() if re.match(r"^[A-Za-z0-9_.-]+==", ln)]
    deps = tomllib.loads((ROOT / "pyproject.toml").read_text(encoding="utf-8"))["project"]["dependencies"]
    names = {re.match(r"[A-Za-z0-9_.-]+", d).group(0).lower() for d in deps}
    assert names <= {r.split("==")[0].lower() for r in reqs}
    blocks = re.split(r"\n(?=[A-Za-z0-9_.-]+==)", lock)[1:]
    assert blocks and all("--hash=sha256:" in b for b in blocks)
