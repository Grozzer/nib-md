#!/bin/sh
# Build Nib.app and the .dmg around it.
#
#   make-app.sh VERSION NIB NIB_TERM OUTDIR
#
# NIB and NIB_TERM are the (universal) binaries. Writes OUTDIR/Nib.app and
# OUTDIR/nib-VERSION-macos.dmg. The app is signed ad hoc only (no Apple
# developer account), so macOS asks before opening it the first time.
set -eu

version=$1
nib=$2
term=$3
out=$4
here=$(cd "$(dirname "$0")" && pwd)

app="$out/Nib.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$nib" "$app/Contents/MacOS/nib"
# The terminal version travels inside the app:
#   /Applications/Nib.app/Contents/MacOS/nib-term
cp "$term" "$app/Contents/MacOS/nib-term"
cp "$here/../icons/nib.icns" "$app/Contents/Resources/nib.icns"
sed "s/@VERSION@/$version/g" "$here/Info.plist" > "$app/Contents/Info.plist"
codesign --force --deep --sign - "$app"

stage=$(mktemp -d)
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
hdiutil create -volname "Nib $version" -srcfolder "$stage" -ov -format UDZO \
    "$out/nib-$version-macos.dmg"
rm -rf "$stage"
