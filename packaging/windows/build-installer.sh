#!/bin/sh
# Build the Windows per-user setup program: dist/dsd-measure-VERSION-windows-x64-setup.exe, plus its .sha256.
# Run in Git Bash on Windows x64 with: the Windows wheel in dist/ (scripts/build-wheel.sh), a 64-bit Python 3.13
# (PYTHON, the same minor version as the embedded one, used only for pip), curl, unzip, sha256sum and Inno Setup 6
# (iscc). The embedded Python and every dependency are checked against SHA-256 values before they are used.
set -eu
cd "$(dirname "$0")/../.."
EMBED_VERSION=3.13.5
EMBED_SHA256=7d2650fd9d1b9d002d4a315d5f354247fd6a44f30517c7ef577b08f57a0fb6d9
PY="${PYTHON:-python}"
ISCC="${ISCC:-iscc}"
command -v "$ISCC" >/dev/null 2>&1 || ISCC="/c/Program Files (x86)/Inno Setup 6/ISCC.exe"
[ -x "$ISCC" ] || command -v "$ISCC" >/dev/null 2>&1 || { echo "build-installer: Inno Setup 6 (iscc) not found; set ISCC" >&2; exit 2; }
set -- dist/dsd_measure-*-py3-none-win_amd64.whl
[ -f "$1" ] || { echo "build-installer: no Windows wheel in dist/ (run scripts/build-wheel.sh first)" >&2; exit 2; }
wheel="$1"
version=$(basename "$wheel" | cut -d- -f2)
b=packaging/windows/build
rm -rf "$b"; mkdir -p "$b/app/python"
curl -sSfL -o "$b/embed.zip" "https://www.python.org/ftp/python/$EMBED_VERSION/python-$EMBED_VERSION-embed-amd64.zip"
echo "$EMBED_SHA256  $b/embed.zip" | sha256sum -c -
unzip -q "$b/embed.zip" -d "$b/app/python"
# The embedded Python reads only this file for its path: add the package folder and switch the site module on.
pth=$(ls "$b"/app/python/python*._pth)
printf 'Lib\\site-packages\n.\nimport site\n' > "$b/pth.new"
sed -n '/^python[0-9]*\.zip$/p' "$pth" | cat - "$b/pth.new" > "$b/pth.out"
cp "$b/pth.out" "$pth"
site="$b/app/python/Lib/site-packages"; mkdir -p "$site"
"$PY" -m pip install -q --disable-pip-version-check --no-compile --require-hashes --only-binary=:all: \
  --target "$site" -r requirements.lock
"$PY" -m pip install -q --disable-pip-version-check --no-compile --no-deps --target "$site" "$wheel"
cp packaging/windows/dsd-measure.cmd "$b/app/"
cp LICENSE-MIT LICENSE-APACHE NOTICE "$b/app/"
# The licence page of the setup program: both licences, as the README says.
{ printf 'dsd-measure is licensed under the MIT License or the Apache License 2.0, at your option. Both texts follow.\n\n'
  cat LICENSE-MIT; printf '\n----------------------------------------\n\n'; cat LICENSE-APACHE; } > "$b/licences.txt"
# Check the staged tree before packing it: the prebuilt core must come from the wheel.
"$b/app/python/python.exe" -I -c "from dsd_measure import encode; l = encode._build_lib(); assert '_prebuilt' in l.parts, l; print('core:', l)"
"$b/app/dsd-measure.cmd" versions >/dev/null
"$ISCC" /Qp "/DAppVersion=$version" packaging/windows/dsd-measure.iss
out="dist/dsd-measure-$version-windows-x64-setup.exe"
(cd dist && sha256sum "$(basename "$out")" > "$(basename "$out").sha256")
cat "$out.sha256"
