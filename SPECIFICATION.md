# Gallery Syncher: specification

Gallery Syncher moves photos and videos, with their metadata, between four places: a folder, Immich, iCloud Photos
and Google Photos, from any one to any other where a free route exists. It uploads to Immich the way the Immich
mobile apps do. One Rust core and one
egui window on macOS, Linux and Windows; the Mac version is the reference and is built first.

Status: mockups approved 2026-11-28; any-to-any routes asked for the same day (renamed from Immich Syncher then).
Building starts on the Mac. Each section cites the survey finding (`fnd_N`) it
rests on; the evidence is in `.investigation/` (untracked).

## 1. Signing in to Immich (fnd_1, fnd_5)

- The user types the server URL, email and password, as in the mobile app.
- The app reads `GET <url>/.well-known/immich` and uses its `api.endpoint` if present, else `<url>/api`. It then
  checks `GET /api/server/ping` and `GET /api/server/version`.
- `POST /api/auth/login` with `{email, password}` returns an `accessToken`. The app sends it on every call as the
  `x-immich-user-token` header. The password is never stored; the token is.
- Saved servers each have a Name, a URL, an email and a token. They are kept in the app's own vault behind an
  Administrator Password, never in the Keychain. Sign Out calls `POST /api/auth/logout` and deletes the token.
- Version handling: on servers before v3.0 the app also sends `deviceAssetId` and `deviceId` with each upload; on
  v3.0 and later it doesn't.
- A self-signed certificate is refused by default. Trusting it is a choice per server, with a warning.

## 2. Uploading (fnd_2, fnd_3, fnd_4)

Every source ends in the same upload pipeline:

1. **Find** the files and keep the ones whose extension is in the server's `GET /api/server/media-types`.
2. **Hash** each file with SHA-1, read in a stream, never loaded whole.
3. **Ask the server** which hashes it already has: `POST /api/assets/bulk-upload-check`, in batches of 5,000 (as the Immich CLI does).
   Files it has count as "already on the server" and are skipped.
4. **Upload** each new file with one multipart `POST /api/assets`. The text fields go first: `fileCreatedAt`,
   `fileModifiedAt`, `filename`, `isFavorite`, `duration` for videos, `visibility`, plus `livePhotoVideoId`
   when paired. Then the `assetData` file part and, when present, `sidecarData`. A `201` means created and a
   `200` means duplicate; both count as done.
5. **Remember** each done file in the app's local state: path, size, modified time, SHA-1 and the asset id.
   A file whose size and modified time are unchanged is not hashed again on the next run.

The rules:

- **Three uploads at a time** (the mobile app's figure). Each failure is retried 3 times with growing waits, then
  listed as failed with the server's message. Pause, Resume and Cancel act between files; a cancelled upload
  leaves nothing half-made on the server.
- **Dates:** `fileCreatedAt` is the file's capture date when the source knows it (PhotoKit, Takeout JSON),
  otherwise the file's own creation time. `fileModifiedAt` is its modified time. The server overrides both from
  EXIF when the file has it.
- **Live Photos:** the motion video is uploaded first with `visibility=hidden`, then the still with
  `livePhotoVideoId` set to the video's asset id (as iOS does). In a folder, a pair is a still (HEIC/JPG) and a
  MOV with the same name.
- **Sidecars:** `<file>.xmp`, or else `<name>.xmp`, is attached as `sidecarData` (as the Immich CLI does).
- **Media is never changed or transcoded.** The bytes uploaded are the source's bytes.

## 3. Sources and destinations

Every transfer is one **source** feeding one **destination** through a shared asset record: the file's bytes (never
changed), its capture date, location, description, favourite flag, albums and Live Photo partner. Each source fills
what it knows; each destination keeps what it can. So any source works with any destination, and the window warns
before a transfer about what the destination will drop.

| Source | Mac | Linux | Windows | Finding |
|---|---|---|---|---|
| Folder (with `.xmp` sidecars when present) | yes | yes | yes | fnd_2, fnd_3 |
| Immich (albums or everything; metadata from the API) | yes | yes | yes | fnd_1 |
| iCloud Photos | the Photos library (PhotoKit) | Apple's data export | Apple's data export, or the iCloud for Windows Photos folder | fnd_6, fnd_7 |
| Google Photos | Takeout, from Drive or files | same | same | fnd_8, fnd_10, fnd_11, fnd_17 |

| Destination | Mac | Linux | Windows | Keeps | Finding |
|---|---|---|---|---|---|
| Immich | yes | yes | yes | everything (location and description through an `.xmp` sidecar when not in the file) | fnd_2 |
| Folder | yes | yes | yes | everything: an `.xmp` sidecar beside each file, a subfolder per album, the capture date as modified time | — |
| iCloud Photos | Photos library import (PhotoKit) | not offered (section 3.3) | files into the iCloud for Windows Photos folder | Mac: everything; Windows: only what is inside the file | fnd_6, fnd_14 |
| Google Photos | Library API upload | same | same | description and app-made albums; date and location only from inside the file; no favourites | fnd_9 |
| Google Drive | Drive API upload into the app's Syncher folder | same | same | everything, as a folder: an `.xmp` sidecar, a sub-folder per album, the capture date as modified time, the description, favourites as Drive's star | — |

A source and destination that are the same place (Immich to Immich, Google to Google) are not offered.

### 3.1 Folder → Immich

- The user picks a folder by button or by dropping it on the window. Subfolders are included, and hidden files and
  folders are left out. Files, several folders, or a mix of both can also be dropped on the window: they become the
  source as one, for whatever destination is chosen (a dropped folder keeps its name at the front of its files' paths).
  On Google Takeout or Apple Export, dropped archives and unpacked folders are that export instead.
- Before uploading, the window shows how many photos and videos it found, their total size, and how many the server
  already has.

### 3.2 iCloud Photos on the Mac (fnd_6)

- The app reads the Mac's Photos library through PhotoKit (`objc2-photos`), so iCloud Photos is reached through
  Photos.app's own sync. It needs no Apple sign-in and works with Advanced Data Protection. macOS asks once for
  access to Photos.
- **To Immich:** the app uploads each asset's original resource, with its capture date and favourite flag, and
  Live Photo pairs as in section 2. When "Optimise Mac Storage" leaves only a preview on the Mac, PhotoKit
  downloads the original from iCloud first, with progress shown. Edited photos are uploaded as edited; the
  original is kept as well when "Also upload originals of edited photos" is on (off by default). Albums are
  matched to Immich albums by name, created when missing, as the mobile app does (`POST /api/albums`,
  `PUT /api/albums/{id}/assets`). Later runs read only what changed, using PhotoKit's change tokens.
- **From Immich:** the user picks Immich albums, or everything. The app downloads each original
  (`GET /api/assets/{id}/original`) to a private temporary folder and imports it into Photos with PhotoKit, setting
  the capture date, location, favourite flag and album. Live Photos are imported as a pair. The temporary copy is
  deleted after a successful import. Photos then syncs the import to iCloud.
- macOS 27's `PHAssetResourceUploadJob` (Photos uploads in the background itself) is tried as a prototype step.
  It replaces the in-app upload only if tests show it sends Immich's multipart form correctly.

### 3.3 iCloud Photos on Linux and Windows (fnd_7)

- **Direct route, pending his decision (section 7):** the icloud.com web service, as Fuji (Rust, MIT) does it
  (fnd_14). It reads the library with albums, and uploads files whose date and location iCloud reads from the
  file itself; it can set favourites afterwards. It needs his Apple ID sign-in with two-factor authentication,
  "Access iCloud Data on the Web" when Advanced Data Protection is on, and it goes against Apple's terms on
  automated access.
- The supported route without that is **Apple's data export** (privacy.apple.com → "Transfer a copy of your data" / "Request a
  copy"). The user downloads its `.zip` parts; the app reads them in place (or the folder they unpack to), like a
  Takeout, and sends them as in section 2. It needs no sign-in from the app. From `Photo Details*.csv` it takes the
  favourite flag, "hidden" (archived in Immich) and "deleted" (left out); each `Albums/<name>.csv` becomes an album
  of that name. The CSV's creation date is only to the minute, so it stands in for the file's own time and a date
  inside the file wins. Location and description stay inside the files: the export has no column for them. A HEIC
  or JPEG and a MOV of the same name are a Live Photo. Rows are matched within their own part, since two parts can
  each hold an `IMG_0001.HEIC`. In the window, the From list shows **Apple Export** in place of iCloud Photos on
  Linux, and beside it on Windows.
- **On Windows, iCloud Photos is the iCloud for Windows Photos folder** (`Pictures\iCloud Photos\Photos`), which
  Apple's app keeps in step with iCloud Photos. As a source it is read like any folder (section 3.1); files kept
  only in iCloud are downloaded by Windows as they are read. As a destination each file is written whole (first in
  the app's own temporary folder, so iCloud never uploads half a file) and gets its capture date as modified time;
  no sidecars or album subfolders go into Apple's folder, and an existing name is never overwritten (`IMG (1).jpg`).
  iCloud keeps only what is inside each file, so the notice line names what stays behind (albums, favourites,
  descriptions, places not in the file) and says it needs the Mac. As on the Mac, the app remembers what it sent:
  a file sent before is "already there" while it is still in the folder (checking by checksum would download the
  whole library). When iCloud for Windows isn't set up for Photos, the window says so and how to set it up.
- Linux can't write into iCloud Photos without the web route, so iCloud Photos isn't offered as a destination there.

### 3.4 Google Photos → Immich (fnd_8, fnd_10)

- No free, official route reads a Google Photos library directly any more (fnd_11). The closest to direct: the user
  sets up, once, a Takeout of Google Photos delivered to Google Drive and scheduled every two months; the app finds
  the archives in Drive (`drive.readonly`, with the same Google Cloud project as section 3.5) and fetches them
  itself. On the Mac, when Google Drive for desktop is installed, the archives also appear as files in its folder,
  so the app reads them there with no Google sign-in of its own (fnd_17). The user can also point the app at
  downloaded `.zip` or `.tgz` files or an unpacked folder. The archives are read in place and never unpacked to disk in full.
- Each photo or video is matched to its JSON file by our own rules. They are tried in order: the exact name; the
  JSON's `title`; names compared NFC-normalised and case-folded; the last `(N)` duplicate index, wherever Takeout
  put it; the `supplemental-metadata` infix, itself possibly cut short; names cut to 46, 47, 50 or 51 characters;
  Live Photo and Pixel motion videos (`.MP`, `.MV`) taking the still's JSON; and `-edited` copies, including
  localised and cut-short suffixes (fnd_16). A match found only by a loose rule (for example a video using a
  photo's JSON) gives the date but not the location. When several files could match one JSON, none is matched
  and the file is listed for the user. From the JSON the app takes the capture time (`photoTakenTime`), the description, the favourite
  flag, the archived state and the location. The location and description go into an XMP sidecar sent with the
  upload, because the server takes GPS only from EXIF or a sidecar. Album folders become Immich albums.
  "Trashed" items are left out.
- The matching rules are written by us from the behaviour documented in the survey; immich-go's AGPL code is not
  used.

### 3.5 Immich → Google Photos (fnd_9)

- Google's Library API allows uploading and creating albums the app made (`photoslibrary.appendonly`), and nothing
  else since 31 March 2025. The app can't read or change anything already in Google Photos.
- The user creates their own free Google Cloud project and OAuth client once, following the app's step-by-step
  guide; the app never ships a shared client id. Sign-in uses the system browser with PKCE and a loopback address.
  The refresh token goes into the app's vault.
- The window's **Google Account…** sheet (☰, or Sign In… on the notice line when To = Google Photos has no
  sign-in) holds both steps, one Google account per app: Import Client File… (or the `.json` dropped on the sheet;
  a file that isn't a Desktop client is explained under the client box and nothing changes), which shows the project
  and the client ID shortened in the middle, never the secret; then Sign In with Google…, which opens Google's page
  in the browser and waits, with Copy Link (the address, for when no browser opened) and Cancel. Signed in, it says
  what the app may do and offers Sign Out, which forgets the sign-in and revokes it at Google; nothing in Google
  Photos or Drive is touched. When Google's token answer says the sign-in ends (`refresh_token_expires_in`, a
  client in Testing: 7 days), the end date is kept and the sheet says when, and that publishing the client stops it.
  When Google refuses the refresh token, the sheet says the sign-in has ended and offers Sign In with Google… again.
  Importing a different client forgets the sign-in. With the vault locked, Import and Sign In ask for the
  Administrator Password first. Setup Guide opens the built-in copy of `docs/google-cloud-setup.md` in the browser.
- With To = Google Photos and no sign-in, nothing is scanned: the notice line says "Not signed in to Google. Sign in
  to send to Google Photos." with its Sign In… button, and the footer says to sign in to start.
- The app downloads each Immich original, uploads its bytes (`POST /v1/uploads`), then creates the media item
  (`mediaItems:batchCreate`) with the Immich description, adding it to an app-made album named after the Immich
  album. Google reads the capture date from the file's EXIF. Favourites can't be set through the API, so the
  window says so.

### 3.6 Any source → Google Drive

- Files go, unchanged, into a folder named Syncher at the top of the user's Google Drive, each in a sub-folder named
  after its first album; a file in no album goes into Syncher itself. Missing folders are made.
- Same Google sign-in as section 3.5, with Drive's `drive.file` permission: the app may change only what it made.
  Syncher carries an app property (`gallerySyncher=root`), so it is the app's own folder and is found again even
  when renamed. A sign-in made before this permission existed is told to sign in to Google again.
- Each file goes up in one resumable upload, with the capture date as its modified time, the description, and
  favourites as Drive's star; the source's `.xmp` sidecar, or one written when there is more to keep, goes beside it.
- Drive says what it already has (the receiving end decides): a file of the same name and size in the same folder,
  with the same SHA-1 when both sides know it, is "Already there".
- The window's To list has Google Drive, shown as "Syncher folder, a folder per album"; with no sign-in it says
  "Not signed in to Google. Sign in to send to Google Drive." with Sign In…. Command line: `--to drive`.

### 3.7 Immich → Folder

- Downloads the chosen albums, or everything, as originals into a folder, one subfolder per album. Each file keeps
  the server's file name and gets its capture date as its modified time. Files already there with the same SHA-1
  are skipped.

## 4. The window (to be drawn as a rough mockup first)

One window. Its header row has the server picker with sign-in state, the 📌 Keep on Top button and, at the right
end, ☰. Below it:

- **From** and **To** pickers. Sources: Folder, iCloud Photos (Mac) or Apple export, Google Takeout, Immich.
  Destinations: Immich, iCloud Photos (Mac), Google Photos, Folder.
- **Scan summary:** photos, videos, total size, already on the destination, to transfer.
- **Transfer list:** one row per file, with name, size, state (waiting, hashing, uploading %, done, already
  there, failed with reason) and date, and a filter for each state. The date is the one written inside the file
  (EXIF's date taken for photos, the movie header's for videos; files iCloud keeps only online aren't opened for
  it), else the capture date the source knows (Takeout's JSON, Photos, Immich), else the file's modified time.
  Clicking a heading sorts by that column (again turns the order round), as do View → Sort by … and ⌃⌥⌘1–4
  (Ctrl+Alt+1–4 off the Mac); the order is remembered. A row's hover preview never downloads a file kept online only:
  on the Mac it shows none, on Windows the thumbnail Windows has. Select All and Deselect All, and Retry Failed.
- **Footer:** overall progress, speed, time left, and, from the left, Start / Pause / Clear / Cancel (Clear empties the list and forgets the source; the destination stays).
- **☰ menu:** Servers…, Google Account…, Settings…, Back Up App Data…, Restore App Data…, Help, About. Help's
  shortcut is ⌘? on the Mac and F1 on Linux and Windows, as their own apps have it.

On Linux, Destinations leave out iCloud Photos (section 3.3). Keep on Top's shortcut there is Ctrl+Shift+T, since
Ubuntu opens a terminal on Ctrl+Alt+T. GNOME on Wayland lets no app keep itself above other windows, so the app
installs a small GNOME Shell helper of its own (`keep-on-top@gallerysyncher.org`) and asks it over the session bus,
as Herb's Download Manager does; GNOME starts a newly installed helper only at the next login, so the first time
the window says to log out and back in once, and Keep on Top stays on. On a desktop without GNOME Shell it says
Keep on Top needs GNOME.

On Linux the app is a Flatpak (`org.gallerysyncher.app`), built and installed with `linux/scripts/build.sh
--install`; its data folder is `~/.var/app/org.gallerysyncher.app/data/gallery-syncher`.

Every control has hover text, a VoiceOver label and, where it is a command, a menu item and shortcut. Light and dark
follow the system.

## 5. Command line and MCP

The same core as `gallery-syncher` on the command line: `servers`, `login <url> --email <email>`, `logout`,
`use <name>`, `scan`, `upload <folder>`, `download <folder>` (`--album`, repeatable), `import-takeout
<archive>...`, `photos-to-immich`, `immich-to-photos`, `transfer --from <place> --to <place>` for any route,
`albums` (automatic albums: `albums create [--name <name>]...`, `albums skip --name <name>`), `google-client [<file.json>]` (imports the user's own Google OAuth client,
made with `docs/google-cloud-setup.md`, into the vault; never prints its secret), `google-login` (signs in to
Google in the browser with that client) and `google-logout` (revokes the sign-in at Google, then forgets it), `immich-to-google` and `photos-to-google` (`--to
google` for any other source), `mcp`, and `status`,
each with `--json`. Moving commands take `--limit <n>` to move only the first n files. Places are written
`folder:<path>` (or a bare path, `C:\Pictures` on Windows), `immich`, `immich:<album>,<album>`, `photos` (the Mac's
Photos library, or the iCloud for Windows folder on Windows; `photos:edited-originals` also sends the original of
each edited photo on the Mac), `takeout:<archive>,<archive>` or `apple-export:<zip>,<zip>` (Apple's
export of iCloud Photos; these two are sources only). Passwords never
go on the command line: the Administrator Password comes from `GALLERY_SYNCHER_PASSWORD` or a prompt, the Immich
password from `IMMICH_PASSWORD` or a prompt. `GALLERY_SYNCHER_DATA` points the app at another data folder (the
tests use a private one). Exit codes: 0 done, 1 an error, 2 wrong usage, 3 some files failed. A new
Administrator Password needs at least 8 characters. `import-apple-export <zip>...` uploads Apple's export to the
current server; `immich-to-google` comes with its route.

`gallery-syncher mcp` is the built-in MCP server (stdio, one JSON-RPC message per line) for automatic albums:
`suggest_albums`, `create_albums` (with optional new names) and `skip_album`. Set up in Claude Code with
`claude mcp add gallery-syncher -e GALLERY_SYNCHER_PASSWORD=… -- gallery-syncher mcp`. The feature tests use the
commands and the MCP server.

## 6. Data

- App data: the vault (server tokens, the Google client and refresh token, with when Google ends it), the upload state, and settings, in the app's data
  folder. Back Up and Restore export and import it as one file, still encrypted.
- An unreadable state file is an error shown to the user, never treated as "nothing uploaded".
- The app never deletes anything on the server, in Photos, in Google Photos or on disk, except its own temporary
  copies.

## 7. Automatic albums (fnd_18)

Albums made on their own for what is in Immich, as Apple Photos makes its Memories. Nothing that adds cost: no paid
AI service.

- **Trips and events, from time and place alone** (our own code, every system). Photos are grouped by gaps in
  time and distance. Home is the city where most of the library was taken. A run of days away from home is a trip
  ("Lisbon, May 2024"), and a busy day or evening at home is an event ("3 Aug 2019, San José"). City and country
  come from Immich, which already reverse-geocodes each photo. Seasons and "on this day" come the same way.
- **People, pets and themes, from Immich's own AI** when the server has machine learning on. Each named person in
  Immich gets an album (`/search/metadata` with `personIds`). Themes come from smart search (`POST /search/smart`):
  a short built-in list (beach, mountains, snow, food, pets, sunsets, documents) plus any phrase the user types
  ("our dog in the garden"). Immich has no call that makes an album from a search, so the app searches and then
  creates the album. When machine learning is off, these albums aren't offered, and the window says why.
- **An AI agent or a local model, for judgement and naming.** Two ways in, both free of extra cost:
  - **The app's MCP server**, the open standard that Claude Code, Claude Desktop, Codex, Antigravity, Gemini CLI and
    LM Studio all speak as clients. It runs over stdio (`gallery-syncher mcp`) and, for apps that want an address,
    over Streamable HTTP on `127.0.0.1` with a token. Its tools: list the clusters with their metadata, see a contact
    sheet of a cluster's thumbnails, run smart search, plan albums as a dry run, and create them. The agent uses the
    user's own plan. Metadata costs about 5–10k tokens per 1,000 photos and a contact sheet about 50k, so the tools
    send metadata first and contact sheets only when asked (estimates).
  - **A local model the app calls itself**, for people who run one: Ollama, LM Studio, llama.cpp's server or
    anything with the OpenAI-compatible chat API at a local address (Ollama's default is `localhost:11434`). The
    app sends each cluster's metadata, and contact sheets to vision models, and asks for album names and a plan as
    JSON with a fixed schema. The Settings window picks the address and model; nothing is sent until a model is
    chosen.
  - Testing here covers the MCP server with Claude Code and the local route with Ollama. Other MCP clients follow
    the same standard but aren't installed on Herbert's machines (his rule), so they are listed as "should work,
    untested". Paid cloud AI keys are not offered (no added cost).
- **Suggest, then create.** The app lists suggested albums with their photo counts and a few thumbnails, all
  ticked; the user unticks what they don't want and presses Create. Each album the app makes is marked "Made by
  Gallery Syncher" in its description. A later run adds new photos to those albums instead of making new ones,
  and never touches albums the user made. A suggestion the user deletes isn't offered again.
- **No AI model built into the app for now.** Immich's own models cover it without making the app bigger. The face
  models Immich uses are licensed for non-commercial use only, and Apple's MobileCLIP weights carry Apple's own
  terms. On the Mac, Apple's on-device Vision and language models are the candidates if this changes.
- The album list needs its own mockup, approved before it is built.

## 8. Not decided yet

- Whether to build the icloud.com web route for Linux and Windows (section 3.3), given Apple's terms.
- Google's own Takeout transfer to iCloud Photos (fnd_13) plus the Mac route gives Google → iCloud → Immich with
  official steps only; the app's guide can describe it, nothing to build.

- Whether "album per folder" is offered for folder uploads (the Immich CLI has it); not built until asked.
- How motion photos and GPS fare in Google's upload (unverified in the survey).
- The data export's layout for Live Photos and edits (unverified).
