#!/bin/sh
# The memory gate of the web UI and the file analysis (docs/memory-gate.md): N = 100 conversions, all 17 tests including
# the positive controls (which must FAIL the gate they plant a leak into, and do), then the long header-mutation run.
# Run it on an otherwise idle machine; it takes about 5 to 7 minutes. Exit status 0 only if every condition passed.
# HEAP_FLAT_N must stay 100: the margins (160 bytes per conversion, 45 bytes per request) are calibrated there.
set -eu
cd "$(dirname "$0")/.."
PY=${PYTHON:-python3}
HEAP_FLAT_VERBOSE=1 HEAP_FLAT_N=100 $PY -m pytest -q -s -p no:cacheprovider tests/heap_flat
HEAP_FLAT_FUZZ=200000 $PY -m pytest -q -p no:cacheprovider tests/heap_flat -k mutated
