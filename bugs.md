# Bugs

- [x] The server refused every .mp4 (2026-11-28): Immich 3 wants a video's `duration` as whole milliseconds, the app sent "H:MM:SS.fff" (older servers' format), so uploads got 400 "Validation failed". Now sent per server version; errors also name the rejected field.
