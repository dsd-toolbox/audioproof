#!/bin/sh
# Checks the built audioproof image: sh containers/audioproof/check-image.sh ENGINE IMAGE VERSION RELEASE_PROGRAM GOOD_FLAC
# ENGINE is docker or podman. The program runs in the image as its own user, without a network and with a read-only root.
set -eu
[ $# -eq 5 ] || { echo "usage: $0 ENGINE IMAGE VERSION RELEASE_PROGRAM GOOD_FLAC" >&2; exit 2; }
engine=$1 image=$2 version=$3 program=$4 good=$5
run() { "$engine" run --rm --network none --read-only --tmpfs /tmp --cap-drop ALL "$@"; }

# the same program as in the release file
id=$("$engine" create "$image")
"$engine" cp "$id:/usr/local/bin/audioproof" image-audioproof
"$engine" rm "$id" > /dev/null
[ "$(sha256sum < image-audioproof)" = "$(sha256sum < "$program")" ] || { echo "the program in the image differs from the release file" >&2; exit 1; }
rm -f image-audioproof

# not root, the labels, the licence texts
[ "$("$engine" image inspect --format '{{.Config.User}}' "$image")" = 65534:65534 ] || { echo "the image runs as root" >&2; exit 1; }
for label in source licenses version revision; do
    [ -n "$("$engine" image inspect --format "{{index .Config.Labels \"org.opencontainers.image.$label\"}}" "$image")" ] || { echo "label $label is missing" >&2; exit 1; }
done
[ "$("$engine" image inspect --format '{{index .Config.Labels "org.opencontainers.image.version"}}' "$image")" = "$version" ] || { echo "label version is not $version" >&2; exit 1; }
[ "$(run "$image" --version)" = "audioproof $version" ] || { echo "--version is not $version" >&2; exit 1; }

# a good file is decoded; a broken one is refused with a message and status 1, not a crash
dir=$(mktemp -d)
cp "$good" "$dir/good.flac"
head -c 30 "$good" > "$dir/broken.flac"
chmod -R a+rX "$dir"
run -v "$dir:/data:ro,z" "$image" flac-decode /data/good.flac /tmp/good.wav
status=0
run -v "$dir:/data:ro,z" "$image" flac-decode /data/broken.flac /tmp/broken.wav 2> "$dir/err" || status=$?
[ "$status" = 1 ] || { echo "the broken file ended with status $status, 1 is expected" >&2; cat "$dir/err" >&2; exit 1; }
grep -q '^audioproof: ' "$dir/err" || { echo "no message for the broken file" >&2; cat "$dir/err" >&2; exit 1; }
! grep -q panicked "$dir/err" || { echo "the broken file made it panic" >&2; exit 1; }
rm -rf "$dir"
echo "image ok: audioproof $version, same program as the release file, good file decoded, broken file refused"
