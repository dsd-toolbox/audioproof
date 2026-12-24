#!/bin/sh
# Builds the reference FLAC programs and unpacks the conformance corpus, both pinned by hash:
#   sh containers/audio-verify/build-reference.sh PREFIX
# writes PREFIX/flac and PREFIX/corpus/flac-test-files. The Containerfile runs this script with PREFIX=/out;
# it runs the same way without a container (needs gcc, make, curl, tar, gzip, xz, find and xargs).
# The programs are built with the project's own build system and only run, never linked or copied from.
set -eu
FLAC_VERSION=1.5.0
FLAC_SHA256=f2c1c76592a82ffff8413ba3c4a1299b6c7ab06c734dee03fd88630485c2b920
CORPUS_COMMIT=aa7b0c6cf32994c106ae517a08134c28a96ff5b2
CORPUS_SHA256=36de2310155b4084011fbd56f24603dfef91a26c5433e3f92bd21995b45089c3

[ $# -eq 1 ] || { echo "usage: $0 PREFIX" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1"
prefix=$(cd "$1" && pwd)
corpus=$prefix/corpus/flac-test-files
if [ -e "$prefix/flac" ] || [ -e "$prefix/corpus" ]; then
    echo "$prefix already has flac or corpus; give an empty folder" >&2
    exit 2
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

fetch() { # URL SHA256 FILE
    curl -fsSL --retry 3 -o "$3" "$1"
    echo "$2  $3" | sha256sum -c -
}
fetch "https://github.com/xiph/flac/releases/download/$FLAC_VERSION/flac-$FLAC_VERSION.tar.xz" \
    "$FLAC_SHA256" "$work/flac.tar.xz"
fetch "https://github.com/ietf-wg-cellar/flac-test-files/archive/$CORPUS_COMMIT.tar.gz" \
    "$CORPUS_SHA256" "$work/corpus.tar.gz"

# The corpus first: it is quick, and a wrong file or licence stops the build here.
mkdir -p "$corpus"
tar xzf "$work/corpus.tar.gz" -C "$corpus" --strip-components=1
sh "$here/check-corpus.sh" "$corpus"
echo "$CORPUS_COMMIT" > "$prefix/corpus/SOURCE_COMMIT"

mkdir "$work/flac"
tar xJf "$work/flac.tar.xz" -C "$work/flac" --strip-components=1
cd "$work/flac"
./configure --quiet --prefix="$prefix/flac" --disable-shared --enable-static --disable-ogg \
    --disable-doxygen-docs --disable-examples --disable-cpplibs
# Only the library and the two programs; the project's test programs are not needed.
for part in libFLAC share flac metaflac; do make -s -j"$(nproc)" -C "src/$part"; done
make -s -C src/flac install
make -s -C src/metaflac install
install -D -m 0644 COPYING.GPL "$prefix/flac/share/licenses/COPYING.GPL"
install -D -m 0644 COPYING.Xiph "$prefix/flac/share/licenses/COPYING.Xiph"
# The programs are GPL: who gets them gets their source with them.
install -D -m 0644 "$work/flac.tar.xz" "$prefix/flac/share/source/flac-$FLAC_VERSION.tar.xz"

# The result has to work: the right version, and every file of the common subset decodes without an error.
# A warning is not an error: some files leave out the number of samples on purpose.
"$prefix/flac/bin/flac" --version | grep -qx "flac $FLAC_VERSION"
find "$corpus/subset" -name '*.flac' -print0 |
    xargs -0 -n 4 -P "$(nproc)" "$prefix/flac/bin/flac" --silent --test
echo "flac $FLAC_VERSION built; $(find "$corpus/subset" -name '*.flac' | wc -l) subset files decode"
