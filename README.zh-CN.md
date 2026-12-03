# Mister Download Manager GPUI

[English](README.md)

本项目 `gpui-kit` 分支用 **GPUI / GPUI Kit** 重写 Mister Download Manager 的 UI，在复用上游下载、种子、视频与图库等引擎能力的基础上，提供更现代的桌面界面。

## 代码结构

GPUI 版本是仓库内的独立 workspace：

```
gpui/
  Cargo.toml          # 独立 workspace 与依赖（含 librqbit fork 的 patch）
  crates/
    core/             # 状态、用例、设置、种子、自动化映射、远程生命周期
    jobs/             # 下载 runtime、任务执行、上游引擎接线
    ui/               # 视图、窗口、shell、设置页、命令面板
    desktop/          # 主程序、浏览器 host、CLI、MCP 四个可执行入口
  i18n/               # GPUI 界面的英文与简体中文词条
```

复用的上游 crate：`mdm-engine`（分段下载）、`mdm-tools`（yt-dlp / ffmpeg / gallery-dl）、
`mdm-torrent`、`mdm-extract`、`mdm-debrid`、`mdm-ipc`、`mdm-remote`、`mdm-aria2`、`mdm-cli`、`mdm-mcp`。

## 构建与运行

### 开发

```bash
cargo build --manifest-path gpui/Cargo.toml --workspace
cargo test  --manifest-path gpui/Cargo.toml --workspace
```

产物在 `gpui/target/debug/`：

| 可执行文件 | 用途 |
|---|---|
| `misterdownloadmanager-gpui` | 主程序 |
| `misterdownloadmanager-nmhost` | 浏览器原生消息 host |
| `misterdownloadmanager-cli` | 命令行 |
| `misterdownloadmanager-mcp` | MCP server |

启动主程序：

```bash
gpui/target/debug/misterdownloadmanager-gpui
# 带链接启动；已有实例时会自动唤醒并打开新建下载页
gpui/target/debug/misterdownloadmanager-gpui 'https://example.com/file.zip'
```

### 发布

```bash
cargo build --release --manifest-path gpui/Cargo.toml --workspace # 产物在 gpui/target/release/
```

### 打包

先完成发布，再运行打包脚本：

```bash
gpui/tools/package_app.sh           # 同时生成 .app 和 DMG，产物位于 gpui/target/dist/
gpui/tools/package_app.sh --no-dmg  # 只生成 .app
```

## 浏览器扩展

浏览器扩展使用仓库根目录的 `extension/`，原生消息 host 为 `com.misterdownloadmanager.gpui.host`。要使用自行在浏览器中打开扩展开发者模式，加载未打包的 `extension/` 目录。

## 许可证

原项目版权归 Ahmed Nefzaoui，遵循 [GPL-3.0-or-later](LICENSE)。本分支在相同许可证下继续开发；
第三方图标与素材的归属见 [ATTRIBUTION.md](ATTRIBUTION.md)。
