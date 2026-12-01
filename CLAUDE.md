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

## Build state (branch `prototype`; public on GitHub as dunkelherzmann/gallery-syncher, `main` changes only by merged PR)
- Done: `core/` (gs-core): `asset` (shared record), `immich` (client), `transfer` (engine: Source/Destination traits,
  3 workers, retries, Live pairs video-first), `folder` and `immich_route` (both directions), `xmp`, `state`,
  `vault`, `store` (data folder, vault-backed saved servers, back up/restore), `route` (places as text → sources and
  destinations, scan summary), `takeout_match` (our own Takeout JSON rules) and `takeout` (zip/tgz/folder source;
  a `.tgz` is read by one thread per archive, start to end, keeping up to 8 files aside). `app/src/cli.rs`: the
  command line (spec 5); `app/tests/cli.rs` runs the binary. `app/src/ui.rs` + `theme.rs`: the window (Folder,
  Google Takeout, Immich sources). `app/tests/window.rs`: kittest, snapshots in `app/tests/snapshots`
  (`UPDATE_SNAPSHOTS=true` after an approved change), copies in `target/pictures/`; tests set HOME to a test folder.
- Tests: `scripts/check.sh` (gitleaks, cargo audit, tests and clippy on the Mac, Linux and Windows; `check.sh mac` for the Mac alone). Live tests (`core/tests/live_*.rs`) use the test
  server from untracked `scripts/hosts.env`; they skip without it. The server keeps every run's uploads, so a live test
  must not depend on what is (or isn't) already there: `live_albums` picks a year no photo on the server has.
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
  The small sheet mockups are approved (design/reviews.md).
- Google Cloud (set up 2026-11-29, in his Edge via Claude in Chrome: the built-in browser can't use his passkey):
  project `gallery-syncher`, Photos Library and Drive APIs on, consent screen External in Testing (refresh tokens end
  after 7 days; "In production" unverified is his call), scopes = `google.rs` SCOPES, his Gmail the only test user,
  Desktop client "Gallery Syncher". Its JSON is `~/Downloads/Oauth - Gallery Syncher.json`: never in the repo;
  `gallery-syncher google-client <file>` puts it in the vault (steps for anyone: `docs/google-cloud-setup.md`,
  helper `scripts/google-cloud-setup.sh`/`.ps1`; Google has no API for the consent screen or Desktop clients).
- Google Account sheet (`ui.rs` `Dialog::GoogleAccount`, `guide.rs` for Setup Guide): its saves go through
  `DataDir::save_google` (reads the vault from disk, touches only the Google fields). Window tests run every Google
  call against a stand-in started in `home()` (`GALLERY_SYNCHER_GOOGLE_URL`, `GALLERY_SYNCHER_NO_BROWSER`); a click
  that copies is checked with `h.step()`, as `run_ok` keeps only the last frame's output.
- A live test against Herbert's own accounts goes through the window, not the CLI: the CLI asks for the vault's
  Administrator Password (his to type), and without a terminal it fails with "Device not configured".
  To check his Drive, use Claude in Chrome (his Edge): a `navigate` with no tabId makes a tab group and returns its
  tabId; use that id for the next calls, never 0 or a guess.
- Next: PhotoKit (iCloud) both ways, Takeout from Drive, Google Photos upload, the other pairs, `.app` install.

## Linux (from branch `linux-port`, merged into `prototype`)
- Worker clone `~/Projects/gallery-syncher` on machine `linux` (send commits as an incremental `git bundle`
  with `mc-exec linux --put`, then `git fetch` it there). `linux/scripts/build.sh --install` builds and installs the
  Flatpak `org.gallerysyncher.app`; snapshots in `app/tests/snapshots-linux` (drawn on the worker, never on the Mac).
- Apple Export source (`core/src/apple_export.rs`): in the From list on Linux (in place of iCloud Photos) and on Windows.

## Windows (from branch `windows-port`, merged into `prototype`)
- Built and tested on the Windows worker through Master Control, in `%USERPROFILE%\Projects\gallery-syncher-windows`
  (a clone of a git bundle; untracked `scripts\hosts.env` copied there). There:
  `cargo test --workspace`, and `windows\scripts\build.ps1 [-Install]`: `dist\Gallery Syncher.exe` (the window, no
  console: `app/src/bin/gallery-syncher-window.rs`) and `gallery-syncher.exe` (commands), copied to the Desktop;
  `-Install` puts both in Program Files with a Start menu entry and an Installed apps entry (`uninstall.ps1`).
- Colours: File Explorer's, sampled on the worker (`theme.rs` `explorer`); shapes stay the Mac's. Snapshots in
  `app/tests/snapshots-windows`. iCloud Photos there is the iCloud for Windows folder (`core/src/icloud_folder.rs`).
- `app/build.rs` embeds `windows/app.ico` (from `icon/make.sh`, via `icon/ico.py`) and the version.

## Icon
- `icon/icon.svg` (64 px and up) and `icon/icon-small.svg` (16 and 32 px) are the sources; `icon/make.sh` draws
  `app/assets/icon-*.png` from them and `macos/scripts/build.sh` builds the `.icns`. Edit the SVGs, never the PNGs.
  Style: Herbert's icon references (`herberts-preferences/references/app-icons`, design.md rule 5); Designer passed.

## Traps (egui and kittest)
- Windows: the window tests crash now and then (0xc0000005) in AMD's driver, `atio6axx.dll` at offset 7e3ab6 (2026-11-29 and 2026-12-01). Check
  the module in the Application event log before calling a crash that one; if it is, run the check again.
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
- A new field in the vault's `Secrets` is lost if an older build of the app is open: it reads the vault without the
  field and drops it on its next save. Have Herbert quit the app before a newer CLI writes the vault, then install.
- `check.sh mac` never compiles `cfg(windows)`/`cfg(target_os = "linux")` code (e.g. `core/tests/live_routes.rs`): when a
  shared function's signature changes, grep every caller in core/ and app/, src and tests.
- winit 0.30 has file drag and drop on macOS, Windows and X11 only, never Wayland, and picks Wayland whenever
  WAYLAND_DISPLAY is set: so on Linux `window.rs` asks for X11 when DISPLAY is set (GNOME's XWayland, GNOME's title bar). A drop's files all come in one frame on macOS and Windows; kittest drops push to
  `h.input_mut().dropped_files` (`drop_all` in window.rs). A Master Control `drag` from Files tests a real drop
  on the Linux machine (select several with ctrl-clicks first).
- Inter off the Mac must be the variable font: a static Regular file silently draws every "semibold" as regular.
- Hover previews (`core/src/thumb.rs`, `app/src/thumbs.rs`): Windows' shell rejects `/` in a path
  (`SHCreateItemFromParsingName`; test paths built with `join("a/b")` have one), so `thumb.rs` swaps them; Linux
  loads GStreamer at run time with `libloading` (no headers on the worker, none in a portable binary). Window tests
  that hover a row go through `hover_row`, which waits for the preview's thread, or the picture changes run to run.

## Releases
- Public repo dunkelherzmann/gallery-syncher (`main` takes merged PRs only). A release: `macos/scripts/build.sh --zip`
  on the Mac, `sh linux/scripts/build.sh --bundle` on the Linux worker, `windows\scripts\build.ps1` then
  `package.ps1` on the Windows worker (Inno Setup 6), all at the same tagged commit; `SHA256SUMS.txt` over the five
  files (the four builds and `windows/install-windows.ps1`), then `gh release create vX --latest`. Install from the release on each machine
  (Windows: the README's `irm … | iex` line), never over an app Herbert has open.
