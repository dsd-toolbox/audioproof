#!/bin/sh
# Checks a built audio-verify image: sh containers/audio-verify/check-image.sh ENGINE IMAGE
# ENGINE is docker or podman. Everything runs in the image as its own user, without a network.
set -eu
[ $# -eq 2 ] || { echo "usage: $0 ENGINE IMAGE" >&2; exit 2; }
version=$("$1" run --rm --network none "$2" --version)
echo "$version"
[ "$version" = "flac 1.5.0" ] || { echo "not flac 1.5.0" >&2; exit 1; }
# The single quotes are meant: the variables belong to the shell in the image.
# shellcheck disable=SC2016
"$1" run --rm --network none --entrypoint /bin/sh "$2" -euc '
    metaflac --version
    set -- "$AUDIO_VERIFY_CORPUS"/subset/*.flac
    [ $# -eq 64 ] || { echo "$# common files, 64 are expected" >&2; exit 1; }
    flac --silent --test "$@"
    # the licences ask for these: the texts, and the source of the GPL programs
    licences=/opt/flac/share/licenses
    test -s "$licences/COPYING.GPL"; test -s "$licences/COPYING.Xiph"; test -s "$AUDIO_VERIFY_CORPUS/LICENSE.txt"
    test -s /opt/flac/share/source/flac-1.5.0.tar.xz
    echo "$# common files decode; licence texts and source are there"'
