### Added

- **Cookies for video sites, from a file:** **Options → Sites Logins → Cookies for video sites** has a third choice, **From a file**, for a `cookies.txt` (the Netscape format) or a JSON export saved from your browser. Each video's site gets only its own cookies from it, expired ones left out; MDM only reads the file, again for each look-up and download, and never changes or uploads it. The copy yt-dlp gets lives in MDM's own data folder and is deleted when the look-up or download ends ([A cookie file](docs/video.md#a-cookie-file)).
