# 设置界面简化模式设计与实现记录

> 分支：`feat/ui-redesign`
> 参考：macOS 迅雷设置窗口（4 个 tab：通用 / 通知 / 浏览器插件 / 高级；截图保存在本机 `gpui/tmp/settings-redesign-shots/`）
> 日期：2026-12-21
> 范围：保留现有 14 个分区的高级设置页面代码不变；新增「简化模式 / 高级模式」切换。简化模式点击左下角设置后直接显示迅雷风格的设置页面；高级模式保持当前 `gpui-kit-modern::Settings` 三栏页面不变。所有新文案走 `mdm_core::i18n::tr`，中英文目录同步维护。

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
| 浏览器插件 | Safari / Chrome / Microsoft Edge 添加插件 | `advanced_integration`、`browsers`（Apple Safari / Google Chrome / Microsoft Edge 开关） | 是 | 显示集成总开关 + 三行浏览器捕获开关，右侧按钮切换启用状态；其他浏览器保留高级模式 |
| 浏览器插件 | 浏览器插件加载状态 | 无真实安装检测 | 否 | 不伪造「未安装」状态；用真实捕获开关 |
| 高级 / 其他设置 | 响应剪贴板 | `clipboard_autostart` | 是 | 直接对应 |
| 高级 / 其他设置 | 自动捕获剪贴板中的 40 位磁力链接 | 无独立开关 | 否 | 当前剪贴板提示覆盖所有可捕获链接，无独立磁力捕获开关 |
| 高级 / 其他设置 | 在状态栏显示迅雷图标 | `minimize_to_tray` / `close_to_tray` | 是（适配） | 以 MDM 真实托盘行为命名：最小化到通知区域、关闭窗口时保持运行 |
| 高级 / 其他设置 | 启动时关联 BT 种子文件 (.torrent 文件) | `torrent_associations` | 是 | 直接对应，改动时调用 `set_torrent_handlers` 并反馈错误 |
| 高级 / 其他设置 | 启用日志记录 / 上传日志 | 无 | 否 | MDM 无日志上传设置 |
| 高级 / 其他设置 | 共享分析与改进 | 无 | 否 | MDM 无遥测设置 |
| 通用 / 通用 | （MDM 自有）保留下载统计 | `stats_record` | 是 | 与迅雷「通用」组并列，放在开机启动之后 |
| 高级 / 其他设置 | （MDM 自有）设置界面模式 | `simple_settings` | 是 | 简化页「使用高级设置页面」开关；高级页「常规」末尾提供切回简化页的开关，实现双向切换并持久化 |

## 4. 简化模式界面规划（迅雷风格复刻）

- 布局：内容区铺浅灰设置底色；顶部居中 4 个图标+文字 tab（通用 / 通知 / 浏览器插件 / 高级），选中项蓝色图标/文字 + 浅蓝圆角底；下方分组表单，分组顶部右侧控件对齐，组间 1px 分割线；左侧标签列固定宽度右对齐，右侧控件列左对齐。
- 控件：复选框使用 `gpui-kit-modern::Checkbox`；数字使用紧凑步进器（上下箭头）；文件夹选择用白色圆角字段 + 右侧「选择保存目录」按钮；单选使用 `gpui-kit-modern::Radio`；浏览器行使用图标 + 名称 + 右侧胶囊按钮；通知页提示音开关勾选后展开白色音频文件字段 +「选择提示音」按钮。
- 模式切换：`Settings.simple_settings: bool` 默认 `true`（新老配置缺省进入简化模式）；简→高在「高级」tab 勾选「使用高级设置页面」；高→简在高级模式「常规」页末尾勾选「使用简化设置页面」。高级模式既有页面代码保持不变，仅追加这一个切换项。
- 状态：简化页 tab 选择存于 `Shell.simple_tab`（会话内保持，不额外落盘）。

## 5. 简化页面设置映射与实现记录（实时更新）

> 状态说明：`待实现` / `已实现` / `已实机验证` / `未采用（仅高级）`。
> 本表随实现同步更新；所有设置字段与高级模式共用同一个 `Settings`，不另存副本。

| Tab | 分组 | 简化页文案 | 设置字段 | 状态 | 实现备注 |
| --- | --- | --- | --- | --- | --- |
| 通用 | 通用 | 开机启动 Mister Download Manager | `launch_on_startup` | 已实现 | 复用 `mdm_core::launch::set`；便携模式禁用 |
| 通用 | 通用 | 保留下载统计 | `stats_record` | 已实现 | 直接写设置并持久化 |
| 通用 | 传输任务 | 同时下载的最大任务数 | `max_active` | 已实机验证 | 紧凑步进器（1–8），调用 `set_max_active`；验证 3 → 4 并写入 `gpui.json` |
| 通用 | 传输任务 | 新建任务弹窗中输入时自动解析种子、视频和图库链接 | `add_auto_parse` | 已实现 | 直接写设置并持久化 |
| 通用 | 下载位置 | 下载位置（文件夹字段）+ 选择保存目录 | `save_to` | 已实现 | 复用 `pick_folder` + `set_save_category_folder("general", ...)`，字段显示当前目录末级名称 |
| 通用 | 下载位置 | 自动修改为上次使用的目录 | `change_folder_on_last` | 已实现 | 直接写设置并持久化 |
| 通用 | 下载模式 | 不限速 / 限速下载 + 速度档位（1/5/10/50 MB/s） | `speed_limit` | 已实机验证 | 复用 `set_global_speed_limit`；验证 0 → 1 MB/s → 5 MB/s 并写入 `gpui.json`，同时同步底部限速工具与各下载引擎 |
| 通知 | 任务提示 | 显示下载完成对话框 | `show_complete` | 已实现 | 对应迅雷「下载完成后通知」；复用既有翻译 |
| 通知 | 任务提示 | 下载完成后播放提示音 | `sounds[0].0` | 已实机验证 | 复选框切换后立即展开提示音文件行；验证勾选后 `sounds[0] = [true, ""]` 写入 |
| 通知 | 任务提示 | 提示音文件（未选择提示音 / 选择提示音） | `sounds[0].1` | 已实现 | 复用 `pick_sound_file`，选中后写入 `sounds[0] = (true, path)` 并持久化 |
| 浏览器插件 | 浏览器插件 | 允许浏览器扩展接管下载 | `advanced_integration` | 已实现 | 直接写设置并持久化 |
| 浏览器插件 | 浏览器插件 | Safari / Google Chrome / Microsoft Edge 捕获开关 | `browsers` | 已实机验证 | 操作 `Apple Safari` / `Google Chrome` / `Microsoft Edge` 对应项；验证 Safari 点击后变为「未启用下载捕获」并写入 `browsers` |
| 浏览器插件 | 任务确认 | 浏览器添加任务前显示新建任务界面 | `show_start_dialog` | 已实现 | 直接写设置并持久化 |
| 浏览器插件 | 任务确认 | 测试浏览器集成... | 无（打开现有弹窗） | 已实现 | 复用 `open_browser_test` |
| 高级 | 其他设置 | 响应剪贴板 | `clipboard_autostart` | 已实现 | 对应迅雷「响应剪贴板」，直接写设置并持久化 |
| 高级 | 其他设置 | 使用 Mister Download Manager 打开磁力链接和 .torrent 文件 | `torrent_associations` | 已实现 | 复用 `set_torrent_handlers`，失败显示 `torrent_note` |
| 高级 | 其他设置 | 最小化到通知区域 | `minimize_to_tray` | 已实现 | 对应迅雷状态栏图标一类的托盘行为，按 MDM 实际语义命名 |
| 高级 | 其他设置 | 关闭窗口时保持运行 | `close_to_tray` | 已实现 | 直接写设置并持久化 |
| 高级 | 设置页面 | 使用高级设置页面 | `simple_settings` | 已实机验证 | 勾选后 `simple_settings = false` 并立即渲染原 14 分区高级设置页（截图 18） |
| 高级模式 | 常规页末尾 | 使用简化设置页面 | `simple_settings` | 已实机验证 | 高级模式唯一新增项；滚动到常规页底部勾选后 `simple_settings = true` 并回到简化页（切回时重置到「通用」tab，截图 19/26/27） |

## 6. 验证记录

- [x] `cargo check -p mdm-ui` 通过（仅保留原有的 4 个 dead_code 告警）。
- [x] `cargo test -p mdm-ui --lib`：27 项通过。
- [x] `cargo test -p mdm-core i18n::`：10 项通过（新增中英文条目与 context 行通过目录一致性检查）。
- [x] `cargo test -p mdm-core settings::tests::settings_survive_a_round_trip`：通过（`simple_settings` 随设置往返）。
- [x] 实机验证（`MDM_DATA_DIR=gpui/tmp/ui-redesign-verify`，窗口级截图 `gpui/tmp/settings-redesign-shots/`）：
  - `15-simple-general-final.png`：简化「通用」tab（通用 / 传输任务 / 下载位置 / 下载模式）。
  - `16-simple-speed-limited.png`：限速模式与 1/5/10/50 MB/s 档位。
  - `21-simple-notify-final.png`、`22-simple-notify-sound-on.png`：通知 tab 与提示音文件行展开。
  - `13-simple-browsers.png`、`24-browser-toggled.png`：浏览器插件 tab 与 Safari 开关切换。
  - `17-simple-advanced-final.png`、`18-advanced-mode-on.png`：高级 tab 与切换到高级设置模式。
  - `19-advanced-general-bottom.png`、`20-back-to-simple.png`：高级模式常规页末尾的简化切换项与切回简化模式。
  - `26-advanced-from-simple.png`、`27-back-to-simple-general.png`：最终构建验证简→高→简切换并回到简化「通用」tab。
  - `25-simple-dark.png`：暗色模式下简化设置页面。
- 实测交互：最大并发步进器 3 → 4；限速 0 → 1 MB/s → 5 MB/s；Safari 捕获开关关闭；提示音开关开启；简→高→简切换并持久化 `simple_settings`。

## 7. 实现文件与后续注意

- 新增 `gpui/crates/ui/src/shell/settings/simplified.rs`：4 个顶部 tab 的简化页面与 Thunder 风格分组/控件。
- `gpui/crates/ui/src/shell/settings.rs`：`settings()` 根据 `simple_settings` 分流到简化页；原高级页代码保持原样；注册 `SimpleTab` 子模块。
- `gpui/crates/ui/src/shell/settings/items.rs`：高级模式「常规」末尾追加唯一的「使用简化设置页面」切换项。
- `gpui/crates/core/src/settings.rs`：新增 `simple_settings: bool`（默认 `true`），写入 `gpui.json` 并使设置往返测试覆盖该字段。
- `gpui/crates/ui/src/shell.rs`：新增 `simple_tab` / `simple_scroll` 会话状态；从其他路由进入设置时重置到「通用」tab。
- `gpui/crates/ui/src/theme.rs`：新增 app 级颜色 `settings_bg` / `settings_bar` / `settings_tab_selected`（仅 MDM 使用，不进入 `gpui-kit-modern`）。
- `gpui/i18n/en.tsv`、`gpui/i18n/zh-hans.tsv`：新增简化设置页面文案以及 `simplified / General = 通用` context 行。
- 后续如继续增加简化项：先在 §3 对照表登记取舍，再在 §5 表中实时更新字段与状态；不得破坏高级模式既有页面。
