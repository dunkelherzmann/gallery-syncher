# Bugs

- [x] The server refused every .mp4 (2026-11-28): Immich 3 wants a video's `duration` as whole milliseconds, the app sent "H:MM:SS.fff" (older servers' format), so uploads got 400 "Validation failed". Now sent per server version; errors also name the rejected field.
- [x] From iCloud Photos nothing was ever "Already there" (2026-11-28): Photos files can't be hashed before sending, and the server's "duplicate" answer to the upload was counted as Done. Now shown as Already there.
- [x] The Linux window stayed dark when GNOME was set to light (2026-11-28, found in testing): under Wayland winit can't tell egui the system's appearance. The app now reads GNOME's colour scheme from the desktop portal and follows it while running (checked live both ways on the Linux machine).
  - [x] Linux
- [ ] Windows: the window doesn't follow a live light/dark switch (found in testing, 2026-11-28): switching Windows' app mode while Gallery Syncher is open leaves the window and its title bar in the old mode until it is restarted; a fresh start follows the system correctly. Seen with the registry switch plus the `WM_SETTINGCHANGE` "ImmersiveColorSet" broadcast Settings sends; winit 0.30 re-reads the mode on that message only when no theme is forced (egui sends none for System), so the cause is still open; not yet tried through the Settings app itself.
  - [ ] Windows
- [ ] Windows: `live_login_upload_download_and_logout` failed once at its download step in a full `cargo test --workspace` run (found in testing, 2026-11-29, at 65491f2): the command failed with nothing on stderr; the same test passed alone right after and in earlier full runs. The test now prints the command's output too, so the next failure shows why.
  - [ ] Windows
- [ ] Linux: files and folders dropped on the window never reach the app under GNOME on Wayland (found in testing, 2026-11-29): winit 0.30.13 reports file drops only on X11 (its Wayland backend has no drag and drop), and the Flatpak runs on Wayland (`--socket=wayland`). This was already true of the folder drop. Ways out: run the Flatpak on XWayland (drop `--socket=wayland`, keeping `fallback-x11`; GNOME then draws the title bar, and fractional scaling may blur), or wait for winit's Wayland drag and drop.
  - [ ] Linux
