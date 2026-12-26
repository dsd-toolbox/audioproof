#!/bin/sh
# Are the release files the same when somebody else builds them? Builds a copy of this commit in another folder, with another home
# folder and cargo registry, and compares the bytes. Linux only.
#   sh scripts/repeat-release-file.sh        with the program in target/release, after `release-file.sh build`
#   sh scripts/repeat-release-file.sh DIR    with the files in DIR, after `release-file.sh pack DIR`
set -eu
cd "$(dirname "$0")/.."
git() { command git -c safe.directory="$PWD" "$@"; }
work=$(mktemp -d)
trap 'rm -rf "${work:?}"' EXIT
copy="$work/a/deeper/folder"
mkdir -p "$work/another home" "$copy"
git archive HEAD | tar -x -C "$copy"
SOURCE_DATE_EPOCH=$(git log -1 --format=%ct)
# rustup, where there is one, keeps its compilers in the first home folder
RUSTUP_HOME=${RUSTUP_HOME:-$HOME/.rustup}
export SOURCE_DATE_EPOCH RUSTUP_HOME

again() (
  unset CARGO_TARGET_DIR
  export HOME="$work/another home" CARGO_HOME="$work/another home/.cargo"
  sh "$copy/scripts/release-file.sh" "$@"
)
same() { # FIRST SECOND
  sha256sum "$1" "$2"
  [ "$(sha256sum < "$1")" = "$(sha256sum < "$2")" ] || { echo "error: ${1##*/} is not the same when it is built again" >&2; exit 1; }
  echo "the same bytes: ${1##*/}"
}

if [ $# -eq 0 ]; then
  again build
  same "${CARGO_TARGET_DIR:-target}/release/audioproof" "$copy/target/release/audioproof"
else
  again pack "$work/second"
  for file in "$work"/second/*; do same "$1/${file##*/}" "$file"; done
fi
