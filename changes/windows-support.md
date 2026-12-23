### Added

- **Windows build of the GPUI interface**: the GPUI workspace now builds for
  Windows (`x86_64-pc-windows-msvc`) and can be cross-compiled from macOS with
  `gpui/tools/build_windows.sh`, which packages a portable ZIP and an NSIS
  installer with `gpui/tools/package_windows.sh`. Windows gets its own
  single-instance channel (a named pipe), global shortcut (`RegisterHotKey`),
  notification-area icon, native open/save/folder dialogs, Explorer reveal,
  Recycle Bin, sound playback, start-with-Windows and torrent-handler registry
  entries, and hides the window to the notification area instead of closing.