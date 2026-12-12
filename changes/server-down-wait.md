### Changed

- **A server that is down is waited out**: when a server, or the Cloudflare in front of it, answers 500, 502, 504, 520-524 or 530, a download (and a video's pieces) keeps trying for up to 10 minutes, up to 30 seconds apart, instead of failing after a few quick tries. Any progress starts the count again.
