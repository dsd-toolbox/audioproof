#!/bin/sh
# The soak: repeated full-profile runs of the reference chain with parallel workers, inside a time cap.
# It looks for three faults: a hang (one run takes longer than RUN_LIMIT seconds), a worker leak (a
# dsd-measure process is left after a run ended) and result drift (a results.json differs from the first run's).
# usage: sh scripts/soak.sh OUTDIR [MINUTES] [JOBS]      (defaults: 90 minutes, 4 jobs)
# Environment: PYTHON (default python3), RUN_LIMIT (seconds for one run, default 3600), MIN_RUNS (default 2), SETTLE (seconds the process count has to fall back after a run, default 30).
# A run that has started is finished; no new run starts once MINUTES have passed (and at least MIN_RUNS are done).
# Exit 0: no fault; 1: a fault (the last lines say which); 2: bad usage.
set -u
[ $# -ge 1 ] || { echo "usage: sh scripts/soak.sh OUTDIR [MINUTES] [JOBS]" >&2; exit 2; }
minutes=${2:-90}
jobs=${3:-4}
limit=${RUN_LIMIT:-3600}
min_runs=${MIN_RUNS:-2}
settle=${SETTLE:-30}
PY=${PYTHON:-python3}
mkdir -p "$1" || exit 2
out=$(cd "$1" && pwd)
cd "$out" || exit 2
$PY -m dsd_measure.cli init suite.toml > /dev/null || exit 1

# Processes of this tool other than this shell and its own children now: the leak check compares counts.
count_procs() { pgrep -f "dsd_measure|dsd-measure" 2>/dev/null | grep -vx "$$" | wc -l | tr -d ' '; }

start=$(date +%s)
deadline=$((start + minutes * 60))
base_procs=$(count_procs)
n=0; faults=0
: > soak-summary.txt
while :; do
    now=$(date +%s)
    if [ "$n" -ge "$min_runs" ] && [ "$now" -ge "$deadline" ]; then break; fi
    n=$((n + 1))
    t0=$(date +%s)
    timeout -k 30 "$limit" $PY -m dsd_measure.cli run suite.toml --profile full --jobs "$jobs" --no-cache -o "run$n" > "run$n.log" 2>&1
    rc=$?
    secs=$(( $(date +%s) - t0 ))
    if [ "$rc" -eq 124 ] || [ "$rc" -eq 137 ]; then
        echo "FAULT hang: run $n did not end in $limit s"; faults=$((faults + 1))
        pkill -f "dsd_measure|dsd-measure" 2>/dev/null
    elif [ "$rc" -ne 0 ]; then
        echo "FAULT run $n exited $rc (see run$n.log)"; tail -n 5 "run$n.log"; faults=$((faults + 1))
    fi
    # A worker that is still leaving when the run has ended is not a leak: the count gets SETTLE seconds
    # (default 30) to fall back to the first count. A process that is still there then is a leak, and is named.
    procs=$(count_procs); waited=0
    while [ "$procs" -gt "$base_procs" ] && [ "$waited" -lt "$settle" ]; do
        sleep 1; waited=$((waited + 1)); procs=$(count_procs)
    done
    if [ "$procs" -gt "$base_procs" ]; then
        echo "FAULT leak: $procs dsd-measure processes after run $n (waited $waited s), $base_procs before the first"; faults=$((faults + 1))
        pgrep -af "dsd_measure|dsd-measure" 2>/dev/null | grep -v "^$$ " | cut -c1-200
        pkill -f "dsd_measure|dsd-measure" 2>/dev/null
    fi
    if [ "$n" -gt 1 ] && [ "$rc" -eq 0 ]; then
        for f in $(cd run1 && find . -name results.json | sort); do
            if ! cmp -s "run1/$f" "run$n/$f"; then
                echo "FAULT drift: run $n differs from run 1 in $f"; faults=$((faults + 1))
            fi
        done
    fi
    echo "run $n: exit $rc, $secs s, $procs processes" | tee -a soak-summary.txt
    # Keep the disk small: only the first run is kept for the comparison.
    [ "$n" -gt 1 ] && rm -rf "run$n"
done
echo "soak: $n runs in $(( $(date +%s) - start )) s, $jobs jobs, $faults faults" | tee -a soak-summary.txt
[ "$faults" -eq 0 ]
