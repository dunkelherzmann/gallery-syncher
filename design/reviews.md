# Design reviews

One line per Designer verdict and per approval by Herbert, newest last, written by
`~/.agents/library/herberts-preferences/scripts/review-log.py`. The commit is the one the review judged
(`+changes`: uncommitted work on top of it, committed together with this line).

- 2026-11-28 · main window mockups (design/main-window-*, first-run-*, sign-in-*, sign-in-failed-*, icloud-ready-*, immich-to-google-paused-*, takeout-drive-*) · Herbert APPROVED · @ aebf219 · recorded afterwards from the spec's "mockups approved 2026-11-28"
- 2026-11-28 · main window as built (app/src/ui.rs, theme.rs) · Designer FAIL, 8 high · round 1 · @ 79d078d · recorded afterwards from the session
- 2026-11-28 · main window as built (app/src/ui.rs, theme.rs) · Designer FAIL, 2 high · round 2 · @ ef7e3ce · recorded afterwards; fixes since in c4be64e, no round 3 yet
- 2026-11-28 · small sheet mockups (design/unlock-*, choose-password-*, servers-*, settings-*, about-*, help-*) · Designer FAIL, 1 high · round 2 · @ ef7e3ce+changes · recorded afterwards
- 2026-11-28 · small sheet mockups · Designer FAIL, 1 high · round 3 · @ eebd4ad+changes · recorded afterwards
- 2026-11-28 · small sheet mockups · Designer PASS, 0 high · round 4 · @ eebd4ad+changes · recorded afterwards; committed in c28f670; awaiting Herbert's approval
- 2026-11-28 · app icon (icon/icon.svg) · Designer FAIL, 2 high · round 1 · @ c28f670+changes · recorded afterwards
- 2026-11-28 · app icon (icon/icon.svg) · Designer FAIL, 2 high · round 2 · @ c28f670+changes · recorded afterwards
- 2026-11-28 · app icon (icon/icon.svg) · Designer FAIL, 3 high · round 3 · @ c28f670+changes · recorded afterwards
- 2026-11-28 · app icon (icon/icon.svg, icon-small.svg) · Designer FAIL, 1 high · round 4 · @ c28f670+changes · recorded afterwards
- 2026-11-28 · app icon (icon/icon.svg, icon-small.svg) · Designer PASS, 0 high · round 5 · @ c28f670+changes · recorded afterwards; its centring hint was then applied in 12fa884
- 2026-11-28 · app icon as committed (icon/icon.svg @ 12fa884) · Designer PASS, 0 high · round 6 · @ 12fa884 · recorded afterwards; its one low point (the hint measured an invisible ring) undone in 41de331, which restores the round-5 drawing
- 2026-11-28 · small sheet mockups (design/unlock-*, choose-password-*, servers-*, settings-*, about-*, help-*) · Herbert APPROVED · @ 0213827 · "approve them and keep going"
- 2026-11-28 · small sheets as built (app/src/ui.rs dialogs; snapshots unlock, choose-password, servers, settings, about, help, sign-in) · Designer FAIL, 4 high · round 1 · @ 7247676+changes
- 2026-11-28 · small sheets as built (app/src/ui.rs dialogs; snapshots incl. sign-in-failed, choose-password-filled) · Designer FAIL, 2 high · round 2 · @ 7247676+changes
- 2026-11-28 · small sheets as built (app/src/ui.rs dialogs; snapshots unlock, choose-password, servers, settings, about, help, sign-in) · Designer PASS, 0 high · round 3 · @ 7247676+changes · lows left: Sign In checkbox-to-buttons gap ~38 pt, faint light checkbox, three Sign In states unpictured
- 2026-11-28 · automatic albums mockups (design/auto-albums-*, auto-albums-menu-*, auto-albums-ml-off-*, settings-auto-albums-*) · Designer FAIL, 1 high · round 1 · @ a676bfb+changes
- 2026-11-28 · Linux window as built (snapshots-linux, design/linux-real, theme.rs gnome()) · Designer FAIL, 5 high · round 1 · @ 633349a · recorded at e60797a's parent work; fixes since in e60797a, 633349a
- 2026-11-28 · Linux window as built (snapshots-linux, design/linux-real) · Designer PASS, 0 high · round 2 · @ 0a1d013 · lows: log-out notice unpictured; header buttons a little wider (Inter); Apple Export slot in layout.md awaits Herbert
- 2026-11-28 · Windows port window (theme.rs explorer, app/tests/snapshots-windows, real app on Windows 11) · Designer FAIL, 1 high · round 1 · @ c49d991 · judged c49d991: light picture missing, semibold lost off the Mac, no From-list or iCloud-not-set-up pictures; fixed in 1c413d8..e3a51bc
- 2026-11-28 · Windows port window (theme.rs explorer, app/tests/snapshots-windows, real app on Windows 11) · Designer FAIL, 1 high · round 2 · @ fec8538 · judged e3a51bc: iCloud-not-set-up message cut off in the footer; fixed in 4498388
- 2026-11-28 · Windows port window (theme.rs explorer, app/tests/snapshots-windows, real app on Windows 11) · Designer PASS, 0 high · round 3 · @ fec8538+changes · 1 low kept: the short reason shows in footer and empty list, as the Mac shows every route reason
- 2026-11-28 · Windows port From list pictures (app/tests/snapshots-windows/from-list-*), regenerated after round 3 · Designer PASS, 0 high · round 4 · @ 2d420f1 · same low as round 3 kept (short reason in footer and empty list, as the Mac does)
- 2026-11-29 · merged ports: Linux menus (Help F1), Windows Apple Export ready (snapshots-linux/*-menu-*, snapshots-windows/apple-export-ready-*) · Designer PASS, 0 high · round 1 · @ b13ae15+changes · lows: no hover picture of the Apple Export slot; real Windows frame with Apple Export not pictured; F1 not yet in design/layout.md (it has Herbert's uncommitted edits)
- 2026-11-29 · ☰ menu Quit/Exit item (snapshots*/{main,edit,view}-menu-*) · Designer FAIL, 1 high · round 1 · @ c52eb83+changes · judged at a793cc7: Linux/Windows pictures not yet redrawn
- 2026-11-29 · ☰ menu Quit/Exit item (snapshots*/{main,edit,view}-menu-*) · Designer PASS, 0 high · round 2 · @ c52eb83+changes · judged at 150e76e; lows: no hover picture of the item, first-run mockup not redrawn
- 2026-11-29 · To = Google Photos window (snapshots/{to-list,to-google,google-not-signed-in,google-album-*}-*) · Designer FAIL, 2 high · round 1 · @ 6674c51+changes · at deb5621~: favourites notice missing, album slot text not pop-up
- 2026-11-29 · To = Google Photos window (snapshots/{to-list,to-google,google-not-signed-in,google-album-*}-*) · Designer FAIL, 1 high · round 2 · @ 6674c51+changes · at deb5621: drop-zone Choose… cut the border
- 2026-11-29 · To = Google Photos window (snapshots/{to-list,to-google,google-not-signed-in,google-album-*}-*) · Designer FAIL, 1 high · round 3 · @ 6674c51+changes · at 9cae5c1: Mac passes; high = Linux/Windows pictures not drawn yet
- 2026-11-29 · Google Account sheet mockups (design/google-account-*, to-google-signed-out-*) · Designer FAIL, 2 high · round 1 · @ 6674c51+changes · address the app can't know; no signed-out To picture
- 2026-11-29 · Google Account sheet mockups (design/google-account-*, to-google-signed-out-*) · Designer FAIL, 1 high · round 2 · @ 6674c51+changes · album slot drawn as text
- 2026-11-29 · Google Account sheet mockups (design/google-account-*, to-google-signed-out-*) · Designer PASS, 0 high · round 3 · @ 6674c51+changes · 5 lows: more hover pictures, dark row hover faint, row hover text vs table, Drive Takeout signed-out not drawn, spacing unmeasured
- 2026-11-29 · To = Google Photos window (snapshots*/{to-list-google,to-google,google-not-signed-in,google-album-*}-*) · Designer PASS, 0 high · round 4 · @ f1c7c2f+changes · at f1c7c2f, Mac/Linux/Windows; lows: To chevron gap on Linux/Windows, interim sign-in footer until the sheet, no installed-frame/Immich-route/To-hover pictures
- 2026-11-29 · Google Account sheet mockups (design/google-account-*, to-google-signed-out-*) · Herbert APPROVED · @ fd98a72+changes · with the four recommendations: Setup Guide opens in the browser; Sign Out also revokes at Google; one Google account; Testing note only when Google says the sign-in ends
- 2026-11-29 · Google Account sheet, built (snapshots/google-account-*, to-google-signed-out-*, menus) · Designer PASS, 0 high · round 1 · @ 4cfe919+changes · Mac only at 4cfe919; lows: Linux/Windows not judged yet, real frame, more hover pictures, Sign Out hover covers a line
- 2026-11-29 · Google Account sheet, built, Linux/Windows (snapshots-*/google-account-*) · Designer FAIL, 1 high · round 2 · @ 3e75943+changes · None row text under Import Client File… off the Mac
- 2026-11-29 · Google Account sheet, built, Linux/Windows (snapshots-*/google-account-*) · Designer FAIL, 1 high · round 3 · @ 3e75943+changes · signed-in ticked line nearly touched Sign Out off the Mac
- 2026-11-29 · Google Account sheet, built, Mac/Linux/Windows (snapshots*/google-account-*) · Designer PASS, 0 high · round 4 · @ 3e75943+changes · at 3e75943; lows: Sign Out hover covers a line, 'makes' wraps alone off the Mac, Linux dark row hover faint, frame/hover pictures, Client ID wraps off the Mac
- 2026-11-29 · drop files or folders on the list box, Mac/Linux/Windows (snapshots*/first-run-*, dropped-items-*) · Designer PASS, 0 high · round 1 · @ cc5aeee+changes · judged at c319a09 (+ other sessions' uncommitted auto-albums hunks in design/); lows: no hover pictures of the N items list or the changed hover texts, layout.md slot line (added 137efb8), destination path cut off on Linux/Windows (unchanged field)
- 2026-11-29 · Linux window through XWayland, GNOME's title bar (target/pictures/linux-xwayland-*.png) · Herbert APPROVED · @ d3e3f97+changes · "Looks good, finish it"
- 2026-11-29 · Linux window through XWayland, GNOME's title bar (target/pictures/linux-xwayland-window-*, files-*) · Designer PASS, 0 high · round 2 · @ 9d9ec7a+changes · round 1 FAIL: no light picture; low: light title bar stands apart only faintly (GNOME's own frame, Herbert's call)
- 2026-11-29 · Row hover preview mockups (design/hover-thumbnail-*) · Designer PASS, 0 high · round 1 · @ 7c9385c+changes · lows: box taller than the text (160 tile), loading and failed states not drawn, light box edge, dark row hover faint
- 2026-11-29 · Row hover preview mockups (design/hover-thumbnail-*) · Herbert APPROVED · @ 7c9385c+changes · "Approve, build it" (160-point picture left of the path)
