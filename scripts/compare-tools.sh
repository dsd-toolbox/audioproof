#!/bin/sh
# The same files read by audioproof, SoX and ffmpeg; prints every difference (docs/tool-comparison.md):
#   sh scripts/compare-tools.sh [FOLDER]
# Builds SoX and ffmpeg from the source archives named below, checked by hash, into FOLDER (default: target/compare-tools) and
# uses what an earlier run built there. Needs a Rust toolchain, a C compiler, make, curl, tar, bzip2 and xz. Both are only run
# as programs, never linked or copied from.
set -eu
SOX_VERSION=14.4.2
SOX_SHA256=81a6956d4330e75b5827316e44ae381e6f1e8928003c6aa45896da9041ea149c
FFMPEG_VERSION=8.1.4
FFMPEG_SHA256=8155bdaf6640bfcec206d543a152832d1737a225eb64edf7d9e4f912f0f04bac

[ $# -le 1 ] || { echo "usage: $0 [FOLDER]" >&2; exit 2; }
cd "$(dirname "$0")/.."
mkdir -p "${1:-target/compare-tools}"
tools=$(cd "${1:-target/compare-tools}" && pwd)
sox=$tools/sox-$SOX_VERSION/bin/sox
ffmpeg=$tools/ffmpeg-$FFMPEG_VERSION/bin/ffmpeg
jobs=$(getconf _NPROCESSORS_ONLN)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

fetch() { # URL SHA256 FILE
    curl -fsSL --retry 3 -o "$3" "$1"
    if command -v sha256sum >/dev/null; then echo "$2  $3" | sha256sum -c - >&2; else echo "$2  $3" | shasum -a 256 -c - >&2; fi
}
quietly() { # the output of a build only when it fails
    "$@" >"$work/log" 2>&1 || { tail -40 "$work/log" >&2; exit 1; }
}

if [ ! -x "$sox" ]; then
    fetch "https://downloads.sourceforge.net/project/sox/sox/$SOX_VERSION/sox-$SOX_VERSION.tar.bz2" "$SOX_SHA256" "$work/sox.tar.bz2"
    tar xjf "$work/sox.tar.bz2" -C "$work"
    # code of 2015: a newer C standard makes errors of what were warnings then. WAV is built in, so no other library is needed
    (cd "$work/sox-$SOX_VERSION" &&
        quietly ./configure --prefix="$tools/sox-$SOX_VERSION" --disable-shared --enable-static --disable-openmp \
            --without-magic --without-png --without-ladspa --without-mad --without-id3tag --without-lame --without-twolame \
            CFLAGS="-O2 -std=gnu89 -w" &&
        quietly make -s -j"$jobs" && quietly make -s install)
fi
# a program from an earlier run may lack a filter that was added to the list below
if ! { [ -x "$ffmpeg" ] && "$ffmpeg" -hide_banner -filters | grep -q " pan "; }; then
    fetch "https://ffmpeg.org/releases/ffmpeg-$FFMPEG_VERSION.tar.xz" "$FFMPEG_SHA256" "$work/ffmpeg.tar.xz"
    tar xJf "$work/ffmpeg.tar.xz" -C "$work"
    # only the parts the comparison uses
    (cd "$work/ffmpeg-$FFMPEG_VERSION" &&
        quietly ./configure --prefix="$tools/ffmpeg-$FFMPEG_VERSION" --disable-everything --disable-autodetect --disable-doc \
            --disable-network --disable-x86asm --disable-ffprobe --enable-protocol=file --enable-demuxer=wav \
            --enable-decoder=pcm_f64le --enable-encoder=pcm_f64le --enable-muxer=null \
            --enable-filter=aformat,ametadata,anull,aresample,astats,asubcut,atrim,bandreject,ebur128,firequalizer,pan &&
        quietly make -s -j"$jobs" && quietly make -s install)
fi

cargo build --release --locked -p audioproof --example compare_tools
"${CARGO_TARGET_DIR:-target}/release/examples/compare_tools" "$sox" "$ffmpeg"
