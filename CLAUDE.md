# Gallery Syncher

Rust egui app moving photos and videos with metadata between a folder, Immich, iCloud Photos and Google Photos,
any source to any destination (SPECIFICATION section 3). Stage: mockups approved 2026-11-28 (renamed from Immich Syncher that day); building on the Mac. Test Immich server: Podman on the Linux worker, ~/immich-test. Spec `SPECIFICATION.md`; trackers
`enhancements.md`, `bugs.md`; survey evidence (untracked) in `.investigation/` (`survey/*.md`, Craft `survey.cany`
findings fnd_1–17).

## Mockups
- Drawn by `.investigation/design-refs/mock.py` (untracked): `python3 .investigation/design-refs/mock.py design`
  writes the SVGs; there is no rsvg here, so PNGs come from headless Edge at 2x:
  `"/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge" --headless=new --hide-scrollbars
  --force-device-scale-factor=2 --window-size=1100,720 --screenshot=$PWD/design/X.png file://$PWD/design/X.svg`.
- `design/layout.md` (parts, hover texts, shortcuts) and `design/references.md` (idea sources) go with them.

## Build state (branch `prototype`, local only)
- Done: `core/` (gs-core): `asset` (shared record), `immich` (client), `transfer` (engine: Source/Destination traits,
  3 workers, retries, Live pairs video-first), `folder` and `immich_route` (both directions), `xmp`, `state`,
  `vault`, `store` (data folder, vault-backed saved servers, back up/restore), `route` (places as text → sources and
  destinations, scan summary), `takeout_match` (our own Takeout JSON rules) and `takeout` (zip/tgz/folder source;
  a `.tgz` is read by one thread per archive, start to end, keeping up to 8 files aside). `app/src/cli.rs`: the
  command line (spec 5); `app/tests/cli.rs` runs the binary. `app/src/ui.rs` + `theme.rs`: the window (Folder,
  Google Takeout, Immich sources). `app/tests/window.rs`: kittest, snapshots in `app/tests/snapshots`
  (`UPDATE_SNAPSHOTS=true` after an approved change), copies in `target/pictures/`; tests set HOME to a test folder.
- Tests: `scripts/check.sh` (gitleaks, cargo audit, tests, clippy). Live tests (`core/tests/live_*.rs`) use the test
  server from untracked `scripts/hosts.env`; they skip without it.
- Server quirk: with `sidecarData`, don't send the `filename` field (the server checks the sidecar's type against it).
- Herbert's rule (2026-11-28): the receiving end decides what it already has (Immich's checksum check or its
  "duplicate" answer). Never skip a file from the app's own memory of past sends: that risks false positives.
  Exceptions he chose: Google Photos (it shows the app only what the app made) and iCloud Photos as destination
  (PhotoKit can't be asked by checksum) keep the app's record, or every rerun would send everything again.
- Field formats change between Immich majors (3.x wants `duration` as whole ms, older "H:MM:SS.fff"): check the
  server's own `GET /api/spec.json` and branch on `version.major`.
- Also done: `core/src/photos.rs` (PhotoKit source and destination; Live pairs, edited originals, albums;
  reading checked read-only on Herbert's library through the installed app, started with `open` so macOS asks in
  Gallery Syncher's name), `albums.rs` (trips/events; plan and create, marked "Made by Gallery Syncher"),
  `local_ai.rs` (OpenAI-compatible local model names albums), `app/src/mcp.rs` (MCP server; checked with Claude
  Code). The window snapshots never touch Photos: a test that could rescan sets `state = None`.
- Herbert chose PhotoKit testing: read-only on his library, writes only in a second macOS user ("Gallery Test").
  The small sheet mockups are approved (design/reviews.md). Waiting on him: the Google Cloud project.
- Next: PhotoKit (iCloud) both ways, Takeout from Drive, Google Photos upload, the other pairs, `.app` install.

## Linux (branch `linux-port`, merged with the Windows port)
- Worker clone `~/Projects/gallery-syncher` on machine `linux` (no remote: send commits as an incremental `git bundle`
  with `mc-exec linux --put`, then `git fetch` it there). `linux/scripts/build.sh --install` builds and installs the
  Flatpak `org.gallerysyncher.app`; snapshots in `app/tests/snapshots-linux` (drawn on the worker, never on the Mac).
- Apple Export source (`core/src/apple_export.rs`) replaces iCloud Photos in the From list off the Mac.

## Icon
- `icon/icon.svg` (64 px and up) and `icon/icon-small.svg` (16 and 32 px) are the sources; `icon/make.sh` draws
  `app/assets/icon-*.png` from them and `macos/scripts/build.sh` builds the `.icns`. Edit the SVGs, never the PNGs.
  Style: Herbert's icon references (`herberts-preferences/references/app-icons`, design.md rule 5); Designer passed.

## Traps (egui and kittest)
- Inside a sheet (`modal`), `ui.with_layout(Layout::right_to_left(..))` takes all the height left, which is last
  frame's sheet height, so the sheet never shrinks: button rows use `button_row` (fixed height).
- egui stops clicks behind a sheet but a hover-only widget's hover text can still show through when the sheet
  changes under a still pointer: hover-only items skip their hover text while `dialog != None`.
- A window test that might rescan must never reach Photos (a macOS prompt in Claude's name): set `state = None`.
- Pictures that aren't about hovering call `away(&mut h)` first, or the test pointer is drawn in them.
- A version number in a snapshot changes every commit: the tests set `AppState.version`.
- Linux (GNOME, Wayland): winit can't tell egui the system's light/dark, so `main.rs` reads the portal's
  `color-scheme` and sets egui's fallback theme plus the title bar's (`ViewportCommand::SetTheme`). Keep on Top needs
  the app's GNOME Shell helper; inside the Flatpak every D-Bus name it calls needs a `--talk-name` in the manifest,
  or the call fails as if GNOME weren't there.
- Inter off the Mac must be the variable font: a static Regular file silently draws every "semibold" as regular.
