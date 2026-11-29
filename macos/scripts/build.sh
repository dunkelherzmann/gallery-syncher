#!/bin/sh
# Builds "Gallery Syncher.app" for this Mac into dist/: the program, its icon and its Info.plist, signed ad hoc.
# Uses only cargo and what ships with macOS (sips, iconutil, codesign).
#
#   macos/scripts/build.sh [--install | --zip]
#
# --zip also writes dist/Gallery-Syncher-<version>-macOS.zip, the release file.
set -eu
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"
VERSION="$(scripts/version.sh)"
APP="$ROOT/dist/Gallery Syncher.app"

cargo build --release -p gallery-syncher
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/gallery-syncher "$APP/Contents/MacOS/gallery-syncher"
sed "s/VERSION/$VERSION/g" macos/Info.plist >"$APP/Contents/Info.plist"

# The icon in every size macOS asks for, from the one large picture.
SET="$(mktemp -d)/AppIcon.iconset"
mkdir -p "$SET"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" app/assets/icon-1024.png --out "$SET/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" app/assets/icon-1024.png --out "$SET/icon_${size}x${size}@2x.png" >/dev/null
done
# The two smallest sizes from the simpler drawing, which stays readable there (icon/icon-small.svg).
cp app/assets/icon-16.png "$SET/icon_16x16.png"
cp app/assets/icon-32.png "$SET/icon_16x16@2x.png"
cp app/assets/icon-32.png "$SET/icon_32x32.png"
iconutil -c icns "$SET" -o "$APP/Contents/Resources/AppIcon.icns"
rm -rf "$(dirname "$SET")"

# Signed with no identity: enough for this Mac to run it; another Mac asks once (right-click, Open).
codesign --force --sign - "$APP" >/dev/null 2>&1

if [ "${1:-}" = "--zip" ]; then
    ZIP="$ROOT/dist/Gallery-Syncher-$VERSION-macOS.zip"
    rm -f "$ZIP"
    ditto -c -k --norsrc --noextattr --keepParent "$APP" "$ZIP"
    echo "$ZIP"
    exit 0
fi

# --install puts it in /Applications, unless the app is running there.
if [ "${1:-}" = "--install" ]; then
    if pgrep -f "/Applications/Gallery Syncher.app/" >/dev/null; then
        echo "Gallery Syncher is running; quit it and run this again to install." >&2
        exit 1
    fi
    rm -rf "/Applications/Gallery Syncher.app"
    cp -R "$APP" /Applications/
    echo "/Applications/Gallery Syncher.app"
    exit 0
fi
echo "$APP"
