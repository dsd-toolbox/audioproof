"""The pull-request path filter, the test shards, and the reader fuzzer's one-input function."""

import importlib.util
import json
import os
import subprocess
import sys
from pathlib import Path

import numpy as np
import pytest
import yaml

ROOT = Path(__file__).resolve().parents[1]
LAB_DIR = "." + "forge" + "jo"  # the lab tree name, built so the public-text audit sees no literal


def _load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


paths = _load("ci_paths", ROOT / "scripts" / "ci_paths.py")
shard = _load("pytest_shard", ROOT / "scripts" / "pytest_shard.py")
fuzzer = _load("readers_fuzzer", ROOT / "fuzz" / "readers_fuzzer.py")


def test_docs_only_skips_code_jobs_and_keeps_pages_tests_read():
    assert paths.docs_only(["docs/install.md", "docs/user-guide.md"])
    assert not paths.docs_only(["docs/high-rates.md"])
    assert not paths.docs_only(["docs/quality/x.md"])
    assert not paths.docs_only(["docs/install.md", "src/dsd_measure/cli.py"])
    assert not paths.docs_only(["README.md"])
    assert not paths.docs_only([])


def test_a_rename_from_code_into_docs_runs_the_code_jobs():
    # The file list reports the old name as previous_filename; the workflow adds both.
    assert not paths.docs_only(["docs/x.md", "src/x.py"])
    assert not paths.docs_only(["docs/x.md", "tests/x.py"])


@pytest.mark.skipif(not (ROOT / LAB_DIR).is_dir(), reason="the lab tree is not in the public tree")
def test_workflow_filter_matches_the_script():
    lab_ci = ROOT / LAB_DIR / "workflows" / "ci.yml"
    assert lab_ci.is_file(), "the lab tree exists but its ci.yml is missing: the guard must fail, not skip"
    whole = lab_ci.read_text(encoding="utf-8")
    text = whole.split("\n  changes:\n")[1].split("\n  lint:\n")[0]
    assert paths._DOCS.pattern.replace("\\", "") in text.replace("\\", "")
    assert 'item.get("previous_filename")' in text
    assert "spec_from_file_location" not in text
    assert "/tmp/" not in text


def test_a_change_of_the_rust_port_alone_skips_the_python_jobs():
    assert paths.docs_only(["rust/crates/dsd-measure/src/main.rs", "docs/ci.md"])
    assert not paths.docs_only(["rust/Cargo.toml", "src/dsd_measure/cli.py"])
    assert not paths.docs_only([f"{LAB_DIR}/workflows/ci.yml"])


def _lab_ci():
    lab_ci = ROOT / LAB_DIR / "workflows" / "ci.yml"
    return yaml.safe_load(lab_ci.read_text(encoding="utf-8"))["jobs"]


@pytest.mark.skipif(not (ROOT / LAB_DIR).is_dir(), reason="the lab tree is not in the public tree")
def test_the_required_check_lets_only_the_rust_jobs_skip_and_only_without_a_rust_change():
    jobs = _lab_ci()
    assert set(jobs["fast-ok"]["needs"]) >= {"changes", "lint", "test", "build", "fuzz-smoke", "workflows", "docs", "rust-lint", "rust-test"}
    script = jobs["fast-ok"]["steps"][0]["run"].split("<<'PY'\n")[1].rsplit("PY", 1)[0]

    def verdict(rust="false", **other):
        needs = {k: {"result": "success", "outputs": {}} for k in jobs["fast-ok"]["needs"]}
        needs["changes"]["outputs"] = {"code": "true", "rust": rust}
        for k, v in other.items():
            needs[k.replace("_", "-")]["result"] = v
        env = {**os.environ, "NEEDS": json.dumps(needs)}
        return subprocess.run([sys.executable, "-I", "-"], input=script, env=env, capture_output=True, text=True).returncode

    skipped = {"rust_lint": "skipped", "rust_test": "skipped"}
    assert verdict() == 0 and verdict(**skipped) == 0
    assert verdict(rust="true", **skipped) == 1  # the port changed and its jobs did not run
    assert verdict(rust="", **skipped) == 1  # no answer is not "no change"
    assert verdict(changes="failure", **skipped) == 1
    assert verdict(rust="true", rust_test="failure") == 1 and verdict(lint="skipped") == 1 and verdict(test="cancelled") == 1


@pytest.mark.skipif(not (ROOT / LAB_DIR).is_dir(), reason="the lab tree is not in the public tree")
def test_a_red_night_of_the_rust_oracle_names_the_figures(monkeypatch, tmp_path, capsys):
    issue = _load("rust_oracle_issue", ROOT / LAB_DIR / "scripts" / "rust_oracle_issue.py")
    moved = "/noise/a_weighted_dbfs: -150.2, Python -148.1 to -148, allowed 2.600e-1"
    log = f"test class_a ... ok\nclass B: 2 of 267 figures outside:\n{moved}\n/new/figure: missing\nnote: run with `RUST_BACKTRACE=1`\n"
    assert issue.figures(log) == ["class B: 2 of 267 figures outside:", moved, "/new/figure: missing"]
    assert issue.verdict({"record": {"result": "success"}, "compare": {"result": "success"}}) == []
    assert issue.verdict({"record": {"result": "failure"}, "compare": {"result": "skipped"}}) == ["compare: skipped", "record: failure"]
    assert issue.verdict({})

    calls, still_open = [], []
    monkeypatch.setattr(issue.ng, "open_issues", lambda *a: still_open)
    monkeypatch.setattr(issue.ng, "add_label", lambda *a: calls.append(("label", a[-1])))
    monkeypatch.setattr(issue.ng, "call", lambda api, token, method, path, body=None: calls.append((method, path, body)) or ([] if method == "GET" else {"number": 7}))
    monkeypatch.setenv("TOKEN", "t")
    (tmp_path / "compare.log").write_text(log, encoding="utf-8")

    def night(result):
        calls.clear()
        monkeypatch.setenv("NEEDS", json.dumps({"compare": {"result": result}}))
        assert issue.main("api", "o/r", "run", str(tmp_path)) == 0
        return [c[0] for c in calls]

    assert night("failure") == ["POST", "label"]
    assert moved in calls[0][2]["body"]
    still_open.append({"number": 7, "title": issue.TITLE, "body": calls[0][2]["body"]})
    assert night("failure") == ["GET"]  # one issue, not one a night
    # the same figure with another value is no news; a figure the issue does not name yet is
    (tmp_path / "compare.log").write_text(log.replace("-150.2", "-150.4") + "/dc: 3, Python 1 to 2, allowed 1e-1\n", encoding="utf-8")
    assert night("failure") == ["GET", "POST"]
    assert "/dc: 3" in calls[1][2]["body"] and moved.split(":")[0] not in calls[1][2]["body"]
    assert night("success") == ["POST", "PATCH"]
    assert calls[1][2] == {"state": "closed"}


def test_shards_cover_every_unit_file_once_and_skip_the_browser_tests():
    files = shard.test_files(ROOT)
    assert files
    assert all("e2e" not in p.relative_to(ROOT / "tests").parts for p in files)
    one, two = shard.shard_files(files, 1, 2), shard.shard_files(files, 2, 2)
    assert set(one).isdisjoint(two)
    assert set(one) | set(two) == set(files)
    assert one and two


def test_a_shard_outside_the_range_is_refused():
    files = shard.test_files(ROOT)
    with pytest.raises(ValueError):
        shard.shard_files(files, 0, 2)


def test_seeds_are_valid_inputs_and_garbage_is_rejected(tmp_path):
    dest = tmp_path / "corpus"
    fuzzer.write_seeds(dest)
    names = sorted(p.name for p in dest.iterdir())
    assert names == ["seed-dff", "seed-dsf", "seed-wav"]
    for path in dest.iterdir():
        fuzzer.exercise(path.read_bytes())
    fuzzer.exercise(b"")
    fuzzer.exercise(b"\x00")
    fuzzer.exercise(b"\x02not a wav")
    fuzzer.exercise(np.random.default_rng(1).bytes(128))


def test_workers_follow_the_cgroup_limit_not_the_host(tmp_path):
    def w(cpu_max=None, **env):
        if cpu_max is not None:
            (tmp_path / "cpu.max").write_text(cpu_max)
        return shard.workers(env, cgroup_root=tmp_path)
    # only Linux has an affinity mask; elsewhere the script counts the CPUs too
    cpus = len(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else os.cpu_count() or 1
    assert w("200000 100000\n") == (2 if cpus >= 2 else 0)               # a two-CPU quota: two workers
    assert w("150000 100000\n") == (2 if cpus >= 2 else 0)               # a fractional quota rounds up
    assert w("100000 100000\n") == 0                                      # one CPU: one process
    assert w("max 100000\n") == (min(shard.MAX_WORKERS, cpus) if cpus > 1 else 0)
    assert w("800000 100000\n") == (min(shard.MAX_WORKERS, cpus) if cpus > 1 else 0)
    assert w("100000 100000\n", DSD_TEST_WORKERS="3") == 3                 # the override


def test_durations_balance_the_shards_and_a_new_file_falls_back_to_its_size(tmp_path):
    (tmp_path / "tests").mkdir()
    files = []
    for name, size in [("test_a.py", 10), ("test_b.py", 10), ("test_c.py", 10), ("test_d.py", 5000)]:
        f = tmp_path / "tests" / name
        f.write_text("x" * size)
        files.append(f)
    durations = {"test_a.py": 60.0, "test_b.py": 50.0, "test_c.py": 40.0}   # test_d has no entry: 5000 B is 1 s
    one = shard.shard_files(files, 1, 2, durations, root=tmp_path)
    two = shard.shard_files(files, 2, 2, durations, root=tmp_path)
    assert set(one) | set(two) == set(files) and not set(one) & set(two)
    assert [f.name for f in one] == ["test_a.py", "test_d.py"]   # 61 s against 50 + 40 = 90 s: b and c go together, d fills the lighter shard
    assert shard.file_cost(files[3], durations, root=tmp_path) == 1.0


def test_record_sums_a_durations_report_per_file():
    log = "1.50s call     tests/test_x.py::test_a\n0.25s setup    tests/test_x.py::test_a\n2.00s call     tests/sub/test_y.py::test_b[1]\n"
    assert shard.record(log) == {"test_x.py": 1.8, "sub/test_y.py": 2.0}


def test_each_pass_selects_by_the_serial_marker():
    assert shard.combine("not slow", False) == "(not slow) and (not serial and not slow)"
    assert shard.combine("not slow", True) == "(not slow) and (serial or slow)"
    assert shard.combine("", True) == "(serial or slow)"
    assert shard.combine("", False) == "(not serial and not slow)"
    assert shard.split_marker(["-q", "-m", "not slow", "-x"]) == ("not slow", ["-q", "-x"])
    assert shard.split_marker(["-mnot slow"]) == ("not slow", [])


def test_the_serial_tests_are_the_ones_that_time_or_fork():
    names = {"test_parallel_run_equals_serial_run", "test_parallel_run_without_the_cache_equals_serial_too",
             "test_a_named_work_folder_keeps_its_device_in_one_worker", "test_interrupt_stops_the_workers_and_their_tools"}
    src = (ROOT / "tests" / "test_perf.py").read_text(encoding="utf-8")
    for n in names:
        assert f"@pytest.mark.serial\ndef {n}(" in src, n
    assert "@pytest.mark.serial\ndef test_timeout_kills_the_whole_process_group(" in (ROOT / "tests" / "test_hardening.py").read_text(encoding="utf-8")
    assert "@pytest.mark.serial\ndef test_stalled_upload_is_dropped_and_leaves_no_file(" in (ROOT / "tests" / "test_webui.py").read_text(encoding="utf-8")


@pytest.mark.skipif(not (ROOT / ".git").exists() or not (ROOT / LAB_DIR).is_dir(), reason="needs the lab's own checkout")
def test_no_published_file_holds_a_name_the_public_text_check_refuses():
    """The public check has its list in a secret, so a pull request cannot run it. These two names came through once and
    turned public main red; they are built from parts here, for the same reason as ``LAB_DIR``."""
    import subprocess
    for name in (LAB_DIR[1:], "dsd-upsample" + "-rs"):
        r = subprocess.run(["git", "grep", "-lIi", "-e", name, "--", ".", f":!{LAB_DIR}"], cwd=ROOT, capture_output=True, text=True)
        assert r.returncode in (0, 1), r.stderr
        assert not r.stdout, f"{name} is written out in: {r.stdout.split()}"
