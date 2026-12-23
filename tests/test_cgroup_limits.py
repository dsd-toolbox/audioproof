"""Control-group limits read by the parallel runner (``cgroup_gib``, ``cgroup_cpus``) and the jobs they bound."""

import os

import pytest

from dsd_measure import parallel

GIB = 2**30


def make_tree(tmp_path, rel, files, name="cg"):
    """A fake cgroup-v2 mount: ``files`` maps a path below the root ('' is the root) to {name: text}."""
    root = tmp_path / name
    root.mkdir()
    for sub, names in files.items():
        d = root / sub if sub else root
        d.mkdir(parents=True, exist_ok=True)
        for name, text in names.items():
            (d / name).write_text(text, encoding="utf-8")
    proc = tmp_path / (name + "_proc")
    proc.write_text(rel, encoding="utf-8")
    return str(root), str(proc)


def test_cgroup_dirs_lists_innermost_first(tmp_path):
    root, proc = make_tree(tmp_path, "0::/a/b\n", {})
    got = parallel._cgroup_dirs(root, proc)
    assert got == [os.path.join(root, "a", "b"), os.path.join(root, "a"), root]


def test_cgroup_dirs_ignores_dotdot_and_v1_lines(tmp_path):
    root, proc = make_tree(tmp_path, "4:memory:/old\n0::/a/../b\n", {})
    assert parallel._cgroup_dirs(root, proc) == [os.path.join(root, "a", "b"), os.path.join(root, "a"), root]


def test_cgroup_dirs_unknown_when_unreadable_or_v1_only(tmp_path):
    assert parallel._cgroup_dirs(str(tmp_path), str(tmp_path / "missing")) == []
    root, proc = make_tree(tmp_path, "4:memory:/old\n", {})
    assert parallel._cgroup_dirs(root, proc) == []


def test_cgroup_gib_takes_the_tightest_limit(tmp_path):
    root, proc = make_tree(tmp_path, "0::/a/b\n", {
        "": {"memory.max": "max\n", "memory.current": "1\n"},
        "a": {"memory.max": str(10 * GIB), "memory.current": str(2 * GIB)},
        "a/b": {"memory.max": str(4 * GIB), "memory.current": str(GIB)},
    })
    assert parallel.cgroup_gib(root, proc) == pytest.approx(3.0)


def test_cgroup_gib_never_negative_and_none_without_limit(tmp_path):
    root, proc = make_tree(tmp_path, "0::/a\n", {"a": {"memory.max": str(GIB), "memory.current": str(2 * GIB)}})
    assert parallel.cgroup_gib(root, proc) == 0
    root2, proc2 = make_tree(tmp_path, "0::/a\n", {"a": {"memory.max": "max\n", "memory.current": "5\n"}}, name="cg2")
    assert parallel.cgroup_gib(root2, proc2) is None


@pytest.mark.parametrize("quota,want", [("200000 100000", 2), ("150000 100000", 2), ("50000 100000", 1),
                                         ("max 100000", None), ("100000 0", None), ("garbage", None)])
def test_cgroup_cpus_rounds_up_and_ignores_unlimited(tmp_path, quota, want):
    root, proc = make_tree(tmp_path, "0::/a\n", {"a": {"cpu.max": quota}})
    assert parallel.cgroup_cpus(root, proc) == want


def test_cgroup_cpus_takes_the_tightest_quota(tmp_path):
    root, proc = make_tree(tmp_path, "0::/a/b\n", {
        "a": {"cpu.max": "400000 100000"}, "a/b": {"cpu.max": "200000 100000"}})
    assert parallel.cgroup_cpus(root, proc) == 2


def test_default_jobs_bounded_by_a_cgroup_memory_limit(monkeypatch):
    monkeypatch.delenv("DSD_MEASURE_JOBS", raising=False)
    monkeypatch.setattr(parallel, "cores", lambda: 16)
    monkeypatch.setattr(parallel, "available_gib", lambda: 64.0)
    monkeypatch.setattr(parallel, "cgroup_gib", lambda: 4.0)
    fixed, each = parallel.MEMORY_GIB_DEFAULT
    want = max(1, int((parallel.CGROUP_HEADROOM * 4.0 - fixed) / each))
    assert parallel.default_jobs() == want < 8


def test_default_jobs_is_at_least_one_when_memory_is_short(monkeypatch):
    monkeypatch.delenv("DSD_MEASURE_JOBS", raising=False)
    monkeypatch.setattr(parallel, "cores", lambda: 8)
    monkeypatch.setattr(parallel, "available_gib", lambda: 0.1)
    monkeypatch.setattr(parallel, "cgroup_gib", lambda: None)
    assert parallel.default_jobs("full") == 1


def test_available_gib_reads_meminfo_or_none(monkeypatch, tmp_path):
    import builtins
    real = builtins.open
    f = tmp_path / "meminfo"
    f.write_text("MemTotal: 100 kB\nMemAvailable: 2097152 kB\n", encoding="utf-8")
    monkeypatch.setattr(builtins, "open", lambda p, *a, **k: real(f if p == "/proc/meminfo" else p, *a, **k))
    assert parallel.available_gib() == pytest.approx(2.0)
    f.write_text("MemTotal: 100 kB\n", encoding="utf-8")
    assert parallel.available_gib() is None
