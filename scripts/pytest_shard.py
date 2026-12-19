#!/usr/bin/env python3
"""Run one shard of the unit tests.

    python3 scripts/pytest_shard.py 1/2 -- -q -m "not slow"

Test modules are ``tests/**/test_*.py`` except ``tests/e2e`` (browser tests,
which need Playwright). Files are packed into N shards largest-first, so a
long module does not share a shard with the other long ones. Shard K is
1-based.
"""

import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def test_files(root=None):
    root = Path(root) if root is not None else ROOT
    files = sorted((root / "tests").rglob("test_*.py"))
    return [p for p in files if "e2e" not in p.relative_to(root / "tests").parts]


def shard_files(files, k, n):
    """Return shard ``k`` of ``n`` (1-based). Largest files go first, each into the lightest shard."""
    if n < 1 or not 1 <= k <= n:
        raise ValueError(f"shard must be K/N with 1<=K<=N, got {k}/{n}")
    ordered = sorted(files, key=lambda p: (-p.stat().st_size, str(p)))
    bins = [[] for _ in range(n)]
    load = [0] * n
    for path in ordered:
        slot = min(range(n), key=lambda i: (load[i], i))
        bins[slot].append(path)
        load[slot] += path.stat().st_size
    return sorted(bins[k - 1])


def parse_shard(text):
    parts = text.split("/")
    if len(parts) != 2:
        raise ValueError(f"shard must look like 1/2, got {text!r}")
    return int(parts[0]), int(parts[1])


def main(argv):
    if len(argv) < 2 or argv[1] in ("-h", "--help"):
        print(__doc__.strip())
        return 0 if len(argv) > 1 else 2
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
    cmd = [sys.executable, "-m", "pytest", *extra, *[str(p) for p in files]]
    return subprocess.call(cmd)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
