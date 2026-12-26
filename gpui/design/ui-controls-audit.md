# 界面重复与未抽取的公共控件（2026-12-26）

范围：`gpui/crates/ui` 全部界面代码。目的不是"能不能换成上游组件"（那是
`gpui-kit-audit.md`），而是**同一个界面在本项目里被画了几遍**：哪些重复已经
产生可见漂移，哪些应该收成一个公共控件，收的时候大概能删多少行。

## 0. 结论

- 设置页那一层抽得很好：`labeled_row` / `input_row` / `check_row` / `field_block` /
  `radio_choice` 一共被复用 91 次；菜单面板、滚动条、toast、状态色、锚定几何、
  框选画布、选择模型（`mdm-core::Pick`）也都是公共件。
- 没抽出来的集中在 6 类，合计约 900–1000 行可归并：**模态框骨架、文件选择表、
  菜单卡片、图标按钮+tooltip、按钮语汇、热键录制**。
- 其中 4 类**已经漂移**（不只是重复）：菜单圆角 10 vs 8、行内距 7 vs 10、
  文件表列宽 327 vs 267、图标按钮圆角 6/8/10、对话框底部按钮两套语汇。
  原因很直接：每个对话框/选择器都是当场画的，改一处不会影响另一处。

## 1. 高价值：同一界面画了多遍

### 1.1 模态框骨架 —— 13 处遮罩，其中 12 处各自画卡片

证据（`绝对定位全窗 → 居中 flex → 遮罩 → 卡片` 这一段逐字重复）：

| 位置 | 卡片 |
| --- | --- |
| `shell/settings.rs:2417`（通用设置对话框，18 种 `SettingsDialogKind` 共用） | `w(width).p_5().gap_3()` |
| `shell/overlays.rs:4925/5165/5781/5972/6125/6300/6522/6726/6911/7236/7351`（11 个对话框） | `w(rems(24..34)).p_5().gap_2|3()` |
| `shell/controls/dialog.rs:29`（`modal_frame`，只被 2 个对话框用到：`overlays.rs:1159` / `:7554`） | 只做遮罩+居中，卡片由调用方给 |

卡片样式块本身也重复 8 次：

```rust
.p_5().gap_3().rounded(layout::RADIUS_XL).bg(t.surface)
.border_1().border_color(t.border_strong).occlude()
.track_focus(&dialog.focus).focus_trap("...", &dialog.focus)
```

问题：`modal_frame` 只覆盖了"遮罩+居中"，没覆盖卡片、focus trap、标题行和
底部按钮行，所以 11 个对话框只好各自再写一遍；而 `settings_dialog_view` 里
已经有一个更完整的通用框（标题 + body + 右对齐 Cancel/OK），但绑在
`SettingsDialogKind` 上，别处用不了。

抽取：`controls/modal.rs`

```rust
pub(crate) fn modal_card(t: &Tokens, scrim_id: &str, on_scrim: impl Fn(..) + 'static,
                         width: Pixels, gap: Pixels, focus: &FocusHandle, trap_id: &str,
                         body: impl IntoElement) -> AnyElement
```

宽度与 gap 参数化即可，**视觉零变化**；顺带把 `settings_dialog_view` 的
标题/底栏也搬进来，18 + 11 个对话框共用一套。

### 1.2 文件选择表 —— 表头 4 份、行 3 份、外壳 3 份

| 部件 | 副本 | 列宽 |
| --- | --- | --- |
| 表头 | `picker_table_header`（overlays.rs:3938，被 2 处调用） | 327 / 62 / 89 |
| 表头 | `torrent_picker` 内联（overlays.rs:2202） | 327 / 62 / 89（同一份，逐字复制） |
| 表头 | `thunder_link_step` 内联（overlays.rs:3765） | 267 / 45 / 48 |
| 行 | `video_file_row`（overlays.rs:2560） | 327 / 62 / 89 |
| 行 | 种子选择器内联（overlays.rs:2319） | 相同尺寸 + 右键优先级菜单 |
| 行 | 画册选择器内联（overlays.rs:4206） | 相同尺寸 |
| 名称行 | `picker_name_row`（overlays.rs:3858，被 2 处调用） | 34px 图标 + 两行名 + 铅笔 |
| 名称行 | 种子选择器内联（overlays.rs:2123-2198） | 同上，连 `id("bt-name-edit")` 都相同 |
| 表格外壳 | 种子（overlays.rs:2364）、画册（overlays.rs:4251） | `480×260` + 圆角 4 + `dialog_border` |
| 表格外壳 | 视频（overlays.rs:2795） | `w_full().flex_1()`，其余相同 |

两份名称行共用同一个 `ElementId`，现在只因为各选择器互斥才没撞车。

抽取：`controls/file_table.rs`

```rust
pub(crate) fn file_table(t: &Tokens, header: FileColumns, rows: Vec<AnyElement>) -> AnyElement
pub(crate) fn file_row(t: &Tokens, id: ElementId, checked: bool, icon: &'static str,
                       name: &str, kind: &str, size: &str) -> Stateful<Div>
```

列的 327/62/89 与 267/45/48 是同一套比例的两种宽度，`FileColumns` 用一个
`width: Pixels`（480 / 全宽 / 窄版）推导即可；右键优先级菜单作为 `on_right_click`
参数挂上。

### 1.3 菜单卡片 —— 三处实现，已经漂移

| | `menu_panel`（controls/menu.rs:85） | `row_menu_view`（downloads.rs:4637，卡片在 4730） | `context_menu_view`（context_menu.rs:63，卡片在 178） |
| --- | --- | --- | --- |
| 用途 | 下拉（+ / 排序 / 筛选 / 保存到 / 限速） | 行右键、列表右键 | 详情面板与对话框文件表的右键 |
| 卡片圆角 | `10px` | `8px` | `8px` |
| 卡片内距 | `6px` | `6px` | `6px` |
| 行高 | 由调用方给（勾选 40 / 图标 32） | `30px` | `30px` |
| 行内距 | 由调用方给 | `px(7.)` | `px(10.)` |
| 投影 | y 8 / blur 24 | y 6 / blur 20 | y 6 / blur 20 |
| 最小宽 | 由调用方 | 200 | 168 |
| 行内 chrome 预算 | 由调用方 | 22 | 50 |
| 分隔线 | `menu_divider` | 8px 行 + 1px 线（`mx(20)`） | 完全相同 |
| 高度估算 | 无 | `12 + n*30 + s*8` | 完全相同 |

`row_menu_view` 与 `context_menu_view` 除上表的行内距/最宽/预算外，渲染循环、
宽度测量（`max_text_width` + `menu_panel_width`）、贴边 clamp、"先关菜单再执行
动作"全部逐行同构；两者的卡片与 `menu_panel` 之间则已经分叉成 10 vs 8 两种圆角。

抽取：把三处合并进 `controls/menu.rs` 的 `menu_card(t, entries, width_budget)`，
行高与行内距作为参数，右键菜单与工具栏下拉共用同一个面板函数。

### 1.4 图标按钮 + tooltip —— 每个按钮 ~22 行样板

每个"悬停有三态 + 提示"的按钮都手写这四件事：固定尺寸盒子、hover 底色、
`role`/`aria`、以及

```rust
let bounds = Rc::new(Cell::new(None));
.on_children_prepainted(move |bounds, _, _| { ... })
.on_hover(move |hovered, window, cx| { if *hovered { HoverTip::new(..) } else if ... { None } })
```

| 位置 | 尺寸 / 圆角 | 用的提示槽 |
| --- | --- | --- |
| `chrome.rs:206` 主题切换（含切换后改写提示文案，`chrome.rs:259`） | 42 / 10 | `sidebar_tip` |
| `chrome.rs:293` 设置齿轮 | 42 / 10 | `sidebar_tip` |
| `downloads/list.rs:825` 行内操作（打开/暂停/定位/删除…） | 30 / 6 | `hover_tip` |
| `search.rs:543` 定位文件 | 30 / 8 | `hover_tip` |

另有简化版（同样手写盒子与 hover，只是没有提示）：`downloads.rs:4127` 搜索圆钮、
`downloads.rs:4148` 新建圆钮，40 / 全圆角。

`Shell` 里为此有两个提示槽（`hover_tip` 在 shell.rs:416、`sidebar_tip` 在 418，
分别在不同层渲染），因为侧栏画在内容列之外。

抽取：`controls/icon_button.rs`

```rust
pub(crate) fn icon_button(id: ElementId, icon: IconName, tip: Option<&'static str>,
                          size: Pixels, radius: Pixels) -> IconButton  // 带 .on_click
```

提示改由控件自己写进 `Shell::hover_tip`（统一一个槽，提示层画在整窗 deferred
里即可覆盖侧栏，`sidebar_tip` 可以删掉）。

### 1.5 按钮语汇 —— 10 种写法

| 角色 | 实现 | 尺寸 / 圆角 |
| --- | --- | --- |
| 通用按钮 | `component::button::Button`（overlays 34 处、settings 6 处） | 主题 |
| 工具栏 pill | `controls/pill.rs::pill_button`（9 处） | 32 / 8 |
| 对话框确认按钮 | `controls/dialog.rs::dialog_button`（2 个对话框） | 32 / 6 |
| 详情面板描边 pill | `downloads.rs:5413::panel_pill`（5 处） | 28 / 14（描边） |
| 底部工具 pill | `bottom_tools.rs:201::tool_pill`（4 处） | 26 / 6 |
| 新建任务主按钮 | `overlays.rs:4673` 内联 `add-start` | 28 / 6 |
| 面板 tab | `downloads.rs:5441::panel_tab_button` | 44 行 |
| 侧栏条目 | `chrome.rs:27::sidebar_item` | 48 行 |
| 设置大标签 | `simplified.rs:469` 内联 | 46 / 8 |
| 图标按钮 | 见 §1.4，各处内联 | 30–42 |

同一"主按钮"在对话框里有两套：`settings_dialog_view` 用 `Button::primary`，
`confirm_dialog_view` / `video_or_playlist_view` 用 `dialog_button(Primary)`
（32px 等宽胶囊）。两者颜色同源（`t.accent`），但尺寸、等宽、hover 处理不同。

抽取建议：不动 `Button` 与几处有明确几何的 pill，但把**对话框底部按钮**
统一到一个 `dialog_footer(t, cancel, confirm, kind)`，`dialog_button` 与
`Button` 二选一（推荐保留 `dialog_button`，它是 32px 等宽、与迅雷一致）。

### 1.6 热键录制 —— 两处整段复制

`shell.rs:743` 与 `settings/simplified.rs:377` 的 `on_key_down` 逐字相同
（读 modifiers → `stop_propagation` → Esc 取消 / Backspace 清除 / 其余组装
`Shortcut` → `is_allowed` → `canonical` → 持久化），约 40 行。

抽取：`mdm_core::hotkey` 或 `shell/hotkey_input.rs` 的
`fn recorded_shortcut(event: &KeyDownEvent) -> Option<Shortcut>`。

## 2. 中价值：同形但参数不同

| 项 | 现状 | 建议 |
| --- | --- | --- |
| 键值行 | `panel_row`（30px、8px gap、截断）、`stat_row`（`justify_between`、xs）、`labeled_row`（label + 控件） | 合成 `row(label, trailing)`，`justify` 作为参数；三处各自只有 8–12 行 |
| 空状态 | `list::empty_state`（插画）、`search_empty`、5 处内联 `tr("No files")`（面板 `pt(60)`/14px，选择器 `pt(24)`/13px） | 抽 `empty_note(t, text)`，插画版保留 |
| 对话框底栏 | `justify_end()` 27 处，其中对话框底部 11 处 | 随 §1.5 的 `dialog_footer` 一起收敛 |
| 详情面板底栏 | 74px、左右两端 | 与对话框底栏不同（有左右分组），保持独立 |
| 进度条 | `list::progress_bar`（2px 分段渐变）、`stats::segmented_bar`（canvas）、面板百分比文本 | 前两者语义不同（一行内 vs 卡片内），保持；但分段拼接算法可共用 `progress_fill` |

## 3. 已经抽好的（不要动）

- 设置页行与分组：`labeled_row` 14、`input_row` 22、`check_row` 40、
  `field_block` 9、`radio_choice` 6。
- 菜单几何与行：`anchor_bounds` / `anchored_trigger` / `dropdown_box` /
  `menu_panel_width` / `menu_divider` / `dismissible_menu`（唯一问题是右键菜单
  又抄了两套卡片，见 §1.3）。
- `controls/scroll.rs`（`ScrollableElement` + `scrollbar_overlay`）、
  `controls/toast.rs`、`widgets::status_look`、`controls/text.rs`（文字测量）、
  `list::marquee_canvas`、`mdm-core::{Pick, Selection}`。

## 4. 抽取顺序（按性价比）

| 顺序 | 新控件 | 替换点 | 预计净删 | 风险 |
| --- | --- | --- | --- | --- |
| 1 | `icon_button` + 统一提示槽 | chrome 2、list 1、search 1、downloads 2（无提示版） | −90~110 行 | 低；`sidebar_tip` 需确认侧栏提示层能覆盖 |
| 2 | `modal_card` | 11 个 overlays 对话框 + `modal_frame` 调用方 | −250~300 行 | 低；宽度已参数化，视觉应按像素不变 |
| 3 | `file_table` + `file_row` | 4 表头、3 行、3 外壳、2 名称行 | −300~350 行 | 中；三处选择器的右键菜单与空状态要一起搬，需截图对照 |
| 4 | `menu_card`（合并三处菜单） | `menu_panel` 调用方、`row_menu_view`、`context_menu_view` | −150 行 | 中；会同时修掉 10 vs 8 圆角与行内距 7 vs 10，属可见变化，要出对照图 |
| 5 | `dialog_footer` | 11 处对话框底栏 | −60 行 | 低；会统一 `Button`/`dialog_button` 两套语汇，可见变化 |
| 6 | `recorded_shortcut` | shell.rs、simplified.rs | −40 行 | 低 |

合计约 −950 行，且把 5 处已漂移的视觉参数收成一处。

## 5. 验收

- 1、2、6 属"结构搬移"，行为与像素都不该变：现有 `mdm-ui` 40 项测试 + 主窗口截图。
- 3、4、5 会改变可见参数（列宽、圆角、按钮），按既定做法在真实构建里截前后对照
  （`macos-window-screenshot`），逐像素比一轮再提交。
- 每步单独提交，便于回退。
## 6. 执行现状（2026-12-26）

| 步 | 控件 | 状态 | 证据 |
| --- | --- | --- | --- |
| 1 | `IconButton`（提示槽 Page/Sidebar + `replace_tip`） | 已落地 | driver：悬停出现“切换到深色模式”，点击后提示原地变为“切换到浅色模式”；5 处调用点合并 |
| 2 | `modal_card` | 已落地 | 12 个对话框（11 个 overlays + 设置通用框）迁移；逐项核对原宽度/gap/p_5；站点规则与按键两个对话框截图核对 |
| 4 | `menu_card` / `menu_row` / `menu_separator` / `place_menu` | 已落地 | 列表右键菜单合并前后同点截图 322400 像素 0 差异；`MenuFrame` 保留取舍后的两套圆角与投影 |
| 6 | `recorded_shortcut` | 已落地 | 主窗口与设置窗口共用；`HotkeyRecording{Keep,Cancel,Clear,Set}` |
| 3 | `FileColumns` / `fixed_file_table` / `fill_file_table` + 方勾迁到 controls | 已落地 | 用自造的小种子离线打开种子选择器：悬停行前后 0 像素差异，默认态只有磁盘剩余数字不同；overlays.rs 净减 384 行 |
| 5 | `dialog_footer` | 不做 | 复核后认为两套按钮并非漂移：确认框用 32px 等宽胶囊，设置类对话框用 ghost/primary，各自对应迅雷的不同对话框家族；只抽容器收益为零 |

验证环境：`mdm-desktop` 新增 `driver` feature（`gpui-kit/driver`，仅调试构建），
`GPUI_KIT_DRIVER=stdin` 即可在后台 move/click/key/screenshot，不移动指针、
不抢前台。上面第 1、2、4 步的截图都由它产出。

第 3 步的解锁办法（已用上）：一个自造的 5 文件小种子放进 `MDM_ADD_URL`，新建
任务窗口会预填它，点“立即下载”即本地解析出文件表，全程不需要对等节点。视频与
画册选择器的行/表头/外壳改成了同一个函数，代码同源，但它们的页面仍需要真实
影片/画册地址才能打开。

## 7. driver 顺手发现的两处问题（未改，留待决定）

- 新建任务窗口里对文件行右键，优先级菜单不会显示：`open_context_menu` 只把状态
  放到 Shell，而 `context_menu_view` 只有主窗口的根绘制（`shell.rs:698`），
  独立的新建任务窗口没有这一层。
- 在新建任务窗口里粘贴一个**本地 `.torrent` 路径**不会打开文件表：
  `looks_like_link` 只认 http/https/ftp(s)/magnet，路径进不了链接列表，
  只有磁力链、剪贴板与文件拖放能触发解析。