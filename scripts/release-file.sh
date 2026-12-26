#!/bin/sh
# Builds a release file the way release.yml does, so that anybody can build it again and compare the sums (docs/release.md).
#   sh scripts/release-file.sh test          the whole test suite, with the flags of the release build
#   sh scripts/release-file.sh build         the program only: target/release/audioproof
#   sh scripts/release-file.sh pack [DIR]    build, and write the archive and its software bill of materials to DIR (default: dist)
# `pack` needs Python 3, and git or SOURCE_DATE_EPOCH for the time of the commit.
# The flags take the folder of the cargo registry, which has the user's name in it, out of the program.
set -eu
cd "$(dirname "$0")/.."
mode=${1:-}
out=${2:-dist}

registry=${CARGO_HOME:-$HOME/.cargo}/registry/src
target=$(rustc -vV | sed -n 's/^host: //p')
case $target in
  *windows*) registry=$(cygpath -w "$registry") python=python exe=.exe ;;
  *) python=python3 exe= ;;
esac
# cargo's own form of RUSTFLAGS, one flag here: a folder with a space in its name does not split it
unset RUSTFLAGS
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$registry=cargo-registry"

case $mode in
  test)
    rustc --version
    exec cargo test --release --workspace --locked --no-fail-fast ;;
  build | pack) ;;
  *) echo "usage: $0 test | build | pack [DIR]" >&2; exit 2 ;;
esac

cargo build --release --locked -p audioproof
program=${CARGO_TARGET_DIR:-target}/release/audioproof$exe
[ -f "$program" ] || { echo "error: there is no $program" >&2; exit 1; }
if grep -aqF -e "$registry" "$program"; then
  echo "error: $registry is still in the program" >&2; exit 1
fi
[ "$mode" = pack ] || exit 0

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
name=audioproof-$version-$target
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "${work:?}"' EXIT
mkdir "$work/$name"
cp README.md CHANGELOG.md LICENSE-MIT LICENSE-APACHE NOTICE "$program" "$work/$name/"
"$python" -I scripts/third_party_licenses.py > "$work/$name/THIRD-PARTY-LICENSES"
"$python" -I scripts/sbom.py "$program" > "$out/$name.cdx.json"
"$work/$name/audioproof$exe" --version

case $target in
  *windows*)
    rm -f "$out/$name.zip"
    zip=$(cygpath -w "$(cd "$out" && pwd)/$name.zip")
    (cd "$work" && 7z a -tzip "$zip" "$name" > /dev/null) ;;
  *)
    # every file gets the time of the commit, one owner and fixed rights, in a fixed order
    time=${SOURCE_DATE_EPOCH:-$(git -c safe.directory="$PWD" log -1 --format=%ct)}
    tar -C "$work" --format=gnu --sort=name --mtime="@$time" --owner=0 --group=0 --numeric-owner \
      --mode=u+rwX,go+rX,go-w -cf "$work/file.tar" "$name"
    gzip -9n < "$work/file.tar" > "$out/$name.tar.gz" ;;
esac
