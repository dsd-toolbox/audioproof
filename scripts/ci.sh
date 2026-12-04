#!/bin/sh
# Kept for old habits: the one command is `make check`.
set -eu
cd "$(dirname "$0")/.."
exec make check PYTHON="${PYTHON:-python3}"
