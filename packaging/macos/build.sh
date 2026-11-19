#!/usr/bin/env bash
# Run on macOS (Apple Silicon or Intel) with Xcode Command Line Tools installed.
# Output: dist/macos/提醒助手.app and dist/macos/提醒助手-<version>-macos.dmg
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

APP_NAME="提醒助手"
VERSION="$(sed -nE 's/^version = "(.*)"/\1/p' Cargo.toml | head -1)"
BUNDLE="$ROOT/dist/macos/$APP_NAME.app"

cargo build --release

rm -rf "$BUNDLE"
mkdir -p "$BUNDLE/Contents/MacOS" "$BUNDLE/Contents/Resources"
cp "$ROOT/target/release/$APP_NAME" "$BUNDLE/Contents/MacOS/DeskReminder"
cp "$ROOT/packaging/macos/AppIcon.icns" "$BUNDLE/Contents/Resources/AppIcon.icns"
sed "s/__VERSION__/$VERSION/g" "$ROOT/packaging/macos/Info.plist" > "$BUNDLE/Contents/Info.plist"

codesign --force --sign - "$BUNDLE/Contents/MacOS/DeskReminder"
codesign --force --sign - "$BUNDLE"

hdiutil create -volname "$APP_NAME" -srcfolder "$BUNDLE" -ov -format UDZO \
    "$ROOT/dist/macos/$APP_NAME-$VERSION-macos.dmg"

echo "Built:"
echo "  $BUNDLE"
echo "  $ROOT/dist/macos/$APP_NAME-$VERSION-macos.dmg"
