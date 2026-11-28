#!/bin/sh
# Draws the app icon from icon.svg into app/assets: icon-1024.png (the Mac build makes its .icns from it) and
# icon-256.png (the window's icon), and icon-16.png / icon-32.png from icon-small.svg; and windows/app.ico. Needs a Mac (AppKit draws the SVG); same tool as Herb's Cash Flow.
#   icon/make.sh
set -eu
cd "$(dirname "$0")"
OUT=../app/assets
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
swiftc -O -o "$TMP/render" render.swift
"$TMP/render" icon.svg "$OUT/icon-1024.png" 1024 >/dev/null
"$TMP/render" icon.svg "$OUT/icon-256.png" 256 >/dev/null
# 16 and 32 px come from the simpler drawing (macOS uses them in lists and the menu bar).
"$TMP/render" icon-small.svg "$OUT/icon-16.png" 16 >/dev/null
"$TMP/render" icon-small.svg "$OUT/icon-32.png" 32 >/dev/null
# Windows' .ico: 16, 24 and 32 px from the simpler drawing, 48, 64 and 256 px from the full one.
for size in 24 48 64; do
    src=icon.svg; [ "$size" -le 32 ] && src=icon-small.svg
    "$TMP/render" "$src" "$TMP/icon-$size.png" "$size" >/dev/null
done
python3 ico.py ../windows/app.ico "$OUT/icon-16.png" "$TMP/icon-24.png" "$OUT/icon-32.png" "$TMP/icon-48.png" "$TMP/icon-64.png" "$OUT/icon-256.png"
echo "Icons written."
