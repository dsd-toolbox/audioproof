#!/bin/sh
# Run an oracle script against this checkout's Python tool in a container with the pinned NumPy and SciPy (oracle/Containerfile:
# podman build -t dsdm-oracle oracle). Usage: oracle/run.sh gen_signal.py ../crates/dsd-signal/tests/data/signal
D=$(cd "$(dirname "$0")" && pwd)
exec podman run --rm --cpus 2 --memory 8g -v "$D/..":/w:Z -v "${DSDM_PY_SRC:-$D/../../src}/dsd_measure":/src/dsd_measure:ro,Z \
  -w /w/oracle localhost/dsdm-oracle python3 "$@"
