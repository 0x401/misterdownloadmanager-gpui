//! The settings views: three columns (sections, page, content) and every
//! page's controls. Split out of `shell.rs` so the shell holds the window and
//! the download list, while this module owns the preferences UI.
//!
//! Methods here are `impl Shell` in another module of the same crate; they
//! read and write the same Shell fields as the ones left behind.

use crate::shell::{
    Density, ProxyToggle, Section, Shell, SiteRuleInputs,
    data, field, home_dir, pill, query_host_status,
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
// The look-up is `tr`, not `t`: in this crate `t` is the theme's tokens.
use mdm_core::i18n::{self, fmt, tc, t as tr};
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

/// The interface's language: every catalog the suite ships (91 of them, each
/// by its own name), and the system's own language first.
fn language_item(entity: Entity<Shell>) -> SettingItem {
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
                let label = if *b == 0 { tr("No limit").to_string() } else { format!("{} MB/s", b / 1_000_000) };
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
    .description(tr("The whole program's download limit; it applies to running downloads at once."))
    .keywords(["Speed limit", "Speed", "MB", "KB", "Downloads"])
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
        dropdown_item(entity.clone(), tr("Show on startup"), tr("Which page the program opens on."), vec![tr("Startup page"), tr("All Downloads"), tr("Unfinished"), tc("column", "Queue")],
            vec![(tr("All Downloads"), "all"), (tr("Unfinished"), "unfinished"), (tr("Queues"), "queues")],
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
        block_item(entity.clone(), tr("Portable mode"), tr("Downloads and settings travel with the program's folder."), vec!["data", tr("portable")], |_shell, t, _cx| {
            field(t, tr("Current"), if mdm_core::store::portable_dir().is_some() { tr("Portable mode").to_string() } else { tr("Standard mode").to_string() }).into_any_element()
        }),
        block_item(entity.clone(), tr("Browser capture"), tr("The extension hands downloads to this program."), vec![tr("Extension"), tr("Register"), tr("Receiver"), tr("Add-on")], |shell, t, cx| {
            v_flex().gap_2()
                .child(field(t, tr("Receiver"), if shell.browser_ipc.is_some() { tr("Ready").to_string() } else { tr("Off").to_string() }))
                .child(field(t, tr("Extension registered"), if shell.host_registered { tr("Registered").to_string() } else { tr("Not registered · press the button below").to_string() }))
                .child(field(t, tr("Extensions found"), if shell.extension_browsers.is_empty() { tr("None found").to_string() } else {
                    shell.extension_browsers.iter().map(|(name, version)| format!("{name}{}", if version.is_empty() { String::new() } else { format!(" v{version}") })).collect::<Vec<_>>().join("、")
                }))
                .child(shell.host_button(t, cx))
                .into_any_element()
        }),
        block_item(entity.clone(), tr("Crash reports"), tr("Errors are written to the crashes folder."), vec!["crashes", tr("crash")], |_shell, t, _cx| {
            field(t, tr("Latest"), mdm_core::crash::latest().map(|path| path.file_name().unwrap_or_default().to_string_lossy().into_owned()).unwrap_or_else(|| tr("No crash recorded").to_string())).into_any_element()
        }),
        switch_item(entity.clone(), tr("Remember the window's place"), tr("The window opens where and as large as it was last time."), vec![tr("Window position"), tr("Size"), tr("memory")],
            |shell| shell.settings.restore_window,
            |shell, on| shell.settings.restore_window = on,
        ),
        switch_item(entity.clone(), tr("Launch at startup"), tr("Start this program with the system."), vec![tr("System"), "LaunchAgent", tr("autostart")],
            |shell| shell.settings.launch_on_startup,
            |shell, on| {
                match mdm_core::launch::set(on) {
                    Ok(message) => { shell.settings.launch_on_startup = on; shell.general_note = message; }
                    Err(why) => shell.general_note = why,
                }
            },
        ),
        switch_item(entity.clone(), tr("Keep private downloads"), tr("A private window's downloads stay in the list after it closes."), vec![tr("System"), tr("private"), tr("private")],
            |shell| shell.settings.keep_private_downloads,
            |shell, on| shell.settings.keep_private_downloads = on,
        ),
        switch_item(entity.clone(), tr("Confirm before deleting"), tr("Ask before moving a download to the Trash."), vec![tr("System"), tr("Confirm"), tr("Trash")],
            |shell| shell.settings.confirm_delete,
            |shell, on| shell.settings.confirm_delete = on,
        ),
        block_item(entity, tr("Launch at startup status"), tr("How setting the launch at startup went last time."), vec![tr("System"), tr("Result")], |shell, t, _cx| {
            div().text_xs().text_color(t.text_tertiary)
                .child(if shell.general_note.is_empty() { tr("The launch setting hasn't been changed yet").to_string() } else { shell.general_note.clone() })
                .into_any_element()
        }),
    ]
}

/// Independent items for the remaining simple pages.
fn simple_items(section: Section, entity: Entity<Shell>) -> Vec<SettingItem> {
    match section {
        Section::Appearance => vec![
            dropdown_item(entity.clone(), tc("menu", "Theme"), tr("The interface's colours."), vec![tr("Light"), tr("Dark"), tr("Appearance")],
                vec![(tr("Light"), "light"), (tr("Dark"), "dark")],
                |shell| if shell.dark { "dark" } else { "light" },
                |shell, value| shell.dark = value == "dark",
            ),
            dropdown_item(entity, tr("List density"), tr("How tall each row of the list is."), vec![tr("Compact"), tr("Cozy"), tr("Density")],
                vec![(tr("Compact"), "compact"), (tr("Regular"), "regular"), (tr("Cozy"), "cozy")],
                |shell| match shell.density { Density::Compact => "compact", Density::Regular => "regular", Density::Cozy => "cozy" },
                |shell, value| {
                    shell.density = match value {
                        "compact" => Density::Compact, "cozy" => Density::Cozy, _ => Density::Regular,
                    };
                },
            ),
        ],
        Section::Downloads => vec![
            number_item(entity.clone(), tr("Downloads at a time"), tr("How many downloads run at once; the rest wait."), vec![tr("concurrent"), tr("count"), tr("queue")],
                mdm_core::settings::MIN_ACTIVE as f64, mdm_core::settings::MAX_ACTIVE as f64,
                |shell| shell.settings.active() as f64,
                |shell, value| shell.settings.max_active = value,
            ),
            speed_item(entity),
        ],
        Section::Sounds => vec![
            switch_item(entity, tr("Play a sound when a download finishes"), tr("A short sound plays when a download finishes."), vec![tr("Sounds"), tr("sound"), tr("sound")],
                |shell| shell.settings.sound_on_done,
                |shell, on| shell.settings.sound_on_done = on,
            ),
        ],
        Section::Regional => vec![language_item(entity)],
        Section::Archives => vec![
            switch_item(entity.clone(), tr("Extract archives"), tr("Zip, tar and the like are extracted to a folder of the same name when they finish."), vec!["zip", "tar", tr("Archives")],
                |shell| shell.settings.auto_extract,
                |shell, on| shell.settings.auto_extract = on,
            ),
            switch_item(entity, tr("Keep the archive"), tr("The archive downloaded stays after extracting."), vec![tr("Keep"), tr("Delete")],
                |shell| shell.settings.keep_archive,
                |shell, on| shell.settings.keep_archive = on,
            ),
        ],
        Section::FileTypes => vec![
            block_item(entity, tr("A folder per file type"), tr("Each category can have a folder of its own."), vec![tr("Category"), tr("Folder"), tr("Folder")], |shell, t, cx| {
                v_flex().gap_2().children(Category::ALL.into_iter().map(|c| shell.rule_row(t, c, cx)).collect::<Vec<_>>()).into_any_element()
            }),
        ],
        Section::SaveTo => vec![
            block_item(entity, tr("Save to"), tr("New downloads are saved in this folder."), vec![tr("default folder"), tr("Desktop"), tr("Documents"), tr("Movies")], |shell, t, cx| {
                v_flex().gap_3()
                    .child(field(t, tr("Current"), shell.settings.save_to.display().to_string()))
                    .child(h_flex().gap_1().children(
                        [(tr("Downloads"), "Downloads"), (tr("Desktop"), "Desktop"), (tr("Documents"), "Documents"), (tr("Movies"), "Movies")]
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
            number_item(entity.clone(), tr("Connections per download"), tr("How many connections one download may open at once (1–32)."), vec![tr("Segments"), tr("concurrent"), tr("Connection")],
                mdm_core::settings::MIN_CONNECTIONS as f64, mdm_core::settings::MAX_CONNECTIONS as f64,
                |shell| shell.settings.connections() as f64,
                |shell, value| shell.settings.max_connections = value,
            ),
            block_item(entity, tr("Site rules"), tr("Per site: connections, user agent, headers, browser-like connections."), vec![tr("Headers"), tr("Browser-like"), "User-Agent", tr("site")], |shell, t, cx| {
                v_flex().gap_2()
                    .child(h_flex().gap_1()
                        .child(div().flex_1().min_w_0().text_xs().text_color(t.text_tertiary).child(tr("Site")))
                        .child(div().w(px(48.)).text_xs().text_color(t.text_tertiary).child(tr("Connection")))
                        .child(div().flex_1().min_w_0().text_xs().text_color(t.text_tertiary).child("User-Agent"))
                        .child(div().flex_1().min_w_0().text_xs().text_color(t.text_tertiary).child(tr("Headers")))
                        .child(div().w(px(24.))))
                    .children((0..shell.settings.site_rules.len()).map(|ix| shell.site_rule_row(t, ix, cx)).collect::<Vec<_>>())
                    .child(Button::new("site-rule-add").label(tr("Add a rule")).small()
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
            .description(tr("New downloads take this route; the ones already going stay as they are."))
            .keywords(["Proxy", "Socks", "PAC", "system proxy"]);
            let note_item = block_item(entity.clone(), tr("Proxy status"), tr("Whether the proxy as set can be used."), vec![tr("Proxy"), tr("Status")], |shell, t, _cx| {
                let ready = shell.settings.proxy.ready();
                let note = match shell.settings.proxy.mode {
                    ProxyMode::None => tr("Straight to the network, no proxy."),
                    ProxyMode::System => tr("The proxy the system's network settings give."),
                    ProxyMode::Manual if ready => tr("The address works; new downloads go through this proxy."),
                    ProxyMode::Manual => tr("Fill in an address with a port, and tick at least one scheme."),
                    ProxyMode::Pac if ready => tr("The script is ready; it decides the proxy for each address."),
                    ProxyMode::Pac => tr("The script needs a FindProxyForURL function."),
                };
                div().text_xs().text_color(if ready { t.text_tertiary } else { t.danger }).child(note).into_any_element()
            });
            let manual_item = block_item(entity.clone(), tr("Manual"), tr("Write it as http://host:port."), vec![tr("Address"), tr("UserName"), tr("Password"), "HTTP", "Socks"], |shell, t, cx| {
                if shell.settings.proxy.mode != ProxyMode::Manual {
                    return div().into_any_element();
                }
                v_flex().gap_3()
                    .child(shell.proxy_input(t, tr("Address"), &shell.proxy_url))
                    .child(shell.proxy_input(t, tr("UserName"), &shell.proxy_user))
                    .child(shell.proxy_input(t, tr("Password"), &shell.proxy_password))
                    .child(h_flex().gap_2().items_center()
                        .child(div().w(px(64.)).flex_shrink_0().text_xs().text_color(t.text_tertiary).child(tr("For")))
                        .child(Button::new("proxy-http").label("HTTP")
                            .when(shell.settings.proxy.http, |b| b.primary()).when(!shell.settings.proxy.http, |b| b.ghost())
                            .on_click(cx.listener(|this, _, _, cx| { this.settings.proxy.http = !this.settings.proxy.http; this.persist_settings(); cx.notify(); })))
                        .child(Button::new("proxy-https").label("HTTPS")
                            .when(shell.settings.proxy.https, |b| b.primary()).when(!shell.settings.proxy.https, |b| b.ghost())
                            .on_click(cx.listener(|this, _, _, cx| { this.settings.proxy.https = !this.settings.proxy.https; this.persist_settings(); cx.notify(); }))))
                    .into_any_element()
            });
            let pac_item = block_item(entity, tr("Automatic configuration script"), tr("Paste the PAC script."), vec!["PAC", tr("Script"), "FindProxyForURL"], |shell, t, _cx| {
                if shell.settings.proxy.mode != ProxyMode::Pac {
                    return div().into_any_element();
                }
                v_flex().gap_3().child(shell.proxy_input(t, tr("Script"), &shell.proxy_script)).into_any_element()
            });
            vec![mode_item, note_item, manual_item, pac_item]
        }
        Section::Helpers => vec![
            block_item(entity.clone(), "yt-dlp", tr("Reads video sites and lists their qualities."), vec![tr("Video"), tr("Quality"), tr("Install")], |shell, t, cx| {
                shell.helper_group(t, mdm_core::helpers::HelperKind::YtDlp, tr("Reads video sites, lists their qualities and downloads videos."), cx).into_any_element()
            }),
            block_item(entity, "ffmpeg", tr("Joins picture and sound, and converts formats."), vec![tr("join"), tr("convert")], |shell, t, cx| {
                shell.helper_group(t, mdm_core::helpers::HelperKind::Ffmpeg, tr("Joins picture and sound, and converts formats; a copy installed on the system works too."), cx).into_any_element()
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
            "On startup", "Startup page", "Portable mode", "Browser capture", "Register", "Extension", "Crash reports", "Window position", "System", "Launch at startup", "private", "delete confirmation", "General",
        ],
        Section::Appearance => vec!["Theme", "Light", "Dark", "Density", "Appearance", "Compact", "Cozy"],
        Section::FileTypes => vec!["File types", "A folder per file type", "Category", "Folder", "Folder"],
        Section::SaveTo => vec!["Save to", "Save To", "default folder", "Downloads", "Desktop", "Documents", "Movies"],
        Section::Downloads => vec!["Simultaneous downloads", "concurrent", "Speed limit", "Speed", "download count"],
        Section::Connection => vec!["Connections", "Segments", "Site rules", "Headers", "Browser-like", "User-Agent"],
        Section::Proxy => vec!["Proxy", "Socks", "Manual", "Automatic configuration script", "PAC", "Address", "Username", "Password"],
        Section::Logins => vec!["Site logins", "Username", "Password", "Site"],
        Section::Accounts => vec!["Accounts", "Debrid", "login"],
        Section::Sounds => vec!["When a download finishes", "Sounds", "sound", "sound"],
        Section::Regional => vec!["Regional", "date", "time", "12 hours", "24 hours", "language"],
        Section::Archives => vec!["Extract archives", "The archive", "Archives", "Extract", "7z", "RAR"],
        Section::Helpers => vec!["Tools", "yt-dlp", "ffmpeg", "Video", "Quality", "Install"],
        Section::Remote => vec!["Remote control", "remote", "pairing", "port", "phone"],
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
                    SettingGroup::new().title(tr("When a download finishes")).item(
                        SettingItem::new(
                            tr("Play a sound"),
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
                        .description(tr("A sound plays when a download finishes.")),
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
                    tr("On startup"),
                    tr("Which page the program opens on."),
                    h_flex().gap_1().children(
                        [
                            (StartupView::All, tr("All Downloads")),
                            (StartupView::Unfinished, tr("Unfinished")),
                            (StartupView::Queues, tr("Queues")),
                        ]
                        .into_iter()
                        .map(|(view, label)| self.startup_choice(t, view, label, cx))
                        .collect::<Vec<_>>(),
                    ),
                ))
                .child(setting_group(
                    t,
                    tr("Portable mode"),
                    if mdm_core::store::portable_dir().is_some() {
                        tr("On: the download list, settings and queues live in the data folder beside the program.")
                    } else {
                        tr("Make a folder named data beside the program, restart, and the list travels with it.")
                    },
                    field(
                        t,
                        tr("Current"),
                        if mdm_core::store::portable_dir().is_some() {
                            tr("Portable mode").to_string()
                        } else {
                            tr("Standard mode").to_string()
                        },
                    ),
                ))
                .child(setting_group(
                    t,
                    tr("Browser capture"),
                    tr("Install our browser extension and register the local service, and the page's downloads and videos come here."),
                    v_flex()
                        .gap_2()
                        .child(field(
                            t,
                            tr("Receiver"),
                            if self.browser_ipc.is_some() {
                                tr("Ready").to_string()
                            } else {
                                tr("Off").to_string()
                            },
                        ))
                        .child(field(
                            t,
                            tr("Extension registered"),
                            if self.host_registered {
                                tr("Registered").to_string()
                            } else {
                                tr("Not registered · press the button below").to_string()
                            },
                        ))
                        .child(field(
                            t,
                            tr("Extensions found"),
                            if self.extension_browsers.is_empty() {
                                tr("None found").to_string()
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
                    tr("Crash reports"),
                    tr("An unexpected exit writes the error to the crashes folder."),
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
                    ),
                ))
                .child(setting_group(
                    t,
                    tr("Window position"),
                    tr("The window opens where and as large as you left it."),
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
                    tr("System"),
                    tr("Startup writes a LaunchAgent for you; how private downloads are cleared; what deleting asks first."),
                    v_flex()
                        .gap_2()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(div().w(px(96.)).text_xs().text_color(t.text_secondary).child(tr("Launch at startup")))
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
                                .child(div().w(px(96.)).text_xs().text_color(t.text_secondary).child(tr("Keep private downloads")))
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
                                .child(div().w(px(96.)).text_xs().text_color(t.text_secondary).child(tr("Confirm before deleting")))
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
                    tc("menu", "Theme"),
                    tr("Follow the system, or fix one."),
                    h_flex()
                        .gap_1()
                        .child(self.theme_choice(t, tr("Light"), false, cx))
                        .child(self.theme_choice(t, tr("Dark"), true, cx))
                        .child(pill(t, tr("Follow the system"), false)),
                ))
                .child(setting_group(
                    t,
                    tr("Density"),
                    tr("How tall each row of the list is."),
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
                    tr("A folder per file type"),
                    tr("Each category can have a folder of its own; Default follows the save folder."),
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
                    tr("Save to"),
                    tr("New downloads are saved in this folder."),
                    v_flex()
                        .gap_3()
                        .child(field(
                            t,
                            tr("Current"),
                            self.settings.save_to.display().to_string(),
                        ))
                        .child(
                            h_flex()
                                .gap_1()
                                .children(
                                    [(tr("Downloads"), "Downloads"), (tr("Desktop"), "Desktop"), (tr("Documents"), "Documents"), (tr("Movies"), "Movies")]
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
                    tr("Simultaneous downloads"),
                    tr("How many downloads run at once; the rest wait in the list."),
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
                    tr("Speed limit"),
                    tr("The whole program's download limit; it applies to running downloads at once."),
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
                    tr("When a download finishes"),
                    tr("A sound plays when a download finishes."),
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
                    tr("Extract archives"),
                    tr("Zip, tar, tar.gz and the like are extracted to a folder of the same name when they finish."),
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
                    tr("The archive"),
                    tr("Whether the archive stays after extracting."),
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
                    tr("Reads video sites, lists their qualities and downloads videos."),
                    cx,
                ))
                .child(self.helper_group(
                    t,
                    mdm_core::helpers::HelperKind::Ffmpeg,
                    tr("Joins picture and sound, and converts formats; a copy installed on the system works too."),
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
                    tr("Proxy mode"),
                    tr("New downloads take this route; the ones already going stay as they are."),
                    v_flex()
                        .gap_2()
                        .child(h_flex().gap_1().children(
                            [
                                (ProxyMode::None, tr("No proxy")),
                                (ProxyMode::System, tr("System")),
                                (ProxyMode::Manual, tr("Manual")),
                                (ProxyMode::Pac, tr("Automatic")),
                            ]
                            .into_iter()
                            .map(|(mode, label)| self.proxy_mode(t, mode, label, cx))
                            .collect::<Vec<_>>(),
                        ))
                        .child({
                            let ready = self.settings.proxy.ready();
                            let note = match self.settings.proxy.mode {
                                ProxyMode::None => tr("Straight to the network, no proxy."),
                                ProxyMode::System => tr("The proxy the system's network settings give."),
                                ProxyMode::Manual if ready => tr("The address works; new downloads go through this proxy."),
                                ProxyMode::Manual => tr("Fill in an address with a port, and tick at least one scheme."),
                                ProxyMode::Pac if ready => tr("The script is ready; it decides the proxy for each address."),
                                ProxyMode::Pac => tr("The script needs a FindProxyForURL function."),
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
                        tr("Manual"),
                        tr("Write it as http://host:port or socks5h://host:port."),
                        v_flex()
                            .gap_3()
                            .child(self.proxy_input(t, tr("Address"), &self.proxy_url))
                            .child(self.proxy_input(t, tr("UserName"), &self.proxy_user))
                            .child(self.proxy_input(t, tr("Password"), &self.proxy_password))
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
                                            .child(tr("For")),
                                    )
                                    .child(self.proxy_toggle(t, ProxyToggle::Http, cx))
                                    .child(self.proxy_toggle(t, ProxyToggle::Https, cx)),
                            ),
                    ));
                }
                if self.settings.proxy.mode == ProxyMode::Pac {
                    page = page.child(setting_group(
                        t,
                        tr("Automatic configuration script"),
                        tr("Paste the PAC script; it decides the proxy for each address."),
                        v_flex().gap_3().child(self.proxy_input(t, tr("Script"), &self.proxy_script)),
                    ));
                }
                page.into_any_element()
            }
            Section::Connection => v_flex()
                .gap_4()
                .child(setting_group(
                    t,
                    tr("Connections"),
                    tr("How many connections one download may open at once (1–32)."),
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
                    tr("Site rules"),
                    tr("Edit the table directly; a site is a domain or *.example.com, and the first rule wins."),
                    v_flex()
                        .gap_2()
                        .child(
                            h_flex()
                                .gap_1()
                                .child(div().flex_1().min_w_0().text_xs().text_color(t.text_tertiary).child(tr("Site")))
                                .child(div().w(px(48.)).text_xs().text_color(t.text_tertiary).child(tr("Connection")))
                                .child(div().flex_1().min_w_0().text_xs().text_color(t.text_tertiary).child("User-Agent"))
                                .child(div().flex_1().min_w_0().text_xs().text_color(t.text_tertiary).child(tr("Headers (Name: value, one per line)")))
                                .child(div().w(px(24.))),
                        )
                        .children(
                            (0..self.settings.site_rules.len())
                                .map(|ix| self.site_rule_row(t, ix, cx))
                                .collect::<Vec<_>>(),
                        )
                        .child(
                            Button::new("site-rule-add")
                                .label(tr("Add a rule"))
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
                    tr("This page's options arrive with M3."),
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
            (tr("Downloads"), "Downloads"),
            (tr("Desktop"), "Desktop"),
            (tr("Documents"), "Documents"),
            (tr("Movies"), "Movies"),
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
        self.rule_chip_active(t, category, target, tr("Default"), active, cx)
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
            .label(if on { tr("On") } else { tr("Off") })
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
            tr("Follow").to_string()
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
            tr("No limit").to_string()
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
        let label = if registered { tr("Remove") } else { tr("Register") };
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
                    "browser helper {} failed: {}",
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
                    .label(tr("Browser-like"))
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

impl Shell {
    /// One helper's card on the Helpers page: what is in use, an install
    /// button, and a field to point at a program the person already has.
    pub(crate) fn helper_group(
        &self,
        t: &Tokens,
        kind: mdm_core::helpers::HelperKind,
        hint: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let name = kind.label();
        let status = mdm_core::helpers::status(kind);
        let state = match &status {
            Some(info) => {
                let source = if info.chosen {
                    tr("(chosen)")
                } else if info.system {
                    tr("(system)")
                } else {
                    ""
                };
                format!(
                    "{} {}{}\n{}",
                    name,
                    data(&info.version),
                    source,
                    data(info.path.display())
                )
            }
            None => fmt(tr("{name}: not installed"), &[("name", tr(name))]),
        };
        let busy = self.helper_busy == Some(kind);
        let field = match kind {
            mdm_core::helpers::HelperKind::YtDlp => &self.helper_ytdlp_path,
            mdm_core::helpers::HelperKind::Ffmpeg => &self.helper_ffmpeg_path,
        };
        setting_group(
            t,
            name,
            hint,
            v_flex()
                .gap_2()
                .child(div().text_xs().child(state))
                .child(
                    h_flex()
                        .gap_1()
                        .child(
                            div()
                                .px_3()
                                .h(px(26.))
                                .flex()
                                .items_center()
                                .rounded(layout::RADIUS_MD)
                                .bg(if busy { t.neutral_soft } else { t.accent })
                                .text_color(if busy { t.text_tertiary } else { t.accent_fg })
                                .id(ElementId::Name(format!("helper-install-{name}").into()))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                    let Some(hub) = &this.video else { return };
                                    this.helper_busy = Some(kind);
                                    this.helper_status =
                                        fmt(tr("Installing {name}…"), &[("name", tr(name))]);
                                    hub.install_helper(kind, &this.settings.proxy);
                                    cx.notify();
                                }))
                                .child(if busy { tr("Installing…") } else { tr("Install / Update") }),
                        )
                        .when(status.as_ref().is_some_and(|s| s.chosen), |this| {
                            this.child(
                                div()
                                    .px_3()
                                    .h(px(26.))
                                    .flex()
                                    .items_center()
                                    .rounded(layout::RADIUS_MD)
                                    .border_1()
                                    .border_color(t.border)
                                    .text_xs()
                                    .text_color(t.text_secondary)
                                    .id(ElementId::Name(format!("helper-forget-{name}").into()))
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                        if let Some(hub) = &this.video {
                                            this.helper_status = hub.forget_helper(kind)
                                                .map(|_| {
                                                    fmt(
                                                        tr("{name} uses its default program again"),
                                                        &[("name", tr(name))],
                                                    )
                                                })
                                                .unwrap_or_else(|e| {
                                                    fmt(
                                                        tr("Could not restore it: {why}"),
                                                        &[("why", &data(e))],
                                                    )
                                                });
                                        }
                                        cx.notify();
                                    }))
                                    .child(tr("Restore default")),
                            )
                        }),
                )
                .child(Input::new(field).w_full())
                .child(
                    div()
                        .w(px(90.))
                        .px_3()
                        .h(px(26.))
                        .flex()
                        .items_center()
                        .rounded(layout::RADIUS_MD)
                        .border_1()
                        .border_color(t.border)
                        .text_xs()
                        .text_color(t.text_secondary)
                        .id(ElementId::Name(format!("helper-choose-{name}").into()))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            let path = match kind {
                                mdm_core::helpers::HelperKind::YtDlp =>
                                    this.helper_ytdlp_path.read(cx).value().to_string(),
                                mdm_core::helpers::HelperKind::Ffmpeg =>
                                    this.helper_ffmpeg_path.read(cx).value().to_string(),
                            };
                            if path.is_empty() {
                                this.helper_status = tr("Fill in the program's path first").into();
                            } else if let Some(hub) = &this.video {
                                this.helper_status = hub.choose_helper(kind, path.into())
                                    .map(|v| {
                                        fmt(
                                            tr("{name} {version} is the program now"),
                                            &[("name", tr(name)), ("version", &data(v))],
                                        )
                                    })
                                    .unwrap_or_else(|e| {
                                        fmt(
                                            tr("Could not set it: {why}"),
                                            &[("why", &data(e))],
                                        )
                                    });
                            }
                            let _ = window;
                            cx.notify();
                        }))
                        .child(tr("Use this program")),
                ),
        )
    }
}
