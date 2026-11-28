# Gallery Syncher: window layout (rough draft, round 3, 2026-11-28)

Mac prototype; Linux and Windows use the same layout. Each picture has a light and a dark version (SVG source
beside each PNG). Markers on the pictures match the rows of `references.md`.

| Picture | What it shows |
|---|---|
| `main-window-*` | Folder → Immich while uploading (3 uploading + 1 hashing). The pointer rests on the failed row: the grey row is hover, and its hover text shows the server's full message |
| `first-run-*` | Signed out, no source chosen, empty list; the ☰ menu open with its Transfer submenu |
| `immich-to-google-paused-*` | From = Immich with the album picker's tick-box menu open, To = Google Photos with its album picker and notice line; paused, so Pause reads Resume |
| `icloud-ready-*` | From = iCloud Photos (Mac) → Immich, scanned and ready: the notice line with its option, Start as the default button |
| `takeout-drive-*` | From = Google Takeout read from Google Drive → Immich, while the archives are read |
| `sign-in-*` | The Sign In sheet: server check passed, Name filled from the host, login refused (line under Password, sheet stays open) |
| `sign-in-failed-*` | The sheet with a certificate failure and the Trust box ticked, showing its warning |

## Main window, top to bottom

1. **Title bar:** the smallest native one, "Gallery Syncher" only.
2. **Header row:** server picker with sign-in state (left; "Not signed in" with a hollow dot when signed out) ·
   📌 Keep on Top · ☰ (right end). The picker's menu (a standard menu, not drawn): the saved servers with a tick on
   the current one, then Sign In…, Sign Out.
3. **Route row:** From picker · source slot · → · To picker · destination slot.
   - From: Folder, iCloud Photos (Mac) or Apple Export (Linux, Windows), Google Takeout, Immich.
   - Source slot by source: Folder = path + Choose…; Google Takeout = "3 archives" + Choose… (picks several
     `.zip`/`.tgz` or a folder); Apple Export = path + Choose…; iCloud Photos = the text "Photos library on this
     Mac"; Immich = album picker ("All albums" or the chosen albums, with tick boxes in its menu).
   - Google Takeout's slot starts with a pop-up: **Google Drive** (then the Google account's state and "N archives
     found", e.g. "Signed in · 3 archives found"; "Not signed in" opens Google Account…) or **Files on this
     computer** (then "N archives" or the folder, and Choose…, which picks several `.zip`/`.tgz` files or an
     unpacked folder).
   - Pending Herbert's decision (spec 3.3): on Linux and Windows the From list would also hold **iCloud Photos
     (web)**, read through icloud.com, with an Apple ID sign-in sheet (two-factor code included) mocked later,
     before it is built.
   - To: Immich, iCloud Photos (Mac), Google Photos, Folder. To = Immich has no slot: the server is the header's.
     To = Folder has path + Choose…; To = iCloud Photos and Google Photos have a pop-up for the destination albums: "Albums named as on Immich" (default) or one chosen album.
4. **Notice line** (only for routes that have one, with at most one option at its right):
   - iCloud Photos → Immich: "Originals kept only in iCloud are downloaded first." · option "Also upload
     originals of edited photos" (off).
   - To = Google Photos: "Google Photos can't receive favourites."
   - To = iCloud Photos on Linux or Windows: "Only the files reach iCloud from here; full metadata needs the Mac."
   - From = Google Takeout, when some files couldn't be matched to a JSON file: "N files have no metadata match;
     they are listed under Waiting with their file dates." 
5. **Scan summary:** Photos · Videos · Total size · Already there · To transfer ("—" before a scan).
6. **List bar:** state filter, each segment sized to its label (All, Waiting, Active, Done, Already there,
   Failed, each with its count; Active counts hashing and uploading) · 🔍 Find · Select All · Deselect All ·
   Retry Failed. The list holds every file found, so All = Photos + Videos.
7. **Transfer list** (fills the window): tick box · state icon · Name · Size · State (bar and % while uploading;
   the short reason when failed). Grey row = the row under the pointer; its hover text gives the path, the date
   taken and the full server message. Empty: "Choose a source, or drop a folder here" with Choose….
8. **Footer:** overall bar, "N of M" (or "Paused · N of M", "Ready · M to transfer", "Nothing to transfer yet",
   "Reading archive 2 of 3" while a source is read), speed and time left · Cancel · Pause (Resume when paused) ·
   Start (the default button when ready, dimmed while running or with nothing to transfer).

## ☰ menu

Servers… · Google Account… · Settings… (⌘,) · — · Transfer ▸ (Start ↩, Pause/Resume ⌥⌘P, Cancel esc, — ,
Retry Failed ⌘R) · Edit ▸ (Find ⌘F, Select All ⌘A, Deselect All ⇧⌘A) · View ▸ (Keep on Top ⌥⌘T) · — ·
Back Up App Data… · Restore App Data… · — · Gallery Syncher Help (⌘?) · About Gallery Syncher

The Transfer, Edit and View submenus are new in this round: the spec says every command has a menu item, and
these carry them. The spec's ☰ list needs them added once Herbert approves.

**Mocked later, before they are built:** Servers…, Google Account…, Settings…, About, and the vault-unlock
prompt (Administrator Password) that comes before the first saved token is read.

## Sign In sheet (from the server picker's Sign In…, or Servers…)

1. Title: Sign In to Immich.
2. Server URL, with the check's result on one line under it ("Server found: Immich 2.3", or what failed).
3. Email.
4. Password.
   A refused login shows as one line under Password ("Wrong email or password. Nothing was saved."); the sheet
   stays open with the fields kept, the password selected.
5. Name: filled from the server's host name when the URL is checked (e.g. "photos.family.lan"), and editable.
6. Trust this server's self-signed certificate (off). When the check fails on the certificate, the line under the
   URL says "The server's certificate isn't trusted."; ticking the box shows a one-line warning under it and
   checks again.
7. Cancel · Sign In (default; it runs the server check first if it hasn't passed yet).

## Hover text and shortcuts

| Control | Hover text | Shortcut |
|---|---|---|
| Server picker | Which Immich server to use, and whether you're signed in. Choose Sign In… to add one. | — |
| 📌 Keep on Top | Keep this window above other windows. | ⌥⌘T |
| ☰ | Main menu: servers, Google account, settings, transfer commands, back up and restore. | — |
| From picker | Where the photos and videos come from. | — |
| Google Takeout source pop-up | Read the Takeout archives from Google Drive, or from files on this computer. | — |
| Source Choose… | Choose the folder (or archives) to read. You can also drop a folder on the window. | ⌘O |
| Album picker | Which albums to copy: all of them, or the ones you tick. | — |
| To picker | Where they go. For Immich, the server chosen at the top. | — |
| Destination Choose… | Choose the folder to save into. | ⇧⌘O |
| Notice option (edited originals) | Also upload the original of each edited photo, beside the edited one. | — |
| Summary figures | Each figure's meaning, e.g. "Files the destination already has; they are skipped." | — |
| Filter segment | Show only files in this state. | — |
| 🔍 Find | Show only files whose name contains this text. | ⌘F |
| Select All | Tick every file in the list. | ⌘A |
| Deselect All | Untick every file; unticked files are not transferred. | ⇧⌘A |
| Retry Failed | Put every failed file back in the queue. | ⌘R |
| Row tick box | Transfer this file. | Space |
| Row | Path, date taken, size, and the full server message when it failed. | — |
| Cancel (footer) | Stop after the files in progress; nothing half-made is left on the server. | esc |
| Pause / Resume | Let the files in progress finish, then wait. / Carry on. | ⌥⌘P |
| Start | Transfer the ticked files. | ↩ |
| Sign In: Trust certificate | Accept this server's own certificate. Its fingerprint is shown here. | — |
| Sign In: Cancel / Sign In | Close without saving. / Check the password and save this server. | esc / ↩ |
