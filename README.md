# Mister Download Manager GPUI

本项目 `rewrite` 分支用 **GPUI / GPUI Kit** 重写 Mister Download Manager 的 UI，在 **尽量复用上游现成能力** 的情况下构建更加现代化的布局。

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
  i18n/               # GPUI 界面自有的中英文词条
```

复用的上游 crate：`mdm-engine`（分段下载）、`mdm-tools`（yt-dlp / ffmpeg / gallery-dl）、
`mdm-torrent`、`mdm-extract`、`mdm-debrid`、`mdm-ipc`、`mdm-remote`、`mdm-cli`、`mdm-mcp`。
它们通过路径依赖进入 GPUI workspace，因此两边共用同一套引擎能力与依赖版本。

## 构建与运行

需要 Rust 1.98 或更高版本。GPUI 版本是仓库内的独立 workspace，所有命令都必须显式指定 `gpui/Cargo.toml`，不要用仓库根目录的 manifest（那边解析的是原版 egui 的依赖图）。

### 开发构建（debug）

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

### Release 构建

```bash
cargo build --release --manifest-path gpui/Cargo.toml --workspace
```

产物在 `gpui/target/release/`，文件名与上表相同。`gpui/Cargo.toml` 的 `[profile.release]` 与原版保持一致：`lto = "fat"`、`codegen-units = 1`、`opt-level = "s"`、`debug = "line-tables-only"`，因此发布版更接近原版的体积；代价是 fat LTO 会跨整个依赖图优化，构建时间明显长于 debug。brotli 构建脚本单独保持 `opt-level = 3`，以免词条打包变慢。

### 打包为 macOS 应用

先完成 release 构建，再运行打包脚本（仅支持本机架构，macOS arm64 或 x86_64）：

```bash
cargo build --release --manifest-path gpui/Cargo.toml --workspace
gpui/tools/package_app.sh           # 同时生成 .app 和 DMG
gpui/tools/package_app.sh --no-dmg  # 只生成 .app
```

脚本会：

- 把四个发布版可执行文件复制到 `gpui/target/dist/Mister Download Manager.app/Contents/MacOS/`，并用 `strip -S -x` 去掉符号；
- 复用仓库根目录的 artwork 生成 `AppIcon.icns`，并附带 `LICENSE` / `ATTRIBUTION.md`；
- 写入 bundle id `io.github.anefzaoui.misterdownloadmanager.gpui`（与原版不同，可并存安装），对 helper 和 app 依次做 ad-hoc 签名并校验；
- 默认用 ULMO 格式生成可拖入 Applications 的 DMG，文件名形如 `MisterDownloadManager-1.0.0-gpui-macos-arm64.dmg`，并打印 SHA-256。

打包产物位于 `gpui/target/dist/`。ad-hoc 签名无需 Apple 账号，本机生成、没有下载隔离属性时可直接打开；分发给其他人时对方首次需要右键 → 打开。当前脚本不包含 Intel 交叉编译，也未做公证。

## 浏览器扩展

浏览器扩展使用仓库根目录的 `extension/`，仅修改 host 为 `com.misterdownloadmanager.gpui.host`。要使用自行在浏览器中打开扩展开发者模式，加载未打包的 `extension/`目录。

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
