#!/bin/sh
# Build the platform wheel with the prebuilt C core for this machine into dist/: Linux x86-64 or aarch64 (run it in a
# manylinux_2_28 container so the core links only against old glibc), macOS arm64 or x86-64, or Windows x64 (Git Bash
# with a MinGW-w64 gcc as CC or cc). Needs cc and python3.11 or newer with the `build` package. PLAT overrides the
# platform tag; the default follows `uname`.
set -eu
cd "$(dirname "$0")/.."
case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) plat=manylinux_2_28_x86_64 ;;
  Linux-aarch64) plat=manylinux_2_28_aarch64 ;;
  Darwin-arm64) plat=macosx_11_0_arm64 ;;
  Darwin-x86_64) plat=macosx_10_13_x86_64 ;;
  MINGW64*-x86_64|MSYS*-x86_64|CYGWIN*-x86_64) plat=win_amd64 ;;
  *) echo "build-wheel: no prebuilt wheel for $(uname -s) $(uname -m)" >&2; exit 2 ;;
esac
PY="${PYTHON:-python3}"
DSD_MEASURE_PREBUILT=1 DSD_MEASURE_PLAT="${PLAT:-$plat}" "$PY" -m build --wheel --outdir "${OUT:-dist}" .
