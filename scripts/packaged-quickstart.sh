#!/bin/sh
# Smoke test of the Quick start on an installed (packaged) app: macOS package or Windows setup program.
# Usage: sh scripts/packaged-quickstart.sh COMMAND   (COMMAND is the installed dsd-measure launcher)
# Runs the Quick start's check, `dsd-measure quick ffmpeg`, in an empty directory and checks the same
# things as scripts/container-check.sh quickstart. Needs ffmpeg on PATH.
set -eu
cmd=${1:?usage: packaged-quickstart.sh COMMAND}
command -v ffmpeg >/dev/null 2>&1 || { echo "packaged-quickstart: ffmpeg is not on PATH" >&2; exit 2; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
"$cmd" --version
"$cmd" quick ffmpeg --plan
"$cmd" quick ffmpeg | tee quick.log
test "$(tail -n 1 quick.log | cut -c1-7)" = "Result:"
test -f report/ffmpeg/index.html
grep -q '^\*\*Result:' report/ffmpeg/index.md
echo "packaged-quickstart: ok"
