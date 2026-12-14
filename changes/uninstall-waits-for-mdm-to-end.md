### Fixed

- **Uninstalling right after MDM quits removes the whole program** ([#2728](https://github.com/anefzaoui/misterdownloadmanager/issues/2728)): an uninstall (or an update) started a moment after MDM closed could leave `misterdownloadmanager.exe` in the program folder, because MDM's crash-report helper, a second copy of the program, keeps running a few seconds after the window closes. Setup and the uninstaller now wait for every copy of MDM's program to end, up to 15 seconds, before they replace or remove its files.
