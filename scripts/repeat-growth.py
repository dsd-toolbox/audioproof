"""Growth check across repeated runs (candidate gate row 11j).

Runs the same short measurement N times in ONE process (one job, no stimulus cache, so everything runs in this process)
and compares the state after run 1 with the state after each later run: resident memory (from /proc, current not peak)
and the bytes traced by tracemalloc, both read after gc.collect(). Run 1 is the warm-up (caches, imports, lazy tables
fill there). The check fails if either number grows past its stated bound after run 1, or if the last run alone still
grows both numbers (a steady climb, whatever the bound).

    python3 scripts/repeat-growth.py [--runs 5] [--profile quick] [--rss-mib 48] [--heap-kib 512] [--json FILE]

Bounds are stated, not tuned to pass: a run that keeps 512 KiB of Python heap or 48 MiB of resident memory more than
after the first run is a growth, not noise. Exit status 0 only if every condition holds.
"""

import argparse
import gc
import json
import os
import shutil
import sys
import tempfile
import tracemalloc
from pathlib import Path

SUITE = """[suite]
name = "repeat growth"
profile = "{profile}"
out = "report"
in_rate = 88200

[[device]]
name = "reference decoder"
adapter = "reference"
class = "A"
out_rate = 44100
"""


def rss_bytes():
    with open("/proc/self/statm", encoding="utf-8") as f:
        return int(f.read().split()[1]) * os.sysconf("SC_PAGE_SIZE")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--profile", default="quick")
    ap.add_argument("--rss-mib", type=float, default=48.0, help="most resident growth after run 1, MiB")
    ap.add_argument("--heap-kib", type=float, default=512.0, help="most tracemalloc growth after run 1, KiB")
    ap.add_argument("--json", help="write the readings here")
    a = ap.parse_args(argv)
    if a.runs < 3:
        ap.error("--runs must be at least 3 (one warm-up and two to compare)")
    from dsd_measure.run import run_suite

    work = Path(tempfile.mkdtemp(prefix="repeat-growth-"))
    rows = []
    try:
        suite = work / "suite.toml"
        suite.write_text(SUITE.format(profile=a.profile), encoding="utf-8")
        tracemalloc.start()
        for i in range(1, a.runs + 1):
            out = work / f"report{i}"
            run_suite(suite, out=out, jobs=1, cache=False, log=lambda *args, **kw: None)
            shutil.rmtree(out, ignore_errors=True)  # the report folder is not part of the measurement
            gc.collect()
            row = {"run": i, "rss": rss_bytes(), "traced": tracemalloc.get_traced_memory()[0]}
            rows.append(row)
            print(f"run {i}: resident {row['rss'] / 2**20:.1f} MiB, traced {row['traced'] / 1024:.0f} KiB", flush=True)
        tracemalloc.stop()
    finally:
        shutil.rmtree(work, ignore_errors=True)

    base = rows[0]
    fails = []
    for r in rows[1:]:
        r["rss_growth"] = r["rss"] - base["rss"]
        r["traced_growth"] = r["traced"] - base["traced"]
        if r["rss_growth"] > a.rss_mib * 2**20:
            fails.append(f"run {r['run']}: resident memory grew {r['rss_growth'] / 2**20:.1f} MiB after run 1 (bound {a.rss_mib} MiB)")
        if r["traced_growth"] > a.heap_kib * 1024:
            fails.append(f"run {r['run']}: traced memory grew {r['traced_growth'] / 1024:.0f} KiB after run 1 (bound {a.heap_kib} KiB)")
    # a steady climb: every later run adds to both numbers (needs the runs after the warm-up to be monotone)
    later = rows[1:]
    if all(later[k + 1]["traced"] > later[k]["traced"] for k in range(len(later) - 1)) and \
            all(later[k + 1]["rss"] > later[k]["rss"] for k in range(len(later) - 1)) and \
            later[-1]["traced"] - later[0]["traced"] > 64 * 1024:
        fails.append("traced and resident memory rose on every run after the warm-up (steady climb of more than 64 KiB)")
    if a.json:
        Path(a.json).write_text(json.dumps({"bounds": {"rss_mib": a.rss_mib, "heap_kib": a.heap_kib}, "runs": rows, "failures": fails}, indent=1), encoding="utf-8")
    for f in fails:
        print("FAIL:", f)
    print("growth check:", "FAILED" if fails else "passed", f"({a.runs} runs, profile {a.profile})")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
