# 简化设置窗口选项实际效果与默认值报告（实测复测版）

- 日期：2026-12-22（初测） / 2026-12-23（按用户批注修改并复测）
- 范围：独立设置窗口 5 个 tab（通用 / 下载 / 网络与账号 / 种子 / 浏览器与工具）的全部可见选项
- 说明：上一版只验证了“设置写入 `gpui.json` / `downloads.json`”；2026-12-22 改为逐项验证**实际运行时是否产生效果**并用代码调用链核对原因；2026-12-23 已按用户批注同步中英文文案、修改默认值和删除行为、删除不需要/不适合的设置，并修复其余无效设置
- 环境：macOS 本地开发机，debug 二进制 `gpui/target/debug/misterdownloadmanager`；每项测试使用独立 `MDM_DATA_DIR`（`gpui/tmp/e/<name>`）并重定向 `save_to`，避免污染真实下载目录
- 方法：本地 HTTP 测试服务器（Range / 并发统计 / 限速 / 401 Basic Auth / Last-Modified / 固定大小 / 慢速 / 中断）、`misterdownloadmanager-cli` 驱动下载、真实窗口截屏、文件系统与 `xattr` 检查、`lsof` / `curl` 验证监听与 RPC、伪造 `afplay` 记录声音调用

## 状态说明

| 标记 | 含义 |
| --- | --- |
| ✅ 实际有效 | 已实测产生预期运行时效果（不只持久化） |
| 🟡 部分有效 / 有条件 | 主路径有效，但存在范围限制、分支未覆盖或语义与文案不完全一致 |
| ❌ 实测无效 | 实测无效，或全仓无运行时消费者（只保存设置） |
| ⛔ 未完成实际验证 | 依赖外部服务、真实浏览器扩展、打包后的 `.app` 或环境限制，或需要专项构造场景；备注说明原因 |
| ⏭️ 按要求未测 | 用户明确说明无需测试的项目（开机启动） |

## 初次测试发现与本次处理结果（2026-12-23）

1. **✅ 全局限速 `speed_limit` 已修复**：根因是 `mdm-jobs::build_request` 没有设置 `Options.speed_limit`，`run_fresh`/`run_resume` 随即把 limiter 重置为无限；现在创建/续传 job 时直接传入限速。实测同一个 4 MB 文件、单连接：不限速 1.39 秒完成，1 MB/s 5.45 秒完成。
2. **✅ 不开始下载、只加入队列 `only_add_to_queue` 已修复**：`queue_download` 新增 `manual_queue` 队列标记（持久化到 `downloads.json` 的 `manual_queue`），设置开启时 CLI、Add sheet、浏览器捕获、aria2 等路径只创建 `Queued` 行且不请求网络；`Start`/`Start all`/automation `start` 会清除标记并开始。实测 CLI 添加和新建任务对话框均为 `Queued`、0 个服务器请求、无输出文件，点击/命令开始后正常完成。
3. **✅ 下载时长 `show_duration`、平均速度 `show_avg_speed` 已删除**：这两项没有实际列表实现，已从核心设置、简化/高级设置页、导入导出名称、i18n 与测试中移除。
4. **✅ 不适合 GPUI 的旧设置已删除**：`change_folder_on_last`（无运行时消费者）、`set_creation_date`（GPUI 引擎未传服务器时间）、`mark_downloads`（GPUI 没有来源标记实现）以及高级页恒禁用的 `mv2_extensions` 已移除。
5. **✅ 声音事件“队列处理已开始/停止或完成”已修复**：按队列活跃状态（下载中/等待开始/重试/解压中）的切换触发 `QueueStarted` / `QueueStopped`，普通开始、全部暂停/恢复和定时任务都覆盖。实测完成一个下载时伪 `afplay` 依次收到 3 次调用（开始 + 完成 + 停止）。
6. **✅ “删除下载前确认”选项已删除，Backspace 按标签决定行为**：`confirm_delete` 及其“不再询问”字段从设置/确认逻辑中移除；在“正在下载”“已完成”标签按 Backspace 直接把选中任务移入软件回收站（停止任务、保留本地文件、显示“已移动到回收站”），在“回收站”标签按 Backspace 弹出永久删除确认（默认勾选同时删除本地文件），确认后移除任务和文件。带文件删除（Shift+Delete / ⌘Backspace / 右键“删除任务及文件”）仍会先确认。
7. **✅ “对复制到剪贴板的链接提示下载”按文件类型 + 磁力/视频/画册生效，并改为独立窗口置前**：文件链接仍按 `auto_types` 过滤（复制 `.../small.zip` 会弹，普通网页 `https://example.com/some/page` 不弹）；此外磁力链接、视频页面（如 YouTube 视频页）和画册页面（如 Flickr 相册）不受文件类型限制，也会弹出新建任务窗口（均已实测）。主窗口关闭到托盘/最小化到托盘后，Shell 窗口保留但隐藏，剪贴板监听继续运行：实测关闭或最小化后复制视频/文件链接，应用与新建任务窗口仍会切到最前，关闭新建任务窗口后主窗口保持隐藏；主窗口用第二实例唤醒可正常恢复。
8. **✅ 重复链接处理 `duplicate_action=2` 已修复**：选择“覆盖现有文件”时会先停止旧任务（如需）、删除旧行/旧文件和 part/state 文件，再以同一文件名重新下载；实测旧文件写入哨兵内容后重新添加，最终只有一个 `small.bin` 且内容为新下载的 20000 字节，不再生成 `small (1).bin`。`0`（弹框）与 `1`（编号）保持有效。
9. **✅ `add_auto_parse` 已确认有效（磁力链接场景）**：同一磁力链接在 `false` 时只显示新建任务、不查找节点；`true` 时立即显示“正在查找节点…”。注意 HTTP `.torrent` URL 目前按普通文件处理（不是 GPUI 的磁力/本地种子源）。
10. **✅ 文案与默认值已同步**：`launch_on_startup` 中文改为“开机启动”、英文 `Launch at startup`；`start_immediately` 默认值由 `true` 改为 `false`，中英文新文案为“显示‘新建任务’对话框时立即开始下载”/`Start downloading immediately while displaying "New Task" dialog`。已在中文界面截图/OCR 和 i18n 目录核对。

---

## 通用

| 选项 | 字段 | 默认值 | 实际效果 | 测试方式与备注 |
| --- | --- | --- | --- | --- |
| 开机启动 | `launch_on_startup` | `false` | ⏭️ 按要求未测 | 中文文案已改为“开机启动”，英文为 `Launch at startup`；按要求不测试真实登录/重启，UI 写入路径保留。 |
| 保留下载统计 | `stats_record` | `true` | ✅ 实际有效 | 下载一个小文件：`true` 时生成 `statistics.jsonl` 并写入 1 行；`false` 时没有该文件。 |
| 对复制到剪贴板的链接提示下载 | `clipboard_autostart` | `true` | ✅ 实际有效 | 文件链接按 `auto_types` 过滤（`.../small.zip` 弹出，普通网页 `https://example.com/some/page` 不弹）；磁力链接、视频页面、画册页面也识别并弹出独立新建任务窗口（实测 magnet、YouTube、Flickr、zip）。主窗口关闭/最小化到托盘后仍会弹出并置前；关闭后不弹、重新开启后弹出；重复链接和多词文本仍跳过。 |
| 永久删除文件，不移入废纸篓 | `delete_for_good` | `false` | ⛔ 未完成实际验证 | 代码中 `trash_rows`/`remove_files_rows` 使用该字段选择永久删除或移入废纸篓；因系统废纸篓目录无读取权限，本轮无法区分文件被移入废纸篓还是永久删除。 |
| 将隐私窗口下载保留在列表中 | `keep_private_downloads` | `false` | ✅ 实际有效 | 用 CLI `add --private` 下载：`false` 时下载文件存在但 `downloads.json` 条目为空（不保留在列表）；`true` 时条目保留为 `Complete`。 |
| 最小化到通知区域 | `minimize_to_tray` | `true` | ⛔ 未完成实际验证 | 代码监听窗口可见性并在最小化时关闭到托盘；本轮未对真实最小化/托盘行为做端到端验证。 |
| 关闭窗口时保持运行 | `close_to_tray` | `true` | ✅ 实际有效 | 点击主窗口红点：`true` 时进程存活且窗口从窗口列表消失；`false` 时进程退出（rc=0）。 |
| 单击通知区域图标时显示下载 | `tray_panel` | `true` | ⛔ 未完成实际验证 | 代码在 `desktop/main.rs::click_tray` 分支读取；本轮未模拟点击真实菜单栏托盘图标。 |
| 显示或隐藏窗口的快捷键 | `show_hide_hotkey` | `""` | ✅ 实际有效 | 配置 `Cmd+Shift+M` 后发送组合键：窗口从窗口列表消失（隐藏），再次发送后恢复显示；进程保持运行。 |
| 下载完成声音 | `sounds[0]` | `[false, ""]` | ✅ 实际有效 | 配置系统提示音并用伪 `afplay` 记录：成功下载完成触发一次播放。 |
| 下载失败声音 | `sounds[1]` | `[false, ""]` | ✅ 实际有效 | 请求 404 下载失败时触发一次伪 `afplay` 播放。 |
| 队列处理已开始声音 | `sounds[2]` | `[false, ""]` | ✅ 实际有效 | 队列从无活动到有下载/等待任务时触发，普通开始、全部开始和定时任务均覆盖。 |
| 队列处理已停止/完成声音 | `sounds[3]` | `[false, ""]` | ✅ 实际有效 | 队列中下载/等待/重试/解压全部结束后触发；实测完成一个下载时与开始、完成音一起被伪 `afplay` 记录，共 3 次播放。 |
| 提示音文件选择（选择提示音 / 移除） | `sounds[i].1` | `""` | ⛔ 未完成实际验证 | 已验证文件 `String` 写入后 `afplay` 确实按该路径播放；UI 的“选择提示音”原生文件选择器未完成自动选择验证。 |
| 语言：系统默认 / English / 简体中文 | `lang` | `null` | ✅ 实际有效 | 切换 `lang` 为 `null → en → zh-hans → null` 时窗口标题与界面文案即时切换（`General`/`通用`）。 |
| 使用高级设置页面 | `simple_settings` | `true` | ✅ 实际有效 | 勾选后独立设置窗口关闭，主窗口进入原高级设置页，并写入 `simple_settings=false`。 |

## 下载

| 选项 | 字段 | 默认值 | 实际效果 | 测试方式与备注 |
| --- | --- | --- | --- | --- |
| 同时下载的最大任务数 | `max_active` | `3`（范围 1–8） | ✅ 实际有效 | 设置 1 并添加两个慢下载：只有一个 `Downloading`，另一个 `Queued`；设置 2 后两个都 `Downloading`。 |
| 不限速 / 限速下载 + 档位 1/5/10/50 MB/s | `speed_limit` | `0`（不限速） | ✅ 实际有效 | 修复后 4 MB 文件单连接：不限速 1.39 秒完成，1 MB/s 5.45 秒完成；测试文件大小均为 4,194,304 字节。 |
| 自动解析新建任务中的种子、视频和图库链接 | `add_auto_parse` | `false` | ✅ 实际有效（磁力链接） | 同一磁力链接：`false` 只显示新建任务无查找状态；`true` 立即显示“正在查找节点…”。HTTP `.torrent` URL 仍按普通文件处理，视频/图库真实解析依赖助手未做端到端验证。 |
| 显示下载完成对话框 | `show_complete` | `true` | ✅ 实际有效 | 下载完成后实时截图：`true` 顶部出现“下载完成”绿色 toast；`false` 无 toast。 |
| 以比特/秒 (Mbit/s) 显示下载速度 | `speed_bits` | `false` | ✅ 实际有效 | 下载中主窗口速度：`false` 显示 `3.9MB/s`；`true` 显示 `30.9Mbit/s`，且列表行/总速度均切换单位。 |
| 不开始下载，只将文件添加到队列 | `only_add_to_queue` | `false` | ✅ 实际有效 | CLI 与新建任务对话框添加后任务为 `Queued`、`manual_queue=true`、0 个服务器请求、无输出文件；执行 `start` / 全部开始后正常下载并完成，重启持久化。 |
| 全屏应用或演示运行时暂不弹出窗口 | `hold_popups` | `true` | ⛔ 未完成实际验证 | 代码只在 MDM 主窗口自身 `window.is_fullscreen()` 时延迟完成 toast；本轮未进入全屏完成下载验证。 |
| 显示“新建任务”对话框时立即开始下载 | `start_immediately` | `false` | ✅ 实际有效 | 默认值已改为 `false`；中英文文案已同步。实测默认 `false` 时复制链接只弹新建任务、无任务/请求；开启 `true` 仍在对话框后提前启动，Esc 取消会撤销后台行。 |
| 续传时忽略文件修改时间的变化 | `ignore_mtime` | `false` | ⛔ 未完成实际验证 | 代码已传入 engine `Job::start` 的 `ignore_mtime`；需要构造断点续传 + 修改 mtime 场景，本轮未完成。 |
| 所有下载完成后退出 MDM | `exit_when_all_done` | `false` | ✅ 实际有效 | 添加一个小文件完成下载后，等待约 10 秒倒计时，应用进程退出且 rc=0。 |
| 嵌入章节 | `video_chapters` | `false` | ⛔ 未完成实际验证 | 代码在设置加载时调用 `mdm_tools::video::set_chapters`；需要 yt-dlp 和真实视频站点才能端到端验证。 |
| 按章节拆分 | `video_split_chapters` | `false` | ⛔ 未完成实际验证 | 同上，调用 `set_split_chapters`，未做真实视频下载验证。 |
| 重复下载链接处理（4 选 1） | `duplicate_action` | `0`（询问） | ✅ 实际有效 | `0`：弹“重复的下载链接”对话框；`1`：生成 `small (1).bin`，原任务仍在；`2`：先删除旧行/旧文件/part 状态再下载同名文件，实测旧文件哨兵被覆盖、只有 `small.bin`；`3`：已完成时调用完成提示并返回（代码路径）。 |
| 使用自定义 User-Agent 开关 + 输入框 | `user_agent` | `""` | ✅ 实际有效 | 开关可切换并自动回填/清空；设置 `TestAgent/9.9` 后，测试服务器所有请求的 `User-Agent` 都是 `TestAgent/9.9`；输入框粘贴编辑会持久化。 |
| 下载位置（字段）+ 选择保存目录 | `save_to` | `/Users/0x400/Downloads` | ✅ 实际有效（引擎侧） | 将 `save_to` 指向隔离目录后，所有测试下载的 `dest` 与落盘文件都在该目录；原生“选择保存目录”对话框未自动操作。 |
| 将所有下载保存到常规文件夹 | `one_folder` | `false` | ✅ 实际有效 | 配置 Video 类别目录 `out2` 下载 `video.mp4`：`false` 保存到 `out2/video.mp4`；`true` 强制保存到通用目录 `out/video.mp4`。 |
| 保存到类别标签页 / `+` / 删除 / 恢复内置 | `custom_categories` / `builtin_categories` | `[]` / `[]` | ✅ 实际有效 | 点击 `+` 增加自定义类别；名称输入可改并持久化；删除类别移除；恢复内置按钮可点击不报错；切换 Video 等类别视图正常。 |
| 类别属性：名称 / 文件类型 / 站点 / 默认下载目录 | 类别字段 + `save_to_dir` | 内置类别动态生成；自定义类别字段为空 | 🟡 部分有效 | 名称编辑、增加/删除/恢复已实测；文件类型/站点/目录输入按共享输入实体代码核对；目录“浏览”原生选择器未实测。 |
| 自动开始下载以下文件类型 + 默认 | `auto_types` | 内置扩展名表（`00* 3DM 3DS …`） | 🟡 部分有效 | 供剪贴板提示（`clipboard_offers`）按文件名后缀过滤，也供浏览器捕获规则使用；浏览器捕获未真实扩展验证。 |
| 不从以下站点自动开始下载 + 默认 | `excluded_sites` | `*.update.microsoft.com download.windowsupdate.com *.download.windowsupdate.com siteseal.thawte.com ecom.cimetz.com *.voice2page.com` | ⛔ 未完成实际验证 | 主要用于浏览器扩展捕获规则（`CaptureRules`），本轮没有真实浏览器扩展注入下载；仅 `panel` UI 排除站点代码路径存在。 |
| 不从以下地址自动开始下载（编辑列表…） | `excluded_addresses` | `[]` | ⛔ 未完成实际验证 | 同上，`CaptureRules::accepts` 路径；未使用真实浏览器扩展验证，也未点击对话框做端到端校验。 |
| 不下载小于以下大小的文件（KB） | `capture_min_kb` | `0` | ⛔ 未完成实际验证 | 仅在浏览器捕获规则 `CaptureRules::too_small` 中使用；无真实浏览器扩展/主机注入验证。 |
| 下载完成后解压压缩包 | `auto_extract` | `false` | ✅ 实际有效 | 下载 `simple.zip` 开启后自动解出 `hello.txt` 并保留 `simple.zip`。 |
| 然后将压缩包移至废纸篓 | `keep_archive`（取反显示） | `true`（界面默认勾选） | ✅ 实际有效 | `auto_extract=true` 且 `keep_archive=false` 时下载目录只剩解压出的 `hello.txt`，压缩包被移走（本轮无法读取系统废纸篓确认去向）；默认 `true` 时压缩包保留。 |
| 压缩包内容解压到（3 选 1） | `extract_subfolder` | `0` | ✅ 实际有效 | 实测布局：`0` + 多文件 zip → `folder/one.txt`、`folder/sub/two.txt`；`1` + 单文件 zip → `simple/hello.txt`；`2` + 单文件 zip → 根目录 `hello.txt`。 |
| 下载完成后测试压缩包 | `test_archives` | `true` | ⛔ 未完成实际验证 | 代码在解压后调用 `extract::verify` 并按 `test_archives_gb` 限制大小；未构造能区分解压成功但校验失败的压缩包。 |
| 测试压缩包最大（1/2/4/8/16/32 GB 胶囊） | `test_archives_gb` | `4` | ⛔ 未完成实际验证 | 值能持久化并参与 `size <= limit` 判断（代码核对），未在超过阈值的真实压缩包上验证校验被跳过。 |
| 7-Zip 状态 / 路径 / 自动查找 | `seven_zip_path` | `""` | ⛔ 未完成实际验证 | 路径输入与状态文案可更新；7z/RAR 解压与自动查找按钮未做真实 7-Zip 解压验证（本机未安装 7-Zip）。 |
| 压缩包密码（多行） | `archive_passwords` | `""` | ✅ 实际有效 | 下载密码 zip `encrypted.zip`，设置密码 `secret123` 后成功解出 `secret.txt`。 |

## 网络与账号

| 选项 | 字段 | 默认值 | 实际效果 | 测试方式与备注 |
| --- | --- | --- | --- | --- |
| 单个任务的最大连接数 | `max_connections` | `8` | ✅ 实际有效 | 4 MB 文件、支持 Range 的服务器：设 1 时服务器只收到 1 个请求；设 8 时收到 8 个请求（最大并行 7）。 |
| 下载失败重试次数 | `retry_failed` | `0` | ⛔ 未完成实际验证 | 代码在任务失败后调用 `plan_retry`，但失败自动重试首次等待约 16 秒；本轮未构造超过引擎内部重试上限并等待完整退避周期的端到端测试（503 场景被引擎内部 Busy 重试直接成功，无法区分配置）。 |
| 站点规则表 + 添加规则 | `site_rules` / `conn_exceptions` | `[]` / `[]` | 🟡 部分有效 | 添加规则会写入 `site_rules` 和 `conn_exceptions`；配置站点 UA `SiteRuleUA/7` + 连接数 2 后，服务器收到 UA=`SiteRuleUA/7` 且只发起 2 个请求（默认 8 个），实际生效；连接/UA/Headers/browser-like 各列只测了 UA 与连接上限。 |
| 代理模式：无代理 / 系统 / 手动 / 自动配置脚本 | `proxy.mode` | `"system"` | 🟡 部分有效 | 手动模式填入不可用代理 `http://127.0.0.1:9` 时任务卡在连接阶段且本地测试服务器收不到请求；`none` 模式立即完成（证明手动代理被使用）。系统/PAC 模式未做端到端流量验证。 |
| 手动代理字段：地址 / 用户名 / 密码 / HTTP / HTTPS | `proxy.url` / `proxy.user` / `proxy.password` / `proxy.http` / `proxy.https` | `""` / `""` / `""` / `true` / `true` | 🟡 部分有效 | 地址输入可编辑并参与 `engine_proxy`；用户名/密码/类型勾选未逐项做服务端验证，按代码透传 `Proxy::Manual`。 |
| 自动配置脚本 | `proxy.script` | `""` | ⛔ 未完成实际验证 | 代码在 PAC 模式读取并交给 helper/引擎；本轮未提供真实 PAC 脚本验证。 |
| 服务器/站点用户名和密码 + 新建 | `site_logins` | `[]` | ✅ 实际有效 | 本地 401 Basic Auth 接口：无登录返回 401 Error；添加 `site=127.0.0.1, user=user, password=pass` 后返回 Complete，服务器看到 `Authorization: Basic dXNlcjpwYXNz`。注意 `site=127.0.0.1:8777` 带端口不匹配（按主机匹配）。 |
| 视频网站 Cookie（关 / 各浏览器 / 从文件） | `video_cookies` / `video_cookies_profile` / `video_cookies_file` | `""` / `""` / `""` | ⛔ 未完成实际验证 | 设置值写入并供 yt-dlp 读取（代码核对）；本轮无 yt-dlp 真实视频站点下载验证，原生 cookie 文件选择器未测。 |
| Debrid 服务账户（服务选择 / 密钥 / 检查添加 / 浏览器登录） | `debrid_accounts` | `[]` | ⛔ 未完成实际验证 | 服务胶囊可切换、输入框可写；检查并添加和浏览器登录依赖外网 Debrid API 与真实账号，未端到端验证。 |

## 种子

| 选项 | 字段 | 默认值 | 实际效果 | 测试方式与备注 |
| --- | --- | --- | --- | --- |
| 下载完成后继续做种 | `torrent_keep_sharing` | `true`（并同步 `torrent_share_asked=false`） | ⛔ 未完成实际验证 | 已确认 toggle 写入且 `torrent.rs` 读取 `keep_sharing`/`apply_sharing`；本轮没有真实 BT 任务做种验证。 |
| 按流量计费连接暂停做种 | `torrent_metered_pause` | `true` | ⛔ 未完成实际验证 | 代码 `torrent.rs` 配置与 `metered_pause` 逻辑存在；未构造计费网络/真实 BT 场景。 |
| 分享率停止（开关 + 值） | `torrent_stop_ratio_on` / `torrent_stop_ratio` | `true` / `100` | ⛔ 未完成实际验证 | 值进入 `torrent.rs` 的 share limit 配置（代码核对）；无真实 BT 分享验证。 |
| 做种时长停止（开关 + 分钟） | `torrent_stop_minutes_on` / `torrent_stop_minutes` | `false` / `60` | ⛔ 未完成实际验证 | 同上，传入 `torrent.rs` 停止条件；未做 BT 实测。 |
| 其他做种者数量停止（开关 + 数量） | `torrent_stop_seeds_on` / `torrent_stop_seeds` | `false` / `2` | ⛔ 未完成实际验证 | 同上。 |
| 没有运行中的种子时停止种子引擎 | `torrent_stop_idle` | `true` | ⛔ 未完成实际验证 | 代码 `stop_if_idle`/`stop_idle` 存在；未观察真实引擎释放端口/DHT。 |
| 限制上传速度（开关 + KB/s） | `torrent_upload_on` / `torrent_upload_kb` | `false` / `100` | ⛔ 未完成实际验证 | 有 `torrent_upload_limit` 与非零读取；未做 BT 上传限速实测。 |
| 最多使用一半上传速度（自动测速） | `torrent_upload_auto` / `torrent_upload_measured` | `true` / `[]` | ⛔ 未完成实际验证 | 测速说明与设置路径存在；未进行 30 秒真实测速。 |
| 接受传入连接（开关 + 端口） | `torrent_incoming` / `torrent_port` | `true` / `0` | ⛔ 未完成实际验证 | 端口值传入 `torrent.rs` listen 配置；未建立真实 BT 任务检查监听端口。 |
| UPnP / uTP / DHT / LSD / SOCKS5 代理 | `torrent_upnp` / `torrent_utp` / `torrent_dht` / `torrent_lsd` / `torrent_proxy` | `true` / `true` / `true` / `true` / `false` | ⛔ 未完成实际验证 | 各字段均在 `torrent.rs::config` 读取并更新会话（代码核对）；未做真实 P2P 网络验证。 |
| 加密：优先 / 要求 / 关闭 | `torrent_encryption` | `"prefer"` | ⛔ 未完成实际验证 | 值传入 `cfg.encryption`/`set_encryption`；无真实握手观测。 |
| 使用 MDM 打开磁力链接和 .torrent | `torrent_associations` | `false` | ⛔ 受限/未验证 | debug 可执行文件点击后在页面显示红色 `not running from an app bundle`，不写设置；需打包 `.app` 后验证 LaunchServices 关联。 |
| 将磁力链接交由其他程序处理 | `torrent_no_magnets` | `false` | ⛔ 未完成实际验证 | 写入 `CaptureRules::takes_magnets` 逻辑；无真实浏览器扩展/关联验证。 |
| 监视文件夹路径 + 浏览 | `torrent_watch_dir` | `""` | ✅ 实际有效 | 将测试 `.torrent` 放进监视目录后约 5–7 秒，主窗口自动弹出新建任务对话框并填入该 `.torrent` 路径；`浏览` 原生选择器未测。 |
| 不询问直接添加监视文件夹种子 | `torrent_watch_quiet` | `false` | ⛔ 未完成实际验证 | 代码分支存在（不走 Add sheet 直接解析添加）；本轮只验证了 `false` 分支，未验证 `true` 的静默添加结果。 |
| 阻止此列表中的地址 | `torrent_blocklist` | `""` | ⛔ 未完成实际验证 | 字段传入 `torrent.rs::blocklist_file` 转换逻辑；未启动真实 BT 会话验证屏蔽文件生效。 |
| 自定义 Tracker | `torrent_extra_trackers` | `[]` | ⛔ 未完成实际验证 | 数组传入 `with_extra_trackers` 与会话更新逻辑；未验证真实 tracker announce。 |
| 已封禁的用户 | `torrent_banned` | `[]` | ⛔ 未完成实际验证 | 对话框可打开、截图可见、数组写入设置；未验证真实 BT 会话封禁节点。 |

## 浏览器与工具

| 选项 | 字段 | 默认值 | 实际效果 | 测试方式与备注 |
| --- | --- | --- | --- | --- |
| 允许浏览器扩展接管下载 | `advanced_integration` | `true` | ⛔ 未完成实际验证 | 写入 `CaptureRules.advanced_integration`，nmhost 会据此拒绝/接受；本轮没有真实浏览器扩展验证。 |
| 从以下浏览器捕获下载（12 个复选框） | `browsers` | 12 个均 `true` | ⛔ 未完成实际验证 | 设置保存进 `downloads.json.settings.browsers`（`CaptureRules::capture_off` 读取）；无真实浏览器扩展验证。 |
| 浏览器添加任务前显示新建任务界面 | `show_start_dialog` | `true` | ⛔ 未完成实际验证 | 代码在 `automation.rs::add_waits_for_sheet` 根据浏览器来源命令判断；未用真实浏览器扩展/浏览器 handoff 命令验证。 |
| 自定义按键… | 无（`open_keys_dialog`） | — | ⛔ 未完成实际验证 | 点击按钮可打开设置窗口内“按键”对话框（截图已确认）；弹窗内“同时下载浏览器会打开的文件”复选框对应的 `capture_opened` 行为未用真实浏览器验证。 |
| 自定义浏览器下载面板… | `video_panel` / `video_panel_compact` / `video_panel_full` / `video_panel_scale` / `video_panel_sites` | `true` / `false` / `false` / `100` / `""` | ⛔ 未完成实际验证 | 点击“编辑…”可打开面板编辑对话框（已截图确认）；面板在浏览器中的真实显示未验证。 |
| 测试浏览器集成… | 无（`open_browser_test`） | — | ⛔ 未完成实际验证 | 点击可打开设置窗口内测试对话框（已截图确认）；本机浏览器扩展注册结果未端到端验证。 |
| 帮助程序：yt-dlp / ffmpeg / Node.js / gallery-dl | 无（运行环境状态） | 本机：yt-dlp/ffmpeg 未安装；Node.js 使用 Deno 2.9.8；gallery-dl 使用 `/opt/homebrew/bin/gallery-dl` | ⛔ 未完成实际验证 | 状态文案显示正常；安装/下载与替换程序涉及外部网络和修改用户环境，未执行。 |
| 导出到文件… | 无（原生保存对话框） | — | ⛔ 未完成实际验证 | 需要原生保存对话框，本轮未自动操作。 |
| 复制为文本 | 无（剪贴板） | — | ✅ 实际有效 | 点击后剪贴板得到 6,628 字节 JSON（含 `mdm_settings`、`mdm_version`、`settings`）。 |
| 从文件导入… | 无（原生打开对话框） | — | ⛔ 未完成实际验证 | 原生文件选择器未自动操作。 |
| 粘贴文本 | 无（导入审阅） | — | ✅ 实际有效 | 复制文本后点击“粘贴文本”，出现 toast“导入设置 · 此处的设置已相同。”；解析/比较流程生效。 |
| 自动化 API：允许本机程序控制下载 | `automation_api` | `false` | ✅ 实际有效 | `false` 时 CLI `status --json` 返回 `api-off` 错误；`true` 时返回下载状态 JSON。 |
| 远程控制：允许本地网络控制 | `remote_on` | `false` | ✅ 实际有效 | 开启后 `lsof` 看到实际监听局域网地址端口（默认 8463）；UI 显示已开启、`https://<ip>:8463/` 与证书 SHA-256。 |
| 远程端口 / 监听地址 | `remote_port` / `remote_listen` | `8463` / `""`（所有本地地址） | ✅ 实际有效 | 自定义 `remote_port=8477`、`remote_listen=127.0.0.1` 启动后，`lsof` 实际监听 `127.0.0.1:8477`；默认值绑定到局域网 IP。 |
| 远程状态 / 地址 / 证书 | 只读运行状态 | — | ✅ 实际有效 | 开关切换后状态从关闭变为已开启，地址与证书指纹即时变化。 |
| 已配对设备 / 发送到设备 | `remote_devices` 等 | `[]` | ⛔ 未完成实际验证 | 需要第二台设备配对；本轮未配对设备/未发送。 |
| aria2 RPC 服务开关 / 端口 / 密钥令牌 / 新建密钥 | `aria2_on` / `aria2_port` / `aria2_token` | `false` / `6800` / `""` | ✅ 实际有效 | 开启后无密钥显示“请先设置密钥”；点“新建密钥”生成 32 位 token 并监听 6800；`curl` 调 `aria2.getVersion` 返回 `Mister Download Manager 0.6.1`。 |
| aria2 局域网监听 / 允许网页调用 | `aria2_network` / `aria2_pages` | `false` / `false` | 🟡 部分有效 | `aria2_network=true` 后 `lsof` 看到 127.0.0.1 与两个局域网 IP 都监听 6800；`aria2_pages` 只验证设置写入，未做跨域网页请求。 |
| aria2 地址 / 状态 | 只读运行状态 | — | ✅ 实际有效 | 无密钥时提示；设置密钥后监听建立、RPC 可访问，页面地址/状态更新。 |

## 已删除的选项（2026-12-23）

| 选项 | 字段 | 处理 |
| --- | --- | --- |
| 删除下载任务前确认 | `confirm_delete` | 按用户批注删除；Backspace 改为按标签决定行为（正在下载/已完成→移入回收站，回收站→弹确认） |
| 下载时长（列开关） | `show_duration` | 无实际列表实现，按用户批注删除 |
| 平均速度（列开关） | `show_avg_speed` | 无实际列表实现，按用户批注删除 |
| 自动修改为上次使用的目录 | `change_folder_on_last` | GPUI 无运行时消费者，作为不适合 GPUI 的旧设置删除 |
| 将文件创建日期设为服务器提供的日期 | `set_creation_date` | GPUI 引擎未传该选项，作为不适合 GPUI 的旧设置删除 |
| 将下载的文件标记为来自互联网 | `mark_downloads` | GPUI 无来源标记实现，作为不适合 GPUI 的旧设置删除 |
| 延长 Manifest 2 Chrome 扩展的可用期限 | `mv2_extensions` | 高级页恒禁用的 IDM 时代 Chrome 策略，无实际作用，删除 |

## 总结（2026-12-23 复测后）

- **已修复并实测**：`speed_limit`（4 MB：不限速 1.39s vs 1 MB/s 5.45s）、`only_add_to_queue`（CLI 与新建任务均 `Queued`/0 请求；Start 后完成）、`sounds[2]`/`sounds[3]`（队列开始/停止随队列状态切换，完成下载共触发 3 次伪 `afplay`）、Backspace 按标签行为（正在下载/已完成移动到回收站；回收站弹确认后删除任务和文件）、`clipboard_autostart`（文件按 `auto_types` 过滤，并支持磁力/视频/画册；普通网页链接不弹；主窗口关闭或最小化到托盘后仍弹出独立新建任务窗口并置前）、`duplicate_action=2`（哨兵文件被同名覆盖）、`add_auto_parse`（磁力链接 true 立即查节点、false 不查）。
- **文案与默认值**：`launch_on_startup` → “开机启动” / `Launch at startup`；`start_immediately` 默认 `false`，文案改为“显示‘新建任务’对话框时立即开始下载” / `Start downloading immediately while displaying "New Task" dialog`；中英文目录已同步。中文界面截图 OCR 已确认文案与选项增删。
- **已删除**：`confirm_delete`、`show_duration`、`show_avg_speed`、`change_folder_on_last`、`set_creation_date`、`mark_downloads`、`mv2_extensions`。
- **仍为部分/未端到端验证**：种子真实传输参数、浏览器扩展捕获规则、视频/yt-dlp 相关项、Debrid 外部账号、原生文件选择器、开机启动（按要求未测）；HTTP `.torrent` URL 仍按普通文件下载，未纳入磁力/本地种子解析。
- 复测使用隔离 `MDM_DATA_DIR` 与本地 HTTP 服务器（`gpui/tmp/e`、`gpui/tmp/settings-effect-test`）；测试结束后已停止测试进程和服务器，恢复 Thunder 窗口显示。
