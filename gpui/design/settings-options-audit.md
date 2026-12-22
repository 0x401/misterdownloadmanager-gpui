# 简化设置窗口选项功能测试与默认值报告

- 日期：2026-12-22
- 环境：macOS（本地开发机），debug 二进制 `gpui/target/debug/misterdownloadmanager`，全新测试数据目录 `MDM_DATA_DIR=gpui/tmp/settings-audit-run`
- 范围：独立设置窗口的 5 个 tab（通用 / 下载 / 网络与账号 / 种子 / 浏览器与工具）的全部可见选项
- 默认值来源：`Settings::default()` 实际序列化结果（121 个字段）与界面显示值交叉核对

## 状态说明

| 标记 | 含义 |
| --- | --- |
| ✅ 通过 | 本轮实机点击/输入后，设置写入 `gpui.json`，界面状态或运行时效果符合预期 |
| 🟡 部分通过 | 设置项本身的开关/输入和持久化已验证，但依赖外部环境、原生弹窗或实际运行事件的子流程未完整验证（见备注） |
| ⛔ 受限/未验证 | 本轮环境无法完成端到端验证，或功能只在特定运行形态（如 `.app` bundle）下可用 |

> 测试方式：GUI 自动点击/键盘输入 + 对比 `gpui.json` 字段变化；数字步进器使用箭头点击；文本输入使用剪贴板粘贴；运行时行为辅助用 `lsof`、`curl`、窗口截图确认。未发现点击后既不报错也不改值的“死控件”；所有受测布尔/单选/文本/数字字段均能持久化。

## 通用

| 选项 | 设置字段 | 默认值 | 结果 | 测试方式与备注 |
| --- | --- | --- | --- | --- |
| 开机启动 Mister Download Manager | `launch_on_startup` | `false` | 🟡 部分通过 | 点击后 `false → true` 已写入 `gpui.json`，并实际生成、加载了 `~/Library/LaunchAgents/com.misterdownloadmanager.gpui.plist`（测试后已卸载并删除）。未实际注销/重启验证登录后是否自动拉起；便携模式按代码会拒绝。 |
| 保留下载统计 | `stats_record` | `true` | ✅ 通过 | 点击后 `true → false` 持久化。 |
| 对复制到剪贴板的链接提示下载 | `clipboard_autostart` | `true` | ✅ 通过 | 点击后 `true → false` 持久化。 |
| 删除下载任务前确认 | `confirm_delete` | `true` | ✅ 通过 | 点击后 `true → false` 持久化。 |
| 永久删除文件，不移入废纸篓 | `delete_for_good` | `false` | ✅ 通过 | 点击后 `false → true` 持久化。 |
| 将隐私窗口下载保留在列表中 | `keep_private_downloads` | `false` | ✅ 通过 | 点击后 `false → true` 持久化。 |
| 最小化到通知区域 | `minimize_to_tray` | `true` | 🟡 部分通过 | 点击后 `true → false` 持久化；托盘/窗口的实际最小化行为依赖系统托盘交互，本轮未逐项复测（设计文档记录此前已实机验证）。 |
| 关闭窗口时保持运行 | `close_to_tray` | `true` | 🟡 部分通过 | 点击后 `true → false` 持久化；实际关闭窗口后的驻留行为未在本轮重新触发验证。 |
| 单击通知区域图标时显示下载 | `tray_panel` | `true` | 🟡 部分通过 | 点击后 `true → false` 持久化；代码同时调用 `publish_snapshot()` 同步托盘，实际托盘单击未复测。 |
| 显示或隐藏窗口的快捷键 | `show_hide_hotkey` | `""` | 🟡 部分通过 | 点击录制框后发送 `Shift+Cmd+M`，字段写入 `"Shift+Cmd+M"` 并显示在框中；点击“清空”恢复 `""`。未验证退出后全局热键实际唤起窗口。 |
| 下载完成 / 下载失败 / 队列处理已开始 / 队列处理已停止或完成（4 个开关） | `sounds[0..3].0` | `[false, false, false, false]` | ✅ 通过 | 4 个开关逐一点击，分别变为 `true` 并持久化；勾选后行展开显示提示音文件选择区域。 |
| 提示音文件（选择提示音 / 移除） | `sounds[i].1` | `["", "", "", ""]` | ⛔ 受限/未验证 | 需要原生文件选择器与实际音频输出；本轮未完成文件选择和真实事件播放验证（开关、展开布局正常）。 |
| 语言：系统默认 / English / 简体中文 | `lang` | `null` | ✅ 通过 | 依次点击得到 `null → "en" → "zh-hans" → null`；窗口标题随之为 `General` / `通用`，界面文案即时切换。 |
| 使用高级设置页面 | `simple_settings` | `true` | ✅ 通过 | 点击底部复选框后 `true → false`，独立设置窗口关闭，主窗口进入原高级设置页；持久化成功。 |

## 下载

| 选项 | 设置字段 | 默认值 | 结果 | 测试方式与备注 |
| --- | --- | --- | --- | --- |
| 同时下载的最大任务数 | `max_active` | `3`（范围 1–8） | ✅ 通过 | 点击 NumberInput 上箭头 `3 → 4` 持久化；`gpui-base` 步进器与 `set_max_active` 联动。 |
| 不限速 / 限速下载 | `speed_limit` | `0`（字节/秒） | ✅ 通过 | 点击“限速下载”得到 `1000000`，再点“不限速”回到 `0`；切换限速后显示速度档位胶囊。 |
| 限速档位 1 / 5 / 10 / 50 MB/s | `speed_limit` | 不限速时 `0`；限速默认 1 MB/s | ✅ 通过 | 逐一点击档位得到 `1000000 / 5000000 / 10000000 / 50000000`。 |
| 自动解析新建任务中的种子、视频和图库链接 | `add_auto_parse` | `false` | ✅ 通过 | 点击后 `false → true` 持久化。 |
| 显示下载完成对话框 | `show_complete` | `true` | ✅ 通过 | 点击后 `true → false` 持久化。 |
| 以比特/秒 (Mbit/s) 显示下载速度 | `speed_bits` | `false` | ✅ 通过 | 点击后 `false → true` 持久化，并调用 `mdm_core::task::set_speed_bits`。 |
| 不开始下载，只将文件添加到队列 | `only_add_to_queue` | `false` | ✅ 通过 | 点击后 `false → true` 持久化。 |
| 全屏应用或演示运行时暂不弹出窗口 | `hold_popups` | `true` | ✅ 通过 | 点击后 `true → false` 持久化。 |
| 显示“下载文件信息”对话框时立即开始下载 | `start_immediately` | `true` | ✅ 通过 | 点击后 `true → false` 持久化。 |
| 续传时忽略文件修改时间的变化 | `ignore_mtime` | `false` | ✅ 通过 | 点击后 `false → true` 持久化。 |
| 所有下载完成后退出 MDM | `exit_when_all_done` | `false` | ✅ 通过 | 点击后 `false → true` 持久化（未实际构造全部下载完成场景）。 |
| 下载时长（列开关） | `show_duration` | `false` | ✅ 通过 | 点击后 `false → true` 持久化。 |
| 平均速度（列开关） | `show_avg_speed` | `false` | ✅ 通过 | 点击后 `false → true` 持久化。 |
| 嵌入章节 | `video_chapters` | `false` | ✅ 通过 | 点击后 `false → true` 持久化。 |
| 按章节拆分 | `video_split_chapters` | `false` | ✅ 通过 | 点击后 `false → true` 持久化。 |
| 重复下载链接处理（4 个单选） | `duplicate_action` | `0` | ✅ 通过 | 4 个选项逐一点击：`0 → 3 → 2 → 1 → 0` 全部持久化（0 询问 / 1 编号添加 / 2 覆盖 / 3 已完成提示否则续传）。 |
| 使用自定义 User-Agent（开关） | `user_agent` | `""` | ✅ 通过 | 勾选后自动填入 `Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) …` 并持久化；关闭时清空。 |
| 手动添加下载任务的 User-Agent（输入框） | `user_agent` | `""` | ✅ 通过 | 勾选后输入框可编辑；粘贴自定义字符串后 `gpui.json` 立即变化。 |
| 下载位置（文件夹字段）+ 选择保存目录 | `save_to` | `/Users/0x400/Downloads` | 🟡 部分通过 | 字段正确显示默认目录；`选择保存目录` 走原生文件夹选择器（`pick_folder`），本轮未自动选择目录验证，仅核对了绑定与默认值。 |
| 自动修改为上次使用的目录 | `change_folder_on_last` | `true` | ✅ 通过 | 点击后 `true → false` 持久化。 |
| 将所有下载保存到常规文件夹 | `one_folder` | `false` | ✅ 通过 | 点击后 `false → true` 持久化。 |
| 将文件创建日期设为服务器提供的日期 | `set_creation_date` | `false` | ✅ 通过 | 点击后 `false → true` 持久化。 |
| 将下载的文件标记为来自互联网 | `mark_downloads` | `true` | ✅ 通过 | 点击后 `true → false` 持久化。 |
| 保存到类别标签页 / `+` | `custom_categories` / `builtin_categories`（选中类别为会话状态） | `[]` / `[]` | ✅ 通过 | 点击 `视频` 等类别可切换编辑视图；点击 `+` 新增 `{name:"添加类别", types:[], sites:"", folder:null}` 到 `custom_categories`；粘贴修改名称后持久化；点击 `删除类别` 可移除；`恢复内置类别` 可点击且不报错（默认状态无改动）。 |
| 类别属性：名称 / 文件类型 / 站点 / 默认下载目录 | 类别字段 + `save_to_dir` | 内置类别动态生成；自定义类别字段为空 | 🟡 部分通过 | 自定义类别名称编辑实测通过；文件类型/站点/默认目录输入与共享输入实体绑定（代码核对），目录“浏览”为原生选择器；未逐项输入所有字段。 |
| 自动开始下载以下文件类型 + 默认 | `auto_types` | 内置默认扩展名表（以 `00* 3DM 3DS 3GP 3MF 7Z AAB …` 开头） | 🟡 部分通过 | 多行文本与“默认”按钮复用原高级页实现，本轮界面显示默认列表；未逐字符编辑验证恢复默认。 |
| 不从以下站点自动开始下载 + 默认 | `excluded_sites` | `*.update.microsoft.com download.windowsupdate.com *.download.windowsupdate.com siteseal.thawte.com ecom.cimetz.com *.voice2page.com` | 🟡 部分通过 | 界面正确显示默认文本；复用共享多行输入/默认值恢复逻辑（代码核对），未逐项编辑验证。 |
| 不从以下地址自动开始下载（编辑列表…） | `excluded_addresses` | `[]` | 🟡 部分通过 | 按钮与 `open_addresses_dialog` 复用原实现（代码核对）；本轮未点击打开对话框逐项验证。 |
| 不下载小于以下大小的文件（KB，0 = 任意大小） | `capture_min_kb` | `0` | ✅ 通过 | 输入框粘贴替换为 `500`，`gpui.json` 写入 `500`。 |
| 下载完成后解压压缩包 | `auto_extract` | `false` | ✅ 通过 | 点击后 `false → true` 持久化。 |
| 然后将压缩包移至废纸篓 | `keep_archive`（取反显示） | `true`（界面默认勾选） | ✅ 通过 | 取消勾选后 `keep_archive` 由 `true → false` 持久化。 |
| 压缩包内容解压到（3 个单选） | `extract_subfolder` | `0` | ✅ 通过 | 逐一点击：`0 → 2 → 1 → 0` 持久化（多项目建同名文件夹 / 始终同名文件夹 / 直接当前文件夹）。 |
| 下载完成后测试压缩包 | `test_archives` | `true` | ✅ 通过 | 点击后 `true → false` 持久化。 |
| 测试压缩包，最大（1/2/4/8/16/32 GB 胶囊） | `test_archives_gb` | `4` | ✅ 通过 | 6 个胶囊逐一点击，分别写入 `1 / 2 / 4 / 8 / 16 / 32`。 |
| 7-Zip 状态 / 路径输入 | `seven_zip_path` | `""`（自动查找系统 7-Zip） | ✅ 通过 | 粘贴 `/opt/homebrew/bin/7zz` 后持久化，状态文案随路径更新；未安装时显示“需要 7-Zip … 尚未安装”。“自动查找 7-Zip”按钮代码核对为清空路径并重新检测，未单独确认点击结果。 |
| 压缩包密码（多行） | `archive_passwords` | `""` | ✅ 通过 | 在文本域粘贴 `secret123` 后持久化。 |

## 网络与账号

| 选项 | 设置字段 | 默认值 | 结果 | 测试方式与备注 |
| --- | --- | --- | --- | --- |
| 单个任务的最大连接数 | `max_connections` | `8` | ✅ 通过 | NumberInput 上箭头 `8 → 9` 持久化；范围按 `MIN_CONNECTIONS..=MAX_CONNECTIONS` 夹取。 |
| 下载失败重试次数 | `retry_failed` | `0` | ✅ 通过 | NumberInput 上箭头 `0 → 1` 持久化；上限 20。 |
| 站点规则表 + 添加规则 | `site_rules` / `conn_exceptions` | `[]` / `[]` | 🟡 部分通过 | 点击“添加规则”新增一行：`site_rules=[{site:"",user_agent:"",browser_like:false,headers:[]}]`，并同步 `conn_exceptions=[["",8]]`；站点输入粘贴后持久化。连接数/UA/Headers/browser-like 列未逐项改值（复用现有行控件）。 |
| 代理模式：无代理 / 使用系统设置 / 手动配置 / 自动配置脚本 | `proxy.mode` | `"system"` | ✅ 通过 | 4 个单选逐一点击，得到 `system → pac → manual → system → none`（再次验证同样切换）；不同模式正确展开对应字段。 |
| 手动代理字段：地址 / 用户名 / 密码 / HTTP / HTTPS | `proxy.url` / `proxy.user` / `proxy.password` / `proxy.http` / `proxy.https` | `""` / `""` / `""` / `true` / `true` | 🟡 部分通过 | 切到手动模式后字段显示；地址输入粘贴 `http://127.0.0.1:7890` 后 `proxy.url` 持久化；用户名/密码/类型勾选复用共享输入与 Checkbox（代码核对），未逐个输入。 |
| 自动配置脚本（PAC 模式） | `proxy.script` | `""` | 🟡 部分通过 | 选择自动配置脚本模式时字段显示；未单独输入脚本值验证（代码绑定 `proxy.script`）。 |
| 服务器/站点用户名和密码：站点/路径、用户、密码 + 新建 | `site_logins` | `[]` | ✅ 通过 | 填入站点 `example.com`、用户 `alice`、密码 `pw123` 后点击“新建”，`site_logins` 写入一条记录；空字段点击会提示“请填写网站和用户名。”。 |
| 视频网站 Cookie：关 / Firefox / Chrome / … / 从文件 | `video_cookies` / `video_cookies_profile` / `video_cookies_file` | `""` / `""` / `""` | ✅ 通过（文件选择器除外） | 点击 Firefox → `video_cookies="firefox"`，Chrome → `"chrome"`，关 → `""`，均持久化；“从文件”会走原生文件选择器并写 `video_cookies_file`，本轮未自动选文件。 |
| Debrid 服务账户：服务选择、密钥/账户名、检查并添加、浏览器登录 | `debrid_accounts` | `[]` | 🟡 部分通过 | 5 个服务胶囊（TorBox / Real-Debrid / AllDebrid / Premiumize / Mega-Debrid）均可切换，选中态与帮助链接随之更新；添加账户和浏览器登录需要真实 API 密钥与外网请求，本轮未做端到端验证。 |

## 种子

| 选项 | 设置字段 | 默认值 | 结果 | 测试方式与备注 |
| --- | --- | --- | --- | --- |
| 下载完成后继续做种 | `torrent_keep_sharing`（并同步 `torrent_share_asked`） | `true` / `false` | ✅ 通过 | 点击后 `torrent_keep_sharing: true → false`，同时 `torrent_share_asked: false → true`；关闭分享询问并调用 `apply_sharing`。 |
| 在按流量计费的连接上暂停做种 | `torrent_metered_pause` | `true` | ✅ 通过 | 点击后 `true → false` 持久化。 |
| 分享率达到以下值后停止做种（开关 + 值） | `torrent_stop_ratio_on` / `torrent_stop_ratio` | `true` / `100`（界面显示 `1.00`） | ✅ 通过 | 开关 `true → false` 持久化；数值输入 `1.00 → 2.50` 后字段写入 `250`（百分比存储）。 |
| 做种达到以下时长后停止（开关 + 分钟） | `torrent_stop_minutes_on` / `torrent_stop_minutes` | `false` / `60` | 🟡 部分通过 | 开关 `false → true` 持久化；分钟输入框显示 `60` 并随开关启用，代码按 1–100800 夹取，但未单独粘贴改值验证。 |
| 当其他做种者达到此数量时停止做种（开关 + 值） | `torrent_stop_seeds_on` / `torrent_stop_seeds` | `false` / `2` | 🟡 部分通过 | 开关 `false → true` 持久化；数量输入框显示 `2`，代码按 1–10000 夹取，未单独改值验证。 |
| 没有运行中的种子时停止种子引擎 | `torrent_stop_idle` | `true` | ✅ 通过 | 点击后 `true → false` 持久化。 |
| 将所有种子的上传速度限制为（开关 + KB/s） | `torrent_upload_on` / `torrent_upload_kb` | `false` / `100` | 🟡 部分通过 | 开关 `false → true` 持久化；KB/s 输入显示 `100`，代码按 1–1,000,000 夹取，未单独改值验证。 |
| 最多使用我的一半上传速度（自动测速） | `torrent_upload_auto` / `torrent_upload_measured` | `true` / `[]` | ✅ 通过 | 开关 `true → false` 持久化；测速说明文案显示默认提示，未等待 30 秒真实测速。 |
| 接受传入连接（开关 + 端口） | `torrent_incoming` / `torrent_port` | `true` / `0` | ✅ 通过 | 开关关闭/开启持久化；端口输入框粘贴 `6881` 后写入 `torrent_port=6881`（此前一次坐标偏离已用正确位置复测）。 |
| 在路由器上映射端口（UPnP） | `torrent_upnp` | `true` | ✅ 通过 | 点击后 `true → false` 持久化。 |
| 也通过 uTP 连接（UDP） | `torrent_utp` | `true` | ✅ 通过 | 点击后 `true → false` 持久化。 |
| 通过 DHT 查找节点 | `torrent_dht` | `true` | ✅ 通过 | 点击后 `true → false` 持久化。 |
| 在本地网络中查找节点 | `torrent_lsd` | `true` | ✅ 通过 | 点击后 `true → false` 持久化。 |
| 使用代理（SOCKS5） | `torrent_proxy` | `false` | ✅ 通过 | 移动窗口避开系统其他窗口遮挡后复测：`false → true` 持久化。 |
| 加密：优先 / 要求 / 关闭 | `torrent_encryption` | `"prefer"` | ✅ 通过 | 3 个单选逐一点击：`prefer → disabled → require → prefer` 全部持久化。 |
| 使用 Mister Download Manager 打开磁力链接和 .torrent 文件 | `torrent_associations` | `false` | ⛔ 受限/未验证 | 点击后未改设置，并在页面显示红色提示 `not running from an app bundle`；dev 可执行文件不在 `.app` bundle 中，这是预期限制。真实 LaunchServices 关联需打包后的 `.app` 上验证。 |
| 将磁力链接交由其他程序处理 | `torrent_no_magnets` | `false` | ✅ 通过 | 点击后 `false → true`（再次点击恢复 `false`）持久化。 |
| 添加保存存放此文件夹中的 .torrent 文件（路径 + 浏览） | `torrent_watch_dir` | `""` | ✅ 通过（原生浏览除外） | 输入框粘贴 `/tmp/torrents` 后持久化；`浏览` 为原生文件夹选择器，未自动选目录验证。 |
| 不询问直接添加（所有文件，保存到 Torrents 文件夹） | `torrent_watch_quiet` | `false` | ✅ 通过 | 点击后 `false → true` 持久化。 |
| 阻止此列表中的地址（P2P 或 eMule 格式） | `torrent_blocklist` | `""` | ✅ 通过 | 粘贴 `X630` 到输入框后 `torrent_blocklist` 持久化。 |
| 自定义 Tracker | `torrent_extra_trackers` | `[]` | ✅ 通过 | 粘贴单行 Tracker 后 `torrent_extra_trackers` 写入 `["X640"]`（行分割数组）。 |
| 已封禁的用户…（Banned peers 对话框） | `torrent_banned` | `[]` | ✅ 通过 | 点击按钮在设置窗口内打开对话框；粘贴 `1.2.3.4` 后点击确定，`torrent_banned=["1.2.3.4"]`；Esc 可关闭对话框。 |

## 浏览器与工具

| 选项 | 设置字段 | 默认值 | 结果 | 测试方式与备注 |
| --- | --- | --- | --- | --- |
| 允许浏览器扩展接管下载 | `advanced_integration` | `true` | ✅ 通过 | 点击后 `true → false` 持久化。 |
| 从以下浏览器捕获下载（12 个复选框） | `browsers` | 12 个浏览器均为 `true`：Apple Safari、Brave Browser、Floorp、Google Chrome、Internet Explorer、LibreWolf、Microsoft Edge、Microsoft Edge Legacy、Mozilla Firefox、Opera、Waterfox、Zen Browser | ✅ 通过 | 左右两列共 12 个复选框逐一点击，12 项分别变为 `false` 并写入 `browsers` 数组；实际浏览器下载捕获需浏览器扩展配合，未在本轮验证。 |
| 浏览器添加任务前显示新建任务界面 | `show_start_dialog` | `true` | ✅ 通过 | 点击后 `true → false` 持久化。 |
| 自定义按键以阻止或强制使用 MDM 下载（按键…） | 弹窗；相关字段 `capture_opened` | `capture_opened=true`（defaults） | 🟡 部分通过 | 点击后成功打开“按键”对话框（含“同时下载浏览器会打开的文件”复选框与取消/确定）；本轮未修改并保存该弹窗内选项。 |
| 自定义浏览器中的 MDM 下载面板（编辑…） | `video_panel` / `video_panel_compact` / `video_panel_full` / `video_panel_scale` / `video_panel_sites` | `true` / `false` / `false` / `100` / `""` | 🟡 部分通过 | 点击后成功打开下载面板编辑对话框；本轮未逐项修改弹窗内尺寸/缩放/站点列表。 |
| 测试浏览器集成… | 无（弹窗） | — | ✅ 通过 | 点击后在设置窗口内打开测试对话框（既有实现复用），Esc 可关闭；未安装的浏览器项按既有逻辑显示状态。 |
| 帮助程序：yt-dlp / ffmpeg / Node.js / gallery-dl | 无（运行环境状态） | 本机：yt-dlp/ffmpeg 尚未安装；Node.js 使用 Deno 2.9.8 系统程序；gallery-dl 使用 `/opt/homebrew/bin/gallery-dl` | ⛔ 未完整验证 | 状态文案与“使用其他程序…/安装/使用 MDM 自带的副本”按钮正常显示；安装/下载与替换程序涉及外网下载和修改用户环境，本轮未点击执行。 |
| 导出到文件… | 无（文件对话框） | — | ⛔ 受限/未验证 | 需要原生保存文件对话框，本轮未自动选择保存路径。 |
| 复制为文本 | 无（剪贴板） | — | ✅ 通过 | 点击后剪贴板得到 6,628 字节 JSON（含 `mdm_settings: 1`、`mdm_version: "0.6.1"`、`settings` 对象）。 |
| 从文件导入… | 无（文件对话框） | — | ⛔ 受限/未验证 | 需要原生打开文件对话框，本轮未自动选择文件。 |
| 粘贴文本 | 无（剪贴板导入审阅） | — | ✅ 通过 | 复制文本后点击“粘贴文本”，出现 toast“导入设置 · 此处的设置已相同。”，说明解析与比较流程有效。 |
| 自动化 API：允许本机程序控制下载 | `automation_api` | `false` | 🟡 部分通过 | 点击后 `false → true` 持久化；本轮未实际调用自动化端点（没有可用客户端脚本）。 |
| 远程控制：允许本地网络上的手机和电脑控制 MDM | `remote_on` | `false` | ✅ 通过 | 点击开启后 `remote_on=true`；`lsof` 确认应用在局域网地址 `192.168.2.66:8463` 与 `192.168.2.79:8463` 实际监听；界面状态变为“已开启”，显示 `https://192.168.2.66:8463/` 与证书指纹。 |
| 远程端口 | `remote_port` | `8463` | 🟡 部分通过 | 默认端口 8463 已在实际监听中验证；未修改为其他端口复测。 |
| 监听地址 | `remote_listen` | `""`（占位：每个本地网络地址） | 🟡 部分通过 | 默认空值已实测绑定到所有本地网络地址；自定义监听地址未输入验证。 |
| 远程状态 / 地址 | 只读运行状态 | — | ✅ 通过 | `remote_on` 切换后状态由关闭变为已开启，地址与证书 SHA-256 指纹即时显示。 |
| 已配对设备：配对设备 / 待配对码 / 忘记 | `remote_devices` | `[]` | ⛔ 受限/未验证 | 需要第二台设备与真实配对流程；按钮可见，未完成跨设备配对验证。 |
| 发送到设备：目标设备 / 链接 / 发送选中 / 发送链接 | 无（远程发送） | 无已配对设备 | ⛔ 受限/未验证 | 依赖已配对设备列表；本轮未配对设备，未发送任务验证。 |
| aria2 RPC：应答 aria2 RPC 调用 | `aria2_on` | `false` | ✅ 通过 | 开启后状态先提示“请先设置密钥”；点击“新建密钥”生成 32 位十六进制 `aria2_token` 后，应用在 `127.0.0.1:6800` 及局域网地址监听；`curl` 调用 `aria2.getVersion` 返回 `Mister Download Manager 0.6.1`。 |
| aria2 端口 | `aria2_port` | `6800` | 🟡 部分通过 | 默认端口 6800 已通过监听与 RPC 请求验证；未改用其他端口复测。 |
| 密钥令牌 + 新建密钥 | `aria2_token` | `""` | ✅ 通过 | 点击“新建密钥”生成并持久化随机 token；无 token 时页面给出红色“请先设置密钥”提示；带 token 的 RPC 请求成功。 |
| 同时在局域网内监听 | `aria2_network` | `false` | ✅ 通过 | 开关可持久化；开启后 `lsof` 看到除 `127.0.0.1:6800` 外还监听 `192.168.2.66:6800`、`192.168.2.79:6800`。 |
| 允许网页调用它 | `aria2_pages` | `false` | 🟡 部分通过 | 开关 `false → true` 持久化；未从网页发起跨域 RPC 请求验证。 |
| aria2 地址 / 状态 | 只读运行状态 | — | ✅ 通过 | 无密钥时显示“请先设置密钥”；设置密钥后监听建立，状态与地址更新，RPC 可访问。 |

## 汇总与遗留说明

- 本轮实测中，所有可点击的 Checkbox / Radio / NumberInput / Toggle 胶囊 / 文本输入均能正确写回 `gpui.json`；`NumberInput` 箭头、限速档位、压缩包大小胶囊、保存类别增删改、语言切换、aria2 RPC、远程控制监听均有实际效果证据。
- 无法在本轮环境端到端验证的项目主要集中在：**开机启动真实登录、提示音播放与原生文件选择、帮助程序下载安装、Debrid 外网账户检查/浏览器登录、打包成 `.app` 后的 LaunchServices 关联、跨设备远程配对/发送、导出导入文件对话框**；对应表格已标注原因。
- `torrent_associations` 在 debug 可执行文件下按预期提示 `not running from an app bundle`，不是设置写回失败；需在 `.app` 形态下单独验证系统关联。
- 本轮范围是简化设置窗口展示的选项；`Settings::default()` 中未在简化窗口暴露的字段（如 `debrid_on`、`video_container`、`playlist_name_template`、`video_subs`、`schedule`、`rules`、`save_to` 之外的内部项）未作为 UI 选项逐项测试。
- 测试完成后已关闭测试进程、卸载并删除测试生成的 `~/Library/LaunchAgents/com.misterdownloadmanager.gpui.plist`；测试数据与脚本仅保留在 `gpui/tmp/settings-audit-*`（临时目录）。