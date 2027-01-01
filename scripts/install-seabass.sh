#!/bin/sh
# Installs Seabass, the program of the 2f model, in a fixed version: sh scripts/install-seabass.sh FOLDER
# It is then FOLDER/venv/bin/seabass. Needs Linux x86-64, curl and tar. Does nothing when it is there already.
set -eu
UV_VERSION=0.14.0
UV_SHA256=5ef099434875a9c9178db4c6d058b829f9b0619aaf9258ee38dec848acc216b9

[ $# -eq 1 ] || { echo "usage: $0 FOLDER" >&2; exit 2; }
[ ! -e "$1/seabass-done" ] || exit 0
mkdir -p "$1"
folder=$(cd "$1" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl -fsSL --retry 3 -o "$work/uv.tar.gz" \
    "https://github.com/astral-sh/uv/releases/download/$UV_VERSION/uv-x86_64-unknown-linux-gnu.tar.gz"
echo "$UV_SHA256  $work/uv.tar.gz" | sha256sum -c - >&2
tar xzf "$work/uv.tar.gz" -C "$work"
uv=$work/uv-x86_64-unknown-linux-gnu/uv
export UV_CACHE_DIR="$work/cache" UV_PYTHON_INSTALL_DIR="$folder/python"
"$uv" venv -q --clear -p 3.13 "$folder/venv"
# the packages Seabass asks for, as they were on this day. runez needs pkg_resources, which newer setuptools do not have
"$uv" pip install -q -p "$folder/venv" --exclude-newer 2026-12-31 seabass-2f==0.1.0 'setuptools<81'
touch "$folder/seabass-done"
