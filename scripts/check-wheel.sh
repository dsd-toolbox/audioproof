#!/bin/sh
# check-wheel.sh WHEEL PYTHON: install a platform wheel into a clean venv with `cc` hidden from PATH, then check
# that the C core is the one the wheel ships (not compiled) and that it gives the same bits as the pure-Python loop.
set -eu
wheel="$1"; py="$2"
case "$wheel" in *-py3-none-manylinux*) ;; *) echo "check-wheel: $wheel is not a platform wheel" >&2; exit 1 ;; esac
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
"$py" -m venv "$tmp/venv"
"$tmp/venv/bin/pip" install -q "$wheel"
# A PATH with python and the shell tools but no compiler.
mkdir "$tmp/bin"
for t in sh env; do ln -s "$(command -v $t)" "$tmp/bin/$t"; done
cd "$tmp"  # not the source tree: the installed package is imported
XDG_CACHE_HOME="$tmp/cache" PATH="$tmp/bin" "$tmp/venv/bin/python" -I - <<'PY'
import numpy as np
from dsd_measure import encode
lib = encode._build_lib()
assert "_prebuilt" in lib.parts, f"core was not taken from the wheel: {lib}"
b = np.array([1.0, 0.5, 0.25]); a = np.array([1.0, -0.5, 0.1])
u = np.sin(np.arange(4000) * 0.01) * 0.5
v1, o1, w1 = encode._modulate(u, b, a, use_c=True)
v2, o2, w2 = encode._modulate(u, b, a, use_c=False)
assert (v1 == v2).all() and o1 == o2 and abs(w1 - w2) < 1e-12, "prebuilt core differs from the Python loop"
print("check-wheel: ok", lib)
PY
