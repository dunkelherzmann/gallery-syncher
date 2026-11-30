# Gallery Syncher

Moves photos and videos, with their dates, places, descriptions, favourites and albums, between a folder on your
computer, an [Immich](https://immich.app) server, iCloud Photos, Google Photos and Google Drive. It runs on macOS, Linux and
Windows.

- **Any source to any destination** where a free route exists: a folder, Immich, iCloud Photos, Google Photos (through
  a Google Takeout export) or Apple's export of iCloud Photos, sent to a folder, Immich, iCloud Photos, Google Photos or Google Drive (a top-level Syncher folder, one
  sub-folder per album).
- **Uploads to Immich the way its phone apps do**: it signs in with the server's address, email and password, asks the
  server which files it already has, and sends only the rest. Live Photos stay paired.
- **Nothing is changed or deleted** where the files come from. Only the app's own temporary copies are removed.
- **Saved servers are kept in the app's own vault**, locked with a password you choose, not in the system keychain.
  Back Up and Restore move that data to another computer, still locked.
- **Automatic albums** for trips and events, named by a local AI model if you have one, or by Claude through the
  app's MCP server.
- A simple window that follows your system's light or dark mode: From and To at the top, a list of the files with
  their date and state, sorted as you like, and a picture of each file when the pointer rests on its row. Files and folders can be dropped on it.
- **A command line and an MCP server**, `gallery-syncher`, for scripts and AI assistants.

How it works is described in [SPECIFICATION.md](SPECIFICATION.md).

## Status

A testing app in early development (0.x). It works on all three systems, but not every route is finished. What's
done and what isn't is tracked in [enhancements.md](enhancements.md) and [bugs.md](bugs.md).

| From or to | macOS | Linux | Windows |
|---|---|---|---|
| A folder | both ways | both ways | both ways |
| Immich | both ways | both ways | both ways |
| iCloud Photos | both ways, through the Photos library | from Apple's export only | from Apple's export, or both ways through the iCloud for Windows folder |
| Google Photos | from a Takeout export; to Google Photos with your own Google client | same | same |
| Google Drive | to Drive, with your own Google client | same | same |

Sending to Google Photos or Google Drive needs a free Google Cloud project of your own, because Google lets an app sign in only with
a client its user has set up. [docs/google-cloud-setup.md](docs/google-cloud-setup.md) has every step.

## Installing

Prebuilt files for all three systems are on the [Releases](https://github.com/dunkelherzmann/gallery-syncher/releases)
page. They aren't signed by Apple or Microsoft, so each system asks once before opening them, as described below. Or
build it yourself (further down).

**macOS** (15 or later, Apple silicon): download `Gallery-Syncher-<version>-macOS.zip`, open it, and move
**Gallery Syncher** to Applications. The first time, right-click it and choose **Open**, then **Open** again. If macOS
still refuses, go to System Settings ▸ Privacy & Security and click **Open Anyway**, or run:

```sh
sudo xattr -cr "/Applications/Gallery Syncher.app"
```

**Linux** (Flatpak, x86_64): download `Gallery-Syncher-<version>-Linux.flatpak`, then run:

```sh
flatpak install --user Gallery-Syncher-<version>-Linux.flatpak
flatpak run org.gallerysyncher.app
```

This also installs the freedesktop runtime from Flathub if you don't have it yet. On GNOME, Keep on Top needs you to
log out and back in once after the first start.

**Windows** (10 or 11, 64-bit): the simplest way is the install script. Open PowerShell as administrator
(right-click Start ▸ **Terminal (Admin)**) and paste:

```powershell
irm https://github.com/dunkelherzmann/gallery-syncher/releases/latest/download/install-windows.ps1 | iex
```

It downloads the latest installer, checks it against the release's `SHA256SUMS.txt`, installs the app for all users
in Program Files and opens it. SmartScreen doesn't step in, because it only checks files a browser marked as
downloaded, and the script removes that mark. It changes no security setting. Run it again to update. Notes:

- **Administrator rights are needed.** If you start it without them, Windows asks.
- **Smart App Control** (Windows 11) blocks every unsigned program. If it's On, the script stops and says so. It
  doesn't turn it off for you.

Or download `Gallery-Syncher-<version>-Windows-Setup.exe` and open it. It installs the app for your account only,
with no administrator password. SmartScreen stops it the first time with "Windows protected your PC": click
**More info**, then **Run anyway**. Either way, Settings ▸ Apps removes it.

To use it without installing, download `Gallery-Syncher-<version>-Windows.zip` and extract it. It holds
`Gallery Syncher.exe` (the window) and `gallery-syncher.exe` (the command line).

## Command line and MCP server

```sh
gallery-syncher login https://photos.example.com --email you@example.com
gallery-syncher transfer --from ~/Pictures/Trip --to immich
gallery-syncher transfer --from takeout:takeout-001.zip,takeout-002.zip --to ~/Photos
gallery-syncher status
```

`gallery-syncher help` lists every command. Passwords never go on the command line: they come from a prompt or from
`GALLERY_SYNCHER_PASSWORD` (the vault) and `IMMICH_PASSWORD` (the server). Where it is:
`/Applications/Gallery Syncher.app/Contents/MacOS/gallery-syncher` on a Mac, `gallery-syncher.exe` beside the app on
Windows, and `flatpak run --command=gallery-syncher org.gallerysyncher.app` on Linux.

`gallery-syncher mcp` is an MCP server on standard input and output for automatic albums: an AI assistant can ask
it for suggested albums, then create or skip them. It needs the vault's password in `GALLERY_SYNCHER_PASSWORD`. In
Claude Code, for example:

```sh
claude mcp add gallery-syncher -e GALLERY_SYNCHER_PASSWORD=… -- "/Applications/Gallery Syncher.app/Contents/MacOS/gallery-syncher" mcp
```

Be aware that this keeps the password in plain text in the assistant's settings file. A better way is on the list in
[bugs.md](bugs.md).

## Building

Every version builds from this repository with Rust (rustup).

**macOS** (Apple silicon, the Xcode Command Line Tools):

```sh
macos/scripts/build.sh --install   # builds dist/Gallery Syncher.app and copies it to /Applications
scripts/check.sh                   # gitleaks, cargo audit, then tests and clippy on the Mac, Linux and Windows
```

**Linux** (a Flatpak; the script installs `org.flatpak.Builder` and the freedesktop 25.08 SDK for your account if
they are missing):

```sh
sh linux/scripts/build.sh --install   # then: flatpak run org.gallerysyncher.app
```

**Windows** (the Visual Studio Build Tools): `build.ps1` puts both programs in `dist\` and on the Desktop, and
`package.ps1` makes the installer and the zip from them (it needs Inno Setup 6: `winget install JRSoftware.InnoSetup`).

```powershell
powershell -ExecutionPolicy Bypass -File windows\scripts\build.ps1
powershell -ExecutionPolicy Bypass -File windows\scripts\package.ps1
```

## Privacy

The app connects only to the places you give it: your Immich servers, Google (when you sign in to it), and a local AI
model's address if you set one for album names. It has no update check, no analytics and no account of its own. Its
data (saved servers, what was sent, settings) stays in its data folder on your computer, and the server tokens and
Google sign-in in it are encrypted with your password.

## Support

Gallery Syncher is a testing app, shared publicly so others can benefit from it. It is provided as is: no support is
promised or given. What has been reported and what's done is tracked in the open: [bugs.md](bugs.md) and
[enhancements.md](enhancements.md).

## Licence

MIT: use it, change it, share it. See [LICENSE](LICENSE). By dunkelherzmann (github.com/dunkelherzmann).
