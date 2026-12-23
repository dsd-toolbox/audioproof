#!/bin/sh
# Licence and integrity check of the conformance corpus list, no download needed:
#   sh containers/audio-verify/check-corpus.sh [DIR]
# Without DIR it checks that corpus.sha256 is well formed and names only files under the three groups
# plus the licence and readme. With DIR (an unpacked corpus) it also verifies every hash and that no
# file is missing or extra. The corpus is CC0 1.0 (LICENSE.txt in the corpus).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
list=$here/corpus.sha256
test -s "$list"
bad=$(awk '{ $1=""; sub(/^ /,""); print }' "$list" \
    | grep -Ev '^(LICENSE\.txt|README\.txt|(subset|uncommon|faulty)/[^/]+)$' || true)
if [ -n "$bad" ]; then echo "unexpected paths in corpus.sha256:"; echo "$bad"; exit 1; fi
grep -q '  LICENSE.txt$' "$list"
if [ $# -ge 1 ]; then
    cd "$1"
    sha256sum -c --quiet "$list"
    [ "$(find . -type f | wc -l)" = "$(wc -l < "$list")" ] || { echo "file count differs"; exit 1; }
    grep -q 'CC0 1.0 Universal' LICENSE.txt
fi
echo "corpus list ok"
