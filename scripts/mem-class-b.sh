#!/bin/sh
# Memory check of the class B path (a command device that writes DSD256): the full profile at 44.1 kHz,
# one job, under a LIMIT_KB peak (default 8 GB = 8388608 KB; the gate measured 3.7 GB on 22 and 23 Dec 2026). The device is the built-in reference modulator
# behind a command, so the check measures dsd-measure's own reading, decoding and analysis of a DSF.
# Prints the peak of the whole run and of the biggest process. Exit status 0 only if the peak stays under the limit.
set -eu
cd "$(dirname "$0")/.."
PY=${PYTHON:-python3}
LIMIT_KB=${LIMIT_KB:-8388608}
OUT=${MEM_OUT:-mem-class-b-out}
mkdir -p "$OUT"
cat > "$OUT/suite.toml" <<TOML
[suite]
name = "memory check, class B at DSD256"
in_rate = 44100

[[device]]
name = "modulator"
adapter = "cli"
class = "B"
command = "$PY $PWD/scripts/ref_modulate.py {input} {output} 11289600"
TOML
/usr/bin/time -v -o "$OUT/time.txt" nice -n 19 dsd-measure run "$OUT/suite.toml" --profile "${PROFILE:-full}" --jobs "${JOBS:-1}" --no-cache -o "$OUT/report" > "$OUT/run.log" 2>&1 || { tail -20 "$OUT/run.log"; exit 1; }
grep -E "Maximum resident|Elapsed" "$OUT/time.txt"
kb=$(sed -n "s/.*Maximum resident set size (kbytes): //p" "$OUT/time.txt")
echo "peak ${kb} KB, limit ${LIMIT_KB} KB"
test "$kb" -lt "$LIMIT_KB"
