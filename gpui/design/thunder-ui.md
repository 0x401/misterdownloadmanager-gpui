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
- 文件图标：`fic_*` 共 45 种已全部拷贝并内嵌（除 `bt,btfolder,folder,video,videom3u,videom3u8,music,gif,image,pdf,word,excel,ppt,key,zip,dmg,iso,exe,apk,ipa,document,html,text,unknown` 外，补齐 `bookchm,bookepub,bookmobi,captions,pages,numbers,pkg,ipsw,dll,url,m3u` 等文件类型图标，以及 `magnet` 磁力任务图标与 `cloudcollection,cloudnotes,collection,decompressionfolder,insure,myresources,smallstation,smb,unloading,xunleibox` 虚拟/云文件夹图标）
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
| `screens/02-new-task-menu.png` | 点右上「+」后的弹出菜单：添加链接 / 添加 BT |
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

- `gpui/` workspace 已经依赖 `gpui-kit 1.1.0`（= 官方 GPUI 0.3.0 + gpui-base + gpui-component + gpui-kit-assets）。`gpui/crates/ui` 约 2.46 万行、`shell.rs` / `chrome.rs` / `downloads.rs` / `settings.rs` / `overlays.rs` 等 1030+ 处引用都建立在它上。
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
- `fic_*` 任务列表映射统一在 `shell/downloads/list.rs` 的 `icon_for_name` / `icon_for`（BT 文件选择弹窗与种子文件列表的 `torrent_file_icon` 也复用前者，扩展名→图标对照迅雷 `MacXLSDKs`）：磁力链接在绑定种子哈希前显示 `fic_magnet`，已绑定 BT 任务显示 `fic_btfolder`，`key` 单独用 `fic_key`（不再并入 PPT），字幕扩展名用 `fic_captions`，`.url`/`.webloc` 用 `fic_url`，带查询参数的 URL 先剥离 `?`/`#` 再取扩展名。

### 实现进度（Step 2）

已完成并在隔离数据目录（`MDM_DATA_DIR=gpui/tmp/ui-redesign-data`）运行截图检查：

- `desktop/src/main.rs` 注册 `mdm_ui::AppAssets`；`lib.rs` 默认窗口 1120×700、最小 1000×560，原生透明标题栏。
- `theme.rs` 按迅雷截图逐像素校准 light / dark 两套色板：浅色侧栏 `#E4E4E5`、hover `#DEDEE0`、选中 `#D7DDE8`、分隔线 `#F5F5F5`、弱化文字 `#C0C0C0`；深色（截图像素）内容底 `#1A1A1A`、侧栏 `#555656`、hover `#58595A`、选中 `#555D6A`、主文字 `#BBBBBB`（不是纯白）、次级 `#919191`、弱化 `#6E6E6E`。
- `shell/chrome.rs`：整高灰色侧边栏（品牌块用 MDM 图标，不含迅雷头像/会员）、下载/队列/计划任务/统计信息四个导航项、未完成数蓝色徽标、底部主题切换与设置按钮；hover 用 `sidebar_hover`（变深一档，不再是近白的 `neutral_soft`），深色模式侧栏图标换浅色变体。
- `shell/downloads.rs` + `shell/downloads/list.rs`：顶部 tab 按迅雷为 正在下载（含下载错误任务，计数 = 非 Done）/ 已完成 / 回收站（暂为空态，用迅雷 `empty.recycle.light|dark` 插图；不保留已删除任务）；搜索 toggle、蓝色「+」。
- 工具栏按 tab 切换（迅雷实测）：
  - **正在下载**：左侧有任务时显示总网速（如 `6.1MB/s`，`total_rate > 0`）或 `已暂停`（没有活动任务）；右侧 `全部开始` / `全部暂停` / `按时间排序`。
  - **已完成**：无左侧标题；右侧漏斗图标 `全部`（选中后按钮文案变为当前分类：视频/软件/种子/音乐/文档/压缩包）+ `清除失效任务`（扫除磁盘文件已不存在的已完成条目）。`全部` 下拉为迅雷式圆角面板（全部/视频/软件/种子/音乐/文档/压缩包，当前项蓝色 ✓，点外关闭）。
  - **回收站**：无左侧标题；右侧橙色 `清空回收站`（`#FF7A58` 文字 + 迅雷橙红垃圾桶图标，空态点击提示「回收站是空的」）+ `按时间排序`。
- 排序：点击「按时间排序」pill 弹出迅雷式下拉菜单（按时间/按状态/按名称/按大小 + 分隔线 + 升序/降序，当前项蓝色 ✓），选择后收起并更新按钮文案与列表顺序；点菜单外任意处收起（已完成 tab 无此按钮）。
  - **下拉菜单定位与边框**：排序 pill 外包一层 `.relative().ml(8px)`（按钮 `.ml(0)`），通过 `on_children_prepainted` 把按钮的窗口 bounds 存进 `Shell::sort_button_bounds`（`Rc<Cell<Option<Bounds<Pixels>>>>`）；`sort_menu` 直接取该 bounds：宽度 = 按钮宽度（实测 158.5px 对齐）、x = 按钮左缘、y = 按钮下缘 + 6px（对齐迅雷截图按钮底与菜单顶 12 raw / 6 逻辑 px 间隔）；「正在下载」与「回收站」的排序按钮都捕获。
  - **菜单边框 token**：新增 `menu_border`（light `rgb(0xededed)`，取自迅雷排序下拉与右键菜单卡片边缘实测 raw 237,237,237；dark `rgb(0x2f2f30)`），应用于排序下拉、已完成筛选下拉与右键菜单的 1px 外框；菜单内分隔线保持 `border`（light `#f2f2f2`，与迅雷分隔线实测 242,242,242 一致）。
  - 验证：截图 `gpui/tmp/ui-redesign-shots/{101-menu-base,102-sort-menu,103-row-menu-border,104-dark-sort-menu,105-dark-row-menu-border}.png` 核对菜单与按钮左右边缘对齐、6px 顶间距、亮/暗边框。
- 下载列表改版（用户最新一轮要求）：
  - 删除独立操作列与底部状态栏（连同旧 `StatusBar`/对应测试）。
  - **页面与列表内边距**（迅雷 AX + 像素实测）：标签栏/工具栏左右内边距 40px（`CONTENT_PAD_X` / `CONTENT_PAD_R`）；列表规则线、表头下边框、行 hover 背景与行分隔线左右都不抵边——距侧边栏 17px（`LIST_INSET_L`）、距窗口右缘 40px（`LIST_INSET_R`），宽 823px；表头文字距规则线左端 23px（`LIST_PAD_L`，对齐页面内容左边 40px），行图标距规则线左端 24px（`LIST_ROW_PAD_L`）；文件名单元格右侧再留 28px（`LIST_NAME_PAD_R`），截断后的省略号与「大小」列之间留出约 32px 空隙（迅雷实测 32.5px）。列宽 名称 flex / 大小 200px / 状态 335px（`STATUS_COL_W`），列头 名称/大小/状态（回收站第三列为「时间」）；行高 66px，行底 1px 分隔线。
  - **hover 时大小栏整体变为操作按钮**：Shell 用 `hover_row` 记录当前悬停行，悬停时大小栏直接渲染按钮（不再用 absolute 覆盖/透明隐藏，避免遮住命中区）；移出整行清空 `hover_row` 与 `hover_tip`。按钮 30×30、圆角 6px；分隔线为 1×12px 竖线、左右各 `mx(5px)`，即一个按钮占 41px 槽位，悬停背景框与分隔线之间正好留 5px（与迅雷实测一致）。悬停背景与分隔线同用 `row_action_hover`（light `#DEDEDF` → 截图 `#E4E4E5`，dark `#2E2F30`）。悬停立即在按钮上方弹出深色小气泡 tooltip（`hover_tip` 状态 + `deferred(anchored)`，非 GPUI 延迟 tooltip）。
  - 各 tab / 文件类型的按钮（`row_actions`）：
    - 正在下载：`开始任务`（暂停/失败/排队）或 `暂停任务`（活动/排队中）→ 可选 `播放视频`（有 `video_id` 且未完成/失败）→ `打开文件夹` → `放入回收站`；当前测试数据（非视频、无 `video_id`）显示 3 键。
    - 已完成有效行：`播放视频`（视频扩展名或 `video_id`，用 `ROW_PLAY` 图标）或 `打开文件`（其他文件，`ROW_OPEN` 图标）→ `打开文件夹` → `放入回收站`。
    - 已完成失效行（`task.path()` 不存在）：整行变淡（图标 50% 透明、名称/大小/状态用 `text_tertiary`、状态文案「已删除」），仅 1 个扫帚按钮 `删除失效任务`（`ROW_CLEAR`，点击调用 `remove_rows` 移除条目，不动磁盘文件）。
    - 回收站行（暂为空态，按钮逻辑已就绪）：`还原任务`（回退箭头，`ROW_RESTORE[_LIGHT]`）| `删除任务`（蓝色 ✕，`ROW_REMOVE`）。
    - 迅雷资源对应修正：`shortscut.task.remove@2x.png` 才是垃圾桶（放入回收站）；`shortscut.task.delete.press@2x.png` 是蓝色 ✕（回收站删除任务）；`shortscut.task.clear@2x.png` 是扫帚（删除失效任务）；`shortscut.task.delete@2x.png` 只是灰色 ✕，未使用。
  - **状态列进度条**：仅正在下载 tab 显示（已完成/回收站不显示）。`progress_fill()` 把各 segment 的已下载字节数按占比换算成宽度后首尾相接（无间隔），渲染为 310×3px 圆角 1.5px 的连续条（比状态列窄 25px，右缘与迅雷 1055/1080 实测一致；`progress_track` 半透明轨道，填充 0→宽 线性渐变 `#72AEFF → #4BECFF`，渐变跨度即填充宽度，与迅雷 5% 活动行实测一致）；无 segments 时回退到整文件 `done/size`；任何 >0 的填充最小 2px（暂停 0.07% 也能看到左端 1–2px 小段）；进度条与状态文字间距 6px。
  - 新 token：`progress_track`（light `rgba(0,0,0,0.03)` / dark `rgba(255,255,255,0.04)`）、`progress_from #72AEFF`、`progress_to #4BECFF`、`tooltip_bg`（light `#2B2B2B` / dark `#3A3A3C`）、`danger_action`（light `#FF7A58` / dark `#FF8A6A`）、`row_action_hover`（light `#DEDEDF` / dark `#2E2F30`）、`layout::SIZE_COL_W=200`、`layout::STATUS_COL_W=335`。
  - 其余行能力沿用：66px 行、扩展名→迅雷 `fic_*` 图标、多选、拖拽、右键菜单；选中详情已迁到右侧滑出面板（见下）。
  - 新增迅雷图标：`assets/thunder/row.{start,stop,play,play_light,open,folder,trash,trash_light,restore,restore_light,remove,clear}.png`、`toolbar.{filter,filter_light,clear,clear_light}.png`（`assets.rs` 由 `gpui/tmp/gen_assets.py` 生成）。
- 深色模式：搜索、工具栏 pill、行内按钮（播放/还原等）使用 `*_light.png` 变体；暗色行 hover `neutral_soft`、完成失效行 dim 状态、tooltip 深色气泡均实机截图检查。
- 验证：`mdm-ui` 单测 22 个通过（新增 `row_actions_depend_on_the_tab_and_the_file_kind` 与 `progress_fill_lays_segments_end_to_end_without_gaps`）；隔离数据目录实机截图验证 light/dark 的列表、hover 按钮、tooltip、已完成/回收站工具栏、筛选下拉、已完成视频 vs 文件 vs 失效行、回收站空态与提示。

- 最新一轮逐项校准（对照迅雷 5.80.9 截图 `gpui/tmp/thunder-ui/screens/{31-check,35-selected,37-filespanel}.png` 实测）：
  - **列表规则线**：工具栏（全部开始/全部暂停/排序）下方新增一条 1px 下边框，与表头下边框一样左右内缩 `LIST_INSET_L` / `LIST_INSET_R`，两条线都在（迅雷 raw y404 / y486）。
  - **选中行**：`row_selected` light `rgb(0xecf3ff)` → 截图实测 `#F0F6FF`（初版 token 偏暗已校准），dark `rgb(0x242b37)`；选中行不再用 `accent_soft`（侧栏选中仍用）。
  - **名称列**：去掉域名/分类第二行，普通行只显示单行 15px 文件名并垂直居中；种子（BT）行第二行是 13px 蓝色可点击链接 `(共{n}个文件)`（单数/复数额外 i18n 键），文件数为实际勾选下载的文件数，来自 `TorrentHub::swarm(job).files` 中 `chosen` 为真的条数，回退 `task.torrent_files.len()`（`None` 表示全部，无 swarm 时不计）。点击链接（`cx.stop_propagation()`）调用 `Shell::open_torrent_panel(task_id, job, cx)`：选中该行并从窗口右侧滑出 440px 宽的属性面板 Files tab（`torrent_panel: Option<u64>`；主内容盖 `panel_scrim`，侧栏不遮罩；220ms `AnimationExt::with_animation` + `ease_out_quint` 从右滑入）。
  - **右侧属性面板（简版 Files tab，参照 `37-filespanel.png`）**：顶部 42px 文件图标 + 任务名；居中激活 tab `文件列表({n})`（i18n `File list ({n})`）+ 2px 短下划线；文件行 62px：圆形勾选标记（chosen 蓝底白 ✓ / 未选空心圆）、按扩展名取 `fic_*` 图标、文件名 14px、次行 `{done}/{size} - 已下载 {pct:.2}%`、右侧蓝色描边「打开」pill（调用系统打开）。空列表显示「没有文件」；亮/暗主题均支持。Esc、点击 scrim 关闭并清空选中；面板打开时隐藏底部旧详情条，`poll_torrents` 优先按 `torrent_panel` 对应任务轮询。迅雷面板的评论/属性详情 tab、底部「全选/下载选中文件」尚未复刻（用户说明整体属性面板后续再对齐）。
  - **大小列 / 状态列字号**：从 14px 改为 13px（`0.8125rem`），名称保持 15px；大小列拆两段：主值 `done/size` 用 `text_secondary`（`#858585`），百分比 `(85.83%)` 用 `text_tertiary`（`#C0C0C0`），中间 `gap(4px)`；缺失大小仍显示「大小未知」。
  - **hover 操作图标**：PNG 是 52×52 @2x，之前按 18px 渲染导致 glyph 只有 10 逻辑像素；改为 26px（52/2），实测 glyph 约 15px 与迅雷一致（按钮仍 30×30）。
  - **下载中状态行**：`Status::Running` 且无重试倒计时时，进度条下方一行显示速度 + 剩余时间（如 `892KB/s  剩余7分28秒`，`gap(8px)`，均 13px `text_secondary`；速度去掉 `rate()` 的空格，剩余时间用 `size-done / rate` 拆 h/m/s，新增 `Remaining {m} min {s} sec` / `Remaining {h} h {m} min {s} sec` i18n 键）；速度为 0 只显示 `0B/s`。暂停/完成/失败等仍显示原状态文案（13px）。
  - **进度条填充色**：仅 `Status::Running` 用 `#72AEFF → #4BECFF` 渐变；暂停等非活动状态改为纯灰 `progress_paused` light `rgb(0xb4b4b4)`（截图实测 `#C1C1C1`≈`#C0C0C0`）/ dark `rgb(0x5d5d5d)`，各分段仍首尾相接。
  - 本轮验证：`mdm-ui` 22 个单测通过；隔离数据（`gpui/tmp/ui-redesign-data`，拷贝用户只读 torrent session 元数据使 Florence 任务返回 13 个文件）实机截图 `gpui/tmp/ui-redesign-shots/{62-torrent-link,63-panel,65-running,66-paused-fill,67-selected,69-dark-panel,70-dark-closed,71-selected-final,72-panel-final}.png` 核对：工具栏/表头两条线、选中 `#F0F6FF`、slide-out 面板亮/暗、Esc/点遮罩关闭、运行中速度+剩余时间、暂停灰条、13px 字号与 26px 图标。

- 属性面板整合（底部详情条最终移除）：
  - **交互与状态**：删除底部 `detail` / `detail_body` 与旧 5-tab `torrent_detail_view`；右侧面板改为由「当前视图恰好选中 1 项」推导（`Shell::panel_task()`；移除 `torrent_panel` 字段），点击行选中即打开 属性详情，点击种子文件数链接仍直接打开 文件列表；多选/清空/Esc/点遮罩即关闭并清空选择。`select()` 每次选行都把 `panel_tab` 复位到 属性详情；`poll_torrents` 回到按 `shown()` 同步 swarm。
  - **tab 评估**：迅雷右侧面板实际为 `评论 / 文件列表(n) / 属性详情`。评论没有数据不保留；非种子任务 文件列表 无意义，只显示单个居中的「属性详情」；种子任务显示 `文件列表(n)` 与 `属性详情` 两个 tab（各占一半，激活项 semibold + 28×2px 下划线）。旧底部 torrent 的 节点 / Tracker / 分块 不再占顶级 tab，收纳到 属性详情 下半部分的二级 tab（`InfoTab::{Peers,Trackers,Pieces}`），旧 常规 tab 的字段并入 属性详情 的「种子信息」行。
  - **属性详情布局**（对照迅雷 `38-current.png` / `39/40` 实测）：头部 34px 文件图标 + 14px 任务名；正文 `资源大小：` 值行、`下载进度：` 百分比 + 4px 蓝色进度条（0–100%），错误信息用 danger 色；其后每行 label（semibold 14px，按语言自动加 `：` / `: `）+ value（14px `text_primary`）、行高约 40px：状态、传输速度、剩余时间、已下载、连接、服务器（非种子有 host 时）、上传速度（种子）、类别、创建时间（`YYYY-MM-DD HH:MM:SS` 本地时间，由 `task.added` 用 chrono 格式化）、存储位置（18px 文件夹图标 + 目录末级名 + 蓝色描边「查看」pill，点击打开目录）、下载链接（单行截断 + 蓝色描边「复制」pill，点击 `write_to_clipboard` 并提示已复制）、完成任务的 耗时/平均速度、续传能力、限速说明 + 行内限速选择、校验值、解压状态。种子追加「种子信息」小节（信息哈希、分块、节点计数、发送量、分享率、做种时长、分享设置）及 节点 / Tracker / 分块 二级 tab；节点表改为面板宽度友好的两行布局（地址+客户端 / 接收+发送+加密），分块图改为 48 列 × 6px 方块适配 392px 内容宽。
  - **文件列表 tab 保留功能**：迅雷 62px 行样式（圆形勾选、文件类型图标、名称、`已下载/总量 - 已下载 pct%`、打开 pill）之上接入原底部能力：点击圆形勾选可勾选/取消（最后一个文件保持勾选，走 `apply_files_choice`），右键菜单可设优先级 / 重命名（`set_files_priority` / `open_rename_torrent_file`），点击后记录 `picked` 以便 Space / F2 / ⌘A。属性详情与文件列表各自独立的滚动容器 id，切换 tab 不串滚动位置。
  - 本轮验证：`mdm-ui` 22 个单测通过；隔离数据实机截图 `gpui/tmp/ui-redesign-shots/{73-details-normal,74-details-torrent,75-details-torrent-scrolled,76-files-tab-new,77-file-toggle,78-dark-details-normal,79-dark-details-torrent,80-dark-files-open}.png` 核对亮/暗属性详情、种子信息与二级 tab、文件列表、勾选切换及文件数链接直达 文件列表；底部旧详情条已不存在。

- 属性面板打开方式与右键菜单对齐迅雷：
  - **取消选中即弹面板**：`select()` 不再复位/打开属性面板；面板重新由显式 `detail_panel: Option<u64>` 控制。点击行只改变选中高亮；点击 `(共 n 个文件)` 链接仍直接打开 文件列表；右键菜单新增「任务详情」调用 `open_task_details()` 打开面板并默认到 属性详情 tab；关闭面板（Esc / 点遮罩）只清 `detail_panel` 与详情快照，保留行选中。`poll_torrents` 优先同步 `detail_panel` 对应任务。
  - **右键菜单改为自绘 Thunder 风格**：不再用 gpui-kit `PopupMenu`/`ContextMenuExt`，Shell 新增 `row_menu: Option<RowMenuState>`（`targets`、窗口坐标 `position`、`entries`）。右键 `on_mouse_down(MouseButton::Right)` 选中该行后按指针位置弹出（`deferred(anchored(position))` + 全窗透明背板，左/右键点外或 Esc 关闭）。视觉按迅雷 `45-ctx-ctrl.png` 实测：白色圆角 8px 卡片、1px `menu_border` 外框（#EDEDED）、5px 上下内边距、行高 30px、14px `text_primary` 文字、条目容器左右 10px 缩进 + 内部左内边距 7px（文字距菜单左 17px）、悬停 `menu_hover`（light `rgb(0xf3f3f3)` → 截图约 `#F7F7F7`，dark `#2E2F30`）圆角 6px；不可用项显示为 `menu_disabled`（light `rgb(0x8b8b8b)` ≈ `#9E9E9E`）且不响应 hover/click；分隔条为 8px 行高 + 1px `border` 线、左右各缩进 20px；卡片宽 200px（迅雷中文菜单 160px，MDM 最长条目需要 200px）、带柔和阴影；出现位置按窗口边界夹紧，保证完整可见。
  - **菜单内容**：顶部固定「开始任务 / 暂停任务」（按目标状态启用/置灰，新增 `MenuAction::{Start,Pause}` 接到 `start_at`/`stop_at`），其后按组保留原动作（打开、打开文件夹、播放预览、复制链接、重新下载、验证校验和、连接数、连接设置、刷新地址、保存种子、分享限制、删除失效；复制全部地址、从剪贴板批量添加、导入/导出下载列表、导入/导出未完成下载；删除任务及文件、移除），末尾分隔后固定「任务详情」（新增 `MenuAction::TaskDetails` → `open_task_details`）。补充 `Task details`→任务详情、`Export/Import unfinished download...` 中文翻译。
  - **文件列表 tab 细节**：删除文件行的 `picked` 高亮背景（点击勾选/右键都不再出现蓝色/hover 背景）；「打开」pill 仅在该文件已下完（`file.size > 0 && file.done >= file.size`）时可点击、显示蓝色 hover/指针；未完成文件保持淡蓝描边（opacity 0.45）且不绑定点击与 hover（如 cover.png 100% 可打开，其余 0–95.95% 均置灰不可点）。
  - 验证：`mdm-ui` 22 个单测通过；截图 `gpui/tmp/ui-redesign-shots/{82-select-no-panel,83-row-menu,84-menu-hover,85-task-details-open,86-select-no-panel2,87-files-disabled-open,88-file-click-nohover,89-dark-menu,90-ctrlclick-menu}.png` 核对：选中不弹面板、右键/⌘-click 菜单样式亮暗、hover pill、任务详情打开属性详情、文件列表未完成文件打开置灰、点击文件行无背景。

- 文件列表与文件数链接细节：
  - **第二行点击区域**：名称列种子文件数链接（`(共 n 个文件)`）加 `.self_start()`，不再被 v_flex 拉伸占满名称列空白区域，点击只在文字本身范围内触发（实机点名称列右侧空白不再打开面板）。
  - **hover 光标**：文件列表内不再改变鼠标指针样式——移除文件行的 `.cursor_context_menu()`、勾选圆点的 `.cursor_pointer()`，`panel_pill`（查看/复制/打开）与底部按钮均不设置 pointer；保留 `context_menu` 与点击功能。
  - **面板顶部文件名换行**：`torrent_panel_overlay` 顶部标题去掉 `.truncate()`，改为 `.whitespace_normal().line_clamp(2)`，最多显示两行（超出两行以省略号收尾），长种子名不再单行截断；两行标题时 header 自动增高并下推 tab 行。
  - **文件列表 tab 计数同步勾选数**：`panel_tabs` 的 `文件列表(n)` 中 n 改取当前 `chosen` 文件数（`swarm.files.iter().filter(|f| f.chosen).count()`，swarm 为空时回退 `torrent_files` 长度）；单文件勾选/取消、全选/全不选后即时刷新。
  - **底部固定栏**（对照迅雷 `37-filespanel.png` 底部裁剪实测）：文件列表底部固定 74px 高白底栏（`flex_shrink_0`，不做滚动，文件列表滚动区在其上方截断），左右内边距 24px、按钮垂直居中（上下各 16px）。左侧「全选」为 42px 高、圆角 21px 白色描边 pill（`border` 浅灰 + 轻阴影，内容 14px `text_secondary`）：18px 圆点 + `全选`，全部已选时圆点变蓝底白 ✓，否则空心灰圈；语义为切换——非全选时点击调用 `apply_files_choice` 选中全部文件，全部已选时再点调用 `apply_files_choice(row, vec![], cx)` 全不选（0 勾选）。右侧「下载选中文件」为 42px 高、圆角 21px、左右 18px、`t.accent`（#4E9BFF）实心蓝 pill + `accent_fg` 白字（14px），点击将当前勾选列表 `apply_files_choice` 落盘并把暂停/空闲任务 `start_at` 开始；无任何勾选时置灰（opacity 0.45）且不响应点击。允许 0 勾选：同步移除了 `toggle_panel_file` / `set_files_priority` / `toggle_picked_files` 中「至少保留一个文件」的早退限制。新增 i18n `Download selected files`→下载选中文件。
  - 验证：`mdm-ui` 22 个单测通过；截图 `gpui/tmp/ui-redesign-shots/{91-link-blank-click,92-files-footer,93-select-all,94-download-selected,95-after-download,96-tab-count-sync,97-header-wrap,98-select-none,99-select-all-again,100-partial-count}.png` 核对长文件名两行换行、单文件取消勾选后 tab 显示 `文件列表(12)`、全选→全不选后 tab `文件列表(0)` 且「下载选中文件」置灰、再点全选恢复 13。

已知待办：分类筛选/分类右键菜单入口随侧边栏改版暂时移除（`CategoryAction` / `SettingsDialogKind::CategoryEdit|Delete` 用 `allow(dead_code)` 暂留）；回收站现为软件内真实存储（`Task.trashed` / `trashed_at`）；放入回收站不触碰本地文件，回收站内删除/清空会先弹出迅雷式确认卡片并按「同时删除本地文件」决定是否处理本地文件；「正在下载」计数含失败项；设置页、队列/计划/统计内容页与空状态仍沿用旧视觉，待下一轮对齐迅雷。


- 新建下载界面（Thunder 5.80.9 实测规格，参考截图 `gpui/tmp/ref-newtask/thunder-mac-newtask-{actual,filled,link}.png`、`thunder-mac-bt-select.png` 与 AX `gpui/tmp/ax-{filled-link,bt-select,newtask-live}.txt`）：
  - **入口**：`+` 按钮下拉为 2 项菜单（添加链接 / 添加 BT；批量任务走新建任务输入框，支持多链接与 `{01-12}` / `[1..5]` / `{a-z}` 通配符范围展开，图标 `menu.item.*.png`，146px 宽、32px 行高、右对齐 + 下方 6px、`menu_border` 边框）；`添加链接` 打开空白新建任务或预填剪贴板链接，`添加 BT` 仅在剪贴板为磁力/种子链接时预填。设置 → Downloads 新增 `Automatically parse torrent and video links in the new task dialog`（`add_auto_parse`，默认关）：关闭时遵循 Thunder 的延迟解析，种子/视频链接只有第一次点「立即下载」后才开始解析；打开时恢复输入即解析的旧流程。
  - **新建任务主对话框（596 宽）**：`#FAFAFA` 圆角 12 卡片（无外描边，柔和阴影），标题「新建任务」20px semibold 居中（header 47px），右上 28×28 关闭 X；左右 24px 内边距。多行 URL 框 548×189、白底、1px `#E5E5E5`、圆角 6，占位文案为「添加多个下载链接时，请确保每行只有一个链接。」。直链/多链接时下方 16px 处出现 548×240 文件表：表头 28px「文件名 / 类型 / 大小」（列宽 267 / 45 / 48，表头列间 1px 分隔线），表体行 27px：18px 蓝色圆角方形勾选（`dialog_accent #0A81FF`）+ 可编辑文件名（单链接）或文件名静态文本；类型为小写扩展名，大小未知显示 `-`，未勾选的行不加入任务；表底内嵌 24px 汇总栏「已选中{n}个文件, 共 {size}」（0 字节显示 `0 KB`）。无表格时文件表位置为空隙，保存行距 URL 框 49px；有表格时距表底 33px。保存行：「下载到本地:」蓝色方形勾选 + 13px 标签 + `#E0E0E0` 圆角 6 文件夹字段（`createTask.download.path.png` 20px 文件夹图标 + 目录末级名 + 蓝色双箭头，点击打开目录选择器）+ 103×30 灰底「选择本地目录」按钮。右下主按钮「立即下载」90×28 圆角 6：可用 `#0A81FF` 白字，禁用 `#EDEDED` 灰字；无「稍后下载」、无云盘行、无 Tab/搜索/子文件夹选项。
  - **新建BT任务文件选择弹窗（520 宽）**：种子元数据到达后同一遮罩层切换为 520 宽 `#FAFAFA` 圆角 12 卡片，标题「新建BT任务」；头部行：34×34 `fic_btfolder.png` + 最多两行 15px 种子名 + 右侧 24×24 蓝色铅笔（点击切到可编辑 Input，再点确认）；文件表 480×260（表头 28px「文件名称 / 类型 / 大小」，列宽 327 / 62 / 89，行高 26px）：18px 蓝色方形勾选 + 18px 迅雷 `fic_*` 文件类型图标 + 文件名 + 小写类型 + 十进制大小；右键保留优先级菜单。表下 36px 一行：左侧五个 50px 类型勾选 `全选 / 视频 / 音乐 / 图片 / 其他`（不是筛选器：按类型批量全选/全不选；没有该类型文件时灰底禁用），右侧汇总「已选中{n}个文件，共{size}」；下一行右对齐「磁盘剩余: {size}」由 `mdm_core::startcheck::free_space` 实时读取。保存行「存储到本地:」（注意与主对话框「下载到本地:」不同）+ 文件夹字段 + 选择本地目录按钮；右下「立即下载」90×28；云盘行省略，无「稍后下载」、无搜索/子文件夹/排除文件名控件。大小采用 Thunder 的十进制单位格式（如 1.56 GB、313.01 GB、0 KB）。
  - **验证**：`mdm-ui` 单测通过；隔离数据实机截图 `gpui/tmp/ui-redesign-shots/{115-newtask-empty,116-newtask-link,117-newtask-magnet,118-bt-select,119-newtask-multi,120-bt-dark}.png` 核对空白/直链带表/磁力已填未解析/解析后 BT 文件选择/多链接三行/暗色 BT 弹窗。

- 新建任务保存位置下拉框（按用户截图校准）：主对话框标签改为「下载到:」、BT 对话框改为「存储到:」，两者都去掉本地/云盘勾选框（我们只有本地保存一种）。Grey 文件夹字段内是可编辑输入框（可直接输入路径，修改即同步 `sheet.dir`），右侧为蓝色圆角小方块 + 白色默认双箭头（`IconName::ChevronsUpDown`）作为下拉按钮；点击箭头打开 mac 风格白色圆角弹层（覆盖选框至其底边、略偏左、右侧蓝箭头保持可见，阴影 + `menu_border`）：行高 24px、16px 橙色文件夹图标、每行左侧 24px 勾选栏（当前项显示白色 ✓）、当前项整行高亮 `dialog_select`（light `#44ACFE` / dark `#0A84FF`）白字白勾。列表顺序：用户在设置中配置的下载目录（`Settings.save_to`，始终排在首位，切换其他目录后也不会消失）→ 最近使用的位置（`Settings.recent_add_dirs` 持久化于 `gpui.json`，最多 6 个，选文件夹/选择本地目录时置顶，不再内置本地常用目录）。选择后更新字段与 `dir_input`；路径不存在时在开始下载时自动创建（普通下载、视频、画册、种子均在启动处 `create_dir_all`）；Video 分类「按剧集名建立子目录」开启时，单个普通文件（如 `庆余年.S01E32.mp4`）及通配符批量（如 `庆余年.S01E{01-10}.mp4`，展开后同属一部剧集）自动预填 `<Video 分类目录>/庆余年`（只加一级目录，继承 Video 分类目录规则与 `one_folder`），文件名变化自动跟随，手动输入/选择目录后不再覆盖；单个已识别剧集链接在输入框与列表之间显示「下载第 [A] 到第 [B] 集」范围行（默认 A=B=识别集数），只校验不自动改动另一个数字，范围合法时把输入框链接改为对应通配符范围并展开列表，非法（起始集大于结束集或超过 1000 集）时在「立即下载」旁红色提示并禁用按钮，窗口高度同步 +34px；`Esc` 或点击外部只关下拉；刚打开 200ms 内忽略行点击，避免打开菜单的那次点击穿透选中被菜单覆盖的行。新 i18n：`Download to:`→下载到:、`Store to:`→存储到:。验证截图：`121-save-row.png`（新保存行）、`122-save-menu.png`（下拉弹层）、`123-picked-desktop.png`（选桌面）、`126-reopen-desktop.png`（重新打开高亮桌面且打开点击不会误选）、`127-esc-closes-menu.png`（Esc 只关菜单）。

- 任务行 hover 动作与软件回收站（对照迅雷 `gpui/tmp/thunder-ui/screens/{17-thunder-tooltip,20-thunder-downloading-hover,25-thunder-trash-hover}.png`）：
  - **打开文件夹目标**：新增 `Task::is_folder_download()` 与 `Task::reveal_target()`，单文件任务（普通链接/视频等）的「打开文件夹」在 Finder 中直接定位文件 `task.path()`（`open -R`），种子/文件夹任务（`torrent_id` / `torrent_hash` / `gallery_id`）才定位 `task.dir` 文件夹；行内动作、右键菜单与选中项打开统一走该目标。
  - **悬停提示居中**：行内动作图标按钮外包一层 wrapper，用 `on_children_prepainted` 抓取按钮 bounds，hover 时以图标中心（不再以鼠标位置）为锚点；`hover_tip_view` 按图标中心水平居中、`y = 图标中心 − 45px`（非 ASCII 字符按 12px 估宽），并按窗口宽度夹紧；实机截图 `132-tooltip-folder.png` 确认「打开文件夹」气泡与图标垂直居中对齐。动作执行/切换视图/移除行后清空 `hover_tip` / `hover_row`，不再残留幽灵提示。
  - **播放图标**：行 hover 的播放动作改用迅雷提取资源 `shortscut.task.playing@2x.png`（52×52，圆圈内播放三角，平均描边色 `#7D838E`），覆盖 `row.play.png` / `row.play_light.png`；旧的无圆圈三角 `shortscut.task.mediaplay` 已移除。截图 `134-done-video-hover.png` 确认已完成视频行 hover 为圆形播放图标。
  - **软件回收站**：`Task` 新增 `trashed: bool` 与 `trashed_at: u64`（store 以 `"trashed"` / `"trashed_at"` 读写并保持其余原版字段不变）。`move_to_trash()` 停止任务/做种/移除队列、清 retry/速率/连接并标记 `trashed`，不做二次确认、不删除任何本地文件；`View::Trash` 由 `task.trashed` 驱动，其他视图/计数/工具栏/调度/pump 全部排除 trashed。回收站行 hover 显示迅雷同款还原（灰）与删除（蓝 X）动作：Restore 还原并清 `trashed_at`，归回 正在下载 或 已完成；Delete / 清空回收站仅移除软件记录，不触碰本地文件；回收站「时间」列显示 `YYYY/MM/DD HH:MM 已删除`（本地时间，读取 `trashed_at`）。验证截图：`135-trash-no-confirm.png`（正在/已完成行点击放入回收站后无确认框、无提示残留、不删文件）、`136-trash-tab.png`（回收站行与「已删除」时间）、`137-trash-hover.png`（还原/蓝 X 动作）、`138-restored.png`（还原回已完成）、`139-unfinished-trash.png`（暂停任务放入回收站）。
  - 已知小节：回收站行的右键通用菜单仍按非本地删除保护（`menu_do` 避免删本地文件）；回收站内行的列排序/时间列样式与 属性详情 的进一步对齐留待下一步。

- 二次确认弹窗与操作提示（对照用户提供的迅雷 5.80.9 截图 `eb49b5fa…png` / `4113aa50…png`）：
  - **确认卡片（`confirm_dialog_view`）**：全部 `ConfirmDialog` 改为迅雷样式 360×312、圆角 20px 白色卡片 + 柔和阴影，覆盖原 26rem Windows 式对话框：顶部 68×68 红色垃圾桶图标（从迅雷截图提取透明 PNG `thunder/dialog.delete.png`，`#FF764F`），18px semibold 标题「您确定要永久删除当前选中的任务吗？」，15px `#5F5F5F` 副标题「您不能撤销此操作」，13px `#B4B4B4` 圆形复选行（`thunder_check_circle`，16px 蓝色 `#4E9BFF` 实心勾 / 未选为描边圆）「同时删除本地文件」，底部 32px 高并排圆角 6px 按钮：`取消`（`#F6F6F6` 底 / `#A1A1A1` 字）与 `立即删除`（`#FFF2EF` 底 / `#F97660` 字），左右各 27px 内边距、按钮间隔 8px、距底 20px；不再显示旧的 “Yes / No / Don't show again / 完成文件警告”。红色重下载保留同一版式但使用蓝色信息图标 + 蓝色主按钮。新增 `confirm_cancel_*`、`confirm_danger_*`、`confirm_subtitle` 主题 token（亮/暗两套）。
  - **回收站删除确认**：回收站行 hover 的蓝色 ✕（`RowActionKind::Remove`）与工具栏「清空回收站」不再直接移除：调用 `confirm_trash_delete` / `confirm_empty_trash` 打开确认卡片，默认勾选「同时删除本地文件」；确认后勾选则走 `remove_files_rows` 处理本地文件，未勾选则 `remove_rows` 仅移除软件记录；取消 / 点遮罩 / Esc 保持原样。实测截图 `142-confirm-delete.png`（勾选态）、`143-confirm-unchecked.png`（取消勾选态、文件保留）。
  - **迅雷 Toast（`Shell::toast` / `toast_view`）**：`Shell` 新增 `ToastState { text, kind, seq }` 与 `show_toast()`（2.6s 自动消失，新 toast 以自增 seq 覆盖旧计时器）；绝对定位在窗口顶部居中（`top: 82px`、整窗水平居中）、46px 高白色胶囊（`#FFFFFF`、1px `#EDEDED` 边框、圆角全径、轻阴影），左侧 24px 状态图标（迅雷资源 `toast.status.success@2x.png` → `thunder/toast.success.png` 绿色圆勾 / `toast.status.failure@2x.png` → `thunder/toast.failure.png` 红色圆叹号），右侧 16px `#454D59` 文字，左 20px / 右 22px 内边距、图标与文字间距 7px；暗色使用 `toast_bg/toast_border/toast_fg` token。
  - **接入提示**：`move_to_trash` → 「已移动到回收站」；`restore_rows` 按目标列表 → 「已还原到正在下载列表」/「已还原到已完成列表」（截图 `140-toast-restore.png`）；`notify_done` / 全屏暂存后的 `flush_held_popups` → 单行「下载完成 · 耗时…，平均速度…」（真实本地 HTTP 下载实测 `145-toast-complete.png`）；面板复制链接、右键复制全部地址、无失效任务、回收站空时清空改用 toast；相关文案补入 `gpui/i18n/{en,zh-hans}.tsv`。

- 工具栏按钮可用态与下拉菜单 hover 修正：
  - **按当前可见列表禁用**：`download_toolbar` 统一按 `self.visible()` 推导按钮可用态——`全部开始` 仅当当前可见行里有 `Paused` / `Failed`；`全部暂停` 仅当有 `Running` / `Connecting` / `Queued`；`按时间排序` dropdown 仅当当前 tab 可见行非空；`已完成 → 全部` filter 仅当存在未放入回收站的 `Done` 行（筛选结果为空时仍可切回其他筛选）；`已完成 → 清除失效任务` 仅当 `missing_rows()` 非空；`回收站 → 清空回收站` 仅当 `trash_count() > 0`；回收站 `按时间排序` 仅当可见行非空。禁用时 pill 置 `opacity(0.45)`、无 hover 背景/手型指针，并且**不绑定 `on_click`**（`download-start-all` / `download-pause-all` / 两个排序 dropdown / filter / clear invalid / empty trash 全部如此）；`sort_menu` 与 `done_filter_menu` 的显示条件也同步检查对应列表非空，避免状态变化后残留菜单。验证截图：`148-toolbar-states.png`（全部开始可用、全部暂停禁用）、`151-done-empty-toolbar.png`（空已完成两个按钮禁用）、`152-trash-empty-toolbar.png`（空回收站两个按钮禁用）。
  - **下拉菜单 hover 背景不再溢出**：`sort_menu_item` 与 `done_filter_item` 去掉自身 `.mx(px(6.))`，改由菜单层统一包一层 `.w_full().px(px(6.))`（与 `+` 菜单相同结构），行本身 `.w_full()` 填满内缩后的内容宽；hover 圆角背景左右各距菜单边框 6px，不再向右超出菜单。（截图 `149-sort-menu-open.png`、`150-sort-menu-hover.png`）

- 通用控件抽取与筛选下拉对齐：
  - **新增 `gpui/crates/ui/src/shell/controls.rs`**：把重复散落在 `downloads.rs` / `overlays.rs` 的通用控件集中为可复用组件——`AnchorBounds` / `anchor_bounds` / `anchored_trigger`（触发按钮 bounds 捕获）、`dropdown_box`（统一 6px 下间隙、窗口夹紧、`min_width` 与 `align_end` 对齐）、`menu_panel`（统一白色圆角卡片 + 阴影 + `menu_border`）、`menu_inset[_with]`（菜单行统一内缩，圆角 hover 背景不再溢出）、`menu_divider`、`dismissible_menu`（统一全窗点击遮罩与 anchored 浮层）、`check_menu_item`（带蓝色勾的菜单行）与 `icon_menu_item`（图标+文字菜单行）；以及 `modal_frame`（统一遮罩 + 居中卡片）、`confirm_card_layout`（迅雷确认卡片外壳/标题/副标题/复选行/底部操作区）、`dialog_button`（Neutral / Primary / Danger 三种底部 pill 按钮）、`dialog_actions`、`confirm_check_row`、`round_check_circle`。
  - **接入范围**：`+` 菜单（`icon_menu_item` + `menu_panel` + `dismissible_menu`）、排序菜单（`dropdown_box` + `check_menu_item` + `menu_panel` + `menu_inset` + `menu_divider` + `dismissible_menu`）、已完成筛选菜单（同套控件，新增 `Shell.done_filter_button_bounds` 捕获触发按钮 bounds）、右键菜单（`menu_inset_with(px(10.))` + `dismissible_menu`）、新建任务保存位置菜单（`menu_panel` + `menu_inset_with(px(5.))` + `dismissible_menu`）、迅雷二次确认卡片（`modal_frame` + `confirm_card_layout` + `confirm_check_row` + `dialog_button` + `dialog_actions`）。原先独立的 `done_filter_item` / `sort_menu_item` / 多处手写 scrim 与卡片样式已删除。
  - **筛选下拉菜单对齐排序菜单**：筛选菜单不再使用写死的 `x/y`（`y=142` 正好贴住按钮下缘），改为像「按 xx 排序」一样从 `done_filter_button_bounds` 取按钮 bounds：`dropdown_box(..., gap=6px, align_end=true)`，菜单 6px 悬于按钮下方、右缘与按钮右缘对齐；宽度取 `max(按钮宽度, 菜单最小宽度)`，最小宽度按最长的本地化筛选项估算（中文至少 112px，英文自动变宽避免「Compressed」截断）。排序菜单仍为按钮宽度、左缘对齐、6px 间隙，`+` 菜单仍为 146px 右缘对齐、6px 间隙。
  - **验证**：`mdm-ui` 22 项单测通过（新增 `controls::tests::dropdown_box_sits_six_px_below_its_trigger` 覆盖 sort/filter/+ 三种几何）；实机截图 `153-done-filter-base.png`、`154-done-filter-open.png`（筛选下拉 6px 间隙、右对齐）、`155-plus-menu.png`（+ 菜单）、`156-sort-menu-refactor.png`（排序菜单）、`157-confirm-refactored.png`（确认卡片保真）。


- 自有组件库 `gpui-kit-modern` 与首批迁移：
  - **独立仓库**：`/Volumes/T7/Github/gpui-kit-modern`（crate `gpui-kit-modern` 0.1.0，edition 2024，GPL-3.0-or-later，默认 features `gpui-pre` + `assets`），以 `gpui-kit` 1.0.0 / `gpui-kit-assets` 为依赖，不依赖 `mdm-core` 或翻译。提供 `theme`（`Tokens` / `light()` / `dark()` / `of()` / `layout` / `Theme` / `ThemeMode` / `ActiveTheme` / `set_mode`，并把令牌投影到 `gpui-base` 的 `ColorTokens`）、`Icon` wrapper、`components::{button, dialog, input, menu}`；`Textarea` 默认给编辑区 8px 上下 / 4px 左右内边距（`gpui-base` 自身另带少量内边距，合计与旧控件一致），并可用 `.padding(Edges)` 覆盖；`Input` / `Textarea` 仍复用 `gpui_base::input::{InputState, TextareaState}` 与 `InputEvent`。
  - **MDM 接入**：`gpui/Cargo.toml` workspace 依赖新增 `gpui-kit-modern = { path = "../../gpui-kit-modern", version = "0.1.0" }`；`theme.rs` 改为薄桥接（`pub use gpui_kit_modern::layout` 与 `Tokens` / `of`，`apply` 保留旧 `gpui-component` 主题写入并同步调用 `gpui_kit_modern::theme::set_mode`）；`shell/controls.rs` 变为对库的重导出并保留 `dismissible_menu` 的 `Shell` 适配器；`shell/downloads.rs` 的 pill 工具栏按钮改由库提供；`shell/overlays.rs` 的新建任务 URL 框、文件清单文件名输入、BT 名称编辑/改名输入与确认卡片复选行改用库控件。其余 `gpui-component` 页面先保留，后续逐步替换。
  - **验证**：`gpui-kit-modern` `cargo test` 3 项单测 + 1 个 doctest 通过；`mdm-ui` 21 项单测与 `misterdownloadmanager` 构建通过；隔离数据实机截图 `158-modern-main.png`（工具栏与主列表保真）、`159-modern-plus.png`（+ 菜单）、`161-modern-newtask-padded.png`（新建任务 URL 框占位与内边距）、`162-modern-link-inline.png` / `168-modern-inline-fixed.png`（解析后文件清单与文件名输入）、`166-modern-confirm-empty.png`（确认卡片与库内蓝色圆勾）。


- `gpui-kit-modern` 0.2.0 扩展与二批迁移：
  - **组件库新增**：`components::checkbox::Checkbox`（基于 `gpui_base::Checkbox`，支持 `label` / `checked` / `indeterminate` / `disabled` / `on_click` / `on_change`）、`components::switch::Switch`（36×20 开关，36×20 轨道 + 16px 白色滑块）、`components::radio::{Radio, RadioGroup}`（水平/垂直组、选中索引与方向键行为来自 `gpui_base::RadioGroup`）、`components::toast::{ToastCard, ToastKind}`（46px 白色胶囊、Lucide 成功/失败图标与自定义 `.icon(...)`）；`Tokens` 增加 `control_thumb`；`pill_button*` 与 `icon_menu_item` 的图标参数泛化为 `impl Into<SharedString>` 并经 `Icon` 渲染，可直接传 `IconName::path(IconName::Play)`。
  - **文档与示例**：新增 `docs/`（Getting started、Theme、Icon、Button、Menu、Dialog、Input & Textarea、Checkbox/Switch/Radio、Toast）、`examples/showcase.rs` 原生示例（`cargo run --example showcase`）与 `website/` 静态文档示例站（`python3 website/build.py` 从 docs 生成 `dist/`，含亮/暗主题切换与交互式组件演示，原生示例截图 `website/src/assets/showcase.png`）。
  - **MDM 迁移**：`mdm-ui` 中全部 `gpui-component` 的 `Icon` 改为 `gpui_kit_modern::Icon`（`.with_size(px(n))`）；`h_flex` / `v_flex` 统一改从 `gpui_kit::base` 导入；两处 `Label` 改为普通 `div` 文本；设置页与请求/导入/按键/下载面板等对话框中的 `Checkbox`、`Switch`、`Radio` / `RadioGroup` 改用 `gpui-kit-modern`；`Shell::toast_view` 改用 `ToastCard` 并传入迅雷状态图标。剩余仍使用 `gpui-component` 的部分为 `Button`、旧对话框/设置页 `Input`/`Textarea`（带 `.small()` / `.disabled()` 的带框样式）、`SettingItem`/`Settings`、`Tab`/`TabBar`、`Notification`、`ContextMenuExt`/`PopupMenuItem`、`TitleBar`、`WindowExt` 与 `Progress`。
  - **验证**：`gpui-kit-modern` `cargo test` 3 项单测 + 1 doctest 通过，`cargo check --example showcase` 通过；`mdm-ui` 21 项单测与 `misterdownloadmanager` 构建通过；隔离数据实机截图 `169-migrated-main.png`、`170-migrated-settings.png`（Switch）、`172-migrated-checkbox.png` / `174-migrated-checkbox3.png`（设置搜索中的开关）、`176-migrated-general-scrolled.png` 与 `177-migrated-keys-dialog.png`（Checkbox）、`179-migrated-radio-horizontal.png`（RadioGroup 水平排列与 Checkbox）。


- `gpui-kit-modern` 0.3.0 扩展与三批迁移：
  - **组件库新增**：`components::button::Button`（带边框的 push button，支持 `label` / `icon` / `small` / `xsmall` / `ghost` / `primary` / `danger` / `selected` / `disabled` / `accessibility_label` / `tooltip` / `on_click` / `Styled`，基于 `gpui_base::Button`）；`components::input::{TextInput, TextArea, FieldSize}`（带边框表单输入框，白底 hairline 边框、24px small / 32px medium、disabled 态与 `TextArea` 外框高度）；`components::tabs::{TabBar, Tab, TabVariant, TabSize}`（outline 胶囊 tab 与 underline tab，支持 `suffix` 操作区）；`components::progress::{Progress, ProgressSize}`（线性进度条，accent 20% 轨道 + accent 指示条）；根级 `title_bar_options()` 透明标题栏参数。
  - **MDM 迁移**：`mdm-ui` 中全部 `Button` 改用 `gpui_kit_modern::components::button::Button`（`label` / `icon` / `small` / `xsmall` / `ghost` / `primary` / `danger` / `selected` / `disabled` / `on_click` 链式 API 与原调用保持一致，并移除组件库的 `ButtonVariants` / `Disableable` / `Sizable` 依赖），所有剩余 `Input` / `Textarea`（设置页、请求对话框、代理输入、搜索框、站点规则等）改用 `TextInput` / `TextArea`，`TabBar` / `Tab`（保存类别 underline tabs、统计页 outline tabs、视频质量 tabs）改用现代 Tabs，`Progress`（托盘面板）改用现代 Progress，`lib.rs` 窗口标题栏改用 `gpui_kit_modern::title_bar_options()`。`gpui/Cargo.toml` 依赖版本更新为 0.3.0。
  - **剩余 `gpui-component` 面**：仅剩 `gpui-component` 的 `Settings` / `SettingItem` / `SettingField` 设置页框架（设置侧栏、搜索、分组渲染），`Notification` 与 `WindowExt::push_notification`（应用内通知队列与窗口层），`ContextMenuExt` / `PopupMenuItem`（右键菜单与优先级菜单），`ScrollableElement::overflow_y_scrollbar` 滚动条样式，`theme.rs` 中 `gpui-component` 主题写入桥接和 `tray_panel.rs` 的 `ActiveTheme` 取色。
  - **验证**：`gpui-kit-modern` `cargo test`、`cargo check --example showcase`、`python3 website/build.py` 与 `node --check website/src/assets/site.js` 通过；`mdm-ui` 21 项单测与 `misterdownloadmanager` 构建通过；实机截图 `181-migrated-main.png`、`182-migrated-tabs.png`（outline 统计 tabs，对照基线 `180-tabs-baseline.png`）、`183-migrated-settings-buttons.png`（设置页按钮/开关）、`184-migrated-save-tabs.png`（现代 TextArea / TextInput / Button）、`185-migrated-save-page.png`（underline 保存类别 tabs 与禁用输入框）。


- `gpui-kit-modern` 0.4.0 扩展与四批迁移（完全移除 `gpui-component`）：
  - **组件库新增**：`components::settings::{Settings, SettingPage, SettingGroup, SettingItem, SettingField, NumberFieldOptions, SelectIndex, RenderOptions}`——带搜索的 250px 页面侧栏、页面标题栏、分组卡片、横向/纵向设置行与自定义 `SettingItem::render` 行；`SettingField` 提供受控的 `switch`、`input`、`dropdown`、`scrollable_dropdown` 与 `number_input`（基于 `gpui_base::input::InputState` 并在外部值变化时同步）；`components::scroll::{ScrollableElement, Scrollable, scrollbar_overlay}`——在 `gpui-base` 滚动状态上提供 bounce、keyed `ScrollHandle` 与覆盖式竖向滚动条；`Button::trailing_icon(...)`；`ToastCard` 支持长文案换行（`max_w(520px)`、3 行 clamp、最小高 46px）。新增 `docs/components/settings.md`、`scroll.md`，更新 Button 文档、README、CHANGELOG、Getting started 与静态站点导航/组件卡片。
  - **MDM 迁移**：删除 `gpui-component` 的 `component` feature（`gpui/Cargo.toml`），依赖升级到 `gpui-kit-modern 0.4.0`。设置页改用现代 `Settings`（侧栏搜索/切换、所有页面与分组、代理下拉、语言可滚动下拉、保存位置类别 tabs、导入审阅对话框滚动）；新增 `shell/notify.rs`（`NoticeKind` / `Notification::{info,warning,error,title}`）与 `Shell::show_notification`，把原 `window.push_notification(...)` 调用统一映射到顶部居中 Toast（信息为绿色成功、警告/错误为红色失败，标题与正文 `" · "` 连接）；新增 `shell/context_menu.rs`（`ContextMenuItem` / `ContextMenuRow` / `ContextMenuState`、`Shell::open_context_menu` / `context_menu_view`）在 Shell 顶层渲染 Thunder 风格紧凑右键菜单（动态宽 168–292px、行高 30、圆角 8、`menu_border` 边框、右侧蓝色勾、Esc 与点击外部关闭），替换下载详情文件行、BT 文件行、节点行与 Tracker 行的 `ContextMenuExt`；`tray_panel.rs` 改用现代 `Theme` / `layout` / tokens，`font_spike.rs` 改从 `gpui-base` 导入 flex；`theme.rs::apply` 只调用 `gpui_kit_modern::theme::set_mode`；下载/统计/对话框/设置滚动统一走现代 `overflow_y_scrollbar`；下载列表与设置导出/导入等约 30 处通知改为 Toast。`cargo tree -p mdm-ui -i gpui-component` 已无输出。
  - **验证**：`mdm-ui` 21 项单测通过，`cargo check` 无新增告警（仅保留 4 个旧 dead_code 告警）；实机隔离数据（`MDM_DATA_DIR=gpui/tmp/ui-redesign-verify`）验证主界面、Settings General/Connection/Save-To/Proxy、代理下拉、右键菜单（`206-context-menu.png` 打开、`207-context-menu-action.png` 选择后关闭）、通知转 Toast（`208-toast-notification.png`）与开关显隐（`209-settings-switch-toggled.png`）。


- 侧边栏磨砂半透明：
  - 侧边栏专属颜色是 MDM 自身设置，放在 `mdm-ui/src/theme.rs`：`sidebar_bg(dark)`（亮色 `rgba(0xE9EAEB, 0.847)`，暗色 `rgba(0x28292A, 0.847)`）、`sidebar_selected_fg()`（`#3F85FF`，亮/暗相同，选中文字、Lucide 图标与计数徽章统一使用）、`sidebar_selected_bg(dark)`（`rgba(0x4185FF, 0.102)` 蓝色薄纱，叠在磨砂侧栏上）、`sidebar_fg(dark)`（亮 `#1A1A1A`，暗 `#B2B2B3`，未选中导航文字与 Lucide 图标）与 `sidebar_brand_fg(dark)`（亮 `#1A1A1A`，暗 `#ECF6FF`，品牌标题）；`gpui-kit-modern` 不内置主侧栏背景色，`surface_sunken` 保持不透明，设置分栏、按钮与浮层不受影响。
  - 主窗口 `WindowOptions` 在 macOS 上设置 `window_background: WindowBackgroundAppearance::Blurred`（GPUI 通过 `NSVisualEffectView` 提供窗口后模糊）；`Shell::render` 根节点不再铺整窗不透明背景，内容列由包裹层铺 `canvas`，仅左侧栏透出模糊背景并叠加半透明色。
  - 以纯黑背景并排实测为准（窗口级截图会带入 BlurredView 占位灰底，不能代表真实桌面叠色）：迅雷亮色侧边栏 `#C5C6C7`（197,198,199）、选中底 `#B8BFCC`（184,191,204）、选中文字/图标/徽章 `#3F85FF`、未选中文字 `#1A1A1A`；暗色侧边栏 `#222324`（34,35,36）、选中底 `#252D3A`（37,45,58）、选中文字/图标/徽章 `#3F85FF`、未选中文字 `#B2B2B3`、品牌标题 `#ECF6FF`。MDM 的叠色结果：亮色 `sidebar_bg` → 黑底 `(197,198,199)`，选中薄纱 → `(184,191,205)`；暗色 `sidebar_bg` → 黑底 `(34,35,36)`，选中薄纱 → `(37,45,58)`，选中文字/图标/徽章 `#3F85FF`，未选中导航 `#B2B2B3`，品牌标题 `#ECF6FF`。


- 菜单四边等距：
  - 问题来源：`gpui-kit-modern` 的 `menu_panel` 原本只接收纵向 `pad_y`（只设 `.py`），行 hover 的左右缩进由调用方另包 `menu_inset`/`menu_inset_with` 决定，因此容易上下与左右不一致；MDM 此前右键菜单为上下 5px / 左右 10px，排序与筛选下拉为上下 10px / 左右 6px，`+` 菜单为上下 8px / 左右 6px，设置页下拉为上下 5px / 左右 0。
  - 修复：`gpui-kit-modern::components::menu::menu_panel` 改为单一 `pad` 参数并统一 `.p(pad)`，行直接作为子元素，不再额外包裹横向 `menu_inset`；设置页下拉面板/滚动体改为四边 6px。MDM 所有右键菜单（下载行菜单 `row_menu_view` 与全局 `context_menu`）、排序/筛选/`+` 下拉统一四边 6px，新建任务保存位置弹窗保持原有的四边 5px；不再跟迅雷右键菜单的上下/左右不等边距。验证截图：`243-sort-hover-first.png`、`244-sort-hover-last.png`、`246-context-hover-first.png`、`247-context-hover-last.png`。


- 种子文件列表选中闪动修复：
  - 原因：`TorrentHub::swarm` 直接返回 watch 线程（200ms）缓存快照，`choose_files` 同步写入的 `job.files` 与异步 `session.choose` 更新后的快照之间存在时间差；UI 点击后先本地更新 `chosen`，下一 tick 读回旧快照就被覆盖回去，随后 watch 更新才恢复，表现为选中状态闪动。
  - 修复：`TorrentHub::swarm` 返回前用 `with_job_choice` 把 `job.files` 的权威选择叠加到 `Swarm.files[*].chosen`（`None` 全部选中、`Some([])` 全部不选），live 与 kept-details 两条路径统一生效；新增单测 `job_choice_overrides_stale_swarm_snapshot_flags`。实机单击取消选中与全选/全不选在 0.15s 与 0.85s 两帧状态一致（截图 `249`/`251`、`252`/`253`、`254`/`255`）。


- 图标统一为 Lucide（2026-12-22）：
  - 除文件类型图标（`thunder/fic_*.png`）、空态插画（`empty.recycle.*` / `empty.task.download`）和应用 logo（`app-icon.png`）外，界面图标全部改用 `gpui-kit-assets` 的 Lucide `IconName`：侧边栏与底部主题/设置（Download / ChartPie / Sun / MoonStar / Settings）、顶栏搜索与新建（Search / Plus，圆形按钮与蓝色底由 GPUI 样式绘制）、工具栏 pill（Play / Pause / ArrowUpDown / Funnel / BrushCleaning / Trash）、`+` 菜单（Link / Magnet / ListPlus）、行悬停操作（ArrowDown / Pause / CirclePlay / File / Folder / Trash / Undo2 / X / BrushCleaning）、新建任务保存位置（FolderDown 灰色）、删除确认（Trash 64px `danger_action`）和 Toast（`ToastCard` 默认 CircleCheck / CircleX）。
  - `thunder/` 下不再使用的工具栏、侧边栏、行操作、菜单项、弹窗/Toast PNG 与 `assets.rs` 中的对应常量一并移除；`mdm-ui` 31 项测试通过，真实构建在亮/暗模式检查了主列表、行悬停、已完成/回收站工具栏、`+` 菜单、保存位置下拉、删除确认与 Toast。


- 英文文字自适应与中英文案精简（2026-12-23）：
  - 布局层以 `gpui-kit-modern::text::measure_text_width` / `max_text_width` 实测真实字形宽度为准，菜单/下拉宽度由 `menu_panel_width` 统一计算（含行 chrome、面板 padding、2px 边框与 8px 余量，保留原紧凑 min 宽度、上限不超过窗口宽），不写死某种语言的像素宽度；按钮标签 nowrap 且不被压缩、确认卡 `min_h` 自然增高、TabBar 后缀按钮自动换行、下拉菜单宽度按最长选项扩宽而不省略号截断、KPI 标题自然换行、站点规则 `Connection` 列宽随表头实测对齐。
  - 文案层把冗余冗长的平行短标签改短（代理下拉后三项改为 `Follow system`/`Custom`/`Auto`，对应「跟随系统」「自定义」「自动」；重复下载、压缩包解压位置、加密连接下拉选项同步去冗；保存类别恢复按钮改 `Restore defaults`；站点多字段标签复用 `Sites Logins`）。迅雷原版确认弹窗文案保留。


- 单模式设置、窗口/列宽对齐迅雷与空态纯插画（2026-12-23）：
  - 高级设置页与模式切换彻底移除：只保留独立简化设置窗口（5 个大页签），`Settings.simple_settings` 字段、`Section`/`Route::Settings` 主窗口路由、`settings/items.rs` 与高级页专属状态/目录项全部删除；所有打开设置入口统一走 `Shell::open_settings_tab`。
  - `add_window::open` 经 `cx.defer` 延迟到外层实体租约释放后执行，修复菜单项 AXPress 在 `Shell` 租约内同步 `shell.update` 引起的 `double_lease_panic`。
  - 主窗口最小尺寸实测对齐迅雷为 `1120×700`（迅雷 `AXSize` 写入 `600×400`/`300×780` 均被夹回 `1120×700`）。
  - 任务列表列宽按页签对齐迅雷实测右锚定宽度（右侧留白 40px）：正在下载 `Size` 200px / `Status` 335px；已完成/回收站 `Size` 189px / `Status`(`Time`) 271px，表头与行共用 `column_widths(view)`，1120px 窗宽下已完成/回收站表头落点为窗口 X=620 与 X=809。
  - 空任务列表不再显示文字说明与新建按钮，只保留 160px 插画并在列表空白区居中。

- 滚动条圆头与统计页细节对齐（2026-12-23）：
  - 滚动条滑块在 `gpui-kit-modern` `components/scroll.rs` 两个统一入口设置 `thumb.radius(8px)`（由 base 自动夹成半圆，三态继承），覆盖所有 `overflow_y_scrollbar` 与 `scrollbar_overlay` 页面。
  - 分段条 `segmented_bar` 采用 `canvas` + `PathBuilder` 将各分段按累计比例竖条裁剪到同一个体育场形外轮廓（半径 `height/2`）：各分段紧贴无间隙、内部直切，仅最左端与最右端圆角；按圆弧角度加密采样，首/尾段极窄时外轮廓圆弧仍完整。
  - KPI / outcome 卡片标题行圆点包裹在 16px 行高居中盒内并与文字共享 `line_height(16px)`，圆点与首行文字中心对齐。

- 统计页构成类卡片统一（2026-12-23）：`breakdown` = 12px 连续首尾圆角分段条 + 竖排明细（圆点/名称/数值/占比/可选文件数），应用于「按类型」「按分类」「完成情况」「最常见的失败原因」；并排卡片行使用 `items_stretch` + `half()` 拉伸，同排卡片等高。


- 界面控件改用 `gpui-kit` 自带组件库（2026-12-25）：
  - 依赖层不再使用 `gpui-kit-modern`：`gpui/Cargo.toml` 的 `gpui-kit` 打开 `component` feature（即 `gpui-component` 1.0.0），`gpui-kit-modern` 0.4.1 从 workspace 与 `mdm-ui` 依赖中删除。控件视觉以 `gpui-kit` 组件为准，Thunder 布局与几何不变，允许字号（按钮标签 13→14px）、输入框描边色等细微差异。
  - `theme.rs` 改为应用内设计令牌（`Tokens`、`light()`/`dark()`、`layout`、侧边栏与设置页辅助色）加 `apply()` 桥接：`Theme::change(mode, None, cx)` 后用 `Theme::update` 写入 `radius`/`radius_lg`、关闭组件阴影与焦点环，并把 `theme.colors` 全量映射到令牌（surface/text、border/input、accent、neutral、danger、popover、selection、switch、scrollbar、list、tab 等）。
  - `shell/controls/` 目录承接 Thunder 专有外壳：`menu`（锚定菜单、面板宽度、分隔线）、`dialog`（确认卡与按钮）、`pill`（工具栏药丸按钮）、`tooltip`、`toast`、`scroll`（滚动条助手）、`text`（实测文字宽度）、`chip`（替代 `ToggleGroup` 的 chip 行，保留各自点击回调，因为组件的 `ToggleGroup` 会用自身 `on_click` 覆盖子项回调）。
  - 组件替换：`Icon`、`Button`、`Toggle`、`Checkbox`、`Switch`、`Radio`、`Input`/`Textarea`、`NumberInput`、`Tab`/`TabBar` 全部改从 `gpui_kit::component` 导入；`Icon` 走 `Icon::new(IconName).with_size(...)`，数字输入居中改在 `InputState::set_text_align` 上设置。
  - 验证：`cargo check`/`cargo test`（`mdm-ui` 40 项、`mdm-core` 227 项、`mdm-jobs` 2 项）通过；隔离数据实机截图核对浅色/暗色主窗口、设置窗口通用页与下载页，侧边栏 `#AEAEAE` 三级文字、药丸按钮、勾选/单选框、输入框与数字步进显示正常。
