#!/bin/sh
# Build the macOS installer package for the Mac it runs on:
#   dist/dsd-measure-VERSION-macos-ARCH.pkg (ARCH arm64 or x86-64), plus its .sha256.
# Needs, in dist/, the macOS wheel for this Mac (scripts/build-wheel.sh), and curl, tar, shasum, pkgbuild, pkgutil.
# The package puts a Python 3.13 (python-build-standalone), the locked dependencies and the wheel under
# /usr/local/lib/dsd-measure, a `dsd-measure` command in /usr/local/bin and dsd-measure.app in /Applications.
# The package is not signed or notarised (that is a separate release decision): the SHA-256 is published with it.
# Every download and dependency is checked against a SHA-256 value before use.
set -eu
cd "$(dirname "$0")/../.."
TAG=20261215
PBS=3.13.18+$TAG
case "$(uname -m)" in
  arm64)  arch=arm64;  triple=aarch64; sha=181427362c2020b901e316118aecf7f1c8960a5cba34981c597e2dde35b01793; tag=macosx_11_0_arm64 ;;
  x86_64) arch=x86-64; triple=x86_64;  sha=7acd7e68e2acfc14a3ef90b9b542083a098cd2a34372827cc3169482b7516391; tag=macosx_10_13_x86_64 ;;
  *) echo "build-pkg: unsupported machine $(uname -m)" >&2; exit 2 ;;
esac
set -- dist/dsd_measure-*-py3-none-$tag.whl
[ -f "$1" ] || { echo "build-pkg: no $tag wheel in dist/ (run scripts/build-wheel.sh first)" >&2; exit 2; }
wheel="$1"
version=$(basename "$wheel" | cut -d- -f2)
b=packaging/macos/build
rm -rf "$b"; mkdir -p "$b/root/usr/local/lib/dsd-measure" "$b/root/usr/local/bin" "$b/root/Applications"
curl -sSfL -o "$b/python.tar.gz" "https://github.com/astral-sh/python-build-standalone/releases/download/$TAG/cpython-$(echo "$PBS" | sed 's/+/%2B/')-$triple-apple-darwin-install_only.tar.gz"
echo "$sha  $b/python.tar.gz" | shasum -a 256 -c -
lib="$b/root/usr/local/lib/dsd-measure"
tar -xzf "$b/python.tar.gz" -C "$lib"
py="$lib/python/bin/python3"
"$py" -m pip install -q --disable-pip-version-check --no-compile --require-hashes --only-binary=:all: -r requirements.lock
"$py" -m pip install -q --disable-pip-version-check --no-compile --no-deps "$wheel"
cp packaging/macos/dsd-measure "$lib/dsd-measure"; chmod 755 "$lib/dsd-measure"
cp LICENSE-MIT LICENSE-APACHE NOTICE "$lib/"
printf '#!/bin/sh\nexec /usr/local/lib/dsd-measure/dsd-measure "$@"\n' > "$b/root/usr/local/bin/dsd-measure"
chmod 755 "$b/root/usr/local/bin/dsd-measure"
app="$b/root/Applications/dsd-measure.app/Contents"
mkdir -p "$app/MacOS"
sed "s/@VERSION@/$version/" packaging/macos/Info.plist > "$app/Info.plist"
cp packaging/macos/app-launcher "$app/MacOS/dsd-measure-ui"; chmod 755 "$app/MacOS/dsd-measure-ui"
# Check the staged tree before packing it: the prebuilt core must come from the wheel.
"$py" -I -c "from dsd_measure import encode; l = encode._build_lib(); assert '_prebuilt' in l.parts, l; print('core:', l)"
"$lib/dsd-measure" versions >/dev/null
# Check the command a user runs (/usr/local/bin/dsd-measure) from another directory: a copy of it, pointed at the staged tree.
cmdcheck=$(mktemp -d)
sed "s#/usr/local/lib/dsd-measure/#$PWD/$lib/#" "$b/root/usr/local/bin/dsd-measure" > "$cmdcheck/dsd-measure"
grep -q "$PWD/$lib/dsd-measure" "$cmdcheck/dsd-measure" || { echo "build-pkg: the command does not point at /usr/local/lib/dsd-measure" >&2; exit 1; }
(cd "$cmdcheck" && sh ./dsd-measure versions >/dev/null)
rm -rf "$cmdcheck"
out="dist/dsd-measure-$version-macos-$arch.pkg"
# pkgbuild marks an app "relocatable" by default: the installer then looks for another copy with the same bundle
# identifier (an old one in a user's folder, or the staged tree above) and installs over that one, so nothing appears
# in /Applications. Turn that off for every bundle, and read the finished package back to be sure (issue 393).
pkgbuild --analyze --root "$b/root" "$b/components.plist"
"$py" -I -c '
import plistlib, sys
with open(sys.argv[1], "rb") as f:
    bundles = plistlib.load(f)
if "Applications/dsd-measure.app" not in [c["RootRelativeBundlePath"] for c in bundles]:
    sys.exit("build-pkg: pkgbuild did not find dsd-measure.app in the staged tree")
for c in bundles:
    c["BundleIsRelocatable"] = False
with open(sys.argv[1], "wb") as f:
    plistlib.dump(bundles, f)
' "$b/components.plist"
pkgbuild --root "$b/root" --component-plist "$b/components.plist" --identifier org.dsd-toolbox.dsd-measure --version "$version" --install-location / "$out"
pkgutil --expand "$out" "$b/expanded"
"$py" -I -c '
import sys, xml.etree.ElementTree as ET
moved = [e.get("id") for e in ET.parse(sys.argv[1]).getroot().findall("relocate/bundle")]
if moved:
    sys.exit(f"build-pkg: the package still lets the installer move {moved}")
' "$b/expanded/PackageInfo"
(cd dist && shasum -a 256 "$(basename "$out")" > "$(basename "$out").sha256")
cat "$out.sha256"
