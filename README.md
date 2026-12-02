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
`mdm-torrent`、`mdm-extract`、`mdm-debrid`、`mdm-ipc`、`mdm-remote`、`mdm-aria2`、`mdm-cli`、`mdm-mcp`。

## 已对齐的上游能力

- **aria2 兼容 RPC**：Options → Remote control 里开启，默认关闭；AriaNg 等程序可用
  `http://127.0.0.1:6800/jsonrpc` 和 `token:` 密钥把下载交给本程序。
- **Send to device**：配对其他 MDM、发现局域网设备、发送下载或链接，下载完成后再把文件传过去。
- **下载时长列**：Downloads 设置中可选开启，只统计真正在下载的时间；顺序遵循上游，默认隐藏。
- **启动参数**：`--categories <列表>` / `MDM_CATEGORIES` 可为扩展名指定类别与保存目录。
- **自定义 trackers**：Torrents 设置中添加的 tracker 会写入每个新的公开种子，私有种子不受影响。
- **后台与托盘**：关窗后下载继续，macOS 菜单栏图标提供下载面板、右键菜单和速度限制状态。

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

浏览器扩展使用仓库根目录的 `extension/`，仅修改 host 为 `com.misterdownloadmanager.gpui.host`。要使用自行在浏览器中打开扩展开发者模式，加载未打包的 `extension/`目录。

## 当前限制

- macOS 菜单栏图标、下载面板与 Speed Limiter 状态已实现；Dock 图标的进度提示暂未实现（GPUI 暂无相应 API）。
- RTL 目前依赖 Unicode 双向排版，元素级镜像未做；AccessKit 无障碍接入待做。
- 新增文案在 91 种语言中的大部分仍回退英文，等待翻译。
- 浏览器面板的 compact / full / scale 样式使用扩展默认值。
- Debrid 的 torrent 解锁、站点规则的部分高级字段仍在补齐中。

功能对照详情见 `FEATURE-PARITY.md`（工作文档，不入库）。

## 许可证

原项目版权归 Ahmed Nefzaoui，遵循 [GPL-3.0-or-later](LICENSE)。本分支在相同许可证下继续开发；
第三方图标与素材的归属见 [ATTRIBUTION.md](ATTRIBUTION.md)。
