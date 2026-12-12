### Fixed

- **Bilibili videos download again** ([#2996](https://github.com/anefzaoui/misterdownloadmanager/issues/2996)): Bilibili's video servers send a file only in pieces of limited size, and refused MDM's request for the whole file with a bot-check page ("the site's bot check refused the download"). MDM now asks a server that refuses the whole file for its first piece, and when that comes, downloads the rest in pieces too, on several connections, also after a pause or a restart.
