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
  destinations, scan summary). `app/src/cli.rs`: the command line (spec 5); `app/tests/cli.rs` runs the binary.
- Tests: `scripts/check.sh` (gitleaks, cargo audit, tests, clippy). Live tests (`core/tests/live_*.rs`) use the test
  server from untracked `scripts/hosts.env`; they skip without it.
- Server quirk: with `sidecarData`, don't send the `filename` field (the server checks the sidecar's type against it).
- Next: the egui window per `design/`, then PhotoKit (iCloud), Takeout + Google upload, `.app` packaging and install on the Mac only.
