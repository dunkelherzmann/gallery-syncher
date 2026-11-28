#!/bin/sh
# Draws the app icon from icon.svg into app/assets: icon-1024.png (the Mac build makes its .icns from it) and
# icon-256.png (the window's icon). Needs a Mac (AppKit draws the SVG); same tool as Herb's Cash Flow.
#   icon/make.sh
set -eu
cd "$(dirname "$0")"
OUT=../app/assets
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
swiftc -O -o "$TMP/render" render.swift
"$TMP/render" icon.svg "$OUT/icon-1024.png" 1024 >/dev/null
"$TMP/render" icon.svg "$OUT/icon-256.png" 256 >/dev/null
echo "Icons written."
