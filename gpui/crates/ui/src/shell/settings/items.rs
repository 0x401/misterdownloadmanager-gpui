//! The setting rows themselves: one factory per control kind, and the
//! lists a page hands to gpui-kit's `Settings` so its search can match them.

use gpui_kit::component::setting::{SettingField, SettingItem};
use mdm_core::i18n::t as tr;

use super::*;

/// Wrap one existing control block as its own SettingItem, so gpui-kit's
/// search can match (and hide) it on its own instead of showing the whole page.
pub(crate) fn block_item<F>(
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
    .description(tr(
        "Every window's language. Follow the system uses the one the system is set to.",
    ))
    .keywords(["Language", "language", "Regional"])
}

/// A choice setting with gpui-kit's native Dropdown field. Values are plain
/// strings so any enum can be mapped in the get/set closures.
pub(crate) fn dropdown_item<F, G>(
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
    .description(hint)
    .keywords(
        std::iter::once(title)
            .chain(std::iter::once(hint))
            .chain(keywords.into_iter()),
    )
}

/// A bounded integer setting with gpui-kit's native NumberInput field.
pub(crate) fn number_item<F, G>(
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
    .description(hint)
    .keywords(
        std::iter::once(title)
            .chain(std::iter::once(hint))
            .chain(keywords.into_iter()),
    )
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
    .description(tr(
        "The whole program's download limit; it applies to running downloads at once.",
    ))
    .keywords(["Speed limit", "Speed", "MB", "KB", "Downloads"])
}

/// A boolean setting with gpui-kit's native Switch field. The getter and
/// setter reach the Shell through its entity, so there is no mirror state.
pub(crate) fn switch_item<F, G>(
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
pub(crate) fn general_items(entity: Entity<Shell>) -> Vec<SettingItem> {
    vec![
        dropdown_item(
            entity.clone(),
            tr("Show on startup"),
            tr("Which page the program opens on."),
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
            tr("Downloads and settings travel with the program's folder."),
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
            tr("The extension hands downloads to this program."),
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
            tr("Errors are written to the crashes folder."),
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
            tr("The window opens where and as large as it was last time."),
            vec![tr("Window position"), tr("Size"), tr("memory")],
            |shell| shell.settings.restore_window,
            |shell, on| shell.settings.restore_window = on,
        ),
        switch_item(
            entity.clone(),
            tr("Keep running when closing the window"),
            tr("Checked, a click on MDM's icon shows what is downloading, with Pause and Cancel, and a double click opens the window; unchecked, a click shows or hides the window"),
            vec![tr("System"), tr("menu bar"), tr("tray")],
            |shell| shell.settings.close_to_tray,
            |shell, on| shell.settings.close_to_tray = on,
        ),
        switch_item(
            entity.clone(),
            tr("Show downloads when the notification area icon is clicked"),
            tr("Checked, a click on MDM's icon shows what is downloading, with Pause and Cancel, and a double click opens the window; unchecked, a click shows or hides the window"),
            vec![tr("System"), tr("Downloads"), tr("tray")],
            |shell| shell.settings.tray_panel,
            |shell, on| shell.settings.tray_panel = on,
        ),
        switch_item(
            entity.clone(),
            tr("Launch at startup"),
            tr("Start this program with the system."),
            vec![tr("System"), "LaunchAgent", tr("autostart")],
            |shell| shell.settings.launch_on_startup,
            |shell, on| match mdm_core::launch::set(on) {
                Ok(message) => {
                    shell.settings.launch_on_startup = on;
                    shell.general_note = message;
                }
                Err(why) => shell.general_note = why,
            },
        ),
        switch_item(
            entity.clone(),
            tr("Keep private downloads"),
            tr("A private window's downloads stay in the list after it closes."),
            vec![tr("System"), tr("private"), tr("private")],
            |shell| shell.settings.keep_private_downloads,
            |shell, on| shell.settings.keep_private_downloads = on,
        ),
        switch_item(
            entity.clone(),
            tr("Confirm before deleting downloads"),
            tr("Delete the selected downloads (asks first)"),
            vec![tr("System"), tr("Confirm"), tr("Downloads")],
            |shell| shell.settings.confirm_delete,
            |shell, on| shell.settings.confirm_delete = on,
        ),
        block_item(
            entity,
            tr("Launch at startup status"),
            tr("How setting the launch at startup went last time."),
            vec![tr("System"), tr("Result")],
            |shell, t, _cx| {
                div()
                    .text_xs()
                    .text_color(t.text_tertiary)
                    .child(if shell.general_note.is_empty() {
                        tr("The launch setting hasn't been changed yet").to_string()
                    } else {
                        shell.general_note.clone()
                    })
                    .into_any_element()
            },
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
                tr("The interface's colours."),
                vec![tr("Light"), tr("Dark"), tr("Appearance")],
                vec![(tr("Light"), "light"), (tr("Dark"), "dark")],
                |shell| if shell.dark { "dark" } else { "light" },
                |shell, value| shell.dark = value == "dark",
            ),
            dropdown_item(
                entity,
                tr("List density"),
                tr("How tall each row of the list is."),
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
                tr("Downloads at a time"),
                tr("How many downloads run at once; the rest wait."),
                vec![tr("concurrent"), tr("count"), tr("queue")],
                mdm_core::settings::MIN_ACTIVE as f64,
                mdm_core::settings::MAX_ACTIVE as f64,
                |shell| shell.settings.active() as f64,
                |shell, value| shell.settings.max_active = value,
            ),
            speed_item(entity),
        ],
        Section::Sounds => vec![switch_item(
            entity,
            tr("Play a sound when a download finishes"),
            tr("A short sound plays when a download finishes."),
            vec![tr("Sounds"), tr("sound"), tr("sound")],
            |shell| shell.settings.sound_on_done,
            |shell, on| shell.settings.sound_on_done = on,
        )],
        Section::Regional => vec![language_item(entity)],
        Section::Archives => vec![
            switch_item(
                entity.clone(),
                tr("Extract archives"),
                tr(
                    "Zip, tar and the like are extracted to a folder of the same name when they finish.",
                ),
                vec!["zip", "tar", tr("Archives")],
                |shell| shell.settings.auto_extract,
                |shell, on| shell.settings.auto_extract = on,
            ),
            switch_item(
                entity,
                tr("Keep the archive"),
                tr("The archive downloaded stays after extracting."),
                vec![tr("Keep"), tr("Delete")],
                |shell| shell.settings.keep_archive,
                |shell, on| shell.settings.keep_archive = on,
            ),
        ],
        Section::FileTypes => vec![block_item(
            entity,
            tr("A folder per file type"),
            tr("Each category can have a folder of its own."),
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
            tr("New downloads are saved in this folder."),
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
pub(crate) fn complex_items(section: Section, entity: Entity<Shell>) -> Vec<SettingItem> {
    match section {
        Section::Connection => vec![
            number_item(
                entity.clone(),
                tr("Connections per download"),
                tr("How many connections one download may open at once (1–32)."),
                vec![tr("Segments"), tr("concurrent"), tr("Connection")],
                mdm_core::settings::MIN_CONNECTIONS as f64,
                mdm_core::settings::MAX_CONNECTIONS as f64,
                |shell| shell.settings.connections() as f64,
                |shell, value| shell.settings.max_connections = value,
            ),
            block_item(
                entity,
                tr("Site rules"),
                tr("Per site: connections, user agent, headers, browser-like connections."),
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
                tr("Proxy mode"),
                SettingField::dropdown(
                    vec![
                        ("none".into(), tr("No proxy").into()),
                        ("system".into(), tr("System").into()),
                        ("manual".into(), tr("Manual").into()),
                        ("pac".into(), tr("Automatic").into()),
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
            .description(tr(
                "New downloads take this route; the ones already going stay as they are.",
            ))
            .keywords(["Proxy", "Socks", "PAC", "system proxy"]);
            let note_item = block_item(
                entity.clone(),
                tr("Proxy status"),
                tr("Whether the proxy as set can be used."),
                vec![tr("Proxy"), tr("Status")],
                |shell, t, _cx| {
                    let ready = shell.settings.proxy.ready();
                    let note = match shell.settings.proxy.mode {
                        ProxyMode::None => tr("Straight to the network, no proxy."),
                        ProxyMode::System => tr("The proxy the system's network settings give."),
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
            );
            let manual_item = block_item(
                entity.clone(),
                tr("Manual"),
                tr("Write it as http://host:port."),
                vec![
                    tr("Address"),
                    tr("UserName"),
                    tr("Password"),
                    "HTTP",
                    "Socks",
                ],
                |shell, t, cx| {
                    if shell.settings.proxy.mode != ProxyMode::Manual {
                        return div().into_any_element();
                    }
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
                                        .child(tr("For")),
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
            );
            let pac_item = block_item(
                entity,
                tr("Automatic configuration script"),
                tr("Paste the PAC script."),
                vec!["PAC", tr("Script"), "FindProxyForURL"],
                |shell, t, _cx| {
                    if shell.settings.proxy.mode != ProxyMode::Pac {
                        return div().into_any_element();
                    }
                    v_flex()
                        .gap_3()
                        .child(shell.proxy_input(t, tr("Script"), &shell.proxy_script))
                        .into_any_element()
                },
            );
            vec![mode_item, note_item, manual_item, pac_item]
        }
        Section::Torrents => vec![
            block_item(
                entity.clone(),
                tr("Custom trackers"),
                tr("Added to every new public torrent. Private torrents are left alone."),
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
                tr("Magnet links and .torrent files run in the same session as the original app."),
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
                        .child(
                            div()
                                .text_xs()
                                .text_color(_t.text_tertiary)
                                .child(tr("Only a manual SOCKS5 proxy is used: an HTTP one would let UDP trackers and DHT go around it. Changing this takes effect at the next start.")),
                        )
                        .into_any_element()
                },
            ),
            block_item(
                entity.clone(),
                tr("Sharing limits"),
                tr("A finished torrent keeps sharing until one of these limits is reached; with none set it shares forever."),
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
                tr("Sent bytes divided by the bytes received, as a percentage (200% = 2.0)."),
                vec![tr("Ratio"), tr("Seed")],
                100.0,
                1000.0,
                |shell| f64::from(shell.settings.torrent_stop_ratio),
                |shell, value| shell.settings.torrent_stop_ratio = value,
            ),
            number_item(
                entity.clone(),
                tr("Minutes to share"),
                tr("How long a finished torrent is shared before it stops."),
                vec![tr("Time"), tr("Seed")],
                1.0,
                10080.0,
                |shell| f64::from(shell.settings.torrent_stop_minutes),
                |shell, value| shell.settings.torrent_stop_minutes = value,
            ),
            number_item(
                entity,
                tr("Combined upload cap (KB/s)"),
                tr("How fast all torrents together may send data; 0 means no cap."),
                vec![tr("Upload"), tr("Speed")],
                1.0,
                100_000.0,
                |shell| f64::from(shell.settings.torrent_upload_kb),
                |shell, value| shell.settings.torrent_upload_kb = value,
            ),
        ],
        Section::Helpers => {
            vec![
                block_item(
                    entity.clone(),
                    "yt-dlp",
                    tr("Reads video sites and lists their qualities."),
                    vec![tr("Video"), tr("Quality"), tr("Install")],
                    |shell, t, cx| {
                        shell.helper_group(t, mdm_core::helpers::HelperKind::YtDlp, tr("Reads video sites, lists their qualities and downloads videos."), cx).into_any_element()
                    },
                ),
                block_item(
                    entity.clone(),
                    "ffmpeg",
                    tr("Joins picture and sound, and converts formats."),
                    vec![tr("join"), tr("convert")],
                    |shell, t, cx| {
                        shell.helper_group(t, mdm_core::helpers::HelperKind::Ffmpeg, tr("Joins picture and sound, and converts formats; a copy installed on the system works too."), cx).into_any_element()
                    },
                ),
                block_item(
                    entity.clone(),
                    "Node.js",
                    tr("Runs JavaScript for video sites like YouTube."),
                    vec![tr("JavaScript"), tr("runtime"), tr("YouTube")],
                    |shell, t, cx| {
                        shell.helper_group(t, mdm_core::helpers::HelperKind::JsRuntime, tr("Runs JavaScript for sites like YouTube so all video qualities are listed."), cx).into_any_element()
                    },
                ),
                block_item(
                    entity,
                    "gallery-dl",
                    tr("Downloads the images of a gallery page."),
                    vec![tr("image"), tr("gallery"), tr("Install")],
                    |shell, t, cx| {
                        shell.helper_group(t, mdm_core::helpers::HelperKind::GalleryDl, tr("Downloads the images of a gallery page into one folder."), cx).into_any_element()
                    },
                ),
            ]
        }
        _ => Vec::new(),
    }
}

/// Search words for one section. gpui-kit searches only a SettingItem's
/// title, description and keywords. Since each section's view is one custom
/// item, list every block it holds here so a search for a block's name still
/// finds its page.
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
            "Torrents",
            "Magnet",
            ".torrent",
            "SOCKS5",
            "Sharing",
            "Ratio",
            "Seed",
            "Upload",
        ],
        Section::Remote => vec!["Remote control", "remote", "pairing", "port", "phone"],
    }
}
