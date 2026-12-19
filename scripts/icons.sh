#!/bin/sh
set -eu
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
tauri icon ui/public/mark.svg --output "$dir"
mkdir -p src-tauri/icons
for icon in 32x32.png 128x128.png 128x128@2x.png icon.icns icon.png
do
    cp "$dir/$icon" "src-tauri/icons/$icon"
done
