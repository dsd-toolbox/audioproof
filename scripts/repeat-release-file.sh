#!/bin/sh
# Is the release file the same when somebody else builds it? Builds it in a copy of this commit, in another folder and with another
# home folder and cargo registry, and compares with the files in DIR that `release-file.sh pack DIR` wrote. Linux only.
#   sh scripts/repeat-release-file.sh DIR
set -eu
cd "$(dirname "$0")/.."
[ $# -eq 1 ] || { echo "usage: $0 DIR" >&2; exit 2; }
first=$(cd "$1" && pwd)
work=$(mktemp -d)
trap 'rm -rf "${work:?}"' EXIT
mkdir -p "$work/another home" "$work/a/deeper/folder"
git -c safe.directory="$PWD" archive HEAD | tar -x -C "$work/a/deeper/folder"
time=$(git -c safe.directory="$PWD" log -1 --format=%ct)
# rustup, where there is one, keeps its compilers in the first home folder
export RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
(
  unset CARGO_TARGET_DIR
  export HOME="$work/another home" CARGO_HOME="$work/another home/.cargo" SOURCE_DATE_EPOCH="$time"
  sh "$work/a/deeper/folder/scripts/release-file.sh" pack "$work/second"
)
for file in "$work"/second/*; do
  name=${file##*/}
  sha256sum < "$first/$name"
  sha256sum < "$file"
  cmp "$first/$name" "$file" || { echo "error: $name differs" >&2; exit 1; }
  echo "the same bytes: $name"
done
