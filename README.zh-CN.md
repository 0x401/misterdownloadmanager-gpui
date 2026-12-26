# Mister Download Manager GPUI

<p align="center">
  <img src="docs/images/logo.png" alt="Mister Download Manager's logo" width="160">
</p>

[English](README.md) ｜ 简体中文

Mister Download Manager 是一款跨平台下载管理器，其桌面端界面用 **GPUI / GPUI Kit** 构建，在复用上游下载、种子、视频与图库等引擎能力的基础上，提供更现代的桌面体验。

<p align="center">
  <img src="/gpui/docs/images/main.png" alt="Mister Download Manager's Main Windows">
</p>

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
| `misterdownloadmanager` | 主程序 |
| `misterdownloadmanager-nmhost` | 浏览器原生消息 host |
| `misterdownloadmanager-cli` | 命令行 |
| `misterdownloadmanager-mcp` | MCP server |

启动主程序：

```bash
gpui/target/debug/misterdownloadmanager
# 带链接启动；已有实例时会自动唤醒并打开新建下载页
gpui/target/debug/misterdownloadmanager 'https://example.com/file.zip'
```

### 查看界面结构

`gpui/crates/outline`（`gpui-outline`）给每个元素的布局框描一圈 1px 的红线，用来一眼看清界面的
骨架——谁在哪、哪里没对齐、哪层包装其实是个空壳，而不是一个个控件去点。

不需要任何特殊构建：用的是 gpui 自带的 `DebugBelow`，只在 debug 构建里存在，所以上面那条普通
`cargo build` 就够了，release 里根本没有这段代码。

```bash
MDM_OUTLINE=1 gpui/target/debug/misterdownloadmanager
```

`MDM_OUTLINE` 不设或设为 `0` 就是关。看结果时注意两点：

- 红框画在元素自己背景的**下面**，实底控件会把自己的框盖住，所以常显的其实是透明容器和圆角
  漏出来的角，不是所有框一起出现；
- 开启后，鼠标悬停的元素左上角会打出它的 `GlobalElementId`，照着这个名字就能在源码里找到它。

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

## 许可证

原项目版权归 Ahmed Nefzaoui，遵循 [GPL-3.0-or-later](LICENSE)。本分支在相同许可证下继续开发；
第三方图标与素材的归属见 [ATTRIBUTION.md](ATTRIBUTION.md)。
