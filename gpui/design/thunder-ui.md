# 迅雷 UI 复刻：Step 1 资源整理与 Step 2 方案评估

> 分支：`feat/ui-redesign` · 参考对象：`/Applications/Thunder.app`（Thunder 5.80.9，build 66681，x86_64 + arm64）
> 目标：复刻迅雷的界面结构与视觉，下载核心继续用上游 `mdm-engine` / `mdm-torrent` 等 crate。
> 日期：2026-12-19

> **边界说明**：仓库 `AGENTS.md` / `CONTRIBUTING.md` 的 clean-room 条款要求不把其它下载管理器的代码、图标、文本带进 MDM。本分支按 owner 的明确要求做「迅雷 UI 复刻」研究，因此**原始素材只放在本机 git-ignored 的 `gpui/tmp/thunder-ui/`，不提交、不打包**；仓库里只保留这份清单、结论和后续自己实现的代码。

## 1. 资源位置（本机，已 gitignore）

全部产物在 `gpui/tmp/thunder-ui/`（`gpui/.gitignore` 忽略 `/tmp`，共约 44 MB：解包资源 22 MB + 截图 3 MB + 工具 18 MB）：

```
gpui/tmp/thunder-ui/
├── extracted/                 12 个 Assets.car 解出的 1768 张 PNG（22 MB，按 asset key 命名）
│   ├── app/                   437 张（242 names，10 dark）
│   ├── player/                1018 张（347 names，243 dark，XLEmbeddedPlayer）
│   ├── plugins/               cloudspace 87 / userlogin 79 / xlbrowser 52 / preferences 37
│   │                          / diagnostic 22 / searching 12 / details 8 / xlplayer 2
│   ├── frameworks/            MacXLSDKs 12 / XbaseDefaultPluginsKit 2
│   ├── icns/                  Thunder / plug-in_Icon / torrent / player_AppIcon 的 .iconset
│   ├── lottie/                14 个 Lottie JSON（侧边栏选中态、云盘传输、特权加速、火箭…）
│   ├── loose/                 33 个零散素材（浏览器引导 tiff、VIP gif、播放器滤镜 png、音效、Safari 扩展 pdf）
│   └── <catalog>/manifest.tsv name / scale / appearance / file / pixel size / class / template mode / vector
├── screens/                   8 张 2x 截图
├── inventory/                 清单（见 §2）
├── logs/                      解包日志
└── tools/                     carexport（CoreUI 导出器）、build_inventory.py、axdump.swift、click/esc 等
```

PNG 命名统一为 `<asset key>[@2x][_dark].png`（key 里的 `/` 写成 `__`），例如
`extracted/app/sidebar.download.png`、`sidebar.download@2x_dark.png`、
`toolbar.newTask@2x.png`、`fic_btfolder@2x.png`。
每个资源目录里的 `manifest.tsv` 给出 `name → 文件 → 像素尺寸 / appearance / scale` 的精确映射。

### 各 catalog 数量（`inventory/catalogs.tsv`）

| catalog | 源路径（相对 `Contents/`） | names | PNG | 其中 dark | color assets |
| --- | --- | ---: | ---: | ---: | ---: |
| app | `Resources/Assets.car` | 242 | 437 | 10 | 12 |
| player | `Bundles/XLEmbeddedPlayer.app/.../Assets.car` | 347 | 1018 | 243 | 6 |
| plugins/cloudspace | `PlugIns/cloudspace.xlplugin/...` | 54 | 87 | 0 | 0 |
| plugins/details | `PlugIns/details.xlplugin/...` | 5 | 8 | 2 | 0 |
| plugins/diagnostic | `PlugIns/diagnostic.xlplugin/...` | 15 | 22 | 0 | 0 |
| plugins/preferences | `PlugIns/preferences.xlplugin/...` | 33 | 37 | 12 | 4 |
| plugins/searching | `PlugIns/searching.xlplugin/...` | 8 | 12 | 0 | 0 |
| plugins/userlogin | `PlugIns/userlogin.xlplugin/...` | 108 | 79 | 6 | 63 |
| plugins/xlbrowser | `PlugIns/xlbrowser.xlplugin/...` | 32 | 52 | 14 | 0 |
| plugins/xlplayer | `PlugIns/xlplayer.xlplugin/...` | 1 | 2 | 0 | 0 |
| frameworks/MacXLSDKs | `Frameworks/MacXLSDKs.framework/...` | 8 | 12 | 4 | 0 |
| frameworks/XbaseDefaultPluginsKit | `Frameworks/XbaseDefaultPluginsKit.framework/...` | 1 | 2 | 1 | 0 |
| **合计** | | **854** | **1768** | **292** | **85** |

主应用的 242 个名字按用途分组：文件类型图标 `fic_*` 45、`shortscut.*` 任务操作 28、
会员/权益类 36、`bird_00000..24` 序列帧 25、`sidebar.*` 13、`toolbar.*` 11、
`empty.*` 7、`cloud*` 7、`resource*` 5、`statusbar.*` 5、`menu.*` 4、颜色/其它若干。
最常用的入口：

- 侧边栏：`sidebar.download(_selected)`、`sidebar.cloudspace(_selected)`、`sidebar.discover`、`sidebar.featured`、`sidebar.game`、`sidebar.nas`、`sidebar.settings`、`sidebar.feedback`、`sidebar.vip`
- 顶部：`toolbar.newTask`、`toolbar.search(.dark)`、`toolbar.download.{start,pause,clear,filter,refresh,sort,trash}`、`toolbar.speed.indicator`
- 任务行/操作：`shortscut.task.{start,stop,open,openDir,recover,remove,delete,mediaplay,sharing,teamup,...}`
- 文件图标：`fic_{bt,btfolder,folder,video,audio,image,pdf,word,excel,ppt,zip,dmg,iso,exe,...}`
- 空状态：`empty.{task.download,history.record,recycle.light,recycle.dark,cloudspace.sigin,loading.progress,loading.failure}`

### 颜色 token（`inventory/theme-colors.json`，主应用 12 条）

| asset | Light | Dark (`NSAppearanceNameDarkAqua`) |
| --- | --- | --- |
| `xl.primaryText` | `#1A1A1A` | `#FFFFFF` α 0.65 |
| `xl.mainText` | `#4D4D4D` | `#FFFFFF` α 0.85 |
| `xl.secondaryText` | `#717171` | `#727272` |
| `xl.tertiaryText` | `#6A6F7B` | `#FFFFFF` α 0.30 |
| `xl.viewBackground` | `#FFFFFF` | `#141414` α 0.65 |
| `xl.vipText` | `#844A2A` | `#844A2A` |

播放器还有 6 条（含 `mainwindowBackgroudColor` 等）；`userlogin` 的 63 条颜色主要是会员卡片渐变/标签色。

### 文字与结构清单（`inventory/`）

| 文件 | 说明 |
| --- | --- |
| `assets.tsv` | 全部 asset 的元数据：catalog / name / type / rendition / W×H / scale / appearance / color / bytes / 导出文件 |
| `ui-classes.txt` | 主二进制里读到的 143 个 Swift 类（89 个 UI 相关）：`MainWindowController`、`MainViewController`、`SidebarViewController`、`MainTabViewController`、`StatusbarViewController`、`DownloadingViewController`、`CompletedViewController`、`TrashViewController`、`DownloadCollectionView`、`DownloadHeaderView`、`CreateTaskController`、`BatchTaskWindowController`、`SpeedWindowController`、`FreeDownloadController`、`DownloadEquityWindowController` 等 |
| `nibs.tsv` / `nib-labels.txt` | 100 个顶层 nib（另有 keyedobjects 会合并进父 nib）：路径、大小、可读中文文案、引用的 Swift 类。主程序弹窗 nib + 设置插件 5 个 storyboard + 8 个插件里的 44 个 nib |
| `plugins.tsv` | 11 个 `.xlplugin` 的 bundle id / version / principal class / nib 数 |
| `app-zh-strings.txt` | 主二进制里的 566 条去重中文 UI 文案（Swift 硬编码，不走 `.strings`） |
| `mainmenu-labels.txt` | `MainMenu.nib` 的全部菜单项（关于迅雷 / 偏好设置 / 外观设置 跟随系统·深色·浅色 / 新建下载任务 / 帮助…） |
| `summary.json` | 上述数字的机器可读汇总 |

已知的主程序 nib：`AboutWindowController`、`BatchTaskWindowController`、`BTWaitingController`、
`CloudPathCellView`、`CloudPathRowView`、`CreateBTTaskWindowController`、`CreateTaskController`、
`DownloadEquityFeaturesWindowController`、`DownloadEquityWindowController`、`FreeDownloadController`、
`GroupTaskWindowController`、`MessageCenterController`、`PaymentWindowController`、
`ResourceAnalysisWindowController`、`SpeedWindowController`、`TaskScheduler`（+ `Main.storyboardc`）。
Nib 是 NIBArchive 二进制，`ibtool` / `plutil` 打不开；要完整对象树需要 NIBArchive 解析器（或 Hopper）。

## 2. 运行时截图与实测布局（AXUIElement）

用 `macos-window-screenshot` skill 的 `capture_window.sh` 截图（2x Retina），并用 `tools/axdump`
在 Thunder 运行时导出带真实 frame 的 AX 树（`inventory/ax-*.txt`）。

| 截图 | 内容 |
| --- | --- |
| `screens/01-main-window.png` | 主窗口 · 正在下载（有一个已暂停的 BT 任务，左侧 1 条） |
| `screens/02-new-task-menu.png` | 点右上「+」后的弹出菜单：添加链接 / 添加 BT / 批量添加任务 |
| `screens/03-main-window-modal-dimmed.png` | 打开「新建下载任务」时主窗变暗（该面板是 layer 3 浮动窗，截图脚本按契约只截 layer 0，所以没有面板自身像素；结构与文案见 `ax-new-task-dialog.txt`） |
| `screens/04-completed-tab.png` | 已完成（120 条，列表高 7919px，可虚拟滚动） |
| `screens/05-settings-general.png` | 设置 · 通用 |
| `screens/06-settings-notification.png` | 设置 · 通知 |
| `screens/07-settings-browsers.png` | 设置 · 浏览器插件 |
| `screens/08-settings-advanced.png` | 设置 · 高级 |

主窗口实测（屏幕坐标，逻辑像素；窗口左上角 `[219,130]`，1120×700）：

| 区域 | 实测 |
| --- | --- |
| 窗口 | 1120×700，标题“迅雷”；红绿灯 `[229,137]` / `[249,137]` / `[269,137]`（12×14） |
| 侧边栏 | 宽约 237px（x 219→456，1px `AXSplitter` 在 x=456）；导航行 216×48（icon 26×26 + 文本 x=286 + 右侧计数 x=406），行起点 x=231；底部 3 个 42×42 按钮（x=238 / 318 / 398，间距 80，y=769） |
| 头像/会员块 | 168×198 @ `[255,176]`：头像 68×68 @ `[305,192]`，用户名 `0x400`，SVIP1 徽章 53×16，`低至4.4折` 标签，`续费会员` 按钮 |
| 内容区 | `[460,130 879×700]` |
| 顶部 tab | 正在下载 `[499,188 78×27]` + 计数 1；已完成 `[651,188 60×27]` + 计数 120；回收站 `[787,188 60×27]`；下载记录 `[913,188 78×27]`；搜索 42×42 `[1194,181]`；+ 42×42 `[1258,181]` |
| 分组操作条 | 标题“已暂停” `[499,241 56×44]`；按钮高 34：开启特权加速 115×34 `[809,246]`（暖色渐变）、全部开始 102×34、全部暂停 102×34、按时间排序 130×34 `[1170,246]` |
| 表头 / 列表 | 表头 y=309：名称 x=499 / 大小 x=765 / 状态 x=964；列表 `[460,336 879×422]`；行高 66，文件图标 34×34，文件名+子行(`共1个文件`)+大小(`1.1MB/1.56GB (0.07%)`)+状态(`已暂停`) |
| 底部 | 左下：客服/外观/设置 三个 42×42；右下：`全功能下载插件` `[1058,781 130×26]`、`限速下载` `[1198,781 102×26]` |
| 已完成 tab | 列 x=499 / 839 / 1028；`全部` 74×34 `[1082,241]`、`清除失效任务` 130×34 `[1170,241]`；行高 65 |

弹窗 / 设置窗：

- **新建下载任务**：`[662,298 596×514]`；URL 文本区 `[692,351 524×177]`；文件表 `[686,575 548×42]`（列：文件名 / 类型 / 大小；状态文案 `已选中2个文件，共400 MB`）；`下载到本地` + 目录下拉 326×22 + `选择本地目录` 103×22；`存储到云盘` + `我的云盘` 下拉 + `选择云盘目录`；`立即下载` 90×28 `[1146,762]`；标题“新建任务” `[923,313]`；关闭按钮 `[1223,317 18×18]`。
- **设置窗**：`[506,141 545×678]`；工具栏 `[506,169 545×52]`，4 个 tab（各 55×52，浏览器插件 67×52）：通用 / 通知 / 浏览器插件 / 高级；内容组 `[506,221 545×598]`。四个 tab 的内容、控件和文案已在截图与 AX dump 中完整记录（通用 3 组表单、通知 3 项、浏览器插件 3 行、高级 6 项）。
- 插件设置页在 `PlugIns/preferences.xlplugin/Contents/Resources/*.storyboardc`（GeneralPanel / AdvancePanel / NotificationPanel / PluginPanel / PreferencesWindow），UI 资源在 `extracted/plugins/preferences/`。

## 3. 提取方法（可重跑）

1. **清单**：`assetutil --info <Assets.car>` 给出每个 entry 的 `Name`、`RenditionName`、`W×H`、`Scale`、`Appearance`、颜色分量等。
2. **导出 PNG**：`tools/carexport/carexport <car> <outdir> manifest.tsv`。ObjC 小程序，链接 `/System/Library/PrivateFrameworks/CoreUI.framework`，用 `CUICatalog -initWithURL:error:`、`-allImageNames`、`-imagesWithName:` 取出全部 light / dark × 1x / 2x 变体，按 asset key 命名写 PNG。
   （公开的 `cartool` 旧版 API 在 macOS 15 已失效；`AssetCatalogTinkerer` 的 `act` CLI 能导出但按设计切图名、无法对应 asset key，因此自己写了 `carexport`。）
3. **汇总**：`python3 tools/build_inventory.py` 合并 assetutil 与各 `manifest.tsv`，重新生成 `inventory/`。
4. **布局**：`tools/axdump <pid> windows` 导出 AX 树（需辅助功能权限）；`tools/click` / `tools/esc` 驱动界面状态。
5. **截图**：按 `macos-window-screenshot` skill 的 `capture_window.sh`（单窗口截图）。
6. **Hopper MCP**：本轮静态资源已经够用，未使用；Step 2 若要读 `MainViewController` / `DownloadCollectionView` / `DownloadHeaderView` 的代码级布局（SnapKit 约束链），再用 `/Applications/Hopper Disassembler.app/Contents/MacOS/HopperMCPServer` 反编译定位。

## 4. Step 2 评估：GPUI-kit vs 直接 GPUI，功能怎么接

### 结论一：用 GPUI-kit，不切直接 GPUI

- `gpui/` workspace 已经依赖 `gpui-kit 1.0.0`（= 官方 GPUI 0.3.0 + gpui-base + gpui-component + gpui-kit-assets）。`gpui/crates/ui` 约 2.46 万行、`shell.rs` / `chrome.rs` / `downloads.rs` / `settings.rs` / `overlays.rs` 等 1030+ 处引用都建立在它上。
- `use gpui_kit::*` 就是 GPUI 本体；kit 没有把底层封死。`gpui-kit` 提供的是组件、主题、流程，自绘/特殊布局可以继续用 GPUI 原语（`div()`、`canvas()`、`on_mouse_down`、`window.start_window_move()` 等），两者不是二选一。
- 直接用 GPUI 意味着重新实现 Button、Input、Select、Checkbox、Switch、Table / VirtualList、Sidebar、TitleBar、Menu、Dialog、Sheet、Notification、Progress、Resizable、Lucide 图标与主题系统——这些恰好都是迅雷式界面要用的，成本远大于收益，还会把现有 2.4 万行 UI 全部推倒。
- 只有两处值得绕开现成组件、用 GPUI 原语自绘（仍在 `gpui-kit` 内）：
  1. **迅雷式窗口 chrome**：红绿灯落在侧边栏顶部、侧边栏贯通整窗高度。现 `TitleBar`（`gpui-component`）是整宽 34px 高、macOS 左侧固定留 80px 给红绿灯。可以用 `TitleBar::window_options()` 的窗口选项 + 自绘可拖拽区（`window.start_window_move()`）搭建“侧边栏头部 + 内容区顶栏”的结构，其他区域继续用 kit 组件。
  2. **任务行（66px 高，图标 + 文件名 + 子行 + 大小 + 状态 + hover 操作）**：优先复用 `TableState` / `v_virtual_list`；如果列内组合受限，就用自绘 row + 虚拟列表。

### 结论二：功能直接接现有 `mdm-core` / `mdm-jobs`，不要先做假 UI

现有 GPUI 的分层已经是「view 只画，规则在 core」：

- `mdm-core`：`Task`、`Status`、`Selection`、`Settings`、`queue`、`schedule`、`custom_categories`、`torrent`、`automation`…
- `mdm-jobs`：`Job` / `Runner`（下载/种子/视频等真实执行）
- `mdm-ui`：`Shell`（路由 + 侧边栏 + 状态栏 + overlays）+ 各视图

所以这次 UI 重构只改 `mdm-ui` 的呈现与布局；开始/暂停/删除/新建任务/设置持久化/右键菜单/拖拽等继续走现有 API。迅雷式界面要展示的状态（正在下载 / 已暂停 / 已完成 / 回收站 / 下载记录、进度、速度、数量徽标、空状态）现有数据都有，做 mock 等于另造一套假数据，之后还要拆掉。

建议按界面块推进，每块直接接真数据：

1. **Shell chrome**：自定义标题栏（红绿灯区域归侧边栏）、侧边栏（头像块 + 3 个导航项 + 底部 3 个按钮）、内容区顶部 tab（正在下载 / 已完成 / 回收站 / 下载记录 + 搜索 + “+”）。
2. **下载列表**：分组（正在下载 / 已暂停等）、66px 行布局、列宽（名称 / 大小 / 状态）、分组操作条（暖色主按钮 + 灰色 pill 按钮）、空状态。
3. **新建下载任务面板**：URL 输入区 + 文件表 + 下载到本地 / 云盘路径行 + 立即下载。
4. **设置窗**：545×678 窗口、顶部 4 tab（通用 / 通知 / 浏览器插件 / 高级）的视觉，字段沿用现有设置项。
5. **其它路由**（队列 / 计划 / 其余设置分区 / overlay）：保持现有逻辑，视觉令牌对齐后再逐步替换。

注意：文案继续走 `mdm_core::i18n`，不直接复制迅雷的硬编码中文（只作参考）；键盘路径与 a11y 按现有实现保留。

### 素材使用注意

- 迅雷的会员与广告资产（SVIP 徽章、续费广告图、`Thunder.icns`、`官网Pro版logo` 等）没有进入 MDM：Mac 界面用不到 VIP 提示/会员续费，全部去掉。
- 图标按用户决定直接取自迅雷（忽略上游 clean-room 条款）：拷贝到 `gpui/crates/ui/assets/thunder/` 的图标经 `assets.rs` 内嵌，原始提取物仍只留在 gitignored 的 `gpui/tmp/thunder-ui/`。侧边栏模板图标（`sidebar.*`）另存浅色变体供深色模式使用。

### 实现进度（Step 2）

已完成并在隔离数据目录（`MDM_DATA_DIR=gpui/tmp/ui-redesign-data`）运行截图检查：

- `desktop/src/main.rs` 注册 `mdm_ui::AppAssets`；`lib.rs` 默认窗口 1120×700、最小 1000×560，原生透明标题栏。
- `theme.rs` 按迅雷截图逐像素校准 light / dark 两套色板：浅色侧栏 `#E4E4E5`、hover `#DEDEE0`、选中 `#D7DDE8`、分隔线 `#F5F5F5`、弱化文字 `#C0C0C0`；深色（截图像素）内容底 `#1A1A1A`、侧栏 `#555656`、hover `#58595A`、选中 `#555D6A`、主文字 `#BBBBBB`（不是纯白）、次级 `#919191`、弱化 `#6E6E6E`。
- `shell/chrome.rs`：整高灰色侧边栏（品牌块用 MDM 图标，不含迅雷头像/会员）、下载/队列/计划任务/统计信息四个导航项、未完成数蓝色徽标、底部主题切换与设置按钮；hover 用 `sidebar_hover`（变深一档，不再是近白的 `neutral_soft`），深色模式侧栏图标换浅色变体。
- `shell/downloads.rs` + `shell/downloads/list.rs`：顶部 tab 按迅雷为 正在下载（含下载错误任务，计数 = 非 Done）/ 已完成 / 回收站（暂为空态，用迅雷 `empty.recycle.light|dark` 插图；不保留已删除任务）；搜索 toggle、蓝色「+」。
- 工具栏左侧：正在下载 tab 有任务时显示总网速（如 `6.1MB/s`，`total_rate > 0`）或 `已暂停`（没有活动任务）；已完成/回收站 tab 不显示分组标题与按钮。
- 排序：点击「按时间排序」pill 弹出迅雷式下拉菜单（按时间/按状态/按名称/按大小 + 分隔线 + 升序/降序，当前项蓝色 ✓），选择后收起并更新按钮文案与列表顺序；点菜单外任意处收起。
- 其余行渲染：66px 行、按扩展名映射迅雷 `fic_*` 图标、hover 开始/暂停与删除、多选、拖拽、右键菜单、底部详情面板与状态栏沿用现有逻辑（状态栏背景与画布一致，深色下不再发灰）。
- 深色模式搜索、工具栏 pill 图标新增浅色变体（`*_light.png`）。

已知待办：分类筛选/分类右键菜单入口随侧边栏改版暂时移除（`CategoryAction` / `SettingsDialogKind::CategoryEdit|Delete` 用 `allow(dead_code)` 暂留）；回收站还没有真实存储（删除仍是直接删除）；「正在下载」计数含失败项；设置页、队列/计划/统计内容页与空状态仍沿用旧视觉，待下一轮对齐迅雷。
