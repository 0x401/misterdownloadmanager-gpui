# Mister Download Manager GPUI

<p align="center">
  <img src="docs/images/logo.png" alt="Mister Download Manager's logo" width="160">
</p>

English ｜ [简体中文](README.zh-CN.md)

Mister Download Manager is a cross-platform download manager whose desktop interface is built with **GPUI / GPUI Kit**, reusing the upstream download, torrent, video and gallery engines while providing a modern desktop experience.

<p align="center">
  <img src="/gpui/docs/images/main.png" alt="Mister Download Manager's Main Windows">
</p>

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
| `misterdownloadmanager` | Main application |
| `misterdownloadmanager-nmhost` | Browser native messaging host |
| `misterdownloadmanager-cli` | Command-line interface |
| `misterdownloadmanager-mcp` | MCP server |

Start the main application:

```bash
gpui/target/debug/misterdownloadmanager
# Start with a link; an existing instance is woken and opens the Add download sheet
gpui/target/debug/misterdownloadmanager 'https://example.com/file.zip'
```

### Reviewing the interface's structure

`gpui/crates/outline` (`gpui-outline`) draws a 1px red stroke along every element's layout box, so a
screen's skeleton — what sits where, what is misaligned, which wrapper is a wrapper at all — can be
read at a glance instead of element by element.

Nothing has to be built specially: it is gpui's own `DebugBelow`, which exists in debug builds only,
so the ordinary `cargo build` above is all it takes and a release build does not contain it.

```bash
MDM_OUTLINE=1 gpui/target/debug/misterdownloadmanager
```

`MDM_OUTLINE` unset or `0` keeps it off. Two things to know when reading the result:

- A stroke is painted *under* its own element's background, so an element with an opaque fill hides
  the stroke over itself: what shows is mostly the transparent containers and the corners of rounded
  fills, not every box at once.
- gpui prints the hovered element's `GlobalElementId` in its top-left corner while this is on; it
  names the element to look for in the source.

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

## License

The original project is copyright Ahmed Nefzaoui and licensed under [GPL-3.0-or-later](LICENSE). This branch continues under the same license. Third-party icons and assets are listed in [ATTRIBUTION.md](ATTRIBUTION.md).
