# Mister Download Manager GPUI

[Simplified Chinese](README.zh-CN.md)

Mister Download Manager is a cross-platform download manager whose desktop interface is built with **GPUI / GPUI Kit**, reusing the upstream download, torrent, video and gallery engines while providing a modern desktop experience.

## Repository layout

The GPUI application is a separate workspace inside the repository:

```
gpui/
  Cargo.toml          # workspace and dependencies (including the librqbit fork patch)
  crates/
    core/             # state, use cases, settings, torrents, automation mapping, remote lifecycle
    jobs/             # download runtime, task execution, upstream engine wiring
    ui/               # views, windows, shell, settings pages, command palette
    desktop/          # four binaries: main app, browser host, CLI and MCP server
  i18n/               # English and Simplified Chinese strings for the GPUI interface
```

Upstream crates reused by the GPUI workspace: `mdm-engine` (segmented downloads),
`mdm-tools` (yt-dlp / ffmpeg / gallery-dl), `mdm-torrent`, `mdm-extract`, `mdm-debrid`,
`mdm-ipc`, `mdm-remote`, `mdm-aria2`, `mdm-cli` and `mdm-mcp`.

## Build and run

### Development

```bash
cargo build --manifest-path gpui/Cargo.toml --workspace
cargo test  --manifest-path gpui/Cargo.toml --workspace
```

The binaries are written to `gpui/target/debug/`:

| Binary | Purpose |
|---|---|
| `misterdownloadmanager-gpui` | Main application |
| `misterdownloadmanager-nmhost` | Browser native messaging host |
| `misterdownloadmanager-cli` | Command-line interface |
| `misterdownloadmanager-mcp` | MCP server |

Start the main application:

```bash
gpui/target/debug/misterdownloadmanager-gpui
# Start with a link; an existing instance is woken and opens the Add download sheet
gpui/target/debug/misterdownloadmanager-gpui 'https://example.com/file.zip'
```

### Release

```bash
cargo build --release --manifest-path gpui/Cargo.toml --workspace # output in gpui/target/release/
```

### Packaging

Build the release binaries first, then run the packaging script:

```bash
gpui/tools/package_app.sh           # build both the .app and the DMG under gpui/target/dist/
gpui/tools/package_app.sh --no-dmg  # build only the .app
```

## Browser extension

The browser extension lives in `extension/` at the repository root. Its native messaging host is `com.misterdownloadmanager.gpui.host`. To use it, enable developer mode in your browser and load the unpacked `extension/` directory.

## License

The original project is copyright Ahmed Nefzaoui and licensed under [GPL-3.0-or-later](LICENSE). This branch continues under the same license. Third-party icons and assets are listed in [ATTRIBUTION.md](ATTRIBUTION.md).
