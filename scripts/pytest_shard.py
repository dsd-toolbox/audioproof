#!/usr/bin/env python3
"""Run one shard of the unit tests.

    python3 scripts/pytest_shard.py 1/2 -- -q -m "not slow"

Test modules are ``tests/**/test_*.py`` except ``tests/e2e`` (browser tests,
which need Playwright). Files are packed into N shards largest-cost-first, so a
long module does not share a shard with the other long ones; the cost of a file
is its measured seconds of work in ``tests/durations.json`` (its size when it has no entry
yet). Shard K is 1-based.

Inside a shard the tests run in two passes. Pass 1 runs every test not marked
``serial`` or ``slow`` on ``workers()`` pytest-xdist workers (the CPUs this job really has:
the cgroup limit, the affinity mask, at most MAX_WORKERS; one CPU, or no xdist,
means no workers). Pass 2 runs the tests marked ``serial`` or ``slow`` (timing, process-pool
and memory tests, which must not share the machine with other tests) alone in
one process, as before. The same tests are collected and run as without this
script; only the order and the number of processes change.

    python3 scripts/pytest_shard.py --record LOG    rewrite tests/durations.json from the
                                                    output of ``pytest --durations=0``
"""

import json
import math
import os
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DURATIONS = ROOT / "tests" / "durations.json"
MAX_WORKERS = 4


def workers(environ=None, cgroup_root="/sys/fs/cgroup"):
    """How many xdist workers this job can use: 0 means run in one process."""
    environ = os.environ if environ is None else environ
    if environ.get("DSD_TEST_WORKERS", "").strip():
        return max(0, int(environ["DSD_TEST_WORKERS"]))
    limits = []
    try:
        limits.append(len(os.sched_getaffinity(0)))
    except (AttributeError, OSError):
        limits.append(os.cpu_count() or 1)
    root = Path(cgroup_root)
    try:   # cgroup v2: "max 100000" or "<quota> <period>"
        quota, period = (root / "cpu.max").read_text().split()[:2]
        if quota != "max":
            limits.append(max(1, math.ceil(int(quota) / int(period))))
    except (OSError, ValueError):
        try:   # cgroup v1
            quota = int((root / "cpu" / "cpu.cfs_quota_us").read_text())
            period = int((root / "cpu" / "cpu.cfs_period_us").read_text())
            if quota > 0:
                limits.append(max(1, math.ceil(quota / period)))
        except (OSError, ValueError):
            pass
    n = min(min(limits), MAX_WORKERS)
    return n if n > 1 else 0


def test_files(root=None):
    root = Path(root) if root is not None else ROOT
    files = sorted((root / "tests").rglob("test_*.py"))
    return [p for p in files if "e2e" not in p.relative_to(root / "tests").parts]


def load_durations(path=None):
    """{file relative to tests/ : seconds of work} measured by --record; empty when the file is absent."""
    try:
        return json.loads(Path(path or DURATIONS).read_text())
    except (OSError, ValueError):
        return {}


def file_cost(path, durations, root=None):
    """Seconds of work in a file: measured, or (no entry yet) its size scaled to roughly seconds."""
    root = Path(root) if root is not None else ROOT
    key = Path(path).relative_to(root / "tests").as_posix()
    if key in durations:
        return float(durations[key])
    return Path(path).stat().st_size / 5000.0


def shard_files(files, k, n, durations=None, root=None):
    """Return shard ``k`` of ``n`` (1-based). Costliest files go first, each into the lightest shard."""
    if n < 1 or not 1 <= k <= n:
        raise ValueError(f"shard must be K/N with 1<=K<=N, got {k}/{n}")
    durations = load_durations() if durations is None else durations
    cost = {p: file_cost(p, durations, root) for p in files}
    ordered = sorted(files, key=lambda p: (-cost[p], str(p)))
    bins = [[] for _ in range(n)]
    load = [0.0] * n
    for path in ordered:
        slot = min(range(n), key=lambda i: (load[i], i))
        bins[slot].append(path)
        load[slot] += cost[path]
    return sorted(bins[k - 1])


def record(log_text, root=None):
    """Sum the seconds per test file from ``pytest --durations=0`` output."""
    per = defaultdict(float)
    for m in re.finditer(r"^\s*([0-9.]+)s (?:call|setup|teardown)\s+(\S+?)::", log_text, re.M):
        per[m.group(2)] += float(m.group(1))
    return {k.removeprefix("tests/"): round(v, 1) for k, v in sorted(per.items())}


def combine(expr, serial):
    """The -m expression for one pass: tests marked ``serial`` or ``slow`` (the reference-chain suite) run alone."""
    sel = "(serial or slow)" if serial else "(not serial and not slow)"
    return f"({expr}) and {sel}" if expr else sel


def parse_shard(text):
    parts = text.split("/")
    if len(parts) != 2:
        raise ValueError(f"shard must look like 1/2, got {text!r}")
    return int(parts[0]), int(parts[1])


def split_marker(extra):
    """(-m expression or '', the other arguments)."""
    out, expr, i = [], "", 0
    while i < len(extra):
        if extra[i] == "-m" and i + 1 < len(extra):
            expr = extra[i + 1]
            i += 2
        elif extra[i].startswith("-m") and len(extra[i]) > 2:
            expr = extra[i][2:]
            i += 1
        else:
            out.append(extra[i])
            i += 1
    return expr, out


def has_xdist():
    try:
        import xdist  # noqa: F401
    except ImportError:
        return False
    return True


def run_passes(files, extra, n_workers):
    """Pass 1 (parallel, not serial) then pass 2 (serial). Exit 5 (nothing selected) is fine for one pass, not for both."""
    expr, rest = split_marker(extra)
    names = [str(p) for p in files]
    base = [sys.executable, "-m", "pytest", *rest]
    par = base + (["-n", str(n_workers)] if n_workers else []) + ["-m", combine(expr, False), *names]
    ser = base + ["-m", combine(expr, True), *names]
    codes = []
    for cmd in (par, ser):
        print("+ " + " ".join(cmd[2:]), flush=True)
        codes.append(subprocess.call(cmd))
    real = [c for c in codes if c != 5]
    if not real:
        return 5
    return max(real)


def main(argv):
    if len(argv) < 2 or argv[1] in ("-h", "--help"):
        print(__doc__.strip())
        return 0 if len(argv) > 1 else 2
    if argv[1] == "--record":
        out = record(Path(argv[2]).read_text())
        DURATIONS.write_text(json.dumps(out, indent=1, sort_keys=True) + "\n")
        print(f"pytest_shard: {len(out)} files, {sum(out.values()):.0f} s written to {DURATIONS}")
        return 0
    try:
        k, n = parse_shard(argv[1])
        extra = argv[2:]
        if extra[:1] == ["--"]:
            extra = extra[1:]
        files = shard_files(test_files(), k, n)
    except ValueError as exc:
        print(f"pytest_shard: {exc}", file=sys.stderr)
        return 2
    if not files:
        print(f"pytest_shard: shard {k}/{n} has no files")
        return 0
    n_workers = workers() if has_xdist() else 0
    print(f"pytest_shard: shard {k}/{n}, {len(files)} files, {n_workers or 'no'} xdist workers", flush=True)
    return run_passes(files, extra, n_workers)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
