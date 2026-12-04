# Gallery Syncher: where each part of the mockup comes from

Rough draft, round 3, 2026-11-28. Numbers match the orange markers on the pictures listed in `layout.md`. Findings
(`fnd_N`) are in `.investigation/design-refs.cany` (untracked). We take ideas only: no icons, text, colours or
control shapes come from these apps.

Apps studied, and why:

- **Immich mobile** (source, `mobile/lib/pages/backup`, `widgets/forms/login`): the app whose upload we match.
  Its backup screen and login are the closest to what we do.
- **Immich web** (source, `web/src/routes/UploadPanel.svelte`): the server's own per-file upload list.
- **FileZilla 3** (source, `src/interface/QueueView.cpp`, `queueview_failed.cpp`): a long-lived transfer queue for
  thousands of files, split by state.
- **Transmit 5** (Panic's published help): a Mac transfer app; progress and pause.
- **macOS Image Capture** (Apple's published guide): the stock Mac app for "copy media from here to there".
- Round 4, for the small sheets:
  - **FileZilla 3** again (source, `asksavepassworddialog.cpp`, `loginmanager.cpp`, `sitemanager_dialog.cpp`): it
    locks saved passwords behind one password chosen once, asked for when first needed; and keeps a saved-sites list.
  - **KeePassXC** (source, `src/gui/DatabaseOpenWidget.ui`, `databasekey/PasswordEditWidget.ui`, `AboutDialog.ui`):
    the best-known open-source unlock prompt and choose-a-password pair.
  - **Apple's HIG and AppKit docs** (Settings, Dark Mode, Sheets, Offering help, the standard About panel): what the
    stock Mac apps do for Settings (⌘,), About and Help, and how a sheet closes.

## Main window

| # | Element | From, and why it's proven | Take, change or leave |
|---|---|---|---|
| 1 | Smallest native title bar, app name only | Asked by Herbert (convention 1) | Take. |
| 2 | Server picker with sign-in state (dot + "Signed in", hollow dot + "Not signed in"), at the left of the header row | Asked by Herbert (spec section 4) | Take. Its menu lists saved servers, then Sign In… and Sign Out. It is the only place the server is chosen: To = Immich uses it. |
| 3 | 📌 Keep on Top | Asked by Herbert (convention 9) | Take, next to ☰. |
| 4 | ☰ at the right end of the header row | Asked by Herbert (convention 2) | Take. Items in `layout.md`; drawn open as row 18. |
| 5 | One From → To row at the top: source picker, its path and Choose…, then the destination picker | Image Capture keeps the destination ("Import To") and the action on one bar (fnd_6); Immich mobile puts "what to back up" first (fnd_1) | Change: both ends on one row at the top, read left to right. No device sidebar: we have four sources, a pop-up is enough. Dropping a folder anywhere on the window sets From = Folder (spec 3.1). |
| 6 | Scan summary as five figures: Photos, Videos, Total size, Already there, To transfer | Immich mobile's Total / Backed up / Remainder cards (fnd_1); Immich web's Uploaded / Errors / Duplicates counts (fnd_3) | Change: one row of five, one figure each, no subtitle text. |
| 7 | State filter with a count on each: All, Waiting, Active, Done, Already there, Failed | FileZilla's Queued / Failed / Successful tabs (fnd_4); Immich web's per-state counts (fnd_3) | Change: a segmented filter over one list instead of separate tabs, so "All" stays one click away. Hashing and uploading both count as Active. |
| 8 | Select All, Deselect All, Retry Failed at the right of the filter | Asked by Herbert; Retry Failed is FileZilla's "Reset and requeue all" (fnd_4) | Take. Retry Failed is dimmed when nothing failed. |
| 9 | Rows: checkbox, state icon, name, size, state; a progress bar only on rows being uploaded | Immich web: state icon first, inline bar only while uploading (fnd_3); Transmit: per-file progress at the row (fnd_5) | Take. One figure per row; date, path and hash go in the row's hover text. |
| 10 | Failure reason in the State cell | FileZilla's Reason column for failed files (fnd_4) | Change: no extra column; the short reason sits in State, the server's full message in hover. |
| 11 | Footer: one overall bar, "N of M", speed and time left | Transmit's overview at the bottom (fnd_5); Immich web's "N of M" (fnd_3) | Take. |
| 12 | Cancel, Pause, Start at the bottom right; Start is the default button when ready (`icloud-ready`), dimmed while running | Asked by Herbert (spec 4); Immich mobile uses one Start/Stop toggle (fnd_1); Transmit's Pause lets running files finish (fnd_5) | Change: three buttons, as he asked, never one toggle. Start is dimmed while running; Pause becomes Resume while paused. Pause lets the three running uploads finish, as Transmit does and as the spec says ("between files"). |
| 13 | Empty list before a source is chosen (`first-run`) | No app studied does this well for a folder drop | Ours: a dashed drop area saying "Choose a source, or drop a folder here", with Choose… in it. |
| 14 | A separate error banner under the buttons | Immich mobile (fnd_1) | Leave: failures live in the Failed filter and its count. |
| 15 | Notice line under the route row, with at most one option (`icloud-ready`) | Immich mobile puts its warnings as one line near the action (fnd_1, fnd_2) | Change: one line, only for routes with something to say (iCloud originals, Google favourites, iCloud needs the Mac). The route's one option sits at its right. |
| 16 | Album picker in the source slot when From = Immich, its tick-box menu open (`immich-to-google-paused`); the same picker for To = Google Photos | Immich mobile's "what to back up" album selection with Select at the row end (fnd_1) | Change: a pop-up with "All albums" or tick boxes per album, in the same place the folder path sits. |
| 17 | 🔍 Find field in the list bar | Asked by the review; every file manager the stock apps ship has one | Take: filters the list by name, together with the state filter. |
| 18 | ☰ menu with Transfer, Edit and View submenus (`first-run`) | Asked by Herbert (conventions 2 and 9: every command has a menu item and shortcut) | Ours: the spec's items plus three submenus that carry the window's commands. |
| 19 | Google Takeout source: Google Drive (account state, "N archives found") or files on this computer (`takeout-drive`) | Spec 3.4 (Takeout delivered to Drive every two months); Image Capture's source-then-items flow (fnd_6) | Ours: no app studied reads Takeout from Drive; the slot's pop-up chooses where the archives are. |
| 20 | Hover text on a row: path, date taken, the full server message (`main-window`) | Immich web gives each state icon a title (fnd_3); convention 8 (details in hover) | Take. |

## Sign In sheet

| # | Element | From, and why it's proven | Take, change or leave |
|---|---|---|---|
| S1 | A sheet on the main window: Server URL, Email, Password, Name for the saved server | Asked by Herbert; Immich mobile's field order, URL first (fnd_2) | Take. |
| S2 | The URL is checked before signing in, and the result shows under it ("Server found: Immich 2.3", or what failed, e.g. the certificate: `sign-in-failed`) | Immich mobile checks the server on Next and warns on redirects (fnd_2) | Change: one sheet, not two steps; the check runs when the URL field is left and its result is one line. A redirect is shown in that line, never followed silently. |
| S3 | Trust this server's self-signed certificate, off | Asked by Herbert; Immich mobile shows server warnings as a banner (fnd_2) | Take. Ticking it shows a one-line warning under it and the certificate's fingerprint in hover. |
| S4 | Cancel first, Sign In as the default button | Asked by Herbert | Take. Sign In is dimmed until email and password are filled; it runs the URL check itself (layout.md, Sign In part 7). |
| S5 | Name filled from the server's host name ("photos.family.lan"), editable | Decided for Herbert (round 2) | Take. |
| S7 | A refused login is a line under Password; the sheet stays open (`sign-in`) | Immich mobile shows a failed login as a message and keeps the form (fnd_2) | Change: a line in place of a toast, so it stays until the next try. |
| S6 | OAuth and passkey buttons | Immich mobile (fnd_2) | Leave: the spec signs in with email and password only. |

## Small sheets (round 4)

Findings fnd_7 to fnd_10 are this round's (`.investigation/design-refs.cany`).

| # | Element | From, and why it's proven | Take, change or leave |
|---|---|---|---|
| P1 | Unlock Saved Servers: one sheet at start with one password field and one plain line on why (`unlock`) | Asked by Herbert (spec 1: the vault behind an Administrator Password); FileZilla asks for its one password when a saved one is first needed (fnd_7); KeePassXC's unlock is a headline and one field (fnd_8) | Take, shown at start only when saved servers exist. No key file, hardware key or "remember" box: the spec has none. |
| P2 | A wrong password shows as one line under the field; the sheet stays open | KeePassXC shows the error inside the dialog (fnd_8); FileZilla uses a separate message box (fnd_7) | Take KeePassXC's way, as the Sign In sheet does (S7): the line stays until the next try. |
| P3 | Cancel carries on without the saved servers; Unlock is the default | Asked by Herbert; FileZilla's prompt has OK / Cancel (fnd_7) | Take. After Cancel the picker reads "Saved servers locked" and its menu offers Unlock Saved Servers…. |
| P4 | Choose an Administrator Password after the first successful sign-in (`choose-password`) | Asked by Herbert; FileZilla asks for its password the first time one would be saved (fnd_7) | Take: asked once, when there is first something to lock, never at first start. |
| P5 | One plain line on what it protects | Asked by Herbert; FileZilla's warning line (fnd_7) | Change: what it protects and when it's asked for, in everyday words; "can't be recovered" goes in the field's hover text, not a second line. |
| P6 | Password and Type it again, with "Use at least 8 characters." under the first | FileZilla (password, repeat, at least 8 characters) and KeePassXC (enter, confirm) (fnd_7, fnd_8) | Take, 8 characters as FileZilla (decided 2026-11-28). |
| P8 | "The two passwords differ." under the second field, which is emptied (`choose-password-error`) | FileZilla refuses a mismatch in a message box (fnd_7); KeePassXC keeps errors in the dialog (fnd_8) | Change: a line in place, as P2 and S7. |
| P7 | Cancel and Save | Asked by Herbert | Take. Cancel keeps this run signed in without saving anything. |
| L1 | Servers… as a sheet listing the saved servers (`servers`) | Asked by Herbert; FileZilla's Site Manager keeps saved sites in one list (fnd_9) | Change: a flat list, no folders, Rename or Duplicate: the spec has none. |
| L2 | Each row: name, then URL · email under it | Asked by Herbert | Take: two short lines, nothing else (convention 8); the token stays out of sight. |
| L3 | The one in use marked with a dot and "In use" | The header picker's dot (row 2) | Take, so the sheet and the picker use one sign. Sign Out removes the row (decided 2026-11-28). |
| L4 | Use and Sign Out on each row | Asked by Herbert; FileZilla's Connect acts on the chosen site (fnd_9) | Change: buttons on the row, so no selection is needed first. Use is dimmed on the one in use. |
| L5 | Sign In… at the bottom left, Done at the bottom right | Asked by Herbert; HIG: Done closes a sheet once finished (fnd_10) | Take. Sign In… replaces this sheet with the Sign In sheet (one sheet at a time, fnd_10). |
| L6 | No saved servers: one line and the same two buttons (`servers-empty`) | None of the apps studied shows an empty state for saved servers | Ours: one plain line in the list's place, Sign In… beside it. |
| L7 | Hover text on a row's buttons (`servers`: Sign Out) | Convention 9 (every control explains itself); the main window's row hover (row 20) | Take: what the button does, without repeating its name. |
| T1 | Settings as a sheet opened with ⌘, (`settings`) | Asked by Herbert; HIG: ⌘, opens settings, which hold options changed rarely (fnd_10) | Change: a sheet on the one window instead of a separate settings window, as the other sheets are. |
| T2 | Appearance: As the System, Light, Dark | Asked by Herbert; the system's own Appearance setting has Auto, Light and Dark (fnd_10) | Take, As the System first and the default. The HIG advises against an app-level appearance setting (fnd_10); he asked for it, so it stays. |
| T3 | Where the app keeps its data, as one line and what it holds | Asked by Herbert (spec 6) | Ours: no app studied shows this; read-only text, no new option. |
| A1 | The app icon at the top (`about`) | The stock About window shows icon, name, version and a credits line (fnd_10) | Take: icon, then name. The icon is the app's own (`app/assets/icon-256.png`), 64 pt, centred. |
| A2 | Name and version | Stock About window (fnd_10); FileZilla and KeePassXC show the same first (fnd_7, fnd_8) | Take. Leave the build information and contributor tabs FileZilla and KeePassXC add. |
| A3 | The one-line tagline | Asked by Herbert | Take (it wraps to two lines at this width). |
| A4 | "By dunkelherzmann. A testing app, provided as is." | Asked by Herbert; the stock About's credits line (fnd_10) | Take. |
| A5 | Done, centred | Asked by Herbert | Take. |
| H1 | Help as a sheet opened with ⌘? (`help`) | Asked by Herbert; HIG: help short and tied to the task (fnd_10) | Change: a short sheet in place of a Help Book, since the app has one window and one task. |
| H2 | Five numbered steps in the order of the window | Asked by Herbert | Ours: each step names the control as it reads on screen. |
| H3 | Files are never changed or deleted | Asked by Herbert (spec 6) | Take, in the main window's notice-line style (row 15). |

## Automatic albums (round 5, 2026-11-28, pending approval)

Findings fnd_11 to fnd_19 are this round's (`.investigation/design-refs.cany`). Apps studied, and why:

- **Immich web** (source, `web/src/routes/(user)/explore`): the server the albums go to; its Explore page is
  the closest thing it has to automatic albums.
- **PhotoPrism** (source, `internal/photoprism/moments.go`): an open-source library that makes albums on its own
  (Moments) by month, country, state and label.
- **Apple Photos for Mac** (Apple's published guide): the app Herbert named; Memories and People.
- **Google Photos** (Google's published help): trips made on their own, suggested groups, live albums of people.
- **Lightroom Classic** (Adobe's help, by search) and **digiKam** (published docs): rule-based collections and
  suggested faces you confirm or reject.
- **JetBrains IDEs' MCP server settings** and **Zed's local-model settings** (published docs): how other apps
  connect Claude Code, Codex and others, and how they pick a local Ollama model.

| # | Element | From, and why it's proven | Take, change or leave |
|---|---|---|---|
| B1 | Automatic Albums… in ☰, opening a sheet (`auto-albums-menu`) | Apple Photos keeps Memories in its own place in the sidebar, apart from the library (fnd_14); Immich has a separate Explore page (fnd_11); conventions 2 and 9 (every command in ☰ with a shortcut) | Change: no sidebar or second mode in a one-task window; a ☰ item opening a sheet, like Servers… and Settings…. |
| B2 | One sheet that suggests, then creates on Create | Google Photos offers suggested groups to accept (fnd_15); digiKam's suggested faces wait for Confirm (fnd_17); spec 7 ("suggest, then create") | Take. PhotoPrism makes its albums without asking (fnd_13): leave that. |
| B3 | Suggestions grouped by kind, each group with a tick box and a count | Immich's Explore stacks People, Places, Memories as sections (fnd_11); Apple builds memories around a person, place or event (fnd_14) | Change: four groups in one list (Trips, Events, People, Themes), with a tick box per group so a whole kind is skipped in one click. |
| B4 | Every row ticked by default | Asked by Herbert (spec 7) | Take. |
| B5 | Photo count at the row's right | Immich mobile's counts (fnd_1); convention 8 (one figure per row) | Take. Places and the photo/video split go in the row's hover text. |
| B6 | Five small thumbnails per row, round for people | Immich's Explore: one row of thumbnails per section, people round (fnd_11) | Change: five per album, no "View all"; the sheet is for choosing, not browsing. |
| B7 | An album made earlier shows "Made by Gallery Syncher" and "+N" new photos | Spec 7 (marked in the description; a later run adds to it); PhotoPrism updates its own moments instead of making new ones (fnd_13) | Ours: none of the apps shows which albums are its own; the tag makes it plain before Create. |
| B8 | A field to type a theme, with Find | Apple's "Type to Create" (fnd_14); Immich's smart search (fnd_12) | Change: the phrase runs Immich's smart search and adds a Themes row; no movie, no cloud AI. |
| B9 | A line saying why People and Themes are missing when machine learning is off (`auto-albums-ml-off`) | Immich hides smart-search features silently when it is off (fnd_12); Google Photos needs Face Groups on (fnd_15) | Ours: say why in one line, as the spec asks, rather than hiding without a word. |
| B10 | "N of M albums ticked" and where the names come from, bottom left | The main window's footer line (row 11) | Take: one line, the model named only when one is used. |
| B11 | Cancel · Create (default) | Asked by Herbert; the small sheets' button rule | Take. |
| B12 | A declined or deleted suggestion isn't offered again | PhotoPrism never remakes a deleted moment (fnd_13); digiKam forgets rejections, so they come back (fnd_17) | Take PhotoPrism's way (spec 7). |
| B14 | After Create, rows turn into done / in progress / waiting, with "Making 3 of 11…" and Stop (`auto-albums-making`) | The main window's rows and footer (rows 9, 11); Transmit's Pause lets running files finish (fnd_5) | Take: the same state icons and line as the transfer list; Stop keeps the albums already made. |
| B15 | Nothing to suggest: one line and why (`auto-albums-empty`) | Immich's Explore shows one empty line when it has nothing (fnd_11) | Take, with the reason in plain words. |
| B16 | Server not reachable: the reason and Try Again (`auto-albums-unreachable`) | The Sign In sheet's one-line result (S2, S7) | Take, in the list's place. |
| B13 | A sidebar of saved smart collections that fill on their own | Lightroom Classic (fnd_16) | Leave: rules and a sidebar are more than one window needs; the albums live in Immich. |
| C1 | An "Automatic albums" section in Settings (`settings-auto-albums`) | Asked by Herbert; JetBrains keeps its MCP server in Settings (fnd_18) | Take, below Appearance and Data; the sheet widens to 600 pt like Servers. |
| C2 | The local model's address, Ollama's default as the placeholder | Zed reaches Ollama at an address, localhost:11434 in its example (fnd_19) | Take, empty until typed, so nothing is contacted on its own. |
| C3 | A model pop-up filled from the address, starting on None | Zed lists the installed models in a drop-down (fnd_19); spec 7 (nothing sent until chosen) | Change: None first and the default; vision models marked "sees pictures". |
| C4 | A pop-up of AI apps (Claude Code, Codex, Gemini CLI, Antigravity, Other app) | JetBrains lists detected clients, each with its own config (fnd_18) | Change: no auto-configure (it would write other apps' files); the pop-up only changes the line to copy. |
| C5 | The command to run once, with Copy | JetBrains' Copy Stdio Config (fnd_18) | Take, in a read-only field that wraps; the Administrator Password goes in its place-holder, with one line saying so. |
| C6 | Connect by address, this computer only, as a tick box, off by default (`settings-auto-albums`, `-address`) | JetBrains asks before letting clients in (fnd_18); spec 7 (127.0.0.1 with a token) | Ours: off by default (decided 2026-11-28), so nothing listens until ticked; on runs `gallery-syncher mcp --http <port>`. |
| C7 | Address and token, each with Copy | JetBrains' Copy HTTP Stream Config (fnd_18) | Change: the token shown as dots, copied whole, never displayed; apps send it as `Authorization: Bearer`. |
| C8 | Hover text on Copy saying where the token goes | Convention 9 | Take. |


## Google Account sheet (round 6, 2026-11-29, pending approval)

Findings fnd_20 to fnd_22 are this round's (`.investigation/design-refs.cany`, notes in
`.investigation/design-refs/google/notes.md`). Apps studied, and why:

- **rclone** (published docs, Google Photos backend): the best-known tool that has each user make their own Google
  client, and signs in through the browser and a loopback address, as we do.
- **gphotos-sync** (source docs, `docs/tutorials/oauth2.rst`, `login.rst`): an open-source Google Photos tool built on
  the user's own `client_secret.json`, with a step guide and the 7-day Testing catch.
- **GNOME Online Accounts**, **macOS Internet Accounts** (published help), **Windows Email & accounts** (published
  help): the stock places where each system shows a signed-in Google account and what it's used for.

| # | Element | From, and why it's proven | Take, change or leave |
|---|---|---|---|
| G1 | Google Account… in ☰ opens a sheet (`google-account-*`) | Asked by Herbert (spec 4: ☰ holds Google account…); the Servers sheet (L1) | Take, 600 pt like Servers; also opened from the Takeout slot and To = Google Photos when not signed in. |
| G2 | One line on why: your own free client, made once | rclone now requires an own client (fnd_20); gphotos-sync the same (fnd_21); spec 3.5 | Take, in everyday words; the details live in the guide. |
| G3 | Import Client File… (`.json`), or drop it on the sheet (`google-account-none`) | Asked by Herbert; gphotos-sync takes the downloaded `client_secret.json` (fnd_21) | Change: imported into the vault through a file dialog, not moved by hand to a folder; the CLI's `google-client` does the same. |
| G4 | Setup Guide at the bottom left, opening `docs/google-cloud-setup.md` in the browser | Asked by Herbert; rclone and gphotos-sync both send users to a step guide (fnd_20, fnd_21) | Take: the steps happen in the browser, so the guide opens there, its console links one click away (question 1). |
| G5 | Project and client ID shown, never the secret (`google-account-client`) | Asked by Herbert; the CLI prints the same | Take; the ID shortened in the middle, full in hover. |
| G6 | Sign In with Google… opens the system browser; the row waits, with Copy Link and Cancel buttons (`google-account-waiting`) | rclone: "Waiting for code…" and the link to open by hand (fnd_20); spec 3.5 (system browser, PKCE, loopback) | Change: the wait is a line in the row with two buttons, not a terminal message; Copy Link for when no browser opened. |
| G7 | "Signed in to Google" (the project stays in the client box), and what the app can do, as two ticked lines (`google-account-signed-in`) | GNOME Online Accounts and macOS Internet Accounts list each service an account is used for (fnd_22) | Change: no address, since `SCOPES` has no `openid`/`email` and none are added (decided 2026-11-29); read-only lines, no switches. The hover says the app sees only its own items in Google Photos; `drive.readonly` can read all of Drive, so no claim is made there. |
| G8 | Sign Out, one button, which also revokes the app's access at Google | GNOME's and macOS's one Remove / Delete Account button (fnd_22); GNOME warns its token stays valid at Google (fnd_22) | Change: we revoke the token ourselves, so nothing is left behind; no confirm, since nothing is deleted. |
| G9 | The Testing note: Google ends the sign-in after 7 days, with the date | gphotos-sync warns of the 7-day expiry of an unpublished app (fnd_21) | Ours: shown only when Google's token answer says the sign-in is time-limited (unknown, to check), in the notice-line style (row 15). |
| G10 | Ended or failed: "Not signed in" and the reason under it, Sign In with Google… again (`google-account-ended`) | rclone's reconnect re-runs the sign-in keeping the client (fnd_20); the Sign In sheet's line in place (S7) | Take: the client stays, only the sign-in is redone. |
| G11 | Replace Client File… forgets the sign-in | Asked by Herbert (import for other uses); a token works only with the client that made it (the guide, step 7) | Take; said in its hover text. |
| G12 | Hover text on Setup Guide, Sign Out, the account row (`google-account-row-hover`) and the notice's Sign In… (`to-google-signed-out-hover`), in one weight | Convention 9 | Take. |
| G14 | A wrong file shows one error line under the client box (`google-account-wrong-file`) | The guide's "Web application" client error; the Sign In sheet's line in place (S7, P2) | Take: says which kind of client to make and where in the guide; nothing changes. |
| G15 | Main window, To = Google Photos with no sign-in: the notice line says so, with Sign In… opening Google Account… (`to-google-signed-out`) | The notice line (row 15) and its one control; the Takeout slot's "Not signed in" opening the sheet (row 19) | Ours: replaces the built footer text that sends the user to the command line; as built, nothing is scanned until signed in and the list says "Not signed in to Google"; Start waits for the sign-in. |
| G13 | Several Google accounts, or service switches per account | GNOME and macOS (fnd_22) | Leave: one account per app, as the spec has one vault entry (question 3). |

## Row hover preview (round 7, approved 2026-11-29)

Asked by Herbert: "is it possible to add a pop-up thumbnail view of a file if I hover the pointer over it in from
the list?" Apps looked at, and why: **Immich web timeline** (source read: `web/src/lib/components/assets/thumbnail/`
`Thumbnail.svelte`, `VideoThumbnail.svelte`, `ImageThumbnail.svelte`; notes in
`.investigation/design-refs/hover-preview/`), the destination most transfers go to and the best-known self-hosted
photo grid. **Finder, File Explorer, GNOME Files, digiKam, Lightroom** from what they are known to ship, not looked
at this round: none puts a picture in a list row's hover text (Finder and Lightroom use Quick Look / Loupe on a key,
File Explorer a separate preview pane and a text-only infotip, GNOME Files no row tooltip, digiKam text tooltips
over its own thumbnail grid). So the hover-box picture itself is ours to design; only the details below are
borrowed. No Craft finding ids this round: the shared `design-refs.cany` was not opened while other sessions work
on it.

| # | Element | From, and why it's proven | Take, change or leave |
|---|---|---|---|
| R1 | A picture of the file in the row's hover box, left of the text, 160 px longest side | Asked by Herbert; no file list ships it (above), so it is ours | Ours: one box, not a second pop-up; the text stays as built. |
| R2 | Video: its frame with a play mark and the length | Immich: play icon and `m:ss` / `h:mm:ss` length on every video thumbnail (`VideoThumbnail.svelte`) | Change: one small pill at the bottom right, not over the top edge; nothing plays (Immich plays on hover, too busy for a hover text). |
| R3 | No picture possible: a plain photo or film mark in the tile | Immich shows a neutral grey box and an icon when a thumbnail fails | Take, without Immich's red alert icon: the text already gives a failed file's reason. |
| R4 | Loading: an empty tile of the same size, no spinner | Immich: a grey `bg-gray-300` / dark `bg-gray-700` box (or thumbhash) until the image loads, then a 100 ms fade | Take the same-size quiet box; leave the fade and thumbhash (we have no hash for local files; the wait is short). |
| R5 | Fixed 160 × 160 slot, picture fitted inside | Ours: the box must not jump while the picture loads or between rows | Ours. |
| R6 | Where each source's picture comes from | Ours (sources note below) | Ours. |

Sources (R6): **Folder** and **Apple Export**: the system's own thumbnailer (macOS Quick Look thumbnails, Windows
Shell thumbnails, the freedesktop thumbnail cache on Linux, else our decoder for JPEG/PNG), video frames the same
way. **Google Takeout**: `.zip` entries are read directly; `.tgz` is read start to end only, so no picture (mark);
archives still on Google Drive: no picture. **Immich**: the server's own small thumbnail for the asset (one request,
cached). **iCloud Photos (Mac)**: PhotoKit's thumbnail for the asset, local only, never downloading an original
from iCloud for a hover; none on this Mac: mark.
