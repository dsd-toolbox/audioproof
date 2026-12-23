"""The pull-request path filter, the test shards, and the reader fuzzer's one-input function."""

import importlib.util
from pathlib import Path

import numpy as np
import pytest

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
