# 设置界面简化模式设计与实现记录

> 分支：`feat/ui-redesign`
> 参考：macOS 迅雷设置窗口（4 个 tab：通用 / 通知 / 浏览器插件 / 高级；截图保存在本机 `gpui/tmp/settings-redesign-shots/`）
> 日期：2026-12-21（2026-12-23 按用户批注同步文案、删除 7 个旧选项并修复无效设置）
> 范围（2026-12-23 更新）：当前已彻底移除高级模式与「简化 / 高级」切换，只保留独立简化设置窗口（点击左下角设置直接打开）。早期范围曾「保留 14 个分区的高级设置页面代码不变、支持双模式切换」，下文表格/字段为切换移除前的历史设计记录，其中的 `simple_settings` 与高级页实现均不再存在。所有新文案走 `mdm_core::i18n::tr`，中英文目录同步维护。

## 1. 迅雷设置界面盘点（对照基准）

### 1.1 通用 tab（`02-thunder-settings-general.png`）

| 分组 | 迅雷设置项 | 控件 |
| --- | --- | --- |
| 通用 | 开机启动迅雷 | 复选框 |
| 通用 | 使用内嵌播放器 | 复选框 |
| 通用 | 启动后自动开始未完成任务 | 复选框 |
| 传输任务 | 同时下载的最大任务数 | 数字步进器（默认 5） |
| 传输任务 | 同时上传的最大任务数 | 数字步进器（默认 6） |
| 传输任务 | 创建任务后显示下载界面 | 复选框 |
| 传输任务 | 下载完成后自动打开 | 复选框 |
| 传输任务 | 全局下载速度低于 100 KB/s，自动增加同时下载任务数 | 复选框 + 数字框 + 帮助图标 |
| 传输任务 | 下载 BT 种子文件后自动打开新建面板 | 复选框 |
| 传输任务 | BT 任务静默创建(无提示面板) | 复选框 |
| 下载位置 | 下载位置文件夹选择器 + 选择保存目录 | 文件夹下拉框 + 按钮 |
| 下载位置 | 自动修改为上次使用的目录 | 复选框 |
| 下载模式 | 下载优先 / 上网优先 / 限速下载 | 单选组 |

### 1.2 通知 tab（`04-thunder-settings-notify.png`，原文件名 `04-thunder-settings-browser.png` 保存有误，以图像内容为准）

| 分组 | 迅雷设置项 | 控件 |
| --- | --- | --- |
| 任务提示 | 下载完成后通知 | 复选框 |
| 任务提示 | 下载完成后播放提示音 | 复选框 |
| 任务提示 | 在 Dock 栏显示下载速度 | 复选框 |

### 1.3 浏览器插件 tab（`05-thunder-settings-advanced.png`，图像内容为浏览器插件）

| 行 | 状态文案 | 右侧按钮 |
| --- | --- | --- |
| Safari | 请添加 Safari 插件 | 添加 |
| Chrome | 请先安装浏览器然后添加插件 | 未安装（禁用） |
| Microsoft Edge | 请先安装浏览器然后添加插件 | 未安装（禁用） |

### 1.4 高级 tab（`06-thunder-settings-advanced.png`）

| 分组 | 迅雷设置项 | 控件 |
| --- | --- | --- |
| 其他设置 | 响应剪贴板 | 复选框 |
| 其他设置 | 自动捕获剪贴板中的 40 位磁力链接 | 复选框 |
| 其他设置 | 在状态栏显示迅雷图标 | 复选框 |
| 其他设置 | 启动时关联 BT 种子文件(.torrent 文件) | 复选框 |
| 其他设置 | 启用日志记录 + 上传日志 | 复选框 + 禁用按钮 |
| 其他设置 | 共享分析与改进 | 复选框 + 帮助图标 |

## 2. MDM 当前设置完整清单（高级模式 / 现状）

现有设置页由 `gpui/crates/ui/src/shell/settings.rs` + `settings/items.rs` 渲染，14 个分区；`Settings` 字段定义在 `gpui/crates/core/src/settings.rs`。以下为全部用户可配置项盘点（保留不动，简化页只读取/写入同一批字段）。

### 2.1 常规（General）

- 开机启动 `launch_on_startup`
- 保留下载统计 `stats_record`
- 对复制到剪贴板的链接提示下载 `clipboard_autostart`
- 延长 Manifest 2 Chrome 扩展可用期限 `mv2_extensions`（恒禁用）
- 使用高级浏览器集成 `advanced_integration`
- 删除下载任务前确认 `confirm_delete`
- 永久删除文件，不移入废纸篓 `delete_for_good`
- 将隐私窗口下载保留在列表中 `keep_private_downloads`
- 最小化到通知区域 `minimize_to_tray`
- 关闭窗口时保持运行 `close_to_tray`
- 单击通知区域图标时显示下载 `tray_panel`
- 显示或隐藏窗口的快捷键 `show_hide_hotkey`
- 从以下浏览器捕获下载 `browsers`（12 个浏览器分别开关）
- 测试浏览器集成 / 添加浏览器（测试弹窗，添加恒禁用）
- 自定义按键防止或强制用 MDM 下载 `Keys...` 弹窗（`excluded_sites` 等）
- 自定义 MDM 在浏览器右键菜单的项目（恒禁用）
- 自定义 MDM 浏览器下载面板 `video_panel` / `video_panel_size` / `video_panel_scale` / `video_panel_sites`（`Edit...` 弹窗）
- 导出 / 导入设置（导出到文件、复制文本、从文件导入、粘贴文本、导入审阅弹窗）

### 2.2 文件类型（File types）

- 自动开始下载以下文件类型 `auto_types`（多行文本 + 默认值）
- 不自动下载以下站点 `excluded_sites`（多行文本 + 默认值）
- 不自动下载以下地址 `excluded_addresses`（`Edit list ...` 弹窗）
- 不接管小于该大小的文件（KB，0 = 任意大小）`capture_min_kb`

### 2.3 保存到（Save to）

- 保存类别标签页（内置类别 + 自定义类别 + `+` 添加类别）
- 类别名称、文件类型、站点、默认下载目录（General 类别即全局 `save_to`）
- 删除类别 / 恢复内置类别
- 最后选择类别时更新该类别目录 `change_folder_on_last`
- 将所有下载保存到常规类别目录 `one_folder`
- 文件创建日期使用服务器时间 `set_creation_date`
- 标记下载文件来自互联网 `mark_downloads`

### 2.4 下载（Downloads）

- 同时下载的最大任务数 `max_active`（1–8）
- 全局限速 `speed_limit`（不限速 / 1 / 5 / 10 / 50 MB/s）
- 以 bit/s 显示下载速度 `speed_bits`
- 新建任务弹窗中输入时自动解析种子、视频和图库链接 `add_auto_parse`
- 显示开始下载对话框（浏览器交给 MDM 时先显示新建任务）`show_start_dialog`
- 只添加到队列不开始下载 `only_add_to_queue`
- 下载完成后显示完成对话框 `show_complete`
- 全屏应用或演示运行时暂不弹窗 `hold_popups`
- 显示「文件信息」对话框时立即开始下载 `start_immediately`
- 续传时忽略文件修改时间变化 `ignore_mtime`
- 全部下载完成后退出 MDM `exit_when_all_done`
- 重复链接处理策略 `duplicate_action`（询问 / 编号添加 / 覆盖 / 若已完成显示完成/否则续传）
- 手动添加下载的 User-Agent `user_agent`（输入框 + 自定义开关）
- 下载时长列 `show_duration`
- 平均速度列 `show_avg_speed`
- 视频嵌入章节 `video_chapters`
- 视频按章节拆分 `video_split_chapters`

### 2.5 连接（Connection）

- 默认最大连接数 `max_connections`
- 下载失败重试次数 `retry_failed`
- 站点规则 `site_rules`（站点 / 连接数 / User-Agent / Headers 表格，可添加）
- （底层还保留 `conn_exceptions` 每服务器连接数例外，当前无独立页面控件）

### 2.6 代理 / SOCKS（Proxy）

- 代理模式 `proxy.mode`（无代理 / 使用系统设置 / 手动配置 / 自动配置脚本）
- 手动配置：地址、用户名、密码、HTTP、HTTPS `proxy.http` / `proxy.https`
- 自动配置脚本 `proxy.script`

### 2.7 站点登录（Sites Logins）

- 服务器/站点用户名密码 `site_logins`（站点/路径、用户、密码、新建）
- 视频站点 Cookies `video_cookies` / `video_cookies_profile` / `video_cookies_file`

### 2.8 账户（Accounts）

- Debrid 服务账号 `debrid_accounts`（服务、API key、账户名、检查添加 / 浏览器登录、启用/停用、移除）
- Debrid 总开关 `debrid_on`

### 2.9 声音（Sounds）

- 4 个事件的声音开关 + 声音文件：下载完成 / 下载失败 / 队列开始 / 队列停止或结束 `sounds`

### 2.10 区域（Regional）

- 界面语言 `lang`（跟随系统 / English / 简体中文）

### 2.11 压缩包（Archives）

- 下载完成后解压 `auto_extract`
- 解压后将压缩包移入废纸篓 `keep_archive`（取反显示）
- 解压内容放入位置 `extract_subfolder`
- 下载完成后测试压缩包 `test_archives`
- 测试大小上限 `test_archives_gb`
- 7-Zip 程序路径 `seven_zip_path`（自动查找）
- 解压密码列表 `archive_passwords`

### 2.12 帮助程序（Helpers）

- yt-dlp / ffmpeg / Node.js / gallery-dl 的安装状态、选择/安装/移除等（`helper_group`）

### 2.13 种子（Torrents）

- 完成后继续做种 `torrent_keep_sharing`
- 按流量计费网络暂停做种 `torrent_metered_pause`
- 分享率达到上限停止做种 `torrent_stop_ratio_on` / `torrent_stop_ratio`
- 做种时长上限停止做种 `torrent_stop_minutes_on` / `torrent_stop_minutes`
- 其他种子数达到上限停止做种 `torrent_stop_seeds_on` / `torrent_stop_seeds`
- 接受传入连接 `torrent_incoming` + 监听端口 `torrent_port`
- 路由器端口映射（UPnP）`torrent_upnp`
- 使用 uTP（UDP）`torrent_utp`
- 通过 DHT 查找节点 `torrent_dht`
- 局域网节点发现 `torrent_lsd`
- 连接加密策略 `torrent_encryption`
- 种子走 SOCKS5 代理 `torrent_proxy`
- 用 MDM 打开磁力链接和 .torrent 文件 `torrent_associations`
- 磁力链接交给其他程序 `torrent_no_magnets`
- 没有种子任务时停止种子引擎 `torrent_stop_idle`
- 所有种子任务上传限速 `torrent_upload_on` / `torrent_upload_kb`
- 最多使用一半上传带宽（自动测速）`torrent_upload_auto`（显示测速结果）
- P2P/eMule 屏蔽列表地址 `torrent_blocklist`
- 自定义 Tracker `torrent_extra_trackers`
- 禁止节点 `torrent_banned`（`Banned peers...` 弹窗）
- 监视文件夹自动添加 .torrent `torrent_watch_dir`
- 静默添加监视文件夹中的种子 `torrent_watch_quiet`

### 2.14 远程控制（Remote control）

- 允许本机程序控制下载（自动化 API）`automation_api`
- 允许局域网手机/电脑控制 `remote_on`
- 端口 `remote_port`、监听地址 `remote_listen`、状态、地址、证书指纹
- 配对设备 / 忘记设备 / 待配对码
- 发送到设备（地址、配对码、目标设备、链接、发送选中下载、发送链接）
- aria2 RPC：`aria2_on`、端口 `aria2_port`、Secret token、新 secret、局域网监听 `aria2_network`、允许网页调用 `aria2_pages`、状态与地址

## 3. 迅雷设置 → MDM 对应关系与取舍

原则：只选「MDM 当前真实存在且有等价行为」的设置；不为了填满页面新增虚假功能，不引入迅雷会员/插件安装/日志上传等不适配项；其余保留在高级模式。

| 迅雷分类 | 迅雷设置项 | MDM 对应设置 | 是否放入简化页 | 说明 |
| --- | --- | --- | --- | --- |
| 通用 / 通用 | 开机启动迅雷 | `launch_on_startup` | 是 | 直接对应 |
| 通用 / 通用 | 使用内嵌播放器 | 无 | 否 | MDM 无内嵌播放器设置 |
| 通用 / 通用 | 启动后自动开始未完成任务 | 无独立开关 | 否 | 当前启动行为没有对应持久化设置 |
| 通用 / 传输任务 | 同时下载的最大任务数 | `max_active` | 是 | 复用 `set_max_active`，保持同一并发限制 |
| 通用 / 传输任务 | 同时上传的最大任务数 | 无并发上传数设置 | 否 | 仅有 BT 总上传限速，高级模式保留 |
| 通用 / 传输任务 | 创建任务后显示下载界面 | `show_start_dialog`（语义有差异：浏览器交办时先显示新建任务） | 是（浏览器插件页） | 以实际语义命名，不硬套迅雷文案 |
| 通用 / 传输任务 | 下载完成后自动打开 | 无 | 否 | MDM 无完成后自动打开设置 |
| 通用 / 传输任务 | 全局下载速度低于 100 KB/s 自动增加并发 | 无 | 否 | MDM 无此策略 |
| 通用 / 传输任务 | 下载 BT 种子文件后自动打开新建面板 | 当前种子流程固定，无独立开关 | 否 | 不新增行为 |
| 通用 / 传输任务 | BT 任务静默创建 | 仅有 `torrent_watch_quiet`（监视目录场景） | 否 | 语义不等价，保留高级模式 |
| 通用 / 传输任务 | （MDM 自有）自动解析种子/视频/图库链接 | `add_auto_parse` | 是 | 用户此前明确要求的选项，放入「传输任务」 |
| 通用 / 传输任务 | （MDM 自有）全部下载完成后退出 MDM | `exit_when_all_done` | 否 | 使用频率低，保留高级模式 |
| 通用 / 下载位置 | 下载位置文件夹 + 选择保存目录 | `save_to`（General 类别目录） | 是 | 调用 `set_save_category_folder("general", ...)`，与保存类别共用数据 |
| 通用 / 下载位置 | 自动修改为上次使用的目录 | `change_folder_on_last` | 是 | 直接对应 |
| 通用 / 下载模式 | 下载优先 / 上网优先 / 限速下载 | `speed_limit` | 是（适配） | MDM 只有全局限速：简化为「不限速 / 限速下载」+ 速度档位选择，复用 `set_global_speed_limit` 让 HTTP/BT/视频/图库实时生效；不支持上网优先，不伪造 |
| 通知 / 任务提示 | 下载完成后通知 | `show_complete` | 是 | 对应完成提示/完成对话框 |
| 通知 / 任务提示 | 下载完成后播放提示音 | `sounds[0]` | 是 | 复选框绑定 `sounds[0].0`；勾选后显示与下载位置同款白色字段 +「选择提示音」按钮，复用 `pick_sound_file` 写入 `sounds[0].1`，不引入额外系统音效 |
| 通知 / 任务提示 | 在 Dock 栏显示下载速度 | 无 | 否 | MDM 无 Dock 速度显示 |
| 浏览器插件 | 捕获下载的浏览器列表 | `advanced_integration`、`browsers`（上游 12 个浏览器复选列表） | 是 | 显示集成总开关 + 上游原始「从以下浏览器捕获下载」两列复选框；不做单独的浏览器「已启用」状态（上游没有该状态） |
| 浏览器插件 | 浏览器插件加载状态 | 无真实安装检测 | 否 | 不伪造「未安装」或「已启用」状态 |
| 高级 / 其他设置 | 响应剪贴板 | `clipboard_autostart` | 是 | 直接对应 |
| 高级 / 其他设置 | 自动捕获剪贴板中的 40 位磁力链接 | 无独立开关 | 否 | 当前剪贴板提示覆盖所有可捕获链接，无独立磁力捕获开关 |
| 高级 / 其他设置 | 在状态栏显示迅雷图标 | `minimize_to_tray` / `close_to_tray` | 是（适配） | 以 MDM 真实托盘行为命名：最小化到通知区域、关闭窗口时保持运行 |
| 高级 / 其他设置 | 启动时关联 BT 种子文件 (.torrent 文件) | `torrent_associations` | 是 | 直接对应，改动时调用 `set_torrent_handlers` 并反馈错误 |
| 高级 / 其他设置 | 启用日志记录 / 上传日志 | 无 | 否 | MDM 无日志上传设置 |
| 高级 / 其他设置 | 共享分析与改进 | 无 | 否 | MDM 无遥测设置 |
| 通用 / 通用 | （MDM 自有）保留下载统计 | `stats_record` | 是 | 与迅雷「通用」组并列，放在开机启动之后 |
| 高级 / 其他设置 | （MDM 自有）设置界面模式 | `simple_settings` | 是 | 简化窗口「通用 → 设置页面 → 使用高级设置页面」切回主窗口的过渡版高级设置；高级页「常规」末尾「使用简化设置页面」重新打开独立简化窗口，双向切换并持久化 |

## 4. 独立设置窗口与顶部大标签规划

### 4.1 独立窗口

- 简化模式点击主窗口左下角设置、托盘/菜单的选项、浏览器扩展的 `open-options` 等设置入口时，不再切换主窗口内容，而是打开独立的迅雷风格设置窗口（`gpui/crates/ui/src/settings_window.rs`）。
- 窗口固定为 620×680 内容区，**无原生标题栏文字/标题栏背景**：顶部直接由 5 个大标签栏充当窗口头部，红黄绿交通灯浮在左上角；`is_resizable: false` 且不设最小尺寸，**没有最大化/缩放功能**。窗口仍保留单独的 AX 标题（随当前 tab 变化）以便窗口切换与自动化识别。
- 设置窗口与主窗口共享同一个 `Shell` 实体：在设置窗口修改并发、限速、连接数等会立即影响主窗口列表与下载引擎；主窗口切换主题后设置窗口同步重绘。
- 设置窗口内可打开的所有设置对话框（地址列表、按键、下载面板、测试浏览器集成、禁止节点、导入审阅等）都渲染在设置窗口自身的 `settings_dialog` 顶层浮层，不再弹到主窗口后面；Esc 可关闭当前对话框。设置操作产生的 toast 也渲染在设置窗口顶部（`toast_view`）。
- 再次点击齿轮会聚焦已有设置窗口而不是重复打开；用户点交通灯关闭后再次点击齿轮会重新打开。
- 高级模式当前保留为主窗口内容区里的原 14 分区三栏页面（过渡方案）。在独立窗口「通用 → 设置页面」勾选「使用高级设置页面」会关闭独立窗口并在主窗口打开原设置页；在高级页「常规」末尾勾选「使用简化设置页面」会把主窗口切回下载列表并重新打开独立设置窗口（默认停在「通用」tab）。

### 4.2 原 14 个设置标签 → 5 个顶部大标签（全部已迁入）

| 新顶部大标签 | 合并的原设置分区 | 简化窗口内的分组 |
| --- | --- | --- |
| 通用 | 常规（基础/托盘/隐私/快捷键）、区域、声音 | 通用（基础 + 隐私 + 快捷键）、系统托盘、声音（4 个事件 + 提示音文件）、语言、设置页面 |
| 下载 | 下载、下载位置、文件类型、保存到、压缩包 | 下载（并发/限速/新建任务/结果/列/重复策略/UA）、下载位置、保存到（类别管理）、文件类型、压缩包 |
| 网络与账号 | 连接、代理 / SOCKS、站点登录、账户 | 连接、站点规则、代理/SOCKS、服务器与站点用户名密码、视频网站 Cookies、Debrid 服务账户 |
| 种子 | 种子 | 种子（分享/停止条件/上传）、连接（端口/UPnP/uTP/DHT/LSD/代理/加密/关联/磁力）、屏蔽/Tracker/禁止节点/监视目录 |
| 浏览器与工具 | 常规中的浏览器/扩展/下载面板项、帮助程序、远程控制 | 浏览器扩展 + 浏览器捕获列表（12 个浏览器复选框）、任务确认（新建任务/按键/面板/测试）、帮助程序、导出/导入设置、自动化 API、远程控制、已配对设备、发送到设备、aria2 RPC |

- 独立窗口顶部只保留 5 个图标+文字 tab：通用（Settings 图标）/ 下载（下箭头）/ 网络与账号（网络）/ 种子（硬盘）/ 浏览器与工具（滑杆）。
- 页面视觉继续复刻迅雷：顶部浅灰 tab 栏、选中项蓝色图标文字 + 浅蓝圆角底、正文浅灰背景、左侧分组标签右对齐、右侧控件列、组间 1px 分割线；表单最大宽 580px 居中。
- 控件：`Checkbox`、`Radio`、`Button`、`NumberInput`（`gpui-kit-modern::components::number_input`，包装 `gpui_base::NumberInput`，右侧堆叠上下箭头）、可选胶囊 `Toggle` / `ToggleGroup`（`gpui-kit-modern::components::toggle`，包装 `gpui_base::Toggle` / `ToggleGroup`；测试压缩包上限、保存类别标签、限速档位、浏览器 Cookie/网盘服务切换等统一使用：选中与未选中均为白色表面，选中/悬停文字与边框变为 `dialog_accent`，悬停文字颜色改变）、`TextInput`、`TextArea`、文件夹字段/浏览按钮；所有可见文案走 `mdm_core::i18n`。
- 模式状态：`Settings.simple_settings: bool` 默认 `true`；独立窗口当前 tab 存在 `Shell.simple_tab`（会话内保持，不落盘）。

## 5. 简化设置窗口设置映射与实现记录（实时更新）

> 状态说明：`待实现` / `已实现` / `已实机验证` / `未采用（仅高级）`。
> 所有设置字段与高级模式共用同一个 `Settings`，不另存副本；每次改动后同步更新本表。

### 5.1 通用

| 分组 | 简化窗口文案 | 设置字段 | 状态 | 实现备注 |
| --- | --- | --- | --- | --- |
| 通用 | 开机启动 | `launch_on_startup` | 已实机验证 | 复用 `mdm_core::launch::set`；便携模式禁用；英文 `Launch at startup` |
| 通用 | 保留下载统计 | `stats_record` | 已实现 | 写设置并持久化 |
| 通用 | 对复制到剪贴板的链接提示下载 | `clipboard_autostart` | 已实机验证 | 对应迅雷「响应剪贴板」；文件链接按 `auto_types` 过滤，并按引擎能力识别磁力/视频/画册；主窗口关闭/最小化到托盘后仍打开独立新建任务窗口并置前 |
| 通用 | 永久删除文件，不移入废纸篓 | `delete_for_good` | 已实现 | Windows 文案自动切到 Recycle Bin |
| 通用 | 将隐私窗口下载保留在列表中 | `keep_private_downloads` | 已实现 | 写设置并持久化 |
| 系统托盘 | 最小化到通知区域 | `minimize_to_tray` | 已实机验证 | macOS 读取 AppKit `isMiniaturized` 后将主窗口关闭到通知区域（不从 Dock 最小化，`close_to_tray` 关闭也不退出），点托盘或再次启动重新打开列表 |
| 系统托盘 | 关闭窗口时保持运行 | `close_to_tray` | 已实现 | 写设置并持久化 |
| 系统托盘 | 单击通知区域图标时显示下载 | `tray_panel` | 已实现 | 同时 `publish_snapshot()` 同步托盘 |
| 系统托盘 | 显示或隐藏窗口的快捷键（录制 + 清空） | `show_hide_hotkey` | 已实现 | 复用 `hotkey_focus` / `recording_hotkey` / `mdm_core::hotkey`；窗口根节点处理录音按键与点击取消，支持 Esc/Backspace 清除、冲突提示 |
| 声音 | 下载完成 / 下载失败 / 队列处理已开始 / 队列处理已停止或完成 | `sounds[i].0` | 已实机验证 | 4 个事件开关；队列开始/停止随队列活跃状态切换播放 |
| 声音 | 提示音文件（未选择提示音 / 选择提示音 / 移除） | `sounds[i].1` | 已实现 | 勾选后展开；复用 `pick_sound_file` |
| 语言 | 系统默认 / English / 简体中文 | `lang` | 已实现 | 立即调用 `i18n::set_lang`，窗口标题与 tab 标签随语言重绘 |
| 设置页面 | 使用高级设置页面 | `simple_settings` | 已实机验证 | 关闭独立窗口，主窗口进入原高级设置页并持久化 |

### 5.2 下载

| 分组 | 简化窗口文案 | 设置字段 | 状态 | 实现备注 |
| --- | --- | --- | --- | --- |
| 下载 | 同时下载的最大任务数 | `max_active` | 已实机验证 | `NumberInput`（基于 `gpui-base::NumberInput`），调用 `set_max_active`；范围 1–8 |
| 下载 | 不限速 / 限速下载 + 档位（1/5/10/50 MB/s） | `speed_limit` | 已实机验证 | 复用 `set_global_speed_limit`，限速传入 job `Options.speed_limit`，新建/续传均生效 |
| 下载 | 自动解析新建任务中的种子、视频和图库链接 | `add_auto_parse` | 已实机验证 | 磁力链接 true 立即查节点、false 不查；HTTP `.torrent` 按普通文件下载 |
| 下载 | 显示下载完成对话框 | `show_complete` | 已实现 | 对应迅雷完成提示 |
| 下载 | 以比特/秒 (Mbit/s) 显示下载速度 | `speed_bits` | 已实现 | 同时调用 `mdm_core::task::set_speed_bits` |
| 下载 | 不开始下载，只将文件添加到队列 | `only_add_to_queue` | 已实机验证 | 以 `manual_queue` 入队，不请求网络；Start/全部开始后恢复 |
| 下载 | 全屏应用或演示运行时暂不弹出窗口 | `hold_popups` | 已实现 | 写设置并持久化 |
| 下载 | 显示「新建任务」对话框时立即开始下载 | `start_immediately` | 已实机验证 | 默认 `false`；开启时在对话框后提前启动，取消会撤销 |
| 下载 | 续传时忽略文件修改时间的变化 | `ignore_mtime` | 已实现 | 写设置并持久化 |
| 下载 | 所有下载完成后退出 MDM | `exit_when_all_done` | 已实现 | 写设置并持久化 |
| 下载 | 嵌入章节 / 按章节拆分 | `video_chapters` / `video_split_chapters` | 已实现 | 视频下载相关开关 |
| 下载 | 重复下载链接处理（4 选项单选） | `duplicate_action` | 已实现 | 询问 / 编号添加 / 覆盖 / 已完成则提示否则续传 |
| 下载 | 自定义 User-Agent | `user_agent` | 已实现 | 复用 `user_agent_input` 与订阅；关闭时清空并回填自动 UA |
| 下载位置 | 下载位置（文件夹字段）+ 选择保存目录 | `save_to`（General 类别） | 已实现 | `pick_folder` + `set_save_category_folder("general", ...)` |
| 下载位置 | 将所有下载保存到常规文件夹 | `one_folder` | 已实现 | 写设置并持久化 |
| 保存到 | 类别标签（常规/视频/音乐/文稿/程序/压缩包/其他/自定义）+ `+` | `save_category` / `custom_categories` / `builtin_categories` | 已实现 | 复用 `save_categories` / `add_save_category` / `rename_save_category` / `remove_save_category` / `restore_builtin_categories`；编辑时同步 `save_cat_*` 输入与 `save_to_dir` |
| 保存到 | 名称: / 文件类型: / 站点: / 默认下载目录 | 类别属性 + 目录 | 已实现 | 新增 `save_cat_name_input` / `save_cat_types_input` / `save_cat_sites_input` 三个共享输入与订阅；只读内置类别仅可看、可改目录，自定义类别可编辑/删除 |
| 文件类型 | 自动开始下载以下文件类型（多行 + 默认） | `auto_types` | 已实现 | 复用 `Textarea` 与 `default_auto_types` |
| 文件类型 | 不从以下站点自动开始下载（多行 + 默认） | `excluded_sites` | 已实现 | 复用 `Textarea` 与 `default_excluded_sites` |
| 文件类型 | 不从以下地址自动开始下载（编辑列表…） | `excluded_addresses` | 已实现 | 打开 `open_addresses_dialog`，对话框在设置窗口内浮层显示 |
| 文件类型 | 不下载小于以下大小的文件（KB，0 = 任意大小） | `capture_min_kb` | 已实现 | 新增 `capture_min_kb_input` 输入与订阅，非数字按 0 处理 |
| 压缩包 | 下载完成后解压压缩包 | `auto_extract` | 已实现 | 写设置并持久化 |
| 压缩包 | 然后将压缩包移至废纸篓 | `keep_archive`（取反显示） | 已实现 | 默认勾选表示 `keep_archive=false` |
| 压缩包 | 压缩包内容解压到（3 选项单选） | `extract_subfolder` | 已实现 | 多项时建同名文件夹 / 总是同名文件夹 / 直接解压到当前 |
| 压缩包 | 下载完成后测试压缩包 | `test_archives` | 已实现 | 写设置并持久化 |
| 压缩包 | 测试压缩包，最大（1/2/4/8/16/32 GB 胶囊） | `test_archives_gb` | 已实现 | 放在独立一行避免标签换行，`Toggle` 选中态（白底、蓝色边框/文字） |
| 压缩包 | 7-Zip 状态 / 路径 / 自动查找 | `seven_zip_path` | 已实现 | 复用 `seven_zip_fault` / `seven_zip_checked`；“Find 7-Zip automatically”清空路径 |
| 压缩包 | 压缩包密码（多行） | `archive_passwords` | 已实现 | 复用 `Textarea` |

### 5.3 网络与账号

| 分组 | 简化窗口文案 | 设置字段 | 状态 | 实现备注 |
| --- | --- | --- | --- | --- |
| 连接 | 单个任务的最大连接数 | `max_connections` | 已实机验证 | `NumberInput`（基于 `gpui-base::NumberInput`），范围 `MIN_CONNECTIONS..=MAX_CONNECTIONS` |
| 连接 | 下载失败重试次数 | `retry_failed` | 已实现 | `NumberInput`（基于 `gpui-base::NumberInput`），0–20 |
| 站点规则 | 站点 / 连接 / User-Agent / Headers 表格 + 添加规则 | `site_rules` | 已实现 | 复用 `site_rule_row` 与 `add_site_rule`，内联删行/增行 |
| 代理 / SOCKS | 无代理 / 使用系统设置 / 手动配置 / 自动配置脚本 | `proxy.mode` | 已实现 | 4 选项单选；按模式展开字段 |
| 代理 / SOCKS | 地址 / 用户名 / 密码 / HTTP / HTTPS | `proxy.url` / `proxy.user` / `proxy.password` / `proxy.http` / `proxy.https` | 已实现 | 复用共享输入实体与订阅 |
| 代理 / SOCKS | 脚本 | `proxy.script` | 已实现 | Pac 模式下显示输入 |
| 服务器/站点用户名和密码 | 站点/路径、用户、密码、已有规则列表、新建 | `site_logins` | 已实现 | 复用 `login_*` 输入、`add_site_login` / `remove_site_login` 与 `general_note` |
| 视频网站的 Cookie | 关 + 各浏览器按钮 + 从文件 | `video_cookies` / `video_cookies_profile` / `video_cookies_file` | 已实现 | 复用 `cookie_browsers` / `cookie_browser_label`；文件模式复用 `pick_cookie_file` 并显示空路径提示 |
| Debrid 服务账户 | 服务选择 / API 密钥或用户名:密码 / 账户名 / 检查并添加 / 浏览器登录 / 启停 / 移除 | `debrid_accounts` / `debrid_service` / `debrid_secret` / `debrid_user` | 已实现 | 复用 `ServiceKind::ALL`、`add_debrid_key`、`debrid_by_code`、`toggle_debrid`、`remove_debrid`、`debrid_signin`、`debrid_note` |

### 5.4 种子

| 分组 | 简化窗口文案 | 设置字段 | 状态 | 实现备注 |
| --- | --- | --- | --- | --- |
| 种子 | 下载完成后继续做种 | `torrent_keep_sharing` | 已实现 | 同步 `torrent_share_asked`、关闭分享询问并调用 `apply_sharing` |
| 种子 | 按流量计费的连接上暂停做种 | `torrent_metered_pause` | 已实现 | 写设置并持久化 |
| 种子 | 分享率达到以下值后停止做种（开关 + 值） | `torrent_stop_ratio_on` / `torrent_stop_ratio` | 已实现 | `toggle_with_input`，关闭时输入禁用 |
| 种子 | 做种达到以下时长后停止（开关 + 分钟） | `torrent_stop_minutes_on` / `torrent_stop_minutes` | 已实现 | 同上 |
| 种子 | 当其他做种者达到此数量时停止做种（开关 + 值） | `torrent_stop_seeds_on` / `torrent_stop_seeds` | 已实现 | 同上 |
| 种子 | 没有运行中的种子时停止种子引擎 | `torrent_stop_idle` | 已实现 | 写设置并持久化 |
| 种子 | 将所有种子的上传速度限制为（开关 + KB/s） | `torrent_upload_on` / `torrent_upload` | 已实现 | 同上 |
| 种子 | 最多使用我的一半上传速度（自动测速） | `torrent_upload_auto` | 已实现 | 下方显示 `torrent_upload_measured` 测速结果/说明 |
| 连接 | 接受传入连接（开关 + 端口） | `torrent_incoming` / `torrent_port` | 已实现 | 端口输入随开关禁用 |
| 连接 | 在路由器上映射端口（UPnP） | `torrent_upnp` | 已实现 | 写设置并持久化 |
| 连接 | 也通过 uTP 连接（UDP） | `torrent_utp` | 已实现 | 写设置并持久化 |
| 连接 | 通过 DHT 查找节点 | `torrent_dht` | 已实现 | 写设置并持久化 |
| 连接 | 在本地网络中查找节点 | `torrent_lsd` | 已实现 | 写设置并持久化 |
| 连接 | 使用代理（网络与账号 → 代理/SOCKS，SOCKS5） | `torrent_proxy` | 已实现 | 文案路径已改为简化窗口的分组路径 |
| 连接 | 加密：优先 / 要求 / 关闭（3 选项单选） | `torrent_encryption` | 已实现 | 复用 `encryption_choice` / `encryption_of` |
| 连接 | 使用 Mister Download Manager 打开磁力链接和 .torrent 文件 | `torrent_associations` | 已实现 | 复用 `set_torrent_handlers`，失败显示 `torrent_note` |
| 连接 | 将磁力链接交由其他程序处理 | `torrent_no_magnets` | 已实现 | 关联开启时切换会重新调用注册 |
| 种子 | 添加保存存放此文件夹中的 .torrent 文件（路径 + 浏览） | `torrent_watch_dir` | 已实现 | 复用 `torrent_watch_dir` 输入与 `pick_folder` |
| 种子 | 不询问直接添加（所有文件，保存到 Torrents 文件夹） | `torrent_watch_quiet` | 已实现 | 写设置并持久化 |
| 种子 | 阻止此列表中的地址（P2P 或 eMule 格式） | `torrent_blocklist` | 已实现 | 共享输入订阅写回 `settings.torrent_blocklist` |
| 种子 | 自定义 Tracker | `torrent_extra_trackers` | 已实现 | 共享输入订阅写回 `settings.torrent_extra_trackers` |
| 种子 | 已封禁的用户… | `torrent_banned` | 已实现 | 复用 `open_banned_peers`，对话框在设置窗口浮层显示 |

### 5.5 浏览器与工具

| 分组 | 简化窗口文案 | 设置字段 | 状态 | 实现备注 |
| --- | --- | --- | --- | --- |
| 浏览器插件 | 允许浏览器扩展接管下载 | `advanced_integration` | 已实现 | 写设置并持久化 |
| 浏览器 | 从以下浏览器捕获下载（12 个复选框） | `browsers` | 已实现 | 与上游清单一致的两列复选框，不再显示单独的浏览器「已启用 / 启用」状态 |
| 任务确认 | 浏览器添加任务前显示新建任务界面 | `show_start_dialog` | 已实现 | 写设置并持久化 |
| 任务确认 | 自定义按键以阻止或强制使用 MDM 下载（按键…） | 无（打开弹窗） | 已实现 | 复用 `open_keys_dialog` |
| 任务确认 | 自定义浏览器中的 MDM 下载面板（编辑…） | `video_panel` / `video_panel_size` / `video_panel_scale` / `video_panel_sites` | 已实现 | 复用 `open_panels_dialog` |
| 任务确认 | 测试浏览器集成... | 无（打开弹窗） | 已实机验证 | 复用 `open_browser_test`，弹窗在设置窗口内显示 |
| 帮助程序 | yt-dlp / ffmpeg / Node.js / gallery-dl 状态与安装操作 | 无（独立状态） | 已实现 | 复用 `helper_group` 四个工具 |
| 导出/导入设置 | 导出到文件… / 复制为文本 / 从文件导入… / 粘贴文本 + 说明 | 无（设置导入导出） | 已实现 | 复用 `export_settings_file` 等四个方法；导入审阅对话框走 `settings_dialog`，toast 在设置窗口顶部显示 |
| 自动化 API | 允许本机程序控制下载 | `automation_api` | 已实现 | 写设置并持久化 |
| 远程控制 | 允许本地网络上的手机和电脑控制 MDM / 端口 / 监听 / 状态 / 地址 / 证书 | `remote_on` / `remote_port` / `remote_listen` | 已实现 | 复用 `remote_*` 状态与输入 |
| 已配对设备 | 配对设备 / 待配对码 / 说明 / 已配对设备列表 + 忘记 | `remote_devices` | 已实现 | 复用 `start_pairing`、`poll_pair`、`remove_device` |
| 发送到设备 | 已配对/发现设备列表 + 地址、配对码、配对、目标设备、链接、发送选中/链接 | 无（远程发送） | 已实现 | 复用 `peers`、`found`、`pair_with`、`send_selection`、`send_task_to_url` |
| aria2 RPC | 应答 RPC / 端口 / 密钥令牌 + 新密钥 / 局域网监听 / 网页调用 / 状态 / 地址 | `aria2_on` / `aria2_port` / `aria2_token` / `aria2_network` / `aria2_pages` | 已实现 | 复用 `mdm_core::aria2::{status,new_secret,url}` |

### 5.6 仍保留在高级模式的项目（非简化窗口缺口）

- `mv2_extensions`（延长 Manifest 2 扩展期限）：高级页原本恒禁用，无用户可改值。
- `conn_exceptions`（每服务器连接数例外）：原高级页就没有独立控件。
- `debrid_on`：原高级页没有暴露的总开关，简化窗口沿用同一行为。
- `excluded_sites` 的浏览器右键菜单项目「自定义 MDM 在浏览器右键菜单的项目」：原高级页恒禁用。
- 原高级设置页面本身继续保留作为过渡；所有用户可操作的 14 分区设置项均已迁入独立简化窗口。

## 6. 验证记录

- [x] `cargo check -p mdm-ui` 通过（仅保留原有 4 个 dead_code 告警）。
- [x] `cargo build -p mdm-desktop --bin misterdownloadmanager` 通过。
- [x] `cargo test -p mdm-ui --lib`：27 项通过。
- [x] `cargo test -p mdm-core i18n::`：10 项通过（新增翻译与目录一致性检查）。
- [x] `cargo test -p mdm-core settings::tests::settings_survive_a_round_trip`：通过（`simple_settings` 随设置往返）。
- [x] 独立窗口实机验证（`MDM_DATA_DIR=gpui/tmp/ui-redesign-verify`，窗口级截图 `gpui/tmp/settings-redesign-shots/`）：
  - `41-standalone-full-general.png`：无原生标题栏的独立窗口；5 个大标签、通用页完整内容（基础/隐私/托盘/快捷键/4 声音/语言）。
  - `60-downloads.png`：下载 tab 顶部（并发/限速/自动解析/完成对话框/队列/弹窗/UA/列/章节/重复策略/UA 输入）。
  - `67-downloads-saveto-view.png`、`70-downloads-saveto-top.png`、`69-downloads-saveto3.png`：下载位置、保存到类别标签与名称/文件类型/站点/目录编辑器、文件类型与压缩包区。
  - `71-saveto-add.png`：点击 `+` 成功创建自定义类别并持久化到 `custom_categories`。
  - `61-network.png`、`72-network-bottom.png`：连接、站点规则、代理、站点登录、Cookies、Debrid 账户。
  - `61-torrents.png`、`73-torrents-bottom.png`：种子分享/上传/连接/加密/关联/监视目录/屏蔽列表/Tracker/禁止节点。
  - `61-browsers.png`、`76-browsers-mid2.png`、`77-browsers-transfer.png`、`75-browsers-bottom.png`：浏览器列表（含其他浏览器）、任务确认、帮助程序、导出/导入、自动化 API、远程控制、配对设备、发送到设备、aria2 RPC。
  - `78-general-bottom.png`：通用页底部语言与「使用高级设置页面」。
- 实测交互：齿轮打开独立窗口（620×680，无标题栏、无缩放/最大化）；切 tab 窗口标题同步变化；下载/网络/种子/浏览器各 tab 滚动与控件显示正常；点击 `+` 新建类别写入 `gpui.json`；toast/设置对话框在独立窗口内渲染；高级 ↔ 简化切换沿用上一轮验证结果（`35`/`36`/`37` 截图）。

## 7. 实现文件与后续注意

- 新增 `gpui/crates/ui/src/settings_window.rs`：独立设置窗口视图（观察共享 `Shell` 实体、动态更新窗口标题、单实例聚焦、关闭/激活主窗口辅助）；透明无标题栏、`is_resizable: false`。
- `gpui/crates/ui/src/lib.rs`：注册 `settings_window` 模块。
- `gpui/crates/ui/src/shell/settings/simplified.rs`：5 个大标签、全部 14 分区设置项的简化页面、设置对话框/toast 浮层与窗口根节点。
- `gpui/crates/ui/src/shell.rs`：新增 `capture_min_kb_input` 与保存类别名称/类型/站点三个共享输入及订阅；`go(Route::Settings)` 在简化模式改为打开/聚焦独立窗口并按原分区映射到对应大标签；`start_route()` 在简化模式下忽略旧设置路由。
- `gpui/crates/ui/src/shell/settings.rs` / `shell/chrome.rs`：简化模式不再渲染到主窗口内容区；主窗口 `Route::Settings` 仅在高级模式渲染原设置页，简化模式兜底显示下载列表。
- `gpui/crates/ui/src/shell/settings/items.rs`：高级模式「常规」末尾「使用简化设置页面」打开独立设置窗口并让主窗口回到下载列表。
- `gpui/crates/core/src/settings.rs`：`simple_settings: bool`（默认 `true`）。
- `gpui/crates/ui/src/theme.rs`：app 级颜色 `settings_bg` / `settings_bar` / `settings_tab_selected`。
- `gpui/i18n/en.tsv`、`gpui/i18n/zh-hans.tsv`：新增 Browsers / Capture downloads from the following browsers / Save every download in the general folder / 新代理路径等文案；移除上游不存在的浏览器「Enabled / Other browsers」文案；此前已增独立窗口与 5 tab 相关文案及 `simplified / General = 通用`。
- 后续注意：不要把这些 MDM 专属设置窗口样式（`theme::settings_*`）写进 `gpui-kit-modern`；所有新增可见文案必须同步维护中英文 TSV；高级模式在所有设置验证稳定后可再移除。


## 8. 2026-12-23 按批注清理与修复

- 文案：`launch_on_startup` → 中文「开机启动」/ 英文 `Launch at startup`；`start_immediately` → 中文「显示“新建任务”对话框时立即开始下载」/ 英文 `Start downloading immediately while displaying "New Task" dialog`，默认值改为 `false`。
- 删除选项：`confirm_delete`（Backspace 改为按标签决定），`show_duration`、`show_avg_speed`（无列表实现），`change_folder_on_last`、`set_creation_date`、`mark_downloads`（GPUI 无运行时实现），`mv2_extensions`（高级页恒禁用旧策略）。
- 修复：队列开始/停止提示音（按队列活跃状态切换）；限速传入新建/续传 job；仅加入队列标记 `manual_queue`；剪贴板提示不再按文件类型过滤；重复链接「覆盖」先删旧文件再同名下载；完整实测结果见 `gpui/design/settings-options-audit.md`。

- 2026-12-23 追加：新建任务对话框改为独立的无标题栏/无红绿灯窗口（`add_window.rs`，样式同原对话框卡片）；恢复剪贴板提示按 `auto_types` 过滤的旧逻辑，命中时激活应用并将新建任务窗口置前。

- 2026-12-23 再追加：剪贴板提示在 `auto_types` 文件类型之外加入磁力、视频页面和画册页面；关闭/最小化到托盘改为将主窗口 orderOut 隐藏而非销毁，Shell 的剪贴板监听继续运行，命中时激活应用并弹出新建任务窗口，关闭新建任务后主窗口保持隐藏；托盘/二次启动唤醒时原窗口恢复。
