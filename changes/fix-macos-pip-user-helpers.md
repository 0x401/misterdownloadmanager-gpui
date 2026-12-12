### Fixed

- **macOS: helpers installed with pip's user install are found** ([#2735](https://github.com/anefzaoui/misterdownloadmanager/issues/2735)): `python3 -m pip install gallery-dl` (or yt-dlp) often installs for the user only, into `~/Library/Python/<version>/bin`, where MDM didn't look, so the Helpers window said the program was missing until it was picked by hand with **Use another program...**. MDM now looks in those folders too, the newest Python's first.
