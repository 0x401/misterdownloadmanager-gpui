### Added

- **Windows build of the GPUI interface**: the GPUI workspace now builds for
  Windows (`x86_64-pc-windows-msvc`) and can be cross-compiled from macOS with
  `gpui/tools/build_windows.sh`, which packages a portable ZIP and an NSIS
  installer with `gpui/tools/package_windows.sh`. Windows gets its own
  single-instance channel (a named pipe), global shortcut (`RegisterHotKey`),
  notification-area icon, native open/save/folder dialogs, Explorer reveal,
  Recycle Bin, sound playback, start-with-Windows and torrent-handler registry
  entries, and hides the window to the notification area instead of closing.
- **A Windows title bar**: the Windows build draws its own caption — the app's
  name and the system's drag area on the left, minimize, maximize/restore and
  close on the right (Windows' own hit testing, so snapping and double-click
  maximize work) — over the main window, the settings window (minimize and
  close) and the New Task window (drag on its head). Dragging any of them no
  longer needs a system frame the interface never had.

- **A title bar that takes the colours under it**: on the main window the
  caption continues the sidebar's grey as far as the sidebar reaches and is the
  canvas beyond it (as the window's own frame is on macOS), instead of one flat
  strip across the two columns; the settings window keeps a single canvas bar.
