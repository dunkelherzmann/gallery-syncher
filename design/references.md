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
