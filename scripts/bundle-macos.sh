#!/usr/bin/env bash
# Builds dist/Lega.app and dist/Lega-<version>-macos-<arch>.dmg.
# Requires: a Rust toolchain and the built-in macOS tools (sips, iconutil, codesign, hdiutil).
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
ARCH=$(uname -m)
DIST=dist
APP="$DIST/Lega.app"
DMG="$DIST/Lega-$VERSION-macos-$ARCH.dmg"
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

echo "==> Build release $VERSION ($ARCH)"
cargo build --release

echo "==> Assembling $APP"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/lega "$APP/Contents/MacOS/Lega"
sed "s/__VERSION__/$VERSION/g" packaging/macos/Info.plist > "$APP/Contents/Info.plist"

ICONSET="$WORK/AppIcon.iconset"
mkdir -p "$ICONSET"
for size in 16 32 128 256 512; do
    sips -z $size $size assets/icon-1024.png --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z $double $double assets/icon-1024.png --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"

# Apache-2.0 asks for the license and notice to travel with the binary.
cp LICENSE NOTICE "$APP/Contents/Resources/"

# Ad-hoc signature: enough for the app to run on Apple Silicon.
# Not notarized, so users must right-click > Open the first time.
codesign --force --deep --sign - "$APP"

echo "==> Creating $DMG"
mkdir -p "$WORK/dmg"
cp -R "$APP" "$WORK/dmg/"
ln -s /Applications "$WORK/dmg/Applications"
rm -f "$DMG"
hdiutil create -volname "Lega" -srcfolder "$WORK/dmg" -ov -format UDZO "$DMG" >/dev/null

echo "==> Done"
du -sh "$APP" "$DMG"
