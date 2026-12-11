#!/bin/sh
# Build the platform wheel with the prebuilt C core for this machine (Linux x86-64 or aarch64) into dist/.
# Run it in a manylinux_2_28 container (it needs cc and python3.11 or newer with the `build` package), so the
# core links only against old glibc. PLAT overrides the platform tag; the default follows `uname -m`.
set -eu
cd "$(dirname "$0")/.."
case "$(uname -m)" in
  x86_64) plat=manylinux_2_28_x86_64 ;;
  aarch64) plat=manylinux_2_28_aarch64 ;;
  *) echo "build-wheel: no prebuilt wheel for $(uname -m)" >&2; exit 2 ;;
esac
PY="${PYTHON:-python3}"
DSD_MEASURE_PREBUILT=1 DSD_MEASURE_PLAT="${PLAT:-$plat}" "$PY" -m build --wheel --outdir "${OUT:-dist}" .
