#!/bin/bash
# Package an existing native build for this Mac only. No installation or distribution.
set -euo pipefail
bin="${1:?binary directory required}"
out="${2:?output directory required}"
root=$(cd "$(dirname "$0")/../.." && pwd -P)
mkdir -p "$out"
bundle="$out/PhotoCraft Studio.app"
mkdir "$bundle"
mac="$bundle/Contents/MacOS"
res="$bundle/Contents/Resources"
mkdir -p "$mac" "$res"
cp "$bin/photocraft" "$mac/PhotoCraft Studio"
cp "$bin/photocraft-cli" "$mac/photocraft-cli"
swiftc -O -module-cache-path "$out/modules" "$root/packaging/macos/PortraitMask.swift" -o "$mac/PortraitMask"
cp "$root/assets/app-icon/photocraft.icns" "$res/PhotoCraft.icns"
cp "$root"/{LICENSE-MIT,LICENSE-APACHE,NOTICE,ATTRIBUTION.md,README.ko-studio.md,easy-studio/studio.html} "$res/"
version=$(awk -F '"' '/^version = "/ {print $2;exit}' "$root/Cargo.toml")
revision=$(git -C "$root" rev-parse --short=10 HEAD)
sed -e "s/@SHORT_VERSION@/$version/g" -e "s/@VERSION@/$version-ko.3/g" \
    -e "s/@BUILD_SHA@/$revision-ko.3/g" \
    -e 's#<string>ai.storyteller.photocraft</string>#<string>local.photocraft.studio2</string>#' \
    "$root/packaging/macos/Info.plist.in" > "$bundle/Contents/Info.plist"
plutil -replace CFBundleVersion -string "24603" "$bundle/Contents/Info.plist"
for key in CFBundleDisplayName CFBundleName CFBundleExecutable; do
    plutil -replace "$key" -string 'PhotoCraft Studio' "$bundle/Contents/Info.plist"
done
plutil -insert LSEnvironment -dictionary "$bundle/Contents/Info.plist"
plutil -insert LSEnvironment.PHOTOCRAFT_CONFIG_DIR -string "$HOME/Library/Application Support/PhotoCraft Studio" "$bundle/Contents/Info.plist"
plutil -lint "$bundle/Contents/Info.plist"
printf 'APPL????' > "$bundle/Contents/PkgInfo"
for helper in photocraft-cli PortraitMask; do
    codesign --force --sign - --options runtime --identifier "local.photocraft.studio2.$helper" "$mac/$helper"
done
codesign --force --sign - --options runtime "$bundle"
codesign --verify --strict --deep --verbose=2 "$bundle"
