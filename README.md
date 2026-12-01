# Mister Download Manager（GPUI 重写版）

本仓库的 `rewrite` 分支是用 **Rust + GPUI / gpui-kit** 重写的新版 Mister Download Manager。
它保留原软件熟悉的工作方式：新建下载、分类列表、详情面板、计划任务、设置页、浏览器捕获、
视频 / 种子 / 图床下载、远程控制与命令行；界面层则完全基于 GPUI 重新实现。

项目的一个原则是**尽量复用上游现成能力**：下载引擎、视频工具、种子会话、解压、Debrid、
命令协议与远程控制直接复用仓库里已有的 crate，GPUI 侧只负责状态、界面与接线，避免另写一套。

## 主要功能

- **下载主体**：多连接分段、断点续传、全局与单任务限速、并发上限、队列与优先级、按星期/时段的计划任务。
- **站点适配**：站点规则覆盖连接数、User-Agent、请求头与仿浏览器连接；Referer / Cookie / POST 上下文透传；代理、PAC、SOCKS 与系统代理。
- **详情面板**：服务器、大小、速度、分段图、校验和与解压结果；种子任务可展开 peers / trackers / pieces 三个标签。
- **视频与图床**：复用 yt-dlp / ffmpeg 查询画质并下载，支持播放列表、字幕与章节；复用 gallery-dl 下载图集。
- **磁力与种子**：在同一个新建下载页先解析文件列表，勾选后才能下载或稍后；复用 librqbit fork 做种、限速与详情统计。
- **文件处理**：完成后自动解压 zip、7z、RAR 与分卷；MD5 / SHA-1 / SHA-256 等校验和校验。
- **账户**：站点登录（Basic / Bearer）与 Real-Debrid、AllDebrid、Premiumize、TorBox、Mega-Debrid 账户管理。
- **列表体验**：排序、搜索、多选、键盘操作、右键菜单、打开/定位文件、废纸篓、窗口位置记忆、⌘K 命令面板。
- **自动化**：独立的 CLI 与 MCP 入口，与运行中的窗口共用命令通道；远程控制提供 HTTPS 页面、设备配对与证书指纹。
- **其它**：单实例、便携模式、崩溃报告、明暗主题、91 种语言可选（中文/英文完整，其余新文案暂回退英文）。

## 代码结构

GPUI 版本是仓库内的独立 workspace，根目录仍在的上游 workspace 互不干扰：

```
gpui/
  Cargo.toml          # 独立 workspace 与依赖（含 librqbit fork 的 patch）
  crates/
    core/             # 状态、用例、设置、种子、自动化映射、远程生命周期
    jobs/             # 下载 runtime、任务执行、上游引擎接线
    ui/               # 视图、窗口、shell、设置页、命令面板
    desktop/          # 主程序、浏览器 host、CLI、MCP 四个可执行入口
  i18n/               # GPUI 界面自有的中英文词条
```

复用的上游 crate：`mdm-engine`（分段下载）、`mdm-tools`（yt-dlp / ffmpeg / gallery-dl）、
`mdm-torrent`、`mdm-extract`、`mdm-debrid`、`mdm-ipc`、`mdm-remote`、`mdm-cli`、`mdm-mcp`。
它们通过路径依赖进入 GPUI workspace，因此两边共用同一套引擎能力与依赖版本。

## 构建与运行

需要 Rust 1.98 或更高版本。构建只针对 GPUI workspace：

```bash
cargo build --manifest-path gpui/Cargo.toml --workspace
cargo test  --manifest-path gpui/Cargo.toml --workspace
```

产物在 `gpui/target/debug/`：

| 可执行文件 | 用途 |
|---|---|
| `misterdownloadmanager-gpui` | 桌面主程序；参数中的链接会交给已运行的实例 |
| `misterdownloadmanager-nmhost` | 浏览器原生消息 host（由主程序自动刷新） |
| `misterdownloadmanager-cli` | 命令行：添加、查询、暂停、删除、配对等 |
| `misterdownloadmanager-mcp` | MCP server，供 AI 助手查询和控制下载 |

启动主程序：

```bash
gpui/target/debug/misterdownloadmanager-gpui
# 带链接启动；已有实例时会自动唤醒并打开新建下载页
gpui/target/debug/misterdownloadmanager-gpui 'https://example.com/file.zip'
```

## 浏览器联动

浏览器扩展使用仓库根目录的 `extension/`，原生 host 名为 `com.misterdownloadmanager.gpui.host`，
与原 egui 版使用的 host 完全分离，不会改写其它程序的配置。

1. 在浏览器中打开扩展开发者模式，加载未打包的 `extension/` 目录。
2. 运行 `misterdownloadmanager-gpui --register` 注册 host；`--unregister` 可移除，`--browser-status` 查看状态。
3. 启动主程序后，浏览器按钮即可把普通下载、视频页面、图片列表和批量链接送到同一个新建下载页。

## 数据与便携模式

主程序、CLI、MCP 和远程控制都使用 `mdm_core::store::data_dir()`，不会误读 egui 版的数据：

- 可执行文件同级存在可写的 `data/` 目录时，列表、设置、IPC 端点都放在其中，整个目录可拷走。
- 否则使用当前平台的 application-support 目录。

## 当前限制

- 托盘 / Dock 的下载进度暂未实现（gpui 暂无相应 API）。
- RTL 目前依赖 Unicode 双向排版，元素级镜像未做；AccessKit 无障碍接入待做。
- 新增文案在 91 种语言中的大部分仍回退英文，等待翻译。
- 浏览器面板的 compact / full / scale 样式使用扩展默认值。
- Debrid 的 torrent 解锁、站点规则的部分高级字段仍在补齐中。

功能对照详情见 `FEATURE-PARITY.md`（工作文档，不入库）。

## 许可证

原项目版权归 Ahmed Nefzaoui，遵循 [GPL-3.0-or-later](LICENSE)。本分支在相同许可证下继续开发；
第三方图标与素材的归属见 [ATTRIBUTION.md](ATTRIBUTION.md)。
