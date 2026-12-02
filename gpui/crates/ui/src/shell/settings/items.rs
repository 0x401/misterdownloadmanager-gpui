//! The setting rows themselves: one factory per control kind, and the
//! lists a page hands to gpui-kit's `Settings` so its search can match them.
//!
//! A row is a title and its control: the original Options dialog writes no
//! sentence under an item, so neither do these pages (the wording is its
//! own too, so the shared catalogs already hold the translations).

use gpui_kit::component::input::Textarea;
use gpui_kit::component::setting::{SettingField, SettingItem};
use gpui_kit::component::switch::Switch;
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

/// One row: a title and a control of its own, with no card around it. Used
/// where the control holds more than a switch (a switch and its box, say).
pub(crate) fn row_item<F>(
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
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .gap_3()
                .child(div().flex_1().min_w_0().text_sm().child(title))
                .child(render(shell, &t, cx))
                .into_any_element()
        })
    })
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

/// Options → Sounds' events, in its order (and in `Settings::sounds`).
const SOUND_EVENTS: [&str; 4] = [
    "Download complete",
    "Download failed",
    "Queue processing started",
    "Queue processing stopped/finished",
];

/// One Independent SettingItem per block on the General page.
pub(crate) fn general_items(entity: Entity<Shell>) -> Vec<SettingItem> {
    vec![
        block_item(
            entity.clone(),
            tr("Browser capture"),
            vec![tr("Extension"), tr("Register"), "receiver", tr("Add-on")],
            |shell, t, cx| shell.host_button(t, cx).into_any_element(),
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
                // A portable copy writes nothing outside its folder: the
                // switch is greyed, as the original greys it.
                let portable = mdm_core::store::portable_dir().is_some();
                v_flex()
                    .gap_2()
                    .child(
                        Switch::new("launch-startup")
                            .accessibility_label(tr("Launch Mister Download Manager on startup"))
                            .checked(!portable && shell.settings.launch_on_startup)
                            .disabled(portable)
                            .on_change(cx.listener(|this, on: &bool, _, cx| {
                                match mdm_core::launch::set(*on) {
                                    Ok(message) => {
                                        this.settings.launch_on_startup = *on;
                                        this.general_note = message;
                                    }
                                    Err(why) => this.general_note = why,
                                }
                                cx.notify();
                            })),
                    )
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
        Section::Downloads => vec![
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
        // The original's Sounds page: one row per event, its switch and the
        // file it plays.
        Section::Sounds => vec![block_item(
            entity,
            tr("Select sounds for Mister Download Manager events"),
            vec![tr("Event"), tr("Sound file"), tr("Sounds")],
            |shell, t, cx| {
                v_flex()
                    .gap_2()
                    .children(
                        (0..SOUND_EVENTS.len()).map(|i| shell.sound_row(t, i, SOUND_EVENTS[i], cx)),
                    )
                    .into_any_element()
            },
        )],
        Section::Regional => vec![language_item(entity)],
        // The original's two check boxes, in its words: extract on completion,
        // then move the archive to the Trash.
        Section::Archives => vec![
            switch_item(
                entity.clone(),
                tr("Extract archives when their download completes"),
                vec!["zip", "tar", tr("Archives")],
                |shell| shell.settings.auto_extract,
                |shell, on| shell.settings.auto_extract = on,
            ),
            switch_item(
                entity.clone(),
                tr("Then move the archives to the Trash"),
                vec![tr("Keep"), tr("Delete")],
                |shell| !shell.settings.keep_archive,
                |shell, on| shell.settings.keep_archive = !on,
            ),
            dropdown_item(
                entity.clone(),
                tr("What an archive holds goes:"),
                vec![tr("Extract"), tr("Folder")],
                vec![
                    (
                        tr("Into a folder named after it, when it holds several things"),
                        "0",
                    ),
                    (tr("Always into a folder named after it"), "1"),
                    (tr("Straight into the archive's folder"), "2"),
                ],
                |shell| match shell.settings.extract_subfolder {
                    1 => "1",
                    2 => "2",
                    _ => "0",
                },
                |shell, value| shell.settings.extract_subfolder = value.parse().unwrap_or(0),
            ),
            switch_item(
                entity.clone(),
                tr("Test archives when their download completes"),
                vec![tr("Test archive"), tr("Archives")],
                |shell| shell.settings.test_archives,
                |shell, on| shell.settings.test_archives = on,
            ),
            // The size limit, in whole gigabytes: the unit rides on the choice.
            dropdown_item(
                entity.clone(),
                tr("Test archives up to"),
                vec![tr("Test archive"), "GB"],
                vec![
                    ("1 GB", "1"),
                    ("2 GB", "2"),
                    ("4 GB", "4"),
                    ("8 GB", "8"),
                    ("16 GB", "16"),
                    ("32 GB", "32"),
                ],
                |shell| match shell.settings.test_archives_gb {
                    1 => "1",
                    2 => "2",
                    8 => "8",
                    16 => "16",
                    32 => "32",
                    _ => "4",
                },
                |shell, value| {
                    shell.settings.test_archives_gb = value.parse().unwrap_or(4);
                },
            ),
            // 7-Zip, as the original's row: which program extracts 7z and RAR,
            // and where a different one is chosen.
            block_item(
                entity.clone(),
                "7-Zip",
                vec!["7z", "RAR", tr("Archives"), tr("Find 7-Zip automatically")],
                |shell, _t, cx| {
                    let chosen = shell.settings.seven_zip_path.trim().to_owned();
                    let program = if chosen.is_empty() {
                        mdm_core::extract::seven_zip()
                    } else {
                        Some(std::path::PathBuf::from(&chosen))
                    };
                    let status = match &program {
                        Some(path) => fmt(
                            tr("7z and RAR archives are extracted by 7-Zip ({path})."),
                            &[("path", &data(path.display()))],
                        ),
                        None => tr(
                            "7z and RAR archives need 7-Zip (7-zip.org), which isn't installed.",
                        )
                        .to_string(),
                    };
                    v_flex()
                        .gap_2()
                        .child(div().text_xs().child(status))
                        .child(Input::new(&shell.seven_zip_path).small().w_full())
                        .when(!chosen.is_empty(), |this| {
                            this.child(
                                Button::new("seven-zip-auto")
                                    .label(tr("Find 7-Zip automatically"))
                                    .small()
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.settings.seven_zip_path.clear();
                                        this.seven_zip_path.update(cx, |input, cx| {
                                            input.set_value("", window, cx);
                                        });
                                        this.persist_settings();
                                        cx.notify();
                                    })),
                            )
                        })
                        .into_any_element()
                },
            ),
            // The passwords Options → Archives tries, one per line.
            block_item(
                entity,
                tr("Archive passwords"),
                vec![tr("Archive password"), tr("Archives")],
                |shell, _t, _cx| {
                    v_flex()
                        .gap_2()
                        .child(Textarea::new(&shell.archive_passwords).h(rems(3.5)))
                        .into_any_element()
                },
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
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .child(shell.settings.save_to.display().to_string()),
                    )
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
            // Only the fields the chosen mode needs: a card appears for that
            // mode alone, as the original greys the ones it doesn't use.
            let mut items = vec![mode_item];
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
        // The original's Torrent settings window: a sentence with its switch
        // and box on one line, then the network leaves, each a row of its own.
        Section::Torrents => vec![
            switch_item(
                entity.clone(),
                tr("Keep sharing torrents after they finish"),
                vec![tr("Seed"), tr("Sharing"), tr("Torrents")],
                |shell| shell.settings.torrent_keep_sharing,
                |shell, on| shell.settings.torrent_keep_sharing = on,
            ),
            row_item(
                entity.clone(),
                tr("Stop sharing at a share ratio of"),
                vec![tr("Ratio"), tr("Seed"), tr("Sharing")],
                |shell, _t, cx| {
                    let on = shell.settings.torrent_stop_ratio_on;
                    h_flex()
                        .gap_3()
                        .items_center()
                        .child(
                            Input::new(&shell.torrent_ratio)
                                .small()
                                .w(rems(6.0))
                                .disabled(!on),
                        )
                        .child(shell.bool_switch_named(
                            "torrent-stop-ratio",
                            tr("Stop sharing at a share ratio of"),
                            on,
                            cx,
                            |this, on| this.settings.torrent_stop_ratio_on = on,
                        ))
                        .into_any_element()
                },
            ),
            row_item(
                entity.clone(),
                tr("Stop sharing after sharing for"),
                vec![tr("Time"), tr("Seed"), tr("Sharing")],
                |shell, t, cx| {
                    let on = shell.settings.torrent_stop_minutes_on;
                    h_flex()
                        .gap_3()
                        .items_center()
                        .child(
                            Input::new(&shell.torrent_minutes)
                                .small()
                                .w(rems(6.0))
                                .disabled(!on),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(if on { t.text_secondary } else { t.text_tertiary })
                                .child(tr("minutes")),
                        )
                        .child(shell.bool_switch_named(
                            "torrent-stop-minutes",
                            tr("Stop sharing after sharing for"),
                            on,
                            cx,
                            |this, on| this.settings.torrent_stop_minutes_on = on,
                        ))
                        .into_any_element()
                },
            ),
            // The listening port belongs to the switch beside it: greyed while
            // incoming connections are off, as the original greys it.
            row_item(
                entity.clone(),
                tr("Accept incoming connections"),
                vec!["TCP", "port", "Torrents"],
                |shell, t, cx| {
                    let on = shell.settings.torrent_incoming;
                    h_flex()
                        .gap_3()
                        .items_center()
                        .child(
                            div()
                                .text_xs()
                                .text_color(if on { t.text_secondary } else { t.text_tertiary })
                                .child(tr("Port:")),
                        )
                        .child(
                            Input::new(&shell.torrent_port)
                                .small()
                                .w(rems(5.0))
                                .disabled(!on),
                        )
                        .child(shell.bool_switch_named(
                            "torrent-incoming",
                            tr("Accept incoming connections"),
                            on,
                            cx,
                            |this, on| this.settings.torrent_incoming = on,
                        ))
                        .into_any_element()
                },
            ),
            switch_item(
                entity.clone(),
                tr("Map the port on the router (UPnP)"),
                vec!["UPnP", "router", "port"],
                |shell| shell.settings.torrent_upnp,
                |shell, on| shell.settings.torrent_upnp = on,
            ),
            switch_item(
                entity.clone(),
                tr("Connect over uTP too (UDP)"),
                vec!["uTP", "UDP", "peers"],
                |shell| shell.settings.torrent_utp,
                |shell, on| shell.settings.torrent_utp = on,
            ),
            switch_item(
                entity.clone(),
                tr("Find peers through the DHT"),
                vec!["DHT", "peers", "trackers"],
                |shell| shell.settings.torrent_dht,
                |shell, on| shell.settings.torrent_dht = on,
            ),
            switch_item(
                entity.clone(),
                tr("Find peers on the local network"),
                vec!["LSD", "local", "peers"],
                |shell| shell.settings.torrent_lsd,
                |shell, on| shell.settings.torrent_lsd = on,
            ),
            switch_item(
                entity.clone(),
                tr("Use the proxy (Options → Proxy / Socks, SOCKS5)"),
                vec!["SOCKS5", "proxy", "Torrents"],
                |shell| shell.settings.torrent_proxy,
                |shell, on| shell.settings.torrent_proxy = on,
            ),
            row_item(
                entity.clone(),
                tr("Open magnet links and .torrent files with Mister Download Manager"),
                vec![tr("Magnet"), ".torrent", tr("Torrents")],
                |shell, t, cx| {
                    v_flex()
                        .gap_1()
                        .items_end()
                        .child(shell.bool_switch_named(
                            "torrent-associations",
                            tr("Open magnet links and .torrent files with Mister Download Manager"),
                            shell.settings.torrent_associations,
                            cx,
                            |this, on| match mdm_core::launch::associate_torrent_types(on) {
                                Ok(()) => {
                                    this.settings.torrent_associations = on;
                                    this.torrent_note.clear();
                                }
                                Err(why) => this.torrent_note = why,
                            },
                        ))
                        .when(!shell.torrent_note.is_empty(), |this| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(t.danger)
                                    .child(shell.torrent_note.clone()),
                            )
                        })
                        .into_any_element()
                },
            ),
            switch_item(
                entity.clone(),
                tr("Stop the torrent engine when no torrent is running"),
                vec!["idle", "engine", tr("Torrents")],
                |shell| shell.settings.torrent_stop_idle,
                |shell, on| shell.settings.torrent_stop_idle = on,
            ),
            row_item(
                entity.clone(),
                tr("Limit uploading for all torrents to"),
                vec![tr("Upload"), tr("Seed"), tr("Speed")],
                |shell, t, cx| {
                    let on = shell.settings.torrent_upload_on;
                    h_flex()
                        .gap_3()
                        .items_center()
                        .child(
                            Input::new(&shell.torrent_upload)
                                .small()
                                .w(rems(6.0))
                                .disabled(!on),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(if on { t.text_secondary } else { t.text_tertiary })
                                .child(tr("KBytes/sec")),
                        )
                        .child(shell.bool_switch_named(
                            "torrent-upload",
                            tr("Limit uploading for all torrents to"),
                            on,
                            cx,
                            |this, on| this.settings.torrent_upload_on = on,
                        ))
                        .into_any_element()
                },
            ),
            // A field with what the original writes under it: the address, the
            // refresh, and when a change lands.
            block_item(
                entity.clone(),
                tr("Block the addresses in this list (P2P or eMule format):"),
                vec!["blocklist", "P2P", "eMule", tr("Torrents")],
                |shell, t, _cx| {
                    v_flex()
                        .gap_2()
                        .child(Input::new(&shell.torrent_blocklist).w_full())
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.text_tertiary)
                                .child(tr(
                                    "Fetched again every 7 days. Changes apply when no torrent is running.",
                                )),
                        )
                        .into_any_element()
                },
            ),
            row_item(
                entity,
                tr("Custom trackers"),
                vec![tr("Trackers"), tr("Torrents"), tr("Public")],
                |shell, _t, _cx| {
                    Input::new(&shell.torrent_trackers)
                        .small()
                        .w(rems(18.0))
                        .into_any_element()
                },
            ),
        ],
        Section::Torrents => vec![
            switch_item(
                entity.clone(),
                tr("Keep sharing torrents after they finish"),
                vec![tr("Seed"), tr("Sharing"), tr("Torrents")],
                |shell| shell.settings.torrent_keep_sharing,
                |shell, on| shell.settings.torrent_keep_sharing = on,
            ),
            // The original's two sharing limits: its sentence, then the box.
            block_item(
                entity.clone(),
                tr("Stop sharing at a share ratio of"),
                vec![tr("Ratio"), tr("Seed"), tr("Sharing")],
                |shell, _t, cx| {
                    h_flex()
                        .gap_3()
                        .items_center()
                        .child(shell.bool_switch_named(
                            "torrent-stop-ratio",
                            tr("Stop sharing at a share ratio of"),
                            shell.settings.torrent_stop_ratio_on,
                            cx,
                            |this, on| this.settings.torrent_stop_ratio_on = on,
                        ))
                        .child(Input::new(&shell.torrent_ratio).small().w(rems(6.0)))
                        .into_any_element()
                },
            ),
            block_item(
                entity.clone(),
                tr("Stop sharing after sharing for"),
                vec![tr("Time"), tr("Seed"), tr("Sharing")],
                |shell, t, cx| {
                    h_flex()
                        .gap_3()
                        .items_center()
                        .child(shell.bool_switch_named(
                            "torrent-stop-minutes",
                            tr("Stop sharing after sharing for"),
                            shell.settings.torrent_stop_minutes_on,
                            cx,
                            |this, on| this.settings.torrent_stop_minutes_on = on,
                        ))
                        .child(Input::new(&shell.torrent_minutes).small().w(rems(6.0)))
                        .child(div().text_xs().text_color(t.text_tertiary).child(tr("minutes")))
                        .into_any_element()
                },
            ),
            switch_item(
                entity.clone(),
                tr("Accept incoming connections"),
                vec!["TCP", "peers", "Torrents"],
                |shell| shell.settings.torrent_incoming,
                |shell, on| shell.settings.torrent_incoming = on,
            ),
            number_item(
                entity.clone(),
                tr("Port:"),
                vec!["port", "listen", "TCP"],
                0.0,
                65535.0,
                |shell| f64::from(shell.settings.torrent_port),
                |shell, value| shell.settings.torrent_port = value as u16,
            ),
            switch_item(
                entity.clone(),
                tr("Map the port on the router (UPnP)"),
                vec!["UPnP", "router", "port"],
                |shell| shell.settings.torrent_upnp,
                |shell, on| shell.settings.torrent_upnp = on,
            ),
            switch_item(
                entity.clone(),
                tr("Connect over uTP too (UDP)"),
                vec!["uTP", "UDP", "peers"],
                |shell| shell.settings.torrent_utp,
                |shell, on| shell.settings.torrent_utp = on,
            ),
            switch_item(
                entity.clone(),
                tr("Find peers through the DHT"),
                vec!["DHT", "peers", "trackers"],
                |shell| shell.settings.torrent_dht,
                |shell, on| shell.settings.torrent_dht = on,
            ),
            switch_item(
                entity.clone(),
                tr("Find peers on the local network"),
                vec!["LSD", "local", "peers"],
                |shell| shell.settings.torrent_lsd,
                |shell, on| shell.settings.torrent_lsd = on,
            ),
            switch_item(
                entity.clone(),
                tr("Use the proxy (Options → Proxy / Socks, SOCKS5)"),
                vec!["SOCKS5", "proxy", "Torrents"],
                |shell| shell.settings.torrent_proxy,
                |shell, on| shell.settings.torrent_proxy = on,
            ),
            switch_item(
                entity.clone(),
                tr("Limit uploading for all torrents to"),
                vec![tr("Upload"), tr("Seed"), tr("Speed")],
                |shell| shell.settings.torrent_upload_on,
                |shell, on| shell.settings.torrent_upload_on = on,
            ),
            number_item(
                entity.clone(),
                tr("KBytes/sec"),
                vec![tr("Upload"), "speed", tr("Seed")],
                1.0,
                1_000_000.0,
                |shell| f64::from(shell.settings.torrent_upload_kb),
                |shell, value| shell.settings.torrent_upload_kb = value as u32,
            ),
            // The system's own handler switch, as the original has it, and the
            // engine that stops when nothing runs.
            block_item(
                entity.clone(),
                tr("Open magnet links and .torrent files with Mister Download Manager"),
                vec![tr("Magnet"), ".torrent", tr("Torrents")],
                |shell, t, cx| {
                    // Only a copy in an .app bundle can say this; elsewhere the
                    // switch is greyed, as the original greys what the system
                    // won't do.
                    let possible = mdm_core::launch::associations_possible();
                    v_flex()
                        .gap_2()
                        .child(
                            Switch::new("torrent-associations")
                                .label(tr(
                                    "Open magnet links and .torrent files with Mister Download Manager",
                                ))
                                .checked(shell.settings.torrent_associations)
                                .disabled(!possible)
                                .on_change(cx.listener(|this, on: &bool, _, cx| {
                                    match mdm_core::launch::associate_torrent_types(*on) {
                                        Ok(()) => {
                                            this.settings.torrent_associations = *on;
                                            this.torrent_note.clear();
                                        }
                                        // The system's words, not a sentence
                                        // this interface made up.
                                        Err(why) => this.torrent_note = why,
                                    }
                                    cx.notify();
                                })),
                        )
                        .when(!shell.torrent_note.is_empty(), |this| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(t.danger)
                                    .child(shell.torrent_note.clone()),
                            )
                        })
                        .into_any_element()
                },
            ),
            switch_item(
                entity.clone(),
                tr("Stop the torrent engine when no torrent is running"),
                vec!["idle", "engine", tr("Torrents")],
                |shell| shell.settings.torrent_stop_idle,
                |shell, on| shell.settings.torrent_stop_idle = on,
            ),
            // The original's blocklist field, in its words.
            block_item(
                entity.clone(),
                tr("Block the addresses in this list (P2P or eMule format):"),
                vec!["blocklist", "P2P", "eMule", tr("Torrents")],
                |shell, t, _cx| {
                    v_flex()
                        .gap_2()
                        .child(Input::new(&shell.torrent_blocklist).w_full())
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.text_tertiary)
                                .child(tr(
                                    "Fetched again every 7 days. Changes apply when no torrent is running.",
                                )),
                        )
                        .into_any_element()
                },
            ),
            block_item(
                entity,
                tr("Custom trackers"),
                vec![tr("Trackers"), tr("Torrents"), tr("Public")],
                |shell, _t, _cx| {
                    Input::new(&shell.torrent_trackers)
                        .w_full()
                        .into_any_element()
                },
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
            "portable",
            "Browser capture",
            "Register",
            "Extension",
            "System",
            "Launch at startup",
            "private",
            "delete confirmation",
            "General",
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
        Section::Downloads => vec!["Speed limit", "Speed", "download time"],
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
        Section::Sounds => vec!["Sounds", "sound", "Event", "Sound file"],
        Section::Regional => vec![
            "Regional", "date", "time", "12 hours", "24 hours", "language",
        ],
        Section::Archives => vec![
            "Extract archives",
            "archives",
            "Archives",
            "Extract",
            "7z",
            "RAR",
        ],
        Section::Helpers => vec!["Tools", "yt-dlp", "ffmpeg", "Video", "Quality", "Install"],
        Section::Torrents => vec![
            "Torrents",
            "Magnet",
            ".torrent",
            "SOCKS5",
            "Sharing",
            "Ratio",
            "Seed",
            "Upload",
            "DHT",
            "uTP",
            "UPnP",
            "Port",
            "LSD",
            "trackers",
        ],
        Section::Remote => vec!["Remote control", "remote", "pairing", "port", "phone"],
    }
}
