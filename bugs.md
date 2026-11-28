# Bugs

- [x] The server refused every .mp4 (2026-11-28): Immich 3 wants a video's `duration` as whole milliseconds, the app sent "H:MM:SS.fff" (older servers' format), so uploads got 400 "Validation failed". Now sent per server version; errors also name the rejected field.
- [x] From iCloud Photos nothing was ever "Already there" (2026-11-28): Photos files can't be hashed before sending, and the server's "duplicate" answer to the upload was counted as Done. Now shown as Already there.
- [x] The Linux window stayed dark when GNOME was set to light (2026-11-28, found in testing): under Wayland winit can't tell egui the system's appearance. The app now reads GNOME's colour scheme from the desktop portal and follows it while running (checked live both ways on the Linux machine).
  - [x] Linux
