//! The settings views: three columns (sections, page, content) and every
//! page's controls. Split out of `shell.rs` so the shell holds the window and
//! the download list, while this module owns the preferences UI.
//!
//! Methods here are `impl Shell` in another module of the same crate; they
//! read and write the same Shell fields as the ones left behind.

use crate::shell::{
    Density, ProxyToggle, Section, Shell, SiteRuleInputs,
    field, home_dir, pill, query_host_status,
};
use crate::theme::{Tokens, layout};
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::setting::{SettingField, SettingItem};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdm_core::settings::{ProxyMode, StartupView};
use mdm_core::Category;

/// Wrap one existing control block as its own SettingItem, so gpui-kit's
/// search can match (and hide) it on its own instead of showing the whole page.
fn block_item<F>(
    entity: Entity<Shell>,
    title: &'static str,
    hint: &'static str,
    keywords: Vec<&'static str>,
    render: F,
) -> SettingItem
where
    F: Fn(&Shell, &Tokens, &mut Context<Shell>) -> AnyElement + 'static,
{
    let getter = entity.clone();
    SettingItem::render(move |_options, _window, app| {
        app.update_entity(&getter, |shell, cx| {
            let t = shell.tokens();
            // Keep the original card (title + hint + border) around the control.
            // Without it the fields would float loose on the page.
            setting_group(&t, title, hint, render(shell, &t, cx)).into_any_element()
        })
    })
    .layout(gpui_kit::Axis::Vertical)
    .keywords(
        std::iter::once(title)
            .chain(std::iter::once(hint))
            .chain(keywords.into_iter()),
    )
}

/// A choice setting with gpui-kit's native Dropdown field. Values are plain
/// strings so any enum can be mapped in the get/set closures.
fn dropdown_item<F, G>(
    entity: Entity<Shell>,
    title: &'static str,
    hint: &'static str,
    keywords: Vec<&'static str>,
    options: Vec<(&'static str, &'static str)>,
    get: F,
    set: G,
) -> SettingItem
where
    F: Fn(&Shell) -> &'static str + 'static,
    G: Fn(&mut Shell, &str) + 'static,
{
    let getter = entity.clone();
    let setter = entity.clone();
    let opts: Vec<(gpui_kit::SharedString, gpui_kit::SharedString)> = options
        .into_iter()
        .map(|(label, value)| (label.into(), value.into()))
        .collect();
    SettingItem::new(
        title,
        SettingField::dropdown(
            opts,
            move |app: &App| {
                gpui_kit::SharedString::from(
                    app.read_entity(&getter, |shell, _| get(shell)).to_owned(),
                )
            },
            move |value: gpui_kit::SharedString, app: &mut App| {
                app.update_entity(&setter, |shell, cx| {
                    set(shell, &value);
                    shell.persist_settings();
                    cx.notify();
                });
            },
        ),
    )
    .description(hint)
    .keywords(
        std::iter::once(title)
            .chain(std::iter::once(hint))
            .chain(keywords.into_iter()),
    )
}

/// A bounded integer setting with gpui-kit's native NumberInput field.
fn number_item<F, G>(
    entity: Entity<Shell>,
    title: &'static str,
    hint: &'static str,
    keywords: Vec<&'static str>,
    min: f64,
    max: f64,
    get: F,
    set: G,
) -> SettingItem
where
    F: Fn(&Shell) -> f64 + 'static,
    G: Fn(&mut Shell, u32) + 'static,
{
    use gpui_kit::component::setting::NumberFieldOptions;
    let getter = entity.clone();
    let setter = entity.clone();
    SettingItem::new(
        title,
        SettingField::number_input(
            NumberFieldOptions { min, max, step: 1.0 },
            move |app: &App| app.read_entity(&getter, |shell, _| get(shell)),
            move |value: f64, app: &mut App| {
                app.update_entity(&setter, |shell, cx| {
                    set(shell, value as u32);
                    shell.persist_settings();
                    cx.notify();
                });
            },
        ),
    )
    .description(hint)
    .keywords(
        std::iter::once(title)
            .chain(std::iter::once(hint))
            .chain(keywords.into_iter()),
    )
}

/// Global speed cap as a native Dropdown, applying the new cap to live jobs.
fn speed_item(entity: Entity<Shell>) -> SettingItem {
    let getter = entity.clone();
    let setter = entity.clone();
    let labels: Vec<(gpui_kit::SharedString, gpui_kit::SharedString)> =
        mdm_core::settings::SPEED_CHOICES
            .iter()
            .map(|b| {
                let label = if *b == 0 { "不限".to_string() } else { format!("{} MB/s", b / 1_000_000) };
                (label.into(), b.to_string().into())
            })
            .collect();
    SettingItem::new(
        "全局限速",
        SettingField::dropdown(
            labels,
            move |app: &App| {
                let speed = app.read_entity(&getter, |shell, _| shell.settings.speed_limit);
                speed.to_string().into()
            },
            move |value: gpui_kit::SharedString, app: &mut App| {
                app.update_entity(&setter, |shell, cx| {
                    if let Ok(bytes) = value.parse::<u64>() {
                        shell.settings.speed_limit = bytes;
                        shell.persist_settings();
                        for task in shell.tasks.clone() {
                            if let Some(pos) = shell.jobs.iter().position(|job| job.id() == task.id) {
                                let limit = shell.limit_for(&task);
                                shell.jobs[pos].set_limit(limit);
                            }
                        }
                        cx.notify();
                    }
                });
            },
        ),
    )
    .description("整个程序的下行速度上限，对正在下载的也立即生效。")
    .keywords(["限速", "速度", "MB", "KB", "下载"])
}

/// A boolean setting with gpui-kit's native Switch field. The getter and
/// setter reach the Shell through its entity, so there is no mirror state.
fn switch_item<F, G>(
    entity: Entity<Shell>,
    title: &'static str,
    hint: &'static str,
    keywords: Vec<&'static str>,
    get: F,
    set: G,
) -> SettingItem
where
    F: Fn(&Shell) -> bool + 'static,
    G: Fn(&mut Shell, bool) + 'static,
{
    let getter = entity.clone();
    let setter = entity.clone();
    SettingItem::new(
        title,
        SettingField::switch(
            move |app: &App| app.read_entity(&getter, |shell, _| get(shell)),
            move |on: bool, app: &mut App| {
                app.update_entity(&setter, |shell, cx| {
                    set(shell, on);
                    shell.persist_settings();
                    cx.notify();
                });
            },
        ),
    )
    .description(hint)
    .keywords(
        std::iter::once(title)
            .chain(std::iter::once(hint))
            .chain(keywords.into_iter()),
    )
}

/// One Independent SettingItem per block on the General page.
fn general_items(entity: Entity<Shell>) -> Vec<SettingItem> {
    vec![
        dropdown_item(entity.clone(), "启动时显示", "打开程序后先显示哪一页。", vec!["启动页", "全部下载", "未完成", "队列"],
            vec![("全部下载", "all"), ("未完成", "unfinished"), ("下载队列", "queues")],
            |shell| match shell.settings.startup_view {
                StartupView::All => "all", StartupView::Unfinished => "unfinished", StartupView::Queues => "queues",
            },
            |shell, value| {
                shell.settings.startup_view = match value {
                    "unfinished" => StartupView::Unfinished,
                    "queues" => StartupView::Queues,
                    _ => StartupView::All,
                };
            },
        ),
        block_item(entity.clone(), "便携模式", "下载、设置随程序目录走。", vec!["data", "随身携带"], |_shell, t, _cx| {
            field(t, "当前", if mdm_core::store::portable_dir().is_some() { "便携模式".to_string() } else { "标准模式".to_string() }).into_any_element()
        }),
        block_item(entity.clone(), "浏览器捕获", "扩展下载交给本程序。", vec!["扩展", "注册", "接收", "插件"], |shell, t, cx| {
            v_flex().gap_2()
                .child(field(t, "接收", if shell.browser_ipc.is_some() { "已就绪".to_string() } else { "未启用".to_string() }))
                .child(field(t, "扩展注册", if shell.host_registered { "已注册".to_string() } else { "未注册 · 点下方按钮".to_string() }))
                .child(field(t, "已装扩展", if shell.extension_browsers.is_empty() { "未检测到".to_string() } else {
                    shell.extension_browsers.iter().map(|(name, version)| format!("{name}{}", if version.is_empty() { String::new() } else { format!(" v{version}") })).collect::<Vec<_>>().join("、")
                }))
                .child(shell.host_button(t, cx))
                .into_any_element()
        }),
        block_item(entity.clone(), "崩溃报告", "错误写进 crashes 文件夹。", vec!["crashes", "异常"], |_shell, t, _cx| {
            field(t, "最近", mdm_core::crash::latest().map(|path| path.file_name().unwrap_or_default().to_string_lossy().into_owned()).unwrap_or_else(|| "没有崩溃记录".to_string())).into_any_element()
        }),
        switch_item(entity.clone(), "记住窗口位置", "下次打开时回到上次的位置和大小。", vec!["窗口位置", "大小", "记忆"],
            |shell| shell.settings.restore_window,
            |shell, on| shell.settings.restore_window = on,
        ),
        switch_item(entity.clone(), "开机启动", "随系统启动本程序。", vec!["系统联动", "LaunchAgent", "自启动"],
            |shell| shell.settings.launch_on_startup,
            |shell, on| {
                match mdm_core::launch::set(on) {
                    Ok(message) => { shell.settings.launch_on_startup = on; shell.general_note = message; }
                    Err(why) => shell.general_note = why,
                }
            },
        ),
        switch_item(entity.clone(), "保留隐身下载", "关闭隐身窗口后仍保留其下载记录。", vec!["系统联动", "隐身", "无痕"],
            |shell| shell.settings.keep_private_downloads,
            |shell, on| shell.settings.keep_private_downloads = on,
        ),
        switch_item(entity.clone(), "删除前确认", "移入废纸篓前先询问。", vec!["系统联动", "确认", "废纸篓"],
            |shell| shell.settings.confirm_delete,
            |shell, on| shell.settings.confirm_delete = on,
        ),
        block_item(entity, "开机启动状态", "最近一次设置开机启动的结果。", vec!["系统联动", "结果"], |shell, t, _cx| {
            div().text_xs().text_color(t.text_tertiary)
                .child(if shell.general_note.is_empty() { "尚未更改开机启动设置".to_string() } else { shell.general_note.clone() })
                .into_any_element()
        }),
    ]
}

/// Independent items for the remaining simple pages.
fn simple_items(section: Section, entity: Entity<Shell>) -> Vec<SettingItem> {
    match section {
        Section::Appearance => vec![
            dropdown_item(entity.clone(), "主题", "选择界面的配色。", vec!["浅色", "深色", "外观"],
                vec![("浅色", "light"), ("深色", "dark")],
                |shell| if shell.dark { "dark" } else { "light" },
                |shell, value| shell.dark = value == "dark",
            ),
            dropdown_item(entity, "列表密度", "下载列表每行的高度。", vec!["紧凑", "舒适", "密度"],
                vec![("紧凑", "compact"), ("标准", "regular"), ("舒适", "cozy")],
                |shell| match shell.density { Density::Compact => "compact", Density::Regular => "regular", Density::Cozy => "cozy" },
                |shell, value| {
                    shell.density = match value {
                        "compact" => Density::Compact, "cozy" => Density::Cozy, _ => Density::Regular,
                    };
                },
            ),
        ],
        Section::Downloads => vec![
            number_item(entity.clone(), "同时下载数", "同时进行的下载数量，其余的排队。", vec!["并发", "数量", "排队"],
                mdm_core::settings::MIN_ACTIVE as f64, mdm_core::settings::MAX_ACTIVE as f64,
                |shell| shell.settings.active() as f64,
                |shell, value| shell.settings.max_active = value,
            ),
            speed_item(entity),
        ],
        Section::Sounds => vec![
            switch_item(entity, "下载完成时播放提示音", "一个下载完成时播放短提示音。", vec!["声音", "提示音", "音效"],
                |shell| shell.settings.sound_on_done,
                |shell, on| shell.settings.sound_on_done = on,
            ),
        ],
        Section::Archives => vec![
            switch_item(entity.clone(), "自动解压", "zip、tar 等下载完成后解压到同名文件夹。", vec!["zip", "tar", "压缩包"],
                |shell| shell.settings.auto_extract,
                |shell, on| shell.settings.auto_extract = on,
            ),
            switch_item(entity, "保留原压缩包", "解压后保留下载到的压缩包文件。", vec!["保留", "删除"],
                |shell| shell.settings.keep_archive,
                |shell, on| shell.settings.keep_archive = on,
            ),
        ],
        Section::FileTypes => vec![
            block_item(entity, "按类型分类保存", "每一类可以有自己的文件夹。", vec!["分类", "目录", "文件夹"], |shell, t, cx| {
                v_flex().gap_2().children(Category::ALL.into_iter().map(|c| shell.rule_row(t, c, cx)).collect::<Vec<_>>()).into_any_element()
            }),
        ],
        Section::SaveTo => vec![
            block_item(entity, "保存到", "新下载放进这个文件夹。", vec!["默认目录", "桌面", "文稿", "影片"], |shell, t, cx| {
                v_flex().gap_3()
                    .child(field(t, "当前", shell.settings.save_to.display().to_string()))
                    .child(h_flex().gap_1().children(
                        [("下载", "Downloads"), ("桌面", "Desktop"), ("文稿", "Documents"), ("影片", "Movies")]
                            .into_iter()
                            .map(|(label, folder)| { let target = home_dir().join(folder); let active = shell.settings.save_to == target; shell.folder_choice(t, label, target, active, cx) })
                            .collect::<Vec<_>>(),
                    ))
                    .into_any_element()
            }),
        ],
        _ => Vec::new(),
    }
}

/// Independent items for the pages with larger controls.
fn complex_items(section: Section, entity: Entity<Shell>) -> Vec<SettingItem> {
    match section {
        Section::Connection => vec![
            number_item(entity.clone(), "每个下载的连接数", "一个下载最多同时开几条连接（1–32）。", vec!["分段", "并发", "连接"],
                mdm_core::settings::MIN_CONNECTIONS as f64, mdm_core::settings::MAX_CONNECTIONS as f64,
                |shell| shell.settings.connections() as f64,
                |shell, value| shell.settings.max_connections = value,
            ),
            block_item(entity, "站点规则", "按域名覆盖连接数、UA、请求头、仿浏览器。", vec!["请求头", "仿浏览器", "User-Agent", "域名"], |shell, t, cx| {
                v_flex().gap_2()
                    .child(h_flex().gap_1()
                        .child(div().flex_1().min_w_0().text_xs().text_color(t.text_tertiary).child("站点"))
                        .child(div().w(px(48.)).text_xs().text_color(t.text_tertiary).child("连接"))
                        .child(div().flex_1().min_w_0().text_xs().text_color(t.text_tertiary).child("User-Agent"))
                        .child(div().flex_1().min_w_0().text_xs().text_color(t.text_tertiary).child("请求头"))
                        .child(div().w(px(24.))))
                    .children((0..shell.settings.site_rules.len()).map(|ix| shell.site_rule_row(t, ix, cx)).collect::<Vec<_>>())
                    .child(Button::new("site-rule-add").label("新增规则").small()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.add_site_rule(window, cx))))
                    .into_any_element()
            }),
        ],
        Section::Proxy => {
            // Setter needs to clear the proxy note on change, so build the
            // dropdown directly instead of through dropdown_item.
            let getter = entity.clone();
            let setter = entity.clone();
            let mode_item = SettingItem::new(
                "代理方式",
                SettingField::dropdown(
                    vec![
                        ("不使用代理".into(), "none".into()),
                        ("系统设置".into(), "system".into()),
                        ("手动配置".into(), "manual".into()),
                        ("自动脚本".into(), "pac".into()),
                    ],
                    move |app: &App| {
                        let m = app.read_entity(&getter, |shell, _| shell.settings.proxy.mode);
                        gpui_kit::SharedString::from(match m {
                            ProxyMode::None => "none", ProxyMode::System => "system",
                            ProxyMode::Manual => "manual", ProxyMode::Pac => "pac",
                        })
                    },
                    move |value: gpui_kit::SharedString, app: &mut App| {
                        app.update_entity(&setter, |shell, cx| {
                            shell.settings.proxy.mode = match value.as_ref() {
                                "system" => ProxyMode::System, "manual" => ProxyMode::Manual,
                                "pac" => ProxyMode::Pac, _ => ProxyMode::None,
                            };
                            shell.persist_settings();
                            cx.notify();
                        });
                    },
                ),
            )
            .description("新下载从这里走网络；已经开始的保持原样。")
            .keywords(["代理", "Socks", "PAC", "系统代理"]);
            let note_item = block_item(entity.clone(), "代理状态", "当前代理配置是否可用。", vec!["代理", "状态"], |shell, t, _cx| {
                let ready = shell.settings.proxy.ready();
                let note = match shell.settings.proxy.mode {
                    ProxyMode::None => "直接连接，不经过代理。",
                    ProxyMode::System => "沿用系统网络设置里的代理。",
                    ProxyMode::Manual if ready => "地址可用，新下载会走这个代理。",
                    ProxyMode::Manual => "请填写带端口的地址，并至少勾选一种协议。",
                    ProxyMode::Pac if ready => "脚本已就绪，按地址决定走哪个代理。",
                    ProxyMode::Pac => "脚本需要包含 FindProxyForURL 函数。",
                };
                div().text_xs().text_color(if ready { t.text_tertiary } else { t.danger }).child(note).into_any_element()
            });
            let manual_item = block_item(entity.clone(), "手动配置", "地址写成 http://主机:端口。", vec!["地址", "用户名", "密码", "HTTP", "Socks"], |shell, t, cx| {
                if shell.settings.proxy.mode != ProxyMode::Manual {
                    return div().into_any_element();
                }
                v_flex().gap_3()
                    .child(shell.proxy_input(t, "地址", &shell.proxy_url))
                    .child(shell.proxy_input(t, "用户名", &shell.proxy_user))
                    .child(shell.proxy_input(t, "密码", &shell.proxy_password))
                    .child(h_flex().gap_2().items_center()
                        .child(div().w(px(64.)).flex_shrink_0().text_xs().text_color(t.text_tertiary).child("用于"))
                        .child(Button::new("proxy-http").label("HTTP")
                            .when(shell.settings.proxy.http, |b| b.primary()).when(!shell.settings.proxy.http, |b| b.ghost())
                            .on_click(cx.listener(|this, _, _, cx| { this.settings.proxy.http = !this.settings.proxy.http; this.persist_settings(); cx.notify(); })))
                        .child(Button::new("proxy-https").label("HTTPS")
                            .when(shell.settings.proxy.https, |b| b.primary()).when(!shell.settings.proxy.https, |b| b.ghost())
                            .on_click(cx.listener(|this, _, _, cx| { this.settings.proxy.https = !this.settings.proxy.https; this.persist_settings(); cx.notify(); }))))
                    .into_any_element()
            });
            let pac_item = block_item(entity, "自动配置脚本", "粘贴 PAC 脚本内容。", vec!["PAC", "脚本", "FindProxyForURL"], |shell, t, _cx| {
                if shell.settings.proxy.mode != ProxyMode::Pac {
                    return div().into_any_element();
                }
                v_flex().gap_3().child(shell.proxy_input(t, "脚本", &shell.proxy_script)).into_any_element()
            });
            vec![mode_item, note_item, manual_item, pac_item]
        }
        Section::Helpers => vec![
            block_item(entity.clone(), "yt-dlp", "解析视频站点、列出画质。", vec!["视频", "画质", "安装"], |shell, t, cx| {
                shell.helper_group(t, mdm_core::helpers::HelperKind::YtDlp, "解析视频站点、列出画质并下载视频。", cx).into_any_element()
            }),
            block_item(entity, "ffmpeg", "合并视频与声音、转换格式。", vec!["合并", "转换"], |shell, t, cx| {
                shell.helper_group(t, mdm_core::helpers::HelperKind::Ffmpeg, "合并视频与声音、转换格式；也可直接使用系统安装的版本。", cx).into_any_element()
            }),
        ],
        _ => Vec::new(),
    }
}

/// Search words for one section. gpui-kit searches only a SettingItem's
/// title, description and keywords. Since each section's view is one custom
/// item, list every block it holds here so a search for a block's name still
/// finds its page.
fn section_keywords(section: Section) -> Vec<&'static str> {
    match section {
        Section::General => vec![
            "启动时", "启动页", "便携模式", "浏览器捕获", "注册", "扩展", "崩溃报告", "窗口位置", "系统联动", "开机启动", "隐身", "删除确认", "通用",
        ],
        Section::Appearance => vec!["主题", "浅色", "深色", "密度", "外观", "紧凑", "舒适"],
        Section::FileTypes => vec!["文件类型", "按类型分类保存", "分类", "目录", "文件夹"],
        Section::SaveTo => vec!["保存到", "保存位置", "默认目录", "下载", "桌面", "文稿", "影片"],
        Section::Downloads => vec!["同时下载", "并发", "限速", "速度", "下载数量"],
        Section::Connection => vec!["连接数", "分段", "站点规则", "请求头", "仿浏览器", "User-Agent"],
        Section::Proxy => vec!["代理", "Socks", "手动配置", "自动配置脚本", "PAC", "地址", "用户名", "密码"],
        Section::Logins => vec!["站点登录", "用户名", "密码", "站点"],
        Section::Accounts => vec!["账户", "Debrid", "登录"],
        Section::Sounds => vec!["下载完成时", "声音", "提示音", "音效"],
        Section::Regional => vec!["区域", "日期", "时间", "12小时", "24小时", "语言"],
        Section::Archives => vec!["自动解压", "原压缩包", "压缩包", "解压", "7z", "RAR"],
        Section::Helpers => vec!["工具", "yt-dlp", "ffmpeg", "视频", "画质", "安装"],
        Section::Remote => vec!["远程控制", "远程", "配对", "端口", "手机"],
    }
}

impl Shell {
    /// The settings window: gpui-kit's Settings component supplies the
    /// section sidebar, search and group framing. Each Section is one page;
    /// its existing view is rendered through the Shell entity so every button
    /// and field keeps its listener.
    pub(crate) fn settings(
        &self,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        use gpui_kit::component::setting::{
            SettingGroup, SettingPage, Settings, SelectIndex,
        };
        let shell = cx.entity();
        let selected = Section::ALL.iter().position(|s| *s == section).unwrap_or(0);
        let pages = Section::ALL.into_iter().map(|which| {
            let entity = shell.clone();
            if which == Section::Sounds {
                let getter = entity.clone();
                let setter = entity.clone();
                return SettingPage::new(which.label()).group(
                    SettingGroup::new().title("下载完成时").item(
                        SettingItem::new(
                            "播放提示音",
                            SettingField::switch(
                                move |app: &App| {
                                    app.read_entity(&getter, |shell, _| {
                                        shell.settings.sound_on_done
                                    })
                                },
                                move |on: bool, app: &mut App| {
                                    app.update_entity(&setter, |shell, cx| {
                                        shell.settings.sound_on_done = on;
                                        shell.persist_settings();
                                        cx.notify();
                                    });
                                },
                            ),
                        )
                        .description("一个下载完成时播放提示音。"),
                    ),
                );
            }
            let items = if which == Section::General {
                general_items(entity.clone())
            } else {
                let mut all = simple_items(which, entity.clone());
                all.extend(complex_items(which, entity.clone()));
                all
            };
            if !items.is_empty() {
                return SettingPage::new(which.label()).groups(
                    items.into_iter().map(|item| SettingGroup::new().item(item)),
                );
            }
            let fallback_entity = entity.clone();
            SettingPage::new(which.label())
                .group(SettingGroup::new().item(
                    SettingItem::render(move |_options, _window, app| {
                        app.update_entity(&fallback_entity, |shell, cx| {
                            let t = shell.tokens();
                            shell.page(&t, which, cx).into_any_element()
                        })
                    },
                    )
                    .keywords(
                        std::iter::once(which.label())
                            .chain(section_keywords(which).into_iter())
                            .collect::<Vec<_>>(),
                    ),
                ))
        });
        let settings = Settings::new("mdm-settings")
            .pages(pages)
            .default_selected_index(SelectIndex {
                page_ix: selected,
                group_ix: None,
            });
        gpui_kit::RenderOnce::render(settings, window, cx)
    }


    fn page(&self, t: &Tokens, section: Section, cx: &mut Context<Self>) -> AnyElement {
        match section {
            Section::General => v_flex()
                .gap_4()
                .child(setting_group(
                    t,
                    "启动时",
                    "打开程序后先显示哪一页。",
                    h_flex().gap_1().children(
                        [
                            (StartupView::All, "全部下载"),
                            (StartupView::Unfinished, "未完成"),
                            (StartupView::Queues, "下载队列"),
                        ]
                        .into_iter()
                        .map(|(view, label)| self.startup_choice(t, view, label, cx))
                        .collect::<Vec<_>>(),
                    ),
                ))
                .child(setting_group(
                    t,
                    "便携模式",
                    if mdm_core::store::portable_dir().is_some() {
                        "已启用：下载列表、设置与队列都保存在程序旁的 data 文件夹。"
                    } else {
                        "在程序所在文件夹建一个名为 data 的目录，重启后即可随身携带下载记录。"
                    },
                    field(
                        t,
                        "当前",
                        if mdm_core::store::portable_dir().is_some() {
                            "便携模式".to_string()
                        } else {
                            "标准模式".to_string()
                        },
                    ),
                ))
                .child(setting_group(
                    t,
                    "浏览器捕获",
                    "安装我们自己的浏览器扩展并注册本机服务后，网页里的下载与视频会交给本程序。",
                    v_flex()
                        .gap_2()
                        .child(field(
                            t,
                            "接收",
                            if self.browser_ipc.is_some() {
                                "已就绪".to_string()
                            } else {
                                "未启用".to_string()
                            },
                        ))
                        .child(field(
                            t,
                            "扩展注册",
                            if self.host_registered {
                                "已注册".to_string()
                            } else {
                                "未注册 · 点下方按钮".to_string()
                            },
                        ))
                        .child(field(
                            t,
                            "已装扩展",
                            if self.extension_browsers.is_empty() {
                                "未检测到".to_string()
                            } else {
                                self.extension_browsers
                                    .iter()
                                    .map(|(name, version)| {
                                        format!("{name}{}", if version.is_empty() {
                                            String::new()
                                        } else {
                                            format!(" v{version}")
                                        })
                                    })
                                    .collect::<Vec<_>>()
                                    .join("、")
                            },
                        ))
                        .child(self.host_button(t, cx)),
                ))
                .child(setting_group(
                    t,
                    "崩溃报告",
                    "程序意外退出时把错误写进 crashes 文件夹。",
                    field(
                        t,
                        "最近",
                        mdm_core::crash::latest()
                            .map(|path| {
                                path.file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned()
                            })
                            .unwrap_or_else(|| "没有崩溃记录".to_string()),
                    ),
                ))
                .child(setting_group(
                    t,
                    "窗口位置",
                    "下次打开时回到上次离开的位置和大小。",
                    h_flex()
                        .gap_1()
                        .child(self.on_off_choice(
                            t,
                            "restore-window",
                            true,
                            self.settings.restore_window,
                            cx,
                            |this, on| this.settings.restore_window = on,
                        ))
                        .child(self.on_off_choice(
                            t,
                            "restore-window",
                            false,
                            self.settings.restore_window,
                            cx,
                            |this, on| this.settings.restore_window = on,
                        )),
                ))
                .child(setting_group(
                    t,
                    "系统联动",
                    "开机启动写入用户 LaunchAgent；隐身下载的清空方式；删除前的确认。",
                    v_flex()
                        .gap_2()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(div().w(px(96.)).text_xs().text_color(t.text_secondary).child("开机启动"))
                                .child(self.on_off_choice(
                                    t,
                                    "launch-startup",
                                    true,
                                    self.settings.launch_on_startup,
                                    cx,
                                    |this, on| {
                                        match mdm_core::launch::set(on) {
                                            Ok(message) => {
                                                this.settings.launch_on_startup = on;
                                                this.general_note = message;
                                            }
                                            Err(why) => this.general_note = why,
                                        }
                                    },
                                ))
                                .child(self.on_off_choice(
                                    t,
                                    "launch-startup",
                                    false,
                                    self.settings.launch_on_startup,
                                    cx,
                                    |this, on| {
                                        match mdm_core::launch::set(on) {
                                            Ok(message) => {
                                                this.settings.launch_on_startup = on;
                                                this.general_note = message;
                                            }
                                            Err(why) => this.general_note = why,
                                        }
                                    },
                                )),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(div().w(px(96.)).text_xs().text_color(t.text_secondary).child("保留隐身下载"))
                                .child(self.on_off_choice(
                                    t,
                                    "keep-private",
                                    true,
                                    self.settings.keep_private_downloads,
                                    cx,
                                    |this, on| this.settings.keep_private_downloads = on,
                                ))
                                .child(self.on_off_choice(
                                    t,
                                    "keep-private",
                                    false,
                                    self.settings.keep_private_downloads,
                                    cx,
                                    |this, on| this.settings.keep_private_downloads = on,
                                )),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(div().w(px(96.)).text_xs().text_color(t.text_secondary).child("删除前确认"))
                                .child(self.on_off_choice(
                                    t,
                                    "confirm-delete",
                                    true,
                                    self.settings.confirm_delete,
                                    cx,
                                    |this, on| this.settings.confirm_delete = on,
                                ))
                                .child(self.on_off_choice(
                                    t,
                                    "confirm-delete",
                                    false,
                                    self.settings.confirm_delete,
                                    cx,
                                    |this, on| this.settings.confirm_delete = on,
                                )),
                        )
                        .when(!self.general_note.is_empty(), |this| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(t.text_tertiary)
                                    .child(self.general_note.clone()),
                            )
                        }),
                ))
                .into_any_element(),
            Section::Appearance => v_flex()
                .gap_4()
                .child(setting_group(
                    t,
                    "主题",
                    "跟随系统，或固定其一。",
                    h_flex()
                        .gap_1()
                        .child(self.theme_choice(t, "浅色", false, cx))
                        .child(self.theme_choice(t, "深色", true, cx))
                        .child(pill(t, "跟随系统", false)),
                ))
                .child(setting_group(
                    t,
                    "密度",
                    "列表每行的高度。",
                    h_flex().gap_1().children(
                        Density::ALL
                            .into_iter()
                            .map(|d| self.density_choice(t, d, cx))
                            .collect::<Vec<_>>(),
                    ),
                ))
                .into_any_element(),
            Section::FileTypes => v_flex()
                .gap_4()
                .child(setting_group(
                    t,
                    "按类型分类保存",
                    "每一类可以有自己的文件夹；「默认」表示跟随保存位置。",
                    v_flex().gap_2().children(
                        Category::ALL
                            .into_iter()
                            .map(|category| self.rule_row(t, category, cx))
                            .collect::<Vec<_>>(),
                    ),
                ))
                .into_any_element(),
            Section::SaveTo => v_flex()
                .gap_4()
                .child(setting_group(
                    t,
                    "保存到",
                    "新下载放进这个文件夹。",
                    v_flex()
                        .gap_3()
                        .child(field(
                            t,
                            "当前",
                            self.settings.save_to.display().to_string(),
                        ))
                        .child(
                            h_flex()
                                .gap_1()
                                .children(
                                    [("下载", "Downloads"), ("桌面", "Desktop"), ("文稿", "Documents"), ("影片", "Movies")]
                                        .into_iter()
                                        .map(|(label, folder)| {
                                            let target = home_dir().join(folder);
                                            let active = self.settings.save_to == target;
                                            self.folder_choice(t, label, target, active, cx)
                                        })
                                        .collect::<Vec<_>>(),
                                ),
                        ),
                ))
                .into_any_element(),
            Section::Downloads => v_flex()
                .gap_4()
                .child(setting_group(
                    t,
                    "同时下载",
                    "同时进行的下载数量，其余的在列表里排队。",
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(self.active_step(t, "−", -1, cx))
                        .child(
                            div()
                                .w(px(36.))
                                .flex()
                                .justify_center()
                                .text_size(px(15.))
                                .font_semibold()
                                .child(self.settings.active().to_string()),
                        )
                        .child(self.active_step(t, "＋", 1, cx)),
                ))
                .child(setting_group(
                    t,
                    "限速",
                    "整个程序的下行速度上限，对正在下载的也立即生效。",
                    h_flex().gap_1().children(
                        mdm_core::settings::SPEED_CHOICES
                            .into_iter()
                            .map(|bytes| self.speed_choice(t, bytes, cx))
                            .collect::<Vec<_>>(),
                    ),
                ))
                .into_any_element(),
            Section::Sounds => v_flex()
                .gap_4()
                .child(setting_group(
                    t,
                    "下载完成时",
                    "一个下载完成时播放提示音。",
                    h_flex()
                        .gap_1()
                        .child(self.sound_choice(t, true, cx))
                        .child(self.sound_choice(t, false, cx)),
                ))
                .into_any_element(),
            Section::Archives => v_flex()
                .gap_4()
                .child(setting_group(
                    t,
                    "自动解压",
                    "zip、tar、tar.gz 等下载完成后解压到同名文件夹。",
                    h_flex()
                        .gap_1()
                        .child(self.on_off_choice(
                            t,
                            "auto-extract",
                            true,
                            self.settings.auto_extract,
                            cx,
                            |this, on| this.settings.auto_extract = on,
                        ))
                        .child(self.on_off_choice(
                            t,
                            "auto-extract",
                            false,
                            self.settings.auto_extract,
                            cx,
                            |this, on| this.settings.auto_extract = on,
                        )),
                ))
                .child(setting_group(
                    t,
                    "原压缩包",
                    "解压后是否保留下载的压缩包。",
                    h_flex()
                        .gap_1()
                        .child(self.on_off_choice(
                            t,
                            "keep-archive",
                            true,
                            self.settings.keep_archive,
                            cx,
                            |this, on| this.settings.keep_archive = on,
                        ))
                        .child(self.on_off_choice(
                            t,
                            "keep-archive",
                            false,
                            self.settings.keep_archive,
                            cx,
                            |this, on| this.settings.keep_archive = on,
                        )),
                ))
                .into_any_element(),
            Section::Helpers => v_flex()
                .gap_4()
                .child(self.helper_group(
                    t,
                    mdm_core::helpers::HelperKind::YtDlp,
                    "解析视频站点、列出画质并下载视频。",
                    cx,
                ))
                .child(self.helper_group(
                    t,
                    mdm_core::helpers::HelperKind::Ffmpeg,
                    "合并视频与声音、转换格式；也可直接使用系统安装的版本。",
                    cx,
                ))
                .child(
                    div()
                        .text_xs()
                        .text_color(t.text_tertiary)
                        .child(self.helper_status.clone()),
                )
                .into_any_element(),
            Section::Proxy => {
                let mut page = v_flex().gap_4().child(setting_group(
                    t,
                    "代理方式",
                    "新下载从这里走网络；已经开始的保持原样。",
                    v_flex()
                        .gap_2()
                        .child(h_flex().gap_1().children(
                            [
                                (ProxyMode::None, "不使用代理"),
                                (ProxyMode::System, "系统设置"),
                                (ProxyMode::Manual, "手动配置"),
                                (ProxyMode::Pac, "自动脚本"),
                            ]
                            .into_iter()
                            .map(|(mode, label)| self.proxy_mode(t, mode, label, cx))
                            .collect::<Vec<_>>(),
                        ))
                        .child({
                            let ready = self.settings.proxy.ready();
                            let note = match self.settings.proxy.mode {
                                ProxyMode::None => "直接连接，不经过代理。",
                                ProxyMode::System => "沿用系统网络设置里的代理。",
                                ProxyMode::Manual if ready => "地址可用，新下载会走这个代理。",
                                ProxyMode::Manual => "请填写带端口的地址，并至少勾选一种协议。",
                                ProxyMode::Pac if ready => "脚本已就绪，按地址决定走哪个代理。",
                                ProxyMode::Pac => "脚本需要包含 FindProxyForURL 函数。",
                            };
                            div()
                                .text_xs()
                                .text_color(if ready { t.text_tertiary } else { t.danger })
                                .child(note)
                        }),
                ));
                if self.settings.proxy.mode == ProxyMode::Manual {
                    page = page.child(setting_group(
                        t,
                        "手动配置",
                        "地址写成 http://主机:端口 或 socks5h://主机:端口。",
                        v_flex()
                            .gap_3()
                            .child(self.proxy_input(t, "地址", &self.proxy_url))
                            .child(self.proxy_input(t, "用户名", &self.proxy_user))
                            .child(self.proxy_input(t, "密码", &self.proxy_password))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        div()
                                            .w(px(64.))
                                            .flex_shrink_0()
                                            .text_xs()
                                            .text_color(t.text_tertiary)
                                            .child("用于"),
                                    )
                                    .child(self.proxy_toggle(t, ProxyToggle::Http, cx))
                                    .child(self.proxy_toggle(t, ProxyToggle::Https, cx)),
                            ),
                    ));
                }
                if self.settings.proxy.mode == ProxyMode::Pac {
                    page = page.child(setting_group(
                        t,
                        "自动配置脚本",
                        "粘贴 PAC 脚本内容，由它按地址决定走哪个代理。",
                        v_flex().gap_3().child(self.proxy_input(t, "脚本", &self.proxy_script)),
                    ));
                }
                page.into_any_element()
            }
            Section::Connection => v_flex()
                .gap_4()
                .child(setting_group(
                    t,
                    "连接数",
                    "一个下载最多同时开几条连接（1–32）。",
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(self.step_button(t, "−", -1, cx))
                        .child(
                            div()
                                .w(px(36.))
                                .flex()
                                .justify_center()
                                .text_size(px(15.))
                                .font_semibold()
                                .child(self.settings.connections().to_string()),
                        )
                        .child(self.step_button(t, "＋", 1, cx)),
                ))
                .child(setting_group(
                    t,
                    "站点规则",
                    "直接编辑表格；站点可用域名或 *.example.com，先列出的规则优先。",
                    v_flex()
                        .gap_2()
                        .child(
                            h_flex()
                                .gap_1()
                                .child(div().flex_1().min_w_0().text_xs().text_color(t.text_tertiary).child("站点"))
                                .child(div().w(px(48.)).text_xs().text_color(t.text_tertiary).child("连接"))
                                .child(div().flex_1().min_w_0().text_xs().text_color(t.text_tertiary).child("User-Agent"))
                                .child(div().flex_1().min_w_0().text_xs().text_color(t.text_tertiary).child("请求头（每行 Name: value）"))
                                .child(div().w(px(24.))),
                        )
                        .children(
                            (0..self.settings.site_rules.len())
                                .map(|ix| self.site_rule_row(t, ix, cx))
                                .collect::<Vec<_>>(),
                        )
                        .child(
                            Button::new("site-rule-add")
                                .label("新增规则")
                                .small()
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.add_site_rule(window, cx);
                                })),
                        ),
                ))
                .into_any_element(),
            _ => v_flex()
                .gap_4()
                .child(setting_group(
                    t,
                    section.label(),
                    "这一页的选项在 M3 迁入。",
                    div().child(""),
                ))
                .into_any_element(),
        }
    }

    fn rule_row(&self, t: &Tokens, category: Category, cx: &mut Context<Self>) -> AnyElement {
        let current = self
            .settings
            .rules
            .iter()
            .find(|rule| rule.category == category)
            .map(|rule| rule.dir.clone());

        let mut chips: Vec<AnyElement> = Vec::new();
        chips.push(self.rule_chip(t, category, None, cx));

        let home = home_dir();
        for (label, folder) in [
            ("下载", "Downloads"),
            ("桌面", "Desktop"),
            ("文稿", "Documents"),
            ("影片", "Movies"),
        ] {
            let target = home.join(folder);
            let active = current.as_ref() == Some(&target);
            chips.push(self.rule_chip_active(t, category, Some(target), label, active, cx));
        }

        h_flex()
            .gap_2()
            .items_center()
            .child(
                div()
                    .w(px(64.))
                    .flex_shrink_0()
                    .text_color(t.text_secondary)
                    .child(category.label()),
            )
            .child(h_flex().gap_1().children(chips))
            .into_any_element()
    }

    fn rule_chip(
        &self,
        t: &Tokens,
        category: Category,
        target: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self
            .settings
            .rules
            .iter()
            .all(|rule| rule.category != category);
        self.rule_chip_active(t, category, target, "默认", active, cx)
    }

    fn rule_chip_active(
        &self,
        t: &Tokens,
        category: Category,
        target: Option<std::path::PathBuf>,
        label: &'static str,
        active: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .px_3()
            .h(px(26.))
            .flex()
            .items_center()
            .rounded(layout::RADIUS_MD)
            .border_1()
            .when(active, |this| {
                this.border_color(t.accent)
                    .bg(t.accent_soft)
                    .text_color(t.accent)
            })
            .when(!active, |this| {
                this.border_color(t.border).text_color(t.text_secondary)
            })
            .id(ElementId::Name(
                format!("rule-{}-{label}", category.label()).into(),
            ))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.settings.set_rule(category, target.clone());
                this.persist_settings();
                cx.notify();
            }))
            .child(label)
            .into_any_element()
    }

    fn startup_choice(
        &self,
        t: &Tokens,
        view: StartupView,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.settings.startup_view == view;
        div()
            .px_3()
            .h(px(26.))
            .flex()
            .items_center()
            .rounded(layout::RADIUS_MD)
            .border_1()
            .when(active, |this| {
                this.border_color(t.accent)
                    .bg(t.accent_soft)
                    .text_color(t.accent)
            })
            .when(!active, |this| {
                this.border_color(t.border).text_color(t.text_secondary)
            })
            .id(ElementId::Name(format!("startup-{label}").into()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.settings.startup_view = view;
                this.persist_settings();
                cx.notify();
            }))
            .child(label)
            .into_any_element()
    }

    fn proxy_mode(
        &self,
        t: &Tokens,
        mode: ProxyMode,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.settings.proxy.mode == mode;
        div()
            .px_3()
            .h(px(26.))
            .flex()
            .items_center()
            .rounded(layout::RADIUS_MD)
            .border_1()
            .when(active, |this| {
                this.border_color(t.accent)
                    .bg(t.accent_soft)
                    .text_color(t.accent)
            })
            .when(!active, |this| {
                this.border_color(t.border).text_color(t.text_secondary)
            })
            .id(ElementId::Name(format!("proxy-mode-{label}").into()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.settings.proxy.mode = mode;
                this.persist_settings();
                cx.notify();
            }))
            .child(label)
            .into_any_element()
    }

    fn proxy_input(
        &self,
        t: &Tokens,
        label: &'static str,
        input: &Entity<InputState>,
    ) -> AnyElement {
        h_flex()
            .gap_3()
            .items_center()
            .child(
                div()
                    .w(px(64.))
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(t.text_tertiary)
                    .child(label),
            )
            .child(div().flex_1().min_w_0().child(Input::new(input).w_full()))
            .into_any_element()
    }

    fn proxy_toggle(
        &self,
        _t: &Tokens,
        which: ProxyToggle,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (label, on) = match which {
            ProxyToggle::Http => ("HTTP", self.settings.proxy.http),
            ProxyToggle::Https => ("HTTPS", self.settings.proxy.https),
        };
        Button::new(ElementId::Name(format!("proxy-toggle-{label}").into()))
            .label(label)
            .when(on, |b| b.primary())
            .when(!on, |b| b.ghost())
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                match which {
                    ProxyToggle::Http => this.settings.proxy.http = !this.settings.proxy.http,
                    ProxyToggle::Https => this.settings.proxy.https = !this.settings.proxy.https,
                }
                this.persist_settings();
                cx.notify();
            }))
            .into_any_element()
    }

    fn folder_choice(
        &self,
        t: &Tokens,
        label: &'static str,
        target: std::path::PathBuf,
        active: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .px_3()
            .h(px(26.))
            .flex()
            .items_center()
            .rounded(layout::RADIUS_MD)
            .border_1()
            .when(active, |this| {
                this.border_color(t.accent)
                    .bg(t.accent_soft)
                    .text_color(t.accent)
            })
            .when(!active, |this| {
                this.border_color(t.border).text_color(t.text_secondary)
            })
            .id(ElementId::Name(format!("folder-{label}").into()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.settings.save_to = target.clone();
                this.persist_settings();
                cx.notify();
            }))
            .child(label)
            .into_any_element()
    }

    fn sound_choice(&self, t: &Tokens, on: bool, cx: &mut Context<Self>) -> AnyElement {
        self.on_off_choice(t, "sound", on, self.settings.sound_on_done, cx, |this, on| {
            this.settings.sound_on_done = on;
        })
    }

    fn on_off_choice(
        &self,
        _t: &Tokens,
        id: &'static str,
        on: bool,
        active_value: bool,
        cx: &mut Context<Self>,
        set: impl Fn(&mut Self, bool) + 'static,
    ) -> AnyElement {
        let active = active_value == on;
        Button::new(ElementId::Name(format!("{id}-{on}").into()))
            .label(if on { "开" } else { "关" })
            .when(active, |b| b.primary())
            .when(!active, |b| b.ghost())
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                set(this, on);
                this.persist_settings();
                cx.notify();
            }))
            .into_any_element()
    }

    fn active_step(
        &self,
        t: &Tokens,
        glyph: &'static str,
        by: i32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .w(px(28.))
            .h(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(layout::RADIUS_MD)
            .border_1()
            .border_color(t.border)
            .text_color(t.text_secondary)
            .hover(|s| s.bg(t.surface_sunken).border_color(t.border_strong))
            .id(ElementId::Name(format!("active-{by}").into()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                let next = this.settings.active() as i32 + by;
                this.settings.max_active = next.clamp(
                    mdm_core::settings::MIN_ACTIVE as i32,
                    mdm_core::settings::MAX_ACTIVE as i32,
                ) as u32;
                this.persist_settings();
                this.pump(cx);
                cx.notify();
            }))
            .child(glyph)
            .into_any_element()
    }

    pub(crate) fn row_limit_choice(
        &self,
        t: &Tokens,
        id: u64,
        bytes: u64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = self
            .tasks
            .iter()
            .find(|task| task.id == id)
            .map(|task| task.speed_limit)
            .unwrap_or(0);
        let active = current == bytes;
        let label = if bytes == 0 {
            "跟随".to_string()
        } else {
            format!("{} MB/s", bytes / 1_000_000)
        };
        div()
            .px_2()
            .h(px(24.))
            .flex()
            .items_center()
            .rounded(layout::RADIUS_MD)
            .border_1()
            .when(active, |this| {
                this.border_color(t.accent)
                    .bg(t.accent_soft)
                    .text_color(t.accent)
            })
            .when(!active, |this| {
                this.border_color(t.border).text_color(t.text_secondary)
            })
            .id(ElementId::Name(format!("row-speed-{id}-{bytes}").into()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                if let Some(at) = this.tasks.iter().position(|task| task.id == id) {
                    this.tasks[at].speed_limit = bytes;
                    this.apply_limit(at, cx);
                }
            }))
            .child(label)
            .into_any_element()
    }

    fn speed_choice(&self, t: &Tokens, bytes: u64, cx: &mut Context<Self>) -> AnyElement {
        let active = self.settings.speed_limit == bytes;
        let label = if bytes == 0 {
            "不限".to_string()
        } else {
            format!("{} MB/s", bytes / 1_000_000)
        };
        div()
            .px_3()
            .h(px(26.))
            .flex()
            .items_center()
            .rounded(layout::RADIUS_MD)
            .border_1()
            .when(active, |this| {
                this.border_color(t.accent)
                    .bg(t.accent_soft)
                    .text_color(t.accent)
            })
            .when(!active, |this| {
                this.border_color(t.border).text_color(t.text_secondary)
            })
            .id(ElementId::Name(format!("speed-{bytes}").into()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.settings.speed_limit = bytes;
                this.persist_settings();
                // Takes effect now; rows with their own cap keep it.
                for task in this.tasks.clone() {
                    if let Some(pos) = this.jobs.iter().position(|job| job.id() == task.id) {
                        let limit = this.limit_for(&task);
                        this.jobs[pos].set_limit(limit);
                    }
                }
                cx.notify();
            }))
            .child(label)
            .into_any_element()
    }

    fn host_button(&self, _t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let registered = self.host_registered;
        let label = if registered { "移除" } else { "注册" };
        Button::new("host-toggle")
            .label(label)
            .primary()
            .small()
            .w(px(60.))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.toggle_browser_host(!registered, cx);
            }))
            .into_any_element()
    }

    fn toggle_browser_host(&mut self, register: bool, cx: &mut Context<Self>) {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let flag = if register {
            "--register"
        } else {
            "--unregister"
        };
        let outcome = std::process::Command::new(exe).arg(flag).output();
        if let Ok(output) = outcome {
            if !output.status.success() {
                eprintln!(
                    "浏览器联动 {} 失败：{}",
                    flag,
                    String::from_utf8_lossy(&output.stderr)
                );
            }
        }
        // Ask again rather than trusting the exit code: a manifest can be
        // written yet still point somewhere else, and the label must match
        // what the browser will actually do.
        self.host_registered = query_host_status();
        cx.notify();
    }

    fn site_rule_row(&self, t: &Tokens, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(inputs) = self.site_inputs.get(at) else {
            return div().into_any_element();
        };
        let on = self
            .settings
            .site_rules
            .get(at)
            .is_some_and(|rule| rule.browser_like);
        h_flex()
            .gap_1()
            .items_center()
            .child(div().flex_1().min_w_0().child(Input::new(&inputs.site).small()))
            .child(div().w(px(48.)).child(Input::new(&inputs.connections).small()))
            .child(div().flex_1().min_w_0().child(Input::new(&inputs.agent).small()))
            .child(div().flex_1().min_w_0().child(Input::new(&inputs.headers).small()))
            .child(
                Button::new(ElementId::Name(format!("site-rule-browser-{at}").into()))
                    .label("仿浏览器")
                    .when(on, |b| b.primary())
                    .when(!on, |b| b.ghost())
                    .small()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        if let Some(rule) = this.settings.site_rules.get_mut(at) {
                            rule.browser_like = !rule.browser_like;
                            this.persist_settings();
                            cx.notify();
                        }
                    })),
            )
            .child(
                div()
                    .w(px(24.))
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(layout::RADIUS_SM)
                    .text_xs()
                    .text_color(t.text_secondary)
                    .hover(|s| s.bg(t.danger_soft).text_color(t.danger))
                    .id(ElementId::Name(format!("site-rule-remove-{at}").into()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        if at < this.settings.site_rules.len() {
                            this.settings.site_rules.remove(at);
                            // Later rows now point at the old indices: rebuild them.
                            let rules = this.settings.site_rules.clone();
                            this.rebuild_site_inputs(&rules, window, cx);
                            this.persist_settings();
                            cx.notify();
                        }
                    }))
                    .child("×"),
            )
            .into_any_element()
    }

    fn add_site_rule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.site_rules.push(mdm_core::siterules::SiteRule {
            connections: mdm_core::settings::DEFAULT_CONNECTIONS,
            ..Default::default()
        });
        let at = self.settings.site_rules.len() - 1;
        let inputs = SiteRuleInputs::new(&self.settings.site_rules[at], at, window, cx);
        self.site_inputs.push(inputs);
        self.persist_settings();
        cx.notify();
    }

    fn rebuild_site_inputs(
        &mut self,
        rules: &[mdm_core::siterules::SiteRule],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The removed row's entities must stay alive until new callbacks exist.
        let _old = std::mem::take(&mut self.site_inputs);
        self.site_inputs = rules
            .iter()
            .enumerate()
            .map(|(at, rule)| SiteRuleInputs::new(rule, at, window, cx))
            .collect();
    }

    fn step_button(&self, t: &Tokens, glyph: &'static str, by: i32, cx: &mut Context<Self>) -> AnyElement {
        div()
            .w(px(28.))
            .h(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(layout::RADIUS_MD)
            .border_1()
            .border_color(t.border)
            .text_color(t.text_secondary)
            .hover(|s| s.bg(t.surface_sunken).border_color(t.border_strong))
            .id(ElementId::Name(format!("conn-{by}").into()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                let next = this.settings.connections() as i32 + by;
                this.settings.max_connections =
                    next.clamp(mdm_core::settings::MIN_CONNECTIONS as i32, mdm_core::settings::MAX_CONNECTIONS as i32)
                        as u32;
                this.persist_settings();
                cx.notify();
            }))
            .child(glyph)
            .into_any_element()
    }

    fn theme_choice(
        &self,
        t: &Tokens,
        label: &'static str,
        dark: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.dark == dark;
        div()
            .px_3()
            .h(px(26.))
            .flex()
            .items_center()
            .rounded(layout::RADIUS_MD)
            .border_1()
            .when(active, |this| {
                this.border_color(t.accent)
                    .bg(t.accent_soft)
                    .text_color(t.accent)
            })
            .when(!active, |this| {
                this.border_color(t.border).text_color(t.text_secondary)
            })
            .id(label)
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.dark = dark;
                cx.notify();
            }))
            .child(label)
            .into_any_element()
    }

    fn density_choice(
        &self,
        t: &Tokens,
        density: Density,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.density == density;
        div()
            .px_3()
            .h(px(26.))
            .flex()
            .items_center()
            .rounded(layout::RADIUS_MD)
            .border_1()
            .when(active, |this| {
                this.border_color(t.accent)
                    .bg(t.accent_soft)
                    .text_color(t.accent)
            })
            .when(!active, |this| {
                this.border_color(t.border).text_color(t.text_secondary)
            })
            .id(density.label())
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.density = density;
                cx.notify();
            }))
            .child(density.label())
            .into_any_element()
    }

}

pub(crate) fn setting_group(
    t: &Tokens,
    title: &'static str,
    hint: &'static str,
    control: impl IntoElement,
) -> impl IntoElement {
    v_flex()
        .gap_2()
        .p_4()
        .rounded(layout::RADIUS_XL)
        .border_1()
        .border_color(t.border)
        .bg(t.surface)
        .child(div().font_semibold().child(title))
        .child(div().text_xs().text_color(t.text_tertiary).child(hint))
        .child(control)
}
