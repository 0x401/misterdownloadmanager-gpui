# gpui-kit 组件采用评估（2026-12-26，gpui-kit 1.1.0）

范围：`gpui/crates/ui` 全部 33.5k 行界面代码，对照当前依赖的 `gpui-kit` 1.1.0
（= GPUI 0.3.0 + gpui-base 1.1.0 + gpui-component 1.1.0 + gpui-kit-assets）逐个模块看：
哪些应当直接换成上游组件，哪些必须继续自绘。

## 0. 结论

- 组件类早就站在上游：`Button` / `Input` / `Textarea` / `NumberInput` / `Checkbox` /
  `Radio` / `Toggle` / `Icon` / `TabBar`（统计页）/ `Scrollbar` / `FocusTrapElement` /
  `Progress` / `open_window` / `theme` 桥接，全部是 `gpui_kit::component`、`gpui_kit::base`。
  自绘控件层只剩约 1.3k 行（`shell/controls/` + `shell/context_menu.rs`）。
- **值得动手的只有两处，且都不是"整块换成上游组件"**：菜单的键盘导航（缺口）
  和 tooltip 的文字测量（现有估算 hack）。其余候选都因为 Thunder 的像素几何或
  `Root` 依赖，迁移的收益小于视觉回归成本。
- 上游能不能吃下剩下的自绘层，取决于三个它目前没有的样式钩子（见 §4）。

## 1. 现状盘点

| 界面 | 现在用什么 | 上游是否已有对应 | 判断 |
| --- | --- | --- | --- |
| 主窗口/新建任务/设置窗口 | `gpui_kit::open_window` + 自建 root | — | 保持 |
| 侧栏（240px 毛玻璃） | 自绘 `chrome.rs` | `sidebar::Sidebar` | 保持（§3） |
| 标题栏（红绿灯落在侧栏顶部） | 自绘 `chrome.rs` + `title_bar_options()` | `TitleBar` | 保持（既定设计） |
| 顶部标签（正在下载/已完成/回收站） | 自绘，20px 带计数 | `tab::TabBar` | 保持 |
| 设置窗口 5 个大标签（图标在上、11px 标签在下） | 自绘，46px pill | `tab::TabBar` | 保持（无竖向 icon+label 形态） |
| 任务列表（66px 行、hover 操作、框选） | `uniform_list` + 自绘行 + marquee canvas | `table` / `v_virtual_list` | 保持 |
| 多选状态 | `mdm-core::{Pick, Selection}`（ids + 区间 + 移除后修正） | 1.1.0 新增 `selection::SelectionModel` | 保持（后者按行号，缺 after-removal 语义） |
| 右侧详情面板与面板内 tab | 自绘 440px 抽屉 + 44px tab 条 | `TabBar` / `Sheet` | 保持 |
| BT 文件表、种子/视频/播放列表选择器 | 自绘列 + 逐文件优先级 + 进度条 | `table` / `tree` | 保持 |
| 全部对话框与 sheet（overlays 7.7k 行） | 自绘卡片 + `focus_trap` + Esc | `Dialog`/`Sheet`/`Notification`（需 `Root`） | 保持 |
| 按钮 | `Button`（工具栏 pill、确认框按钮为自绘 div） | `button::Button` | 基本保持 |
| 文本输入 | `component::input::{Input, Textarea, NumberInput}` | 同上 | 完全上游 |
| 复选/单选/开关 | `Checkbox` / `Radio` / `Toggle` | 同上 | 完全上游 |
| 设置页框架 | 自绘 5 页 + 分组 + 行 | `setting::Settings` / `form` / `group_box` | 保持 |
| 下拉/右键菜单 | 自绘 `controls/menu.rs` + `context_menu.rs` | `menu::{PopupMenu, ContextMenu}` | **见 §2.1** |
| tooltip | 自绘 `controls/tooltip.rs` | `.tooltip()`（需 `Root`）/ base `TooltipPositioner` | **见 §2.2** |
| toast | 自绘顶中 pill | `notification`（需 `Root`） | 保持 |
| 统计页 | `TabBar` + 自绘卡片 / 分段条（canvas）/ 柱状（div） | `chart::*` | 保持 |
| 滚动条 | `base::Scrollbar` 包装（`controls/scroll.rs`） | 同上 | 完全上游 |

## 2. 建议采纳

### 2.1 菜单键盘导航（P0，唯一真实功能缺口）

事实：

- 我们的菜单行只有 hover + `on_click`（`menu.rs:165` / `:212`，右键菜单行在
  `downloads.rs:4700` 附近），Esc 由 Shell 全局处理（`downloads.rs:1043`），
  **没有 ↑/↓/Home/End/Enter 遍历，也没有打开时把焦点交给菜单、关闭后归还**。
- 上游 `PopupMenu` 自带：`enter/escape/up/down` 键绑定（`popup_menu.rs:37-40`）、
  `select_left/right`（子菜单）、焦点归还（`previous_focus_handle`）、
  `Role::Menu` + 位置提示、`min_w/max_w/max_h/scrollable`、子菜单与
  `snap_to_window_with_margin` 的贴边翻转。

代价（为什么不能直接整块换）：

- 卡片外观由 `.popover_style(cx)` 决定（`popup_menu.rs:1822`）：圆角取
  `cx.theme().radius`（我们是 6px，菜单要 10px）、`theme.shadow = false` 没有
  24px 投影、卡片内距 `p_1`（4px，我们是 6px）。
- 行高写死 `rems(1.25)=20px` / `rems(1.625)=26px`（`popup_menu.rs:1405-1408`），
  而 Thunder 是 40px（勾选行）/32px（图标行）/30px（右键菜单行）。
- 自定义行只能经 `PopupMenuItem::element`，行仍被 8px 内距与菜单项 hover 底色包裹。

两条路：

1. **移植键导航到现有控件（推荐）**：把每个菜单收敛成一个
   `Vec<MenuEntry { label, enabled, checked, action }>` 的小模型（右键菜单已有
   `RowMenuEntry`），`controls/menu.rs` 提供 `menu_panel_focused(...)`：按模型画行、
   记录 `focused: Option<usize>`、用 `on_key_down` 处理 ↑/↓/Home/End/Enter/Esc、
   打开时 `window.focus` 到菜单容器。视觉零变化，全部菜单（`+`、排序、已完成筛选、
   行右键、列表右键、保存到、限速、BT 文件右键、设置各下拉）一起受益。
2. **迁到 `PopupMenu`**：行为最全（含子菜单、无障碍菜单语义），但接受卡片圆角
   10→6、失去投影、行高 20/26px 的视觉回归——与"与迅雷像素一致"的既定要求冲突。

### 2.2 tooltip 的文字测量与贴顶翻转（P1）

事实：`controls/tooltip.rs:56` 用"ASCII 6.5px / 其他 12px 字符 + 18px"估算气泡宽度，
混合中英文、粗体或 emoji 会偏差；贴顶时只做 `clamp`（`:75`），气泡会盖住触发控件。

改法（不改静态位置，只让原本估错的情况变准）：

- 宽度改用已有的 `controls/text.rs::measure_text_width`（真实字形宽度，已用于菜单宽度），
  删掉 `tooltip_width` 的字符估算。
- 触发控件顶部空间不足 `TOOLTIP_HEIGHT + TOOLTIP_GAP` 时翻到下方（与上游
  `TooltipPositioner` 的 placement 行为一致），其余仍用现有 6px 间距。

### 2.3 可选的组件补齐（P2，纯增补）

| 想加的 | 上游 | 用在哪 |
| --- | --- | --- |
| `spinner::Spinner` | 已有 | "Reading the torrent…"、刷新地址检查、校验中这类纯文字状态加动效 |
| `kbd::Kbd` | 已有 | 设置里"唤起快捷键"按 macOS 键帽样式显示，而非纯文本 |
| `empty::Empty` | 已有 | 空列表可保留现插画，仅在想要统一图标/说明排版时用 |

## 3. 明确不迁移的原因（逐条）

- **Dialog / Sheet / Notification / `.tooltip()`**：`WindowExt` 的实现是
  `WindowState::read/update`（`window_ext.rs:159-190`），要求每个窗口套组件库的
  `Root`。我们的窗口自建 root、overlays 里已有 7.7k 行状态机与 10 处 `focus_trap`
  （`overlays.rs:1157/4734/4945/5183/5799/5990/6143/6318/6540/6744/6929`、
  `settings.rs:2435`）。换成 `Root` + `open_dialog/open_sheet` 是一次窗口层重构，
  收益只是把已有能力换个出处。
- **Sidebar / TitleBar / StatusBar**：毛玻璃 240px 侧栏、红绿灯落在侧栏顶部、
  Windows 版自绘标题栏，都是 `design/thunder-ui.md` 里的既定取舍。
- **TabBar（主窗口与设置窗口）**：主标签 20px 文本带计数，设置标签是图标在上
  11px 标签在下的 46px pill，上游 tab 只有横向 icon+label 与固定 rem 高度。
  面板内 tab（44px、带 `(n)` 计数与自定义指示线）同理。
- **DataTable / Table / VirtualList / List / Tree**：任务行是 66px 双行 + hover 才出现的
  操作条 + 框选画布 + 分段进度；BT 表是逐文件优先级、勾选、目录行、进度条。
  这些都要替换 delegate 的渲染与命中逻辑，工作量与自绘相当，且 `uniform_list`
  已经提供虚拟化。
- **Select / Combobox / DropdownButton**：Thunder 下拉是统一 6px 四边内距的卡片
  （`changes/feat-ui-redesign.md` 记录过这次对齐），触发器的描边与内距也与
  `Select` 的触发器不同。
- **setting::Settings / form / group_box**：设置页刚按"左列分组标题与首行共享一条
  flex 行"对齐过（见经验 `gpui-settings-group-title-align`），换成上游框架会退回
  shadcn 形态。
- **chart**：统计页的分段条（仅首尾圆角、连续无缝）与点阵图例是迅雷特征，
  `canvas` 已足够。
- **selection::SelectionModel（1.1.0 新增）**：我们用的是 `mdm-core` 的
  `Pick`/`Selection`（按任务 id、支持区间与删除后修正），比按行号的模型更贴合
  下载列表的语义。
- **dialog/pill 按钮**：`dialog_button` 是 32px 等宽、三种配色的自绘 div，
  已有 `Role::Button` + `aria_label`；确认框的回车由 `overlays.rs:7485` 统一接管，
  `Button` 的 `claim_enter` 在这里没有增量。

## 4. 要把剩下的自绘层交给上游，需要上游先提供

1. `PopupMenu` 的卡片样式入口（圆角、投影、卡片内距）与行高（或按 size 之外的
   自定义行高），否则菜单只能二选一：视觉回归或继续自绘。
2. `TabBar`/`Tab` 的高度、指示线与"竖向 icon+label"形态。
3. `Dialog`/`Sheet` 不依赖整体 `Root` 的接入方式（或 `Root` 可嵌套进已有 root）。

在此之前维持现状；若 §2.1 走路线 1，菜单的行为缺口即可补齐而像素不变。

## 5. 动手时的验收

- 行为：菜单键导航要能覆盖主窗口 `+` 菜单、排序、已完成筛选、行右键、保存到、
  限速、计划任务、设置各下拉；Esc 关闭、Enter 执行、焦点归还到触发控件。
- 视觉：菜单卡片与行高截图前后逐像素对比（`macos-window-screenshot`），
  tooltip 只在宽度估错与贴顶两种情况下变化。