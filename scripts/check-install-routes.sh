#!/bin/sh
# Do the ways of installing dsd-measure make the same test signals?
#   action: what the gate action does: every wheel by SHA-256 from requirements.lock (--require-hashes), then dsd-measure
#           from the checkout with --no-deps;
#   tool:   what docs/install.md tells a user to do ("Install with checked dependencies"): the same hashed lock, then
#           `pip install --no-deps .` run inside an unpacked copy of the source;
#   plain:  `pip install .` (what pipx does); NumPy and SciPy are named exactly by pyproject.toml, not hashed.
# Each route writes the SHA-256 table of every test signal (`dsd-measure stimuli --write`); the tables must be identical,
# versions and every file hash. The result is also written side by side to $OUT/routes-side-by-side.txt (default: the
# current folder). Needs network for pip, a C compiler, and about ten minutes.
set -eu
cd "$(dirname "$0")/.."
PY=${PYTHON:-python3}
OUT=${OUT:-$PWD}
W=$(mktemp -d)
trap 'rm -rf "$W"' EXIT INT TERM
SRC=$PWD

echo "route action: requirements.lock with --require-hashes, then --no-deps from the checkout"
$PY -m venv "$W/action"
"$W/action/bin/python" -m pip install -q --disable-pip-version-check --require-hashes -r "$SRC/requirements.lock"
"$W/action/bin/python" -m pip install -q --disable-pip-version-check --no-deps "$SRC"

echo "route tool: the same hashed lock, then --no-deps inside an unpacked copy"
$PY -m venv "$W/tool"
mkdir "$W/copy"
(cd "$SRC" && tar --exclude=.git --exclude=build --exclude='*.egg-info' -cf - .) | (cd "$W/copy" && tar -xf -)
"$W/tool/bin/python" -m pip install -q --disable-pip-version-check --require-hashes -r "$W/copy/requirements.lock"
(cd "$W/copy" && "$W/tool/bin/python" -m pip install -q --disable-pip-version-check --no-deps .)

echo "route plain: pip install ."
$PY -m venv "$W/plain"
"$W/plain/bin/python" -m pip install -q --disable-pip-version-check "$SRC"

for r in action tool plain; do
    (cd "$W" && "$W/$r/bin/dsd-measure" stimuli --write "$W/$r.sha256" | tail -1)
    "$W/$r/bin/python" -c "import numpy, scipy; print('$r: numpy', numpy.__version__, 'scipy', scipy.__version__)"
done

{
    echo "# test-signal SHA-256 per install route (action | tool | plain), $(date -u +%Y-%m-%dT%H:%MZ)"
    paste -d' ' "$W/action.sha256" "$W/tool.sha256" "$W/plain.sha256" | awk '{ if ($1 ~ /^#/) print; else printf "%s %s %s  %s\n", substr($1,1,16), substr($3,1,16), substr($5,1,16), $2 }'
} > "$OUT/routes-side-by-side.txt"

if cmp -s "$W/action.sha256" "$W/tool.sha256" && cmp -s "$W/action.sha256" "$W/plain.sha256"; then
    echo "OK: all install routes make identical test signals ($(grep -vc '^#' "$W/plain.sha256") files)"
else
    echo "FAIL: the install routes differ" >&2
    diff "$W/action.sha256" "$W/tool.sha256" | head -20 >&2 || true
    diff "$W/action.sha256" "$W/plain.sha256" | head -20 >&2 || true
    exit 1
fi
