#!/bin/sh
# How well the scores of `audioproof listener` agree with people (docs/known-answers.md#agreement-with-listeners):
#   sh scripts/listener-agreement.sh [FOLDER]
# Fetches 250 rated passages of separated voices (Bereuter and others, doi 10.5281/zenodo.15911723) and Seabass into FOLDER (default:
# target/listener-agreement) and uses what an earlier run left there. The licence file in that archive is CC BY-NC-SA 4.0: for
# non-commercial use, and nothing of it is in this repository. Run by hand. Needs Linux x86-64, a Rust toolchain, curl and tar.
set -eu
DATA_URL=https://zenodo.org/api/records/15911723/files/gensvs_eval_data.zip/content
DATA_MD5=3790b0f47f56eae10fc9604b3f7a1011

[ $# -le 1 ] || { echo "usage: $0 [FOLDER]" >&2; exit 2; }
cd "$(dirname "$0")/.."
mkdir -p "${1:-target/listener-agreement}"
files=$(cd "${1:-target/listener-agreement}" && pwd)

fetch() {
    [ ! -e "$files/data-done" ] || return 0
    curl -fsSL --retry 3 -o "$files/data.zip" "$DATA_URL"
    echo "$DATA_MD5  $files/data.zip" | md5sum -c - >&2
    touch "$files/data-done"
}
fetch &
f=$!
sh scripts/install-seabass.sh "$files" &
s=$!
cargo build --release --locked -p audioproof --features visqol
wait "$f"
wait "$s"
exec "$files/venv/bin/python" -I scripts/listener_agreement.py "$files" "${CARGO_TARGET_DIR:-target}/release/audioproof"
