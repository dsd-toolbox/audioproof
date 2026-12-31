#!/bin/sh
# The scores of `audioproof listener` beside those that Google and AudioLabs publish for their own test files (docs/known-answers.md):
#   sh scripts/listener-scores.sh [FOLDER]
# Fetches the sound files, and Seabass for the 2f model, into FOLDER (default: target/listener-scores) and uses what an earlier run
# left there. Everything is fetched in a fixed version. Needs Linux x86-64, a Rust toolchain, git, curl and tar. Status 1: a score is
# further from the published one than its limit.
set -eu
VISQOL=a1598b143e73441b19d7ca054f55cd8f920565bf
UV_VERSION=0.14.0
UV_SHA256=5ef099434875a9c9178db4c6d058b829f9b0619aaf9258ee38dec848acc216b9
SASSEC_URL=https://www.audiolabs-erlangen.de/content/resources/00_2019-WASPAA-SEBASS/SASSEC.zip
SASSEC_SHA256=775de730c19f325043748a87db518d4385433238a5d5a9fd3b017efbc957d865

[ $# -le 1 ] || { echo "usage: $0 [FOLDER]" >&2; exit 2; }
cd "$(dirname "$0")/.."
mkdir -p "${1:-target/listener-scores}"
files=$(cd "${1:-target/listener-scores}" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

google() { # only the two folders that are used; git checks the content by its hash
    [ ! -e "$files/visqol/done" ] || return 0
    rm -rf "$files/visqol"
    git init -q "$files/visqol"
    git -C "$files/visqol" fetch -q --depth 1 --filter=blob:none https://github.com/google/visqol "$VISQOL"
    git -C "$files/visqol" -c remote.origin.url=https://github.com/google/visqol -c remote.origin.promisor=true \
        checkout -q "$VISQOL" -- testdata/conformance_testdata_subset testdata/short_duration/5_second
    touch "$files/visqol/done"
}
audiolabs() {
    [ ! -e "$files/2f/done" ] || return 0
    rm -rf "$files/2f"
    mkdir -p "$files/2f"
    curl -fsSL --retry 3 -o "$work/sassec.zip" "$SASSEC_URL"
    echo "$SASSEC_SHA256  $work/sassec.zip" | sha256sum -c - >&2
    curl -fsSL --retry 3 -o "$work/uv.tar.gz" \
        "https://github.com/astral-sh/uv/releases/download/$UV_VERSION/uv-x86_64-unknown-linux-gnu.tar.gz"
    echo "$UV_SHA256  $work/uv.tar.gz" | sha256sum -c - >&2
    tar xzf "$work/uv.tar.gz" -C "$work"
    uv=$work/uv-x86_64-unknown-linux-gnu/uv
    export UV_CACHE_DIR="$work/cache" UV_PYTHON_INSTALL_DIR="$files/2f/python"
    "$uv" venv -q -p 3.13 "$files/2f/venv"
    # the packages Seabass asks for, as they were on this day. runez needs pkg_resources, which newer setuptools do not have
    "$uv" pip install -q -p "$files/2f/venv" --exclude-newer 2026-12-31 seabass-2f==0.1.0 'setuptools<81'
    "$files/2f/venv/bin/python" -I -m zipfile -e "$work/sassec.zip" "$files/2f"
    touch "$files/2f/done"
}
google &
g=$!
audiolabs &
a=$!
cargo build --release --locked -p audioproof --features visqol
wait "$g"
wait "$a"

program=${CARGO_TARGET_DIR:-target}/release/audioproof
c=$files/visqol/testdata/conformance_testdata_subset
s=$files/visqol/testdata/short_duration/5_second
v=$files/2f/SASSEC/Signals
missed=0
# KIND PUBLISHED LIMIT ORIGINAL CHANGED. The published scores: src/include/conformance.h of ViSQOL v3.3.3, and ReferenceNumbers.csv of
# AudioLabs. Seabass itself is up to 0.72 away from the latter.
cat >"$work/list" <<E2
visqol 1.38888 0.001 $c/strauss48_stereo.wav $c/strauss48_stereo_lp35.wav
visqol 2.25017 0.001 $c/steely48_stereo.wav $c/steely48_stereo_lp7.wav
visqol 4.68229 0.001 $c/sopr48_stereo.wav $c/sopr48_stereo_256kbps_aac.wav
visqol 4.46514 0.001 $c/ravel48_stereo.wav $c/ravel48_stereo_128kbps_opus.wav
visqol 4.68429 0.001 $c/moonlight48_stereo.wav $c/moonlight48_stereo_128kbps_aac.wav
visqol 4.22375 0.001 $c/harpsichord48_stereo.wav $c/harpsichord48_stereo_96kbps_mp3.wav
visqol 4.34972 0.001 $c/guitar48_stereo.wav $c/guitar48_stereo_64kbps_aac.wav
visqol 4.33245 0.001 $c/glock48_stereo.wav $c/glock48_stereo_48kbps_aac.wav
visqol 2.34687 0.001 $c/contrabassoon48_stereo.wav $c/contrabassoon48_stereo_24kbps_aac.wav
visqol 4.73210 0.001 $c/castanets48_stereo.wav $c/castanets48_stereo.wav
visqol 4.31451 0.001 $c/guitar48_stereo.wav $s/guitar48_stereo_5_sec.wav
visqol 4.55079 0.001 $s/guitar48_stereo_5_sec.wav $c/guitar48_stereo.wav
two_f 100.000 0.001 $v/orig/female_inst_sim_1.wav $v/orig/female_inst_sim_1.wav
two_f 50.885 0.5 $v/orig/female_inst_sim_1.wav $v/Algo1/female_inst_sim_1.wav
two_f 29.717 0.5 $v/orig/female_inst_sim_1.wav $v/Algo10/female_inst_sim_1.wav
two_f 50.313 0.5 $v/orig/wdrums_inst_sim_1.wav $v/SAOC/wdrums_inst_sim_1.wav
E2
# Seabass translates itself for a minute at every start, so those run side by side
n=0
while read -r kind _ _ original changed; do
    n=$((n + 1))
    if [ "$kind" = two_f ]; then
        "$program" listener "$original" "$changed" --json "$work/$n.json" --seabass "$files/2f/venv/bin/seabass" >"$work/$n.txt" 2>&1 &
    else
        "$program" listener "$original" "$changed" --json "$work/$n.json" >"$work/$n.txt" 2>&1 || :
    fi
done <"$work/list"
wait
n=0
echo "| Model | Changed sound | Published | audioproof | Difference | Limit |"
echo "|---|---|---|---|---|---|"
while read -r kind published limit _ changed; do
    n=$((n + 1))
    "$files/2f/venv/bin/python" -I - "$work/$n.json" "$kind" "$published" "$limit" "$changed" <<'E2' || { missed=1; cat "$work/$n.txt"; }
import json, sys
from pathlib import Path
path, kind, published, limit, changed = sys.argv[1:]
got = json.loads(Path(path).read_text())["sounds"][0][kind]
score = got.get("score", float("nan"))
off = score - float(published)
name = {"visqol": "ViSQOL", "two_f": "2f"}[kind]
print(f"| {name} | {'/'.join(Path(changed).parts[-2:])} | {published} | {score:.5f} | {off:+.5f} | {limit} |")
sys.exit(not abs(off) <= float(limit))
E2
done <"$work/list"
exit "$missed"
