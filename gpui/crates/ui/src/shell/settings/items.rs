//! The setting rows themselves: one factory per control kind, and the
//! lists a page hands to gpui-kit's `Settings` so its search can match them.
//!
//! A row is a title and its control: the original Options dialog writes no
//! sentence under an item, so neither do these pages (the wording is its
//! own too, so the shared catalogs already hold the translations).

use gpui_kit::component::setting::{SettingField, SettingItem};
use mdm_core::i18n::t as tr;

use super::*;

/// Wrap one existing control block as its own SettingItem, so gpui-kit's
/// search can match (and hide) it on its own instead of showing the whole page.
pub(crate) fn block_item<F>(
    entity: Entity<Shell>,
    title: &'static str,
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
            // Keep the original card (title + border) around the control.
            // Without it the fields would float loose on the page.
            setting_group(&t, title, render(shell, &t, cx)).into_any_element()
        })
    })
    .layout(gpui_kit::Axis::Vertical)
    .keywords(std::iter::once(title).chain(keywords))
}

/// The interface's language: every catalog the suite ships (91 of them, each
/// by its own name), and the system's own language first.
pub(crate) fn language_item(entity: Entity<Shell>) -> SettingItem {
    let getter = entity.clone();
    let setter = entity.clone();
    // Each option is (the value the setting keeps, the name it shows): the
    // catalog's code, and the language's own name.
    let mut options: Vec<(gpui_kit::SharedString, gpui_kit::SharedString)> =
        vec![("".into(), tr("Follow the system").into())];
    options.extend(i18n::languages().into_iter().map(|(_, code, name)| {
        (
            gpui_kit::SharedString::from(code),
            gpui_kit::SharedString::from(name),
        )
    }));
    SettingItem::new(
        tr("Language"),
        SettingField::scrollable_dropdown(
            options,
            move |app: &App| {
                // The field shows the option whose value this is: the catalog's
                // code, or `""` for the system's own language.
                app.read_entity(&getter, |shell, _| shell.settings.lang.clone())
                    .unwrap_or_default()
                    .into()
            },
            move |value: gpui_kit::SharedString, app: &mut App| {
                app.update_entity(&setter, |shell, cx| {
                    let code = value.to_string();
                    shell.settings.lang = (!code.is_empty()).then_some(code);
                    i18n::set_lang(shell.settings.lang.as_deref());
                    shell.persist_settings();
                    cx.notify();
                });
            },
        ),
    )
    .keywords(["Language", "language", "Regional"])
}

/// A choice setting with gpui-kit's native Dropdown field. Values are plain
/// strings so any enum can be mapped in the get/set closures.
pub(crate) fn dropdown_item<F, G>(
    entity: Entity<Shell>,
    title: &'static str,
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
    // Each option is (the value the setting keeps, the label the field shows).
    let opts: Vec<(gpui_kit::SharedString, gpui_kit::SharedString)> = options
        .into_iter()
        .map(|(label, value)| (value.into(), label.into()))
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
    .keywords(std::iter::once(title).chain(keywords))
}

/// A bounded integer setting with gpui-kit's native NumberInput field.
pub(crate) fn number_item<F, G>(
    entity: Entity<Shell>,
    title: &'static str,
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
            NumberFieldOptions {
                min,
                max,
                step: 1.0,
            },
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
    .keywords(std::iter::once(title).chain(keywords))
}

/// Global speed cap as a native Dropdown, applying the new cap to live jobs.
pub(crate) fn speed_item(entity: Entity<Shell>) -> SettingItem {
    let getter = entity.clone();
    let setter = entity.clone();
    let labels: Vec<(gpui_kit::SharedString, gpui_kit::SharedString)> =
        mdm_core::settings::SPEED_CHOICES
            .iter()
            .map(|b| {
                let label = if *b == 0 {
                    tr("No limit").to_string()
                } else {
                    format!("{} MB/s", b / 1_000_000)
                };
                (b.to_string().into(), label.into())
            })
            .collect();
    SettingItem::new(
        tr("Speed limit"),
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
                            let pos = shell.jobs().iter().position(|job| job.id() == task.id);
                            if let Some(pos) = pos {
                                let limit = shell.limit_for(&task);
                                shell.jobs()[pos].set_limit(limit);
                            }
                        }
                        cx.notify();
                    }
                });
            },
        ),
    )
    .keywords(["Speed limit", "Speed", "MB", "KB", "Downloads"])
}

/// A boolean setting with gpui-kit's native Switch field. The getter and
/// setter reach the Shell through its entity, so there is no mirror state.
pub(crate) fn switch_item<F, G>(
    entity: Entity<Shell>,
    title: &'static str,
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
    .keywords(std::iter::once(title).chain(keywords))
}

/// One Independent SettingItem per block on the General page.
pub(crate) fn general_items(entity: Entity<Shell>) -> Vec<SettingItem> {
    vec![
        dropdown_item(
            entity.clone(),
            tr("Show on startup"),
            vec![
                tr("Startup page"),
                tr("All Downloads"),
                tr("Unfinished"),
                tc("column", "Queue"),
            ],
            vec![
                (tr("All Downloads"), "all"),
                (tr("Unfinished"), "unfinished"),
                (tr("Queues"), "queues"),
            ],
            |shell| match shell.settings.startup_view {
                StartupView::All => "all",
                StartupView::Unfinished => "unfinished",
                StartupView::Queues => "queues",
            },
            |shell, value| {
                shell.settings.startup_view = match value {
                    "unfinished" => StartupView::Unfinished,
                    "queues" => StartupView::Queues,
                    _ => StartupView::All,
                };
            },
        ),
        block_item(
            entity.clone(),
            tr("Portable mode"),
            vec!["data", tr("portable")],
            |_shell, t, _cx| {
                field(
                    t,
                    tr("Current"),
                    if mdm_core::store::portable_dir().is_some() {
                        tr("Portable mode").to_string()
                    } else {
                        tr("Standard mode").to_string()
                    },
                )
                .into_any_element()
            },
        ),
        block_item(
            entity.clone(),
            tr("Browser capture"),
            vec![
                tr("Extension"),
                tr("Register"),
                tr("Receiver"),
                tr("Add-on"),
            ],
            |shell, t, cx| {
                v_flex()
                    .gap_2()
                    .child(field(
                        t,
                        tr("Receiver"),
                        if shell.browser_ipc.is_some() {
                            tr("Ready").to_string()
                        } else {
                            tr("Off").to_string()
                        },
                    ))
                    .child(field(
                        t,
                        tr("Extension registered"),
                        if shell.host_registered {
                            tr("Registered").to_string()
                        } else {
                            tr("Not registered · press the button below").to_string()
                        },
                    ))
                    .child(field(
                        t,
                        tr("Extensions found"),
                        if shell.extension_browsers.is_empty() {
                            tr("None found").to_string()
                        } else {
                            shell
                                .extension_browsers
                                .iter()
                                .map(|(name, version)| {
                                    format!(
                                        "{name}{}",
                                        if version.is_empty() {
                                            String::new()
                                        } else {
                                            format!(" v{version}")
                                        }
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join("、")
                        },
                    ))
                    .child(shell.host_button(t, cx))
                    .into_any_element()
            },
        ),
        block_item(
            entity.clone(),
            tr("Crash reports"),
            vec!["crashes", tr("crash")],
            |_shell, t, _cx| {
                field(
                    t,
                    tr("Latest"),
                    mdm_core::crash::latest()
                        .map(|path| {
                            path.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned()
                        })
                        .unwrap_or_else(|| tr("No crash recorded").to_string()),
                )
                .into_any_element()
            },
        ),
        switch_item(
            entity.clone(),
            tr("Remember the window's place"),
            vec![tr("Window position"), tr("Size"), tr("memory")],
            |shell| shell.settings.restore_window,
            |shell, on| shell.settings.restore_window = on,
        ),
        switch_item(
            entity.clone(),
            tr("Keep running when closing the window"),
            vec![tr("System"), tr("menu bar"), tr("tray")],
            |shell| shell.settings.close_to_tray,
            |shell, on| shell.settings.close_to_tray = on,
        ),
        switch_item(
            entity.clone(),
            tr("Show downloads when the notification area icon is clicked"),
            vec![tr("System"), tr("Downloads"), tr("tray")],
            |shell| shell.settings.tray_panel,
            |shell, on| shell.settings.tray_panel = on,
        ),
        block_item(
            entity.clone(),
            tr("Launch Mister Download Manager on startup"),
            vec![tr("System"), "LaunchAgent", tr("autostart")],
            |shell, t, cx| {
                v_flex()
                    .gap_2()
                    .child(shell.bool_switch_named(
                        "launch-startup",
                        tr("Launch Mister Download Manager on startup"),
                        shell.settings.launch_on_startup,
                        cx,
                        |this, on| match mdm_core::launch::set(on) {
                            Ok(message) => {
                                this.settings.launch_on_startup = on;
                                this.general_note = message;
                            }
                            Err(why) => this.general_note = why,
                        },
                    ))
                    .when(!shell.general_note.is_empty(), |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(t.text_tertiary)
                                .child(shell.general_note.clone()),
                        )
                    })
                    .into_any_element()
            },
        ),
        switch_item(
            entity.clone(),
            tr("Keep private-window downloads in the list"),
            vec![tr("System"), tr("private"), tr("private")],
            |shell| shell.settings.keep_private_downloads,
            |shell, on| shell.settings.keep_private_downloads = on,
        ),
        switch_item(
            entity.clone(),
            tr("Confirm before deleting downloads"),
            vec![tr("System"), tr("Confirm"), tr("Downloads")],
            |shell| shell.settings.confirm_delete,
            |shell, on| shell.settings.confirm_delete = on,
        ),
    ]
}

/// Independent items for the remaining simple pages.
pub(crate) fn simple_items(section: Section, entity: Entity<Shell>) -> Vec<SettingItem> {
    match section {
        Section::Appearance => vec![
            dropdown_item(
                entity.clone(),
                tc("menu", "Theme"),
                vec![tr("Light"), tr("Dark"), tr("Appearance")],
                vec![(tr("Light"), "light"), (tr("Dark"), "dark")],
                |shell| if shell.dark { "dark" } else { "light" },
                |shell, value| shell.dark = value == "dark",
            ),
            dropdown_item(
                entity,
                tr("Density"),
                vec![tr("Compact"), tr("Cozy"), tr("Density")],
                vec![
                    (tr("Compact"), "compact"),
                    (tr("Regular"), "regular"),
                    (tr("Cozy"), "cozy"),
                ],
                |shell| match shell.density {
                    Density::Compact => "compact",
                    Density::Regular => "regular",
                    Density::Cozy => "cozy",
                },
                |shell, value| {
                    shell.density = match value {
                        "compact" => Density::Compact,
                        "cozy" => Density::Cozy,
                        _ => Density::Regular,
                    };
                },
            ),
        ],
        Section::Downloads => vec![
            number_item(
                entity.clone(),
                tr("Simultaneous downloads"),
                vec![tr("concurrent"), tr("count"), tr("queue")],
                mdm_core::settings::MIN_ACTIVE as f64,
                mdm_core::settings::MAX_ACTIVE as f64,
                |shell| shell.settings.active() as f64,
                |shell, value| shell.settings.max_active = value,
            ),
            speed_item(entity.clone()),
            // MDM's own columns and video options: each a switch of its own.
            switch_item(
                entity.clone(),
                tc("column", "Download duration"),
                vec![tr("column"), tr("time")],
                |shell| shell.settings.show_duration,
                |shell, on| {
                    shell.settings.show_duration = on;
                },
            ),
            switch_item(
                entity.clone(),
                tr("Embed chapters"),
                vec![tr("chapters"), "ffmpeg"],
                |shell| shell.settings.video_chapters,
                |shell, on| {
                    shell.settings.video_chapters = on;
                },
            ),
            switch_item(
                entity,
                tr("Split into chapters"),
                vec![tr("chapters"), tr("Split")],
                |shell| shell.settings.video_split_chapters,
                |shell, on| {
                    shell.settings.video_split_chapters = on;
                },
            ),
        ],
        Section::Sounds => vec![switch_item(
            entity,
            tr("Play a sound"),
            vec![tr("Sounds"), tr("sound"), tr("sound")],
            |shell| shell.settings.sound_on_done,
            |shell, on| shell.settings.sound_on_done = on,
        )],
        Section::Regional => vec![language_item(entity)],
        Section::Archives => vec![
            switch_item(
                entity.clone(),
                tr("Extract archives"),
                vec!["zip", "tar", tr("Archives")],
                |shell| shell.settings.auto_extract,
                |shell, on| shell.settings.auto_extract = on,
            ),
            switch_item(
                entity,
                tr("Keep the archive"),
                vec![tr("Keep"), tr("Delete")],
                |shell| shell.settings.keep_archive,
                |shell, on| shell.settings.keep_archive = on,
            ),
        ],
        Section::FileTypes => vec![block_item(
            entity,
            tr("A folder per file type"),
            vec![tr("Category"), tr("Folder"), tr("Folder")],
            |shell, t, cx| {
                v_flex()
                    .gap_2()
                    .children(
                        Category::ALL
                            .into_iter()
                            .map(|c| shell.rule_row(t, c, cx))
                            .collect::<Vec<_>>(),
                    )
                    .into_any_element()
            },
        )],
        Section::SaveTo => vec![block_item(
            entity,
            tr("Save to"),
            vec![
                tr("default folder"),
                tr("Desktop"),
                tr("Documents"),
                tr("Movies"),
            ],
            |shell, t, cx| {
                v_flex()
                    .gap_3()
                    .child(field(
                        t,
                        tr("Current"),
                        shell.settings.save_to.display().to_string(),
                    ))
                    .child(
                        h_flex().gap_1().children(
                            [
                                (tr("Downloads"), "Downloads"),
                                (tr("Desktop"), "Desktop"),
                                (tr("Documents"), "Documents"),
                                (tr("Movies"), "Movies"),
                            ]
                            .into_iter()
                            .map(|(label, folder)| {
                                let target = home_dir().join(folder);
                                let active = shell.settings.save_to == target;
                                shell.folder_choice(t, label, target, active, cx)
                            })
                            .collect::<Vec<_>>(),
                        ),
                    )
                    .into_any_element()
            },
        )],
        _ => Vec::new(),
    }
}

/// Independent items for the pages with larger controls.
pub(crate) fn complex_items(
    section: Section,
    entity: Entity<Shell>,
    proxy_mode: ProxyMode,
) -> Vec<SettingItem> {
    match section {
        Section::Connection => vec![
            number_item(
                entity.clone(),
                tr("Default max. conn. number"),
                vec![tr("Segments"), tr("concurrent"), tr("Connection")],
                mdm_core::settings::MIN_CONNECTIONS as f64,
                mdm_core::settings::MAX_CONNECTIONS as f64,
                |shell| shell.settings.connections() as f64,
                |shell, value| shell.settings.max_connections = value,
            ),
            block_item(
                entity,
                tr("Site rules"),
                vec![tr("Headers"), tr("Browser-like"), "User-Agent", tr("site")],
                |shell, t, cx| {
                    v_flex()
                        .gap_2()
                        .child(
                            h_flex()
                                .gap_1()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .text_color(t.text_tertiary)
                                        .child(tr("Site")),
                                )
                                .child(
                                    div()
                                        .w(rems(3.0))
                                        .text_xs()
                                        .text_color(t.text_tertiary)
                                        .child(tr("Connection")),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .text_color(t.text_tertiary)
                                        .child("User-Agent"),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .text_color(t.text_tertiary)
                                        .child(tr("Headers")),
                                )
                                .child(div().w(rems(1.5))),
                        )
                        .children(
                            (0..shell.settings.site_rules.len())
                                .map(|ix| shell.site_rule_row(t, ix, cx))
                                .collect::<Vec<_>>(),
                        )
                        .child(
                            Button::new("site-rule-add")
                                .label(tr("Add a rule"))
                                .small()
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.add_site_rule(window, cx)
                                })),
                        )
                        .into_any_element()
                },
            ),
        ],
        Section::Proxy => {
            // Setter needs to clear the proxy note on change, so build the
            // dropdown directly instead of through dropdown_item.
            let getter = entity.clone();
            let setter = entity.clone();
            let mode_item = SettingItem::new(
                tr("Proxy / Socks"),
                SettingField::dropdown(
                    vec![
                        ("none".into(), tr("No proxy/socks").into()),
                        ("system".into(), tr("Use system settings").into()),
                        (
                            "manual".into(),
                            tr("Manual proxy/socks configuration").into(),
                        ),
                        (
                            "pac".into(),
                            tr("Use automatic configuration script").into(),
                        ),
                    ],
                    move |app: &App| {
                        let m = app.read_entity(&getter, |shell, _| shell.settings.proxy.mode);
                        gpui_kit::SharedString::from(match m {
                            ProxyMode::None => "none",
                            ProxyMode::System => "system",
                            ProxyMode::Manual => "manual",
                            ProxyMode::Pac => "pac",
                        })
                    },
                    move |value: gpui_kit::SharedString, app: &mut App| {
                        app.update_entity(&setter, |shell, cx| {
                            shell.settings.proxy.mode = match value.as_ref() {
                                "system" => ProxyMode::System,
                                "manual" => ProxyMode::Manual,
                                "pac" => ProxyMode::Pac,
                                _ => ProxyMode::None,
                            };
                            shell.persist_settings();
                            cx.notify();
                        });
                    },
                ),
            )
            .keywords(["Proxy", "Socks", "PAC", "system proxy"]);
            // The status line and the fields a mode needs: a card appears
            // only for the mode chosen, as the original's greyed fields do.
            let mut items = vec![mode_item];
            if matches!(proxy_mode, ProxyMode::Manual | ProxyMode::Pac) {
                items.push(block_item(
                    entity.clone(),
                    tr("Proxy status"),
                    vec![tr("Proxy"), tr("Status")],
                    |shell, t, _cx| {
                        let ready = shell.settings.proxy.ready();
                        let note = match shell.settings.proxy.mode {
                            ProxyMode::None => tr("Straight to the network, no proxy."),
                            ProxyMode::System => {
                                tr("The proxy the system's network settings give.")
                            }
                            ProxyMode::Manual if ready => {
                                tr("The address works; new downloads go through this proxy.")
                            }
                            ProxyMode::Manual => {
                                tr("Fill in an address with a port, and tick at least one scheme.")
                            }
                            ProxyMode::Pac if ready => {
                                tr("The script is ready; it decides the proxy for each address.")
                            }
                            ProxyMode::Pac => tr("The script needs a FindProxyForURL function."),
                        };
                        div()
                            .text_xs()
                            .text_color(if ready { t.text_tertiary } else { t.danger })
                            .child(note)
                            .into_any_element()
                    },
                ));
            }
            if proxy_mode == ProxyMode::Manual {
                items.push(block_item(
                    entity.clone(),
                    tr("Manual proxy/socks configuration"),
                    vec![
                        tr("Address"),
                        tr("UserName"),
                        tr("Password"),
                        "HTTP",
                        "Socks",
                    ],
                    |shell, t, cx| {
                        v_flex()
                            .gap_3()
                            .child(shell.proxy_input(t, tr("Address"), &shell.proxy_url))
                            .child(shell.proxy_input(t, tr("UserName"), &shell.proxy_user))
                            .child(shell.proxy_input(t, tr("Password"), &shell.proxy_password))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        div()
                                            .w(rems(4.0))
                                            .flex_shrink_0()
                                            .text_xs()
                                            .text_color(t.text_tertiary)
                                            .child(tr("Type")),
                                    )
                                    .child(shell.bool_switch(
                                        "proxy-http",
                                        "HTTP",
                                        shell.settings.proxy.http,
                                        cx,
                                        |this, on| this.settings.proxy.http = on,
                                    ))
                                    .child(shell.bool_switch(
                                        "proxy-https",
                                        "HTTPS",
                                        shell.settings.proxy.https,
                                        cx,
                                        |this, on| this.settings.proxy.https = on,
                                    )),
                            )
                            .into_any_element()
                    },
                ));
            }
            if proxy_mode == ProxyMode::Pac {
                items.push(block_item(
                    entity,
                    tr("Use automatic configuration script"),
                    vec!["PAC", tr("Script"), "FindProxyForURL"],
                    |shell, t, _cx| {
                        v_flex()
                            .gap_3()
                            .child(shell.proxy_input(t, tr("Script"), &shell.proxy_script))
                            .into_any_element()
                    },
                ));
            }
            items
        }
        Section::Torrents => vec![
            block_item(
                entity.clone(),
                tr("Custom trackers"),
                vec![tr("Trackers"), tr("Torrents"), tr("Public")],
                |shell, _t, _cx| {
                    Input::new(&shell.torrent_trackers)
                        .w_full()
                        .into_any_element()
                },
            ),
            block_item(
                entity.clone(),
                tr("Peer-to-peer traffic"),
                vec!["Magnet", ".torrent", "SOCKS5", "DHT"],
                |shell, _t, cx| {
                    v_flex()
                        .gap_2()
                        .child(shell.bool_switch(
                            "torrent-proxy",
                            tr("Send torrents through the manual SOCKS5 proxy"),
                            shell.settings.torrent_proxy,
                            cx,
                            |this, on| this.settings.torrent_proxy = on,
                        ))
                        .into_any_element()
                },
            ),
            block_item(
                entity.clone(),
                tr("Sharing limits"),
                vec![tr("Sharing"), tr("Ratio"), tr("Seed")],
                |shell, _t, cx| {
                    v_flex()
                        .gap_2()
                        .child(shell.bool_switch(
                            "torrent-stop-ratio",
                            tr("Stop at a share ratio"),
                            shell.settings.torrent_stop_ratio_on,
                            cx,
                            |this, on| this.settings.torrent_stop_ratio_on = on,
                        ))
                        .child(shell.bool_switch(
                            "torrent-stop-minutes",
                            tr("Stop after this much time"),
                            shell.settings.torrent_stop_minutes_on,
                            cx,
                            |this, on| this.settings.torrent_stop_minutes_on = on,
                        ))
                        .child(shell.bool_switch(
                            "torrent-upload-cap",
                            tr("Limit the combined upload speed"),
                            shell.settings.torrent_upload_on,
                            cx,
                            |this, on| this.settings.torrent_upload_on = on,
                        ))
                        .into_any_element()
                },
            ),
            number_item(
                entity.clone(),
                tr("Share ratio to stop at"),
                vec![tr("Ratio"), tr("Seed")],
                100.0,
                1000.0,
                |shell| f64::from(shell.settings.torrent_stop_ratio),
                |shell, value| shell.settings.torrent_stop_ratio = value,
            ),
            number_item(
                entity.clone(),
                tr("Minutes to share"),
                vec![tr("Time"), tr("Seed")],
                1.0,
                10080.0,
                |shell| f64::from(shell.settings.torrent_stop_minutes),
                |shell, value| shell.settings.torrent_stop_minutes = value,
            ),
            number_item(
                entity,
                tr("Combined upload cap (KB/s)"),
                vec![tr("Upload"), tr("Speed")],
                1.0,
                100_000.0,
                |shell| f64::from(shell.settings.torrent_upload_kb),
                |shell, value| shell.settings.torrent_upload_kb = value,
            ),
        ],
        Section::Helpers => vec![
            block_item(
                entity.clone(),
                "yt-dlp",
                vec![tr("Video"), tr("Quality"), tr("Install")],
                |shell, t, cx| {
                    shell
                        .helper_group(t, mdm_core::helpers::HelperKind::YtDlp, cx)
                        .into_any_element()
                },
            ),
            block_item(
                entity.clone(),
                "ffmpeg",
                vec![tr("join"), tr("convert")],
                |shell, t, cx| {
                    shell
                        .helper_group(t, mdm_core::helpers::HelperKind::Ffmpeg, cx)
                        .into_any_element()
                },
            ),
            block_item(
                entity.clone(),
                "Node.js",
                vec![tr("JavaScript"), tr("runtime"), tr("YouTube")],
                |shell, t, cx| {
                    shell
                        .helper_group(t, mdm_core::helpers::HelperKind::JsRuntime, cx)
                        .into_any_element()
                },
            ),
            block_item(
                entity,
                "gallery-dl",
                vec![tr("image"), tr("gallery"), tr("Install")],
                |shell, t, cx| {
                    shell
                        .helper_group(t, mdm_core::helpers::HelperKind::GalleryDl, cx)
                        .into_any_element()
                },
            ),
        ],
        _ => Vec::new(),
    }
}

/// Search words for one section. gpui-kit searches only a SettingItem's
/// title and keywords. Since each section's view is one custom item, list
/// every block it holds here so a search for a block's name still finds its
/// page.
pub(crate) fn section_keywords(section: Section) -> Vec<&'static str> {
    match section {
        Section::General => vec![
            "On startup",
            "Startup page",
            "Portable mode",
            "Browser capture",
            "Register",
            "Extension",
            "Crash reports",
            "Window position",
            "System",
            "Launch at startup",
            "private",
            "delete confirmation",
            "General",
        ],
        Section::Appearance => vec![
            "Theme",
            "Light",
            "Dark",
            "Density",
            "Appearance",
            "Compact",
            "Cozy",
        ],
        Section::FileTypes => vec![
            "File types",
            "A folder per file type",
            "Category",
            "Folder",
            "Folder",
        ],
        Section::SaveTo => vec![
            "Save to",
            "Save To",
            "default folder",
            "Downloads",
            "Desktop",
            "Documents",
            "Movies",
        ],
        Section::Downloads => vec![
            "Simultaneous downloads",
            "concurrent",
            "Speed limit",
            "Speed",
            "download count",
        ],
        Section::Connection => vec![
            "Connections",
            "Segments",
            "Site rules",
            "Headers",
            "Browser-like",
            "User-Agent",
        ],
        Section::Proxy => vec![
            "Proxy",
            "Socks",
            "Manual",
            "Automatic configuration script",
            "PAC",
            "Address",
            "Username",
            "Password",
        ],
        Section::Logins => vec!["Site logins", "Username", "Password", "Site"],
        Section::Accounts => vec!["Accounts", "Debrid", "login"],
        Section::Sounds => vec!["When a download finishes", "Sounds", "sound", "sound"],
        Section::Regional => vec![
            "Regional", "date", "time", "12 hours", "24 hours", "language",
        ],
        Section::Archives => vec![
            "Extract archives",
            "The archive",
            "Archives",
            "Extract",
            "7z",
            "RAR",
        ],
        Section::Helpers => vec!["Tools", "yt-dlp", "ffmpeg", "Video", "Quality", "Install"],
        Section::Torrents => vec![
            "Torrents", "Magnet", ".torrent", "SOCKS5", "Sharing", "Ratio", "Seed", "Upload",
        ],
        Section::Remote => vec!["Remote control", "remote", "pairing", "port", "phone"],
    }
}
