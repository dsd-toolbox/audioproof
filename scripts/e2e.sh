#!/bin/sh
# End-to-end browser tests for the web UI (Playwright + Chromium; set DSD_E2E_BROWSERS=chromium,webkit for more).
# Setup once:  PLAYWRIGHT_BROWSERS_PATH=... $PYTHON -m playwright install chromium
set -eu
cd "$(dirname "$0")/.."
PY=${PYTHON:-python3}
$PY -m ruff check src tests
exec $PY -m pytest -q tests/e2e "$@"
