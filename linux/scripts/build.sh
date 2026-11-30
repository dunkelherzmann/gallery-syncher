#!/bin/sh
# Builds Gallery Syncher for Linux as a Flatpak. Run on Linux from anywhere in the repo.
#   linux/scripts/build.sh            builds it into linux/build and checks it starts
#   linux/scripts/build.sh --install  installs it for this user (flatpak run org.gallerysyncher.app), unless it is
#                                     running
#   linux/scripts/build.sh --bundle   also writes dist/Gallery-Syncher-<version>-Linux.flatpak, the release file
# Needs Flathub's org.flatpak.Builder, the freedesktop 25.08 runtime and SDK and its Rust extension; what is
# missing is installed for this user on the first run.
set -eu
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
ID=org.gallerysyncher.app
# The app's version, for About (core/build.rs reads it; the Flatpak build has no git history).
sh "$ROOT/scripts/version.sh" > "$ROOT/version.txt"
cd "$ROOT/linux"
for ref in org.flatpak.Builder org.freedesktop.Platform//25.08 org.freedesktop.Sdk//25.08 org.freedesktop.Sdk.Extension.rust-stable//25.08; do
    flatpak info --user "$ref" >/dev/null 2>&1 || flatpak info "$ref" >/dev/null 2>&1 || flatpak install --user -y --noninteractive flathub "$ref"
done
STATE="$ROOT/linux/.flatpak-builder"
builder() { flatpak run org.flatpak.Builder --state-dir="$STATE" --disable-rofiles-fuse "$@"; }
if [ "${1:-}" = "--bundle" ]; then
    VERSION="$(cat "$ROOT/version.txt")"
    OUT="$ROOT/dist/Gallery-Syncher-$VERSION-Linux.flatpak"
    mkdir -p "$ROOT/dist"
    rm -rf "$ROOT/linux/repo"
    builder --force-clean --repo="$ROOT/linux/repo" build "$ID.yml"
    # The bundle names Flathub, so installing it also fetches the freedesktop runtime when it is missing.
    flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo "$ROOT/linux/repo" "$OUT" "$ID"
    printf 'Built %s\n' "$OUT"
elif [ "${1:-}" = "--install" ]; then
    # Never over a running copy: the gate's pattern can't match this script's own command line.
    if pgrep -f '[b]wrap.*org.gallerysyncher.app' >/dev/null || pgrep -f '^/app/bin/[g]allery-syncher' >/dev/null; then
        echo "Gallery Syncher is running; quit it and run this again to install." >&2
        exit 1
    fi
    builder --user --install --force-clean build "$ID.yml"
    flatpak run --command=gallery-syncher "$ID" help | head -1
    printf 'Installed %s (%s)\n' "$ID" "$(cat "$ROOT/version.txt")"
else
    builder --force-clean build "$ID.yml"
    # The built program answers `help` (run as it was built: `flatpak-builder --run` needs FUSE, which fails here).
    out="$("$ROOT/linux/build/files/bin/gallery-syncher" help 2>&1 || true)"
    printf '%s\n' "$out" | head -1
    printf '%s\n' "$out" | grep -q 'Gallery Syncher moves photos' || { echo "build.sh: the built program didn't start" >&2; exit 1; }
    printf 'Built linux/build (%s)\n' "$(cat "$ROOT/version.txt")"
fi
