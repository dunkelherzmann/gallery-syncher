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
| `unlock-*` | At start with saved servers: Unlock Saved Servers after a wrong password (field emptied and focused, Unlock dimmed); the picker behind reads "Saved servers locked" |
| `choose-password-*` | After the first successful sign-in: Choose an Administrator Password |
| `choose-password-error-*` | The same sheet after Save with two different passwords |
| `servers-*` | Servers…: three saved servers, Home server in use; the pointer on Family server's Sign Out shows its hover text |
| `servers-empty-*` | Servers… with no saved servers |
| `settings-*` | Settings… (⌘,): Appearance and where the data is kept |
| `about-*` | About Gallery Syncher: icon, then name |
| `help-*` | Gallery Syncher Help (⌘?): five steps and the no-change promise |

## Main window, top to bottom

1. **Title bar:** the smallest native one, "Gallery Syncher" only.
2. **Header row:** server picker with sign-in state (left; "Not signed in" with a hollow dot when signed out) ·
   📌 Keep on Top · ☰ (right end). The picker's menu (a standard menu, not drawn): the saved servers with a tick on
   the current one, then Sign In…, Sign Out.
3. **Route row:** From picker · source slot · → · To picker · destination slot.
   - From: Folder, iCloud Photos (Mac) or Apple Export (Linux, Windows), Google Takeout, Immich.
   - Source slot by source: Folder = path + Choose…, or "N items" (every path in the hover text) when several files
     or folders are dropped on the window (one dropped file shows its path); Google Takeout = "3 archives" + Choose… (picks several
     `.zip`/`.tgz` or a folder); Apple Export = the chosen part's name, or "N parts", + Choose… (picks the export's `.zip` parts; an unpacked
     export folder can be dropped on the window); iCloud Photos = the text "Photos library on this
     Mac"; Immich = album picker ("All albums" or the chosen albums, with tick boxes in its menu).
   - Google Takeout's slot starts with a pop-up: **Google Drive** (then the Google account's state and "N archives
     found", e.g. "Signed in · 3 archives found"; "Not signed in" opens Google Account…) or **Files on this
     computer** (then "N archives" or the folder, and Choose…, which picks several `.zip`/`.tgz` files or an
     unpacked folder).
   - Pending Herbert's decision (spec 3.3): on Linux and Windows the From list would also hold **iCloud Photos
     (web)**, read through icloud.com, with an Apple ID sign-in sheet (two-factor code included) mocked later,
     before it is built.
   - To: Immich, iCloud Photos (Mac), Google Photos, Google Drive, Folder. To = Immich has no slot: the server is
     the header's. To = Google Drive has a grey label "Syncher folder, a folder per album" (no pop-up).
     To = Folder has path + Choose…; To = iCloud Photos and Google Photos have a pop-up for the destination albums: "Albums named as on Immich" (default) or one chosen album.
4. **Notice line** (only for routes that have one, with at most one option at its right):
   - iCloud Photos → Immich: "Originals kept only in iCloud are downloaded first." · option "Also upload
     originals of edited photos" (off).
   - To = Google Photos: "Google Photos can't receive favourites."
   - To = Google Drive, not signed in: "Not signed in to Google. Sign in to send to Google Drive." · Sign In….
   - To = iCloud Photos on Linux or Windows: "Only the files reach iCloud from here; full metadata needs the Mac."
   - From = Google Takeout, when some files couldn't be matched to a JSON file: "N files have no metadata match;
     they are listed under Waiting with their file dates." 
5. **Scan summary:** Photos · Videos · Total size · Already there · To transfer ("—" before a scan).
6. **List bar:** state filter, each segment sized to its label (All, Waiting, Active, Done, Already there,
   Failed, each with its count; Active counts hashing and uploading) · 🔍 Find · Select All · Deselect All ·
   Retry Failed. The list holds every file found, so All = Photos + Videos.
7. **Transfer list** (fills the window): tick box · state icon · Name · Size · State (bar and % while uploading;
   the short reason when failed) · Date ("3 Aug 2019 10:20": the date inside the file, else the source's, else
   the file's). Each heading sorts by its column: the sorted one darker with a small triangle (up A to Z, down Z to
   A), a second click turns it round. Grey row = the row under the pointer; its hover text gives the path, the date
   taken and the full server message. Empty: "Choose a source, or drop files or folders here" with Choose….
8. **Footer:** overall bar, "N of M" (or "Paused · N of M", "Ready · M to transfer", "Nothing to transfer yet",
   "Reading archive 2 of 3" while a source is read), speed and time left · Start (the default button when ready, dimmed while running or with nothing to transfer) ·
   Pause (Resume when paused) · Clear (empties the list and forgets the source, back to the drop box; the
   destination stays; dimmed while running or with nothing to clear) · Cancel, in that order from the left
   (Herbert's order, 2026-11-29).

## ☰ menu

Servers… · Google Account… · Settings… (⌘,) · — · Transfer ▸ (Start ↩, Pause/Resume ⌥⌘P, Cancel esc, Clear ⌘K, — ,
Retry Failed ⌘R) · Edit ▸ (Find ⌘F, Select All ⌘A, Deselect All ⇧⌘A) · View ▸ (Keep on Top ⌥⌘T, — · Sort by Name ⌃⌥⌘1 · Sort by Size ⌃⌥⌘2 · Sort by State ⌃⌥⌘3 · Sort by Date ⌃⌥⌘4) · — ·
Back Up App Data… · Restore App Data… · — · Gallery Syncher Help (⌘?) · About Gallery Syncher · — ·
Quit Gallery Syncher (⌘Q; Linux "Quit" Ctrl+Q, Windows "Exit" with no key of ours: Alt+F4 is the system's)

The Transfer, Edit and View submenus are new in this round: the spec says every command has a menu item, and
these carry them. The spec's ☰ list needs them added once Herbert approves.

**Mocked later, before they are built:** Google Account…. (Servers…, Settings…, About, Help and the Administrator
Password sheets are drawn in round 4, below.)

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

## Small sheets (round 4, 2026-11-28)

Each hangs from the top of the window like the Sign In sheet: same width rules, title at the top left, fields with
their label above, a one-line result or error under the field it belongs to, buttons at the bottom right with the
default one last. Only one sheet shows at a time; esc is the left (or only non-default) button, ↩ the default one.
The button row sits the same distance under the last line on every sheet: 32 pt, as on the Sign In sheet (its
checkbox to its buttons). Every sheet is the Sign In sheet's width (470 pt) except Servers… (600 pt): each of its
rows holds a URL · email line and two buttons side by side, and at 470 pt the URL and email would break across
lines. Help's steps and its notice line wrap at the Sign In width.

### Unlock Saved Servers (at start, when saved servers exist)

1. Title: Unlock Saved Servers.
2. One line: "Type the Administrator Password to use the servers you saved."
3. Administrator Password (secure field, focused).
4. A wrong password shows one line under the field: "Wrong Administrator Password." The field is emptied and
   keeps the focus; the sheet stays open (drawn).
5. Cancel · Unlock (default; dimmed while the field is empty, as drawn).
- While the sheet is up, and after Cancel, the header's server picker reads "Saved servers locked" (hollow dot).
  Its menu then holds Unlock Saved Servers… and Sign In…; To = Immich has no server until they are unlocked.

### Choose an Administrator Password (after the first successful sign-in)

1. Title: Choose an Administrator Password.
2. One line: "It locks the sign-ins this app saves. You type it when the app starts."
3. Administrator Password (secure field, focused), with the rule under it: "Use at least 8 characters."
4. Type it again. Save checks both: when they differ, one line under this field, "The two passwords differ.", the
   field is emptied and focused (`choose-password-error`); a shorter password puts "Use at least 8 characters." in
   the same place under the first field, as an error line.
5. Cancel · Save (default; dimmed until both fields are filled).
- Cancel keeps the server signed in for this run only; nothing is saved, and the next start asks to sign in again.

### Servers… (☰ → Servers…, or the server picker's menu)

1. Title: Servers.
2. The saved servers, one row each: a dot on the server in use and "In use" after its name; the name; under it
   the URL · email. Use (dimmed on the one in use) and Sign Out at the row's right.
3. Sign In… (bottom left, opens the Sign In sheet in place of this one) · Done (default, bottom right).
- Sign Out signs out on the server and removes that row (decided 2026-11-28). Signing out of the one in use leaves
  the picker on "Not signed in".
- Empty (`servers-empty`): in the list's place, "No saved servers yet." and under it "Sign in to an Immich server
  and it is kept here."; Sign In… and Done as above.

### Settings… (☰ → Settings…, ⌘,)

1. Title: Settings.
2. Appearance (label above): As the System · Light · Dark (segments, As the System first and the default).
3. Data (label above): the data folder's path (`~/Library/Application Support/Gallery Syncher` on the Mac, the system's own
   place on Linux and Windows), and under it what it holds: saved servers, the record of past transfers, these
   settings.
4. Done (default). Changes apply at once.

### About Gallery Syncher (☰ → About Gallery Syncher)

Centred, top to bottom: the app icon (`app/assets/icon-256.png`, 64 pt) · Gallery Syncher · "Version
0.1.12" (from `scripts/version.sh`) · the tagline "Moves photos and videos, with their metadata, between a folder,
Immich, iCloud Photos and Google Photos." · "By dunkelherzmann. A testing app, provided as is." · Done (default,
centred).

### Gallery Syncher Help (☰ → Gallery Syncher Help, ⌘?)

1. Title: Gallery Syncher Help.
2. Numbered steps, as wide as the notice line under them:
   1. Sign in to your Immich server with the picker at the top left.
   2. Choose From and To, or drop files or folders on the window.
   3. The figures show what will be transferred, and what the destination already has.
   4. Untick files you want to skip, then Start. Pause lets the files in progress finish; Cancel stops after them.
   5. Hover over a failed file to see why; Retry Failed tries every failed file again.
3. A notice line in the main window's style: "Your files are only ever copied: never changed or deleted, here or
   at the destination."
4. Done (default).

## Hover text and shortcuts

| Control | Hover text | Shortcut |
|---|---|---|
| Server picker | Which Immich server to use, and whether you're signed in. Choose Sign In… to add one. | — |
| 📌 Keep on Top | Keep this window above other windows. | ⌥⌘T (Linux: Ctrl+Shift+T) |
| ☰ | Main menu: servers, Google account, settings, transfer commands, back up and restore. | — |
| From picker | Where the photos and videos come from. | — |
| Google Takeout source pop-up | Read the Takeout archives from Google Drive, or from files on this computer. | — |
| Source Choose… | Choose the folder (or archives) to read. You can also drop files or folders on the window. | ⌘O |
| Album picker | Which albums to copy: all of them, or the ones you tick. | — |
| To picker | Where they go. For Immich, the server chosen at the top. | — |
| Album pop-up (To = Google Photos) | Which Google Photos albums the files go into (albums this app makes). | — |
| Drive label (To = Google Drive) | Files go into the folder Syncher at the top of your Google Drive, each in a folder named after its first album; files in no album go into Syncher itself. | — |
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
| Clear | Empty the list and forget the source, to start again. No files are touched. | ⌘K |
| Name heading | Sort by name, A to Z; click again for Z to A. | ⌃⌥⌘1 (Ctrl+Alt+1) |
| Size heading | Sort by size, smallest first; click again for largest first. | ⌃⌥⌘2 (Ctrl+Alt+2) |
| State heading | Sort by state: waiting, active, done, already there, failed; click again to turn it round. | ⌃⌥⌘3 (Ctrl+Alt+3) |
| Date heading | Sort by the date inside each file, oldest first; click again for newest first. | ⌃⌥⌘4 (Ctrl+Alt+4) |
| Sign In: Trust certificate | Accept this server's own certificate. Its fingerprint is shown here. | — |
| Sign In: Cancel / Sign In | Close without saving. / Check the password and save this server. | esc / ↩ |
| Unlock: Administrator Password | The password you chose to lock the saved servers. | — |
| Unlock: Cancel / Unlock | Carry on without the saved servers; unlock them later from the server picker. / Open the saved servers. | esc / ↩ |
| Choose: Administrator Password / Type it again | Asked for each time the app starts. It can't be recovered; if it's lost, sign in to the servers again. / The same password, to catch a typing mistake. | — |
| Choose: Cancel / Save | Use this server now without saving it. / Lock this sign-in, and the ones you add later, with this password. | esc / ↩ |
| Servers: row | The server's name, address and the email you signed in with. | — |
| Servers: Use | Use this server for Immich from now on. | — |
| Servers: Sign Out | Sign out on this server and forget its sign-in. | — |
| Servers: Sign In… / Done | Add another server. / Close. | — / ↩, esc |
| Settings: Appearance | Follow the system's light or dark look, or always use one. | — |
| Settings: Data path | Where the app keeps its data. Back Up App Data… in ☰ saves it to one file. | — |
| Settings / About / Help: Done | Close. | ↩, esc |

## Google Account sheet (round 6, 2026-11-29, pending approval)

Replaces "Mocked later: Google Account…" above. Pictures (light and dark):

| Picture | What it shows |
|---|---|
| `google-account-none-*` | No client imported: the line on why, Import Client File…, Sign In dimmed; the pointer on Setup Guide shows its hover text |
| `google-account-wrong-file-*` | A Web application client file was chosen: the error line under the client box; nothing changed |
| `google-account-client-*` | Client imported, not signed in: project and client ID, Replace Client File…, Sign In with Google… |
| `google-account-waiting-*` | After Sign In with Google…: waiting for the browser, Copy Link and Cancel; Replace Client File… dimmed |
| `google-account-signed-in-*` | Signed in: "Signed in to Google", what the app can do, Sign Out (pointer on it, hover text), the Testing note |
| `google-account-row-hover-*` | The same with the pointer on the account row: its hover text |
| `google-account-ended-*` | The sign-in has ended (or failed): "Not signed in" and the reason, Sign In with Google… again |
| `to-google-signed-out-*` | The main window, Folder → Google Photos with no Google sign-in: the album pop-up, the notice line with Sign In…, the empty list saying "Not signed in to Google", Start dimmed |
| `to-google-signed-out-hover-*` | The same with the pointer on the notice's Sign In…: its hover text |

Opened from ☰ → Google Account…, from the Google Takeout slot's "Not signed in" (Google Drive), and from To = Google
Photos when there is no Google sign-in. A sheet like the others, 600 pt wide like Servers… (each part is a two-line
block with its button at the right); its height follows its content (32 pt, then the button row).

1. Title: Google Account.
2. One line, two at this width: "Sending to Google Photos or Google Drive and reading Takeout from Google Drive need
   your own Google Cloud client. It is free and made once, in about ten minutes."
3. **Google Cloud client** (label above), a box with one row:
   - None: hollow dot, "No client imported", under it "The .json file Google Cloud gives you (step 6 of the
     guide)." · **Import Client File…** (a file dialog for `.json`; dropping the file on the sheet does the same).
   - Imported: dot, the project ID (bold) and "Project", under it "Client ID" and the ID, shortened in the middle
     (full in hover). The secret is never shown. · **Replace Client File…** (dimmed while waiting for the browser).
   - A wrong file (`google-account-wrong-file`) shows one line under the box in the error style: "This is a "Web
     application" client. Import a Desktop app client (step 6 of the guide)." or "This isn't a Google client
     file." Nothing is changed; the line goes at the next import.
4. **Google account** (label above), a box with one row:
   - No client: hollow dot, "Not signed in", "Import a client file first." · Sign In with Google… dimmed.
   - Client, signed out: hollow dot, "Not signed in", "You sign in on Google's own page, in your browser." ·
     **Sign In with Google…**.
   - Waiting: the hashing spinner, "Waiting for the browser…", "Finish signing in on the Google page that opened."
     · **Copy Link** (a button: copies the sign-in address, for when no browser opened) · **Cancel** (stops
     listening; nothing saved). Done also cancels.
   - Signed in: dot, "Signed in to Google" (bold; the project stays in the client box). The app doesn't know the
     account's address: `SCOPES` has no `openid`/`email`, and none are added (decided 2026-11-29). Then three ticked
     lines: "Adds photos and videos to Google Photos, in albums it makes", "Saves files in its own Syncher folder in
     Google Drive" and "Reads your Takeout archives in Google Drive" (from `SCOPES`) · **Sign Out**, centred on the block (revokes the token at Google and removes it from
     the vault; nothing in Google Photos or Drive is touched).
   - Ended or failed: the error icon, "Not signed in" (bold), under it the reason in the normal text colour: "The
     Google sign-in has ended. Sign in again." (refresh token refused, e.g. after 7 days in Testing), "Google
     refused the sign-in: this account isn't a test user of your client." (access blocked), "You declined access
     in the browser." (access denied) · **Sign In with Google…**.
5. The section gap above it (as between the client and account boxes), only when signed in and Google said the sign-in is time-limited (the token answer carries
   `refresh_token_expires_in`; unknown until checked with his client), a notice line in the main window's style:
   "Your client is in Testing, so Google ends this sign-in after 7 days (on <date>). Publishing it in Google Cloud
   stops that; the guide shows how."
6. **Setup Guide** (bottom left) · **Done** (default, bottom right; esc and ↩).

Importing a different client forgets the Google sign-in (its token only works with the client that made it), as
`gallery-syncher google-client` does. The vault is the same one: if the saved servers are locked, Import and Sign In
first ask for the Administrator Password (the Unlock sheet), and the client goes in with the servers.

### Hover text (Google Account sheet)

| Control | Hover text | Shortcut |
|---|---|---|
| ☰ Google Account… | Your own Google Cloud client and the Google sign-in, for Google Photos and Takeout in Google Drive. | — |
| Client row | The Google Cloud project and client ID you imported; the full client ID. | — |
| Import Client File… | Choose the .json file you downloaded from Google Cloud. You can also drop it here. | ⌘O |
| Replace Client File… | Import another client file. You'll need to sign in to Google again. | — |
| Account row (signed in) | What the app can do. In Google Photos it sees only what it added; in Drive it can read your files, and looks only for Takeout archives. | — |
| Sign In with Google… | Opens Google's sign-in page in your browser. | — |
| Copy Link | Copy the sign-in address, to open it in a browser yourself. | — |
| Cancel (waiting) | Stop waiting for the browser; nothing is saved. | esc |
| Sign Out | Sign out here and cancel the app's access at Google. Nothing is deleted. | — |
| Testing note | Google Cloud, Audience, Publish app: then the sign-in lasts. | — |
| Setup Guide | Open the step-by-step guide to making your Google Cloud client, in your browser. | — |
| Done | Close. | ↩, esc |
| Notice Sign In… (main window) | Open Google Account… to import your client or sign in. | — |

### Main window: To = Google Photos with no Google sign-in (`to-google-signed-out`)

Belongs with part 3 (route row) and part 4 (notice line) of the main window above.

- The To slot is the album pop-up, framed with its chevron, "Albums named as at the source", filling the route row
  to the right edge in line with ☰ (as built).
- The notice line, in place of "Google Photos can't receive favourites." (which comes back once signed in), says
  "Not signed in to Google. Sign in to send to Google Photos." in the normal text colour, with one button at its
  right, **Sign In…** (inset from the line's right edge as the icon is from its left, 4 pt above and below), which opens the Google Account sheet (whatever its state: no client, or signed out, or
  ended). It replaces today's footer text "Not signed in to Google. Sign in with: gallery-syncher google-login".
- As built, nothing is scanned until signed in: the figures read "—" and the list's drop area says only "Not
  signed in to Google", with Choose….
- Footer: "Sign in to Google to start"; Start dimmed. Once signed in (the sheet's Done), the notice line changes
  back, the source is scanned and Start becomes the default button.
- The same line and button show for From = Google Takeout with Google Drive chosen ("Not signed in to Google. Sign
  in to read Takeout from Google Drive."), not drawn.

## Row hover preview (round 7, approved 2026-11-29)

Mockups: `hover-thumbnail-photo-*` (a photo), `hover-thumbnail-video-*` (a video), `hover-thumbnail-none-*` (no
picture possible: a photo inside a `.tgz` Takeout archive). Rows R1 to R6 in `references.md`.

- **Where:** inside the row's existing hover box (row 7's hover text), never a second box. The picture sits left of
  the text, both top-aligned; the text is unchanged (bold full path, size, albums, the failure reason when failed).
  The box opens where the row's hover box always has (its left edge at the list's left, below the row); the text
  keeps the width it had without the picture, so a path and its date stay on one line.
  Left, not above: the text is two to four short lines, so a picture above would make the box twice as tall and
  cover more rows; left keeps it one picture high.
- **Size:** a fixed 160 × 160 slot (a quiet tile in the panel colour, thin border, small round corners). The picture
  fits inside with its aspect kept: 160 wide for landscape, 160 tall for portrait, centred. The slot never changes
  size, so the box never jumps between loading, picture and no picture.
- **Video:** from the system's own decoder (AVFoundation on the Mac, the shell's thumbnail on Windows, on Linux
  GNOME's cached picture or else GStreamer, part of GNOME and of the Flatpak runtime): its first frame (or a frame from about a second in, if the first is black), with a small dark pill at
  the picture's bottom right holding a white play mark and the length (`1:42`, `12:05`, `1:02:10`). Length unknown:
  the play mark alone. Nothing plays.
- **Live Photo pairs:** the photo row shows the still; the `.MOV` row shows its frame with the play mark.
- **Loading** (usually under a quarter second): the same empty tile, without a mark and without a spinner; the
  picture replaces it in place when ready. Not drawn separately: it is the `none` tile minus its mark. Pictures
  are made off the UI thread, at most 160 px, and the last few hundred are kept, so moving back over a row shows
  its picture at once.
- **No picture possible** (inside a `.tgz`, damaged or unreadable file, a format the system can't draw, an iCloud
  original not on this Mac, Takeout still on Google Drive): the tile keeps a plain photo mark (or a film mark for a
  video), in the faint text colour. No error wording; a failed file's reason is already in the text.
- **Hover-text table:** the "Row" entry reads "Path, size, albums and the full server message when it failed, beside
  a small picture of the file."
