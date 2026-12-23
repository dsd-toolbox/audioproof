#!/bin/sh
# One aarch64 leg of the ARM test run, started by the continuous-integration workflow.
#   sh scripts/ci-arm.sh MODE      MODE is one of: pr, full, simd
# pr    installs from the lock, checks the PCM test signals, runs the fast tests.
# full  pr, then the slow tests, then the full reference-chain report compared with the committed x86-64 one by `dsd-measure gate`.
#       With CI_ARM_OUT=DIR the two results.json and modcheck.json are kept in DIR.
# Every step's wall time and peak memory are printed at the end, also when a step fails (docs/arm-test-plan.md); with CI_ARM_OUT also to usage.txt.
# simd  the C modulator against the pure-Python one, and the fast analysis tests with NumPy's optional CPU features switched off.
set -eu
mode=${1:?usage: ci-arm.sh pr|full|simd}
cd "$(dirname "$0")/.."
# CI_ARM_ANY_ARCH=1 lets the script itself be tried on another machine (a check of the script, not an ARM result).
[ "$(uname -m)" = aarch64 ] || [ "${CI_ARM_ANY_ARCH:-}" = 1 ] || { echo "::error::this leg is for aarch64, this machine is $(uname -m)"; exit 1; }

if ! command -v cc >/dev/null 2>&1 || ! command -v pgrep >/dev/null 2>&1 || ! python3 -c 'import venv' 2>/dev/null; then
  if command -v dnf >/dev/null 2>&1; then dnf -y -q install --setopt=install_weak_deps=False gcc python3 python3-pip python3-devel git procps-ng
  elif command -v apt-get >/dev/null 2>&1; then apt-get update -q && apt-get install -y -q --no-install-recommends gcc libc6-dev python3 python3-venv python3-pip git procps
  else echo "::error::no dnf or apt-get in this userland"; exit 1; fi
fi
usage=$(mktemp)
began=$(date +%s)
summary() {
  rc=$?
  echo "--- arm leg $mode: wall time and peak resident memory of the largest process, per step ---"
  echo "whole leg: $(($(date +%s) - began)) s, exit status $rc, $(grep MemTotal /proc/meminfo)" >> "$usage"
  # The container's own peak counts all processes together, and the file cache with them, so it is an upper bound.
  if [ -r /sys/fs/cgroup/memory.peak ]; then echo "container peak, file cache included: $(($(cat /sys/fs/cgroup/memory.peak) / 1048576)) MiB" >> "$usage"; fi
  cat "$usage"
  if [ -n "${CI_ARM_OUT:-}" ]; then mkdir -p "$CI_ARM_OUT" && cp "$usage" "$CI_ARM_OUT/usage.txt"; fi
  rm -f "$usage"
}
trap summary EXIT
# step NAME COMMAND...: run COMMAND, add its time and peak memory to the summary, and return its exit status.
step() {
  python3 -I -c '
import resource, subprocess, sys, time
out, name, cmd = sys.argv[1], sys.argv[2], sys.argv[3:]
t = time.monotonic()
rc = subprocess.call(cmd)
rc = 128 - rc if rc < 0 else rc
mib = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss / 1024
with open(out, "a") as f:
    f.write(f"{name}: {time.monotonic() - t:.0f} s, {mib:.0f} MiB, exit status {rc}\n")
sys.exit(rc)' "$usage" "$@"
}
venv=${VENV:-/tmp/arm-venv}
python3 -m venv "$venv"
"$venv/bin/python" -m pip install -q --require-hashes -r requirements.lock
"$venv/bin/python" -m pip install -q --no-deps -e .
# The test tools are not in the lock: they come with their own dependencies (pytest needs pluggy and iniconfig).
"$venv/bin/python" -m pip install -q pytest pyyaml
py=$venv/bin/python
echo "machine: $(uname -m), userland: $(. /etc/os-release && echo "$PRETTY_NAME"), kernel $(uname -r), $($py -V), cc $(cc --version | head -1)"
$py -c 'import numpy; numpy.show_config()' | grep -i -A8 "simd" || true

case $mode in
  pr | full)
    # The 39 informational DSD lines would push the lines that fail the check out of the log's tail: print those last.
    if ! step "test signals" "$venv/bin/dsd-measure" stimuli --check stimuli.sha256 > /tmp/stimuli-check.txt 2>&1; then
      cat /tmp/stimuli-check.txt
      echo "--- the lines that fail the check (a DSD-only difference is reported and passes, see docs/reproduce.md) ---"
      grep -v -e "informational" -e "^making the class" /tmp/stimuli-check.txt || true
      exit 1
    fi
    cat /tmp/stimuli-check.txt
    step "fast tests" "$py" -m pytest -q -m "not slow" tests
    if [ "$mode" = full ]; then
      step "slow tests" "$py" -m pytest -q -m slow tests
      out=$(mktemp -d)
      step "reference chain, full profile" "$venv/bin/dsd-measure" run examples/suites/ref.toml --profile full -o "$out"
      failed=""
      for d in reference-decoder reference-modulator; do
        if [ -n "${CI_ARM_OUT:-}" ]; then mkdir -p "$CI_ARM_OUT/$d"; cp "$out/$d/results.json" "$CI_ARM_OUT/$d/"; fi
        # A figure that is worse makes the leg red at its end; the other device and the modulator check still run.
        "$venv/bin/dsd-measure" gate "examples/reference-chain/$d" "$out/$d" || failed="$failed $d"
      done
      # DSD512 and DSD1024 on the reference modulator (docs/high-rates.md); only modcheck.json is kept (CI_ARM_OUT), and its sha256 is printed.
      mc=$(mktemp -d)
      step "modcheck, DSD64 to DSD1024" "$venv/bin/dsd-measure" modcheck --reference --form gate --rates 64 128 256 512 1024 -o "$mc" || failed="$failed modcheck"
      echo "modcheck.json sha256 (bit hashes of every stream are inside):"; sha256sum "$mc/modcheck.json"
      if [ -n "${CI_ARM_OUT:-}" ]; then cp "$mc/modcheck.json" "$CI_ARM_OUT/"; fi
      [ -z "$failed" ] || { echo "::error::arm leg full: failed:$failed (the output is above)"; exit 1; }
    fi ;;
  simd)
    # Scalar against vector: the modulator in C (compiled -O2, vectorised by the compiler) against the pure-Python loop, bit for bit.
    $py -I - <<'PY'
import numpy as np
from dsd_measure import encode
b, a = encode.design_ntf()
u = np.random.default_rng(1).uniform(-0.5, 0.5, 4000)
c = encode._modulate(u, b, a, use_c=True)
p = encode._modulate(u, b, a, use_c=False)
assert (c[0] == p[0]).all() and c[1] == p[1], "C modulator and scalar modulator write different bits"
print("modulator: C and scalar bits identical over", len(u), "samples")
PY
    # NumPy and OpenBLAS dispatch on the CPU: run the analysis tests with the optional features off and one BLAS thread on the generic core.
    NPY_DISABLE_CPU_FEATURES="ASIMDHP ASIMDDP ASIMDFHM SVE" OPENBLAS_CORETYPE=ARMV8 OPENBLAS_NUM_THREADS=1 \
      step "analysis tests, scalar" "$py" -m pytest -q -m "not slow" tests/test_accuracy.py tests/test_analyse.py tests/test_stream.py ;;
  *) echo "unknown mode $mode"; exit 2 ;;
esac
echo "arm leg $mode: passed"
