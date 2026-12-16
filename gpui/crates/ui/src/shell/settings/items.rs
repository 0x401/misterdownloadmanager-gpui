//! The setting rows themselves: one factory per control kind, and the
//! lists a page hands to gpui-kit's `Settings` so its search can match them.
//!
//! A row is a title and its control: the original Options dialog writes no
//! sentence under an item, so neither do these pages (the wording is its
//! own too, so the shared catalogs already hold the translations).

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::input::Textarea;
use gpui_kit::component::setting::{SettingField, SettingItem};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use mdm_core::i18n::{t as tr, tc};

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
        vec![("".into(), tr("System default").into())];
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
        tr("Speed Limiter"),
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

/// The same switch, with the sentence that explains it under the title: the
/// original keeps that one in a tooltip, which this interface says as the row's
/// description instead (#2487).
pub(crate) fn described_switch_item<F, G>(
    entity: Entity<Shell>,
    title: &'static str,
    description: &'static str,
    keywords: Vec<&'static str>,
    get: F,
    set: G,
) -> SettingItem
where
    F: Fn(&Shell) -> bool + 'static,
    G: Fn(&mut Shell, bool) + 'static,
{
    switch_item(entity, title, keywords, get, set).description(description)
}

/// The same switch, for a title that includes the category being edited.
pub(crate) fn named_switch_item<F, G>(
    entity: Entity<Shell>,
    title: String,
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
    .keywords(keywords)
}

/// Options → Sounds' events, in its order (and in `Settings::sounds`).
const SOUND_EVENTS: [&str; 4] = [
    "Download complete",
    "Download failed",
    "Queue processing started",
    "Queue processing stopped/finished",
];

/// One Independent SettingItem per block on the General page: the original's
/// page, in its own order, with its greyed rows greyed here too.
pub(crate) fn general_items(entity: Entity<Shell>) -> Vec<SettingItem> {
    vec![
        // One row, like every other switch: the portable copy's reason is the
        // system's, and the original greys the switch without a sentence.
        row_item(
            entity.clone(),
            tr("Launch Mister Download Manager on startup"),
            vec![tr("System"), "LaunchAgent", tr("autostart")],
            |shell, _t, cx| {
                let portable = mdm_core::store::portable_dir().is_some();
                Switch::new("launch-startup")
                    .accessibility_label(tr("Launch Mister Download Manager on startup"))
                    .checked(!portable && shell.settings.launch_on_startup)
                    .disabled(portable)
                    .on_change(cx.listener(|this, on: &bool, _, cx| {
                        if mdm_core::launch::set(*on).is_ok() {
                            this.settings.launch_on_startup = *on;
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            },
        ),
        described_switch_item(
            entity.clone(),
            tr("Keep download statistics"),
            tr("Checked, each download that finishes, fails or is removed before finishing is counted in Downloads → Statistics: its size, time, site name and outcome, kept on this computer only. Unchecked, nothing is counted"),
            vec![tr("Statistics"), tr("General")],
            |shell| shell.settings.stats_record,
            |shell, on| shell.settings.stats_record = on,
        ),
        switch_item(
            entity.clone(),
            tr("Offer to download links copied to the clipboard"),
            vec![tr("Clipboard"), tr("Copy"), tr("link")],
            |shell| shell.settings.clipboard_autostart,
            |shell, on| shell.settings.clipboard_autostart = on,
        ),
        // The original shows it greyed (D-021): an IDM-era Chrome policy that
        // has no meaning for a Manifest 3 extension. Shown, and greyed, here too.
        row_item(
            entity.clone(),
            tr("Extend the availability of Manifest 2 Chrome extensions"),
            vec![tr("Extension"), tr("Chrome"), tr("Manifest")],
            |shell, _t, _cx| {
                Switch::new("mv2-extensions")
                    .accessibility_label(tr(
                        "Extend the availability of Manifest 2 Chrome extensions",
                    ))
                    .checked(shell.settings.mv2_extensions)
                    .disabled(true)
                    .into_any_element()
            },
        ),
        switch_item(
            entity.clone(),
            tr("Use advanced browser integration"),
            vec![tr("Browser"), tr("Extension"), tr("capture")],
            |shell| shell.settings.advanced_integration,
            |shell, on| shell.settings.advanced_integration = on,
        ),
        switch_item(
            entity.clone(),
            tr("Confirm before deleting downloads"),
            vec![tr("System"), tr("Confirm"), tr("Downloads")],
            |shell| shell.settings.confirm_delete,
            |shell, on| shell.settings.confirm_delete = on,
        ),
        // #2661: a finished file deleted with its download goes for good
        // instead of to the system's bin. The question before deleting says
        // which; the original's tooltip is the row's description here.
        described_switch_item(
            entity.clone(),
            if cfg!(windows) {
                tr("Delete files for good, without the Recycle Bin")
            } else {
                tr("Delete files for good, without the Trash")
            },
            if cfg!(windows) {
                tr("Checked, a finished file deleted with its download is deleted for good and can't be restored; unchecked, it goes to the Recycle Bin where its drive has one. The question before deleting says which")
            } else {
                tr("Checked, a finished file deleted with its download is deleted for good and can't be restored; unchecked, it goes to the Trash where its drive has one. The question before deleting says which")
            },
            vec![tr("Delete"), tr("Trash"), tr("Recycle Bin"), tr("files")],
            |shell| shell.settings.delete_for_good,
            |shell, on| shell.settings.delete_for_good = on,
        ),
        switch_item(
            entity.clone(),
            tr("Keep private-window downloads in the list"),
            vec![tr("System"), tr("private"), tr("private")],
            |shell| shell.settings.keep_private_downloads,
            |shell, on| shell.settings.keep_private_downloads = on,
        ),
        // The tray's three: the window hides there, closing keeps the program
        // running, and a click on the icon opens the panel (or the window).
        switch_item(
            entity.clone(),
            tr("Minimize to the notification area"),
            vec![tr("Minimize"), tr("tray"), tr("menu bar")],
            |shell| shell.settings.minimize_to_tray,
            |shell, on| shell.settings.minimize_to_tray = on,
        ),
        switch_item(
            entity.clone(),
            tr("Keep running when closing the window"),
            vec![tr("Close"), tr("tray"), tr("quit")],
            |shell| shell.settings.close_to_tray,
            |shell, on| shell.settings.close_to_tray = on,
        ),
        switch_item(
            entity.clone(),
            tr("Show downloads when the notification area icon is clicked"),
            vec![tr("tray"), tr("menu bar"), tr("panel")],
            |shell| shell.settings.tray_panel,
            |shell, on| {
                shell.settings.tray_panel = on;
                // The icon reads the saved settings on its next poll; the
                // snapshot carries this frame's anyway.
                shell.publish_snapshot();
            },
        ),
        hotkey_item(entity.clone()),
        browsers_item(entity.clone()),
        keys_item(entity.clone()),
        menu_items_item(entity.clone()),
        panels_item(entity.clone()),
        transfer_item(entity),
    ]
}

/// Options → Export / Import settings (#1891): export to a file or the
/// clipboard, import from a file or the clipboard, and what never goes in it.
fn transfer_item(entity: Entity<Shell>) -> SettingItem {
    block_item(
        entity,
        tr("Export / Import settings"),
        vec![
            tr("Export settings"),
            tr("Import settings"),
            tr("Export to a file..."),
            tr("Copy as text"),
            tr("Import from a file..."),
            tr("Paste text"),
        ],
        |_shell, t, cx| {
            v_flex()
                .gap_3()
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("settings-export-file")
                                .label(tr("Export to a file..."))
                                .small()
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.export_settings_file(window, cx);
                                })),
                        )
                        .child(
                            Button::new("settings-copy-text")
                                .label(tr("Copy as text"))
                                .small()
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.copy_settings_text(window, cx);
                                })),
                        ),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("settings-import-file")
                                .label(tr("Import from a file..."))
                                .small()
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.import_settings_file(window, cx);
                                })),
                        )
                        .child(
                            Button::new("settings-paste-text")
                                .label(tr("Paste text"))
                                .small()
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.paste_settings_text(window, cx);
                                })),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(t.text_tertiary)
                        .child(tr(
                            "Never included: passwords and sign-ins (they stay in the system's keychain), addresses that carry a sign-in or a private key, the download list, and what belongs to this computer, such as window positions and trusted certificates.",
                        )),
                )
                .into_any_element()
        },
    )
}

/// "Shortcut to show or hide window:" with its box, which records the next
/// combination, and Clear, as the original's row has them.
fn hotkey_item(entity: Entity<Shell>) -> SettingItem {
    let getter = entity;
    SettingItem::render(move |_options, _window, app| {
        app.update_entity(&getter, |shell, cx| {
            let t = shell.tokens();
            let focus = shell.hotkey_focus.clone();
            let recording = shell.recording_hotkey;
            let supported = mdm_core::hotkey::supported();
            let saved = shell.settings.show_hide_hotkey.clone();
            let shown = if !supported {
                // As the original's box has it where no shortcut can be taken.
                tr("Windows and macOS").to_owned()
            } else if recording {
                tr("Press keys...").to_owned()
            } else if saved.is_empty() {
                tr("None").to_owned()
            } else {
                mdm_core::hotkey::Shortcut::parse(&saved).map_or(saved.clone(), |s| s.display())
            };
            // Only a saved combination can be somebody else's; while recording
            // the box already says what it waits for.
            let taken = supported && !recording && !saved.is_empty() && mdm_core::hotkey::taken();
            let label = if taken {
                tr("This shortcut is already in use")
            } else {
                tr("Shortcut to show or hide window:")
            };
            let faint = !supported || recording || saved.is_empty();
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .when(taken, |this| this.text_color(t.danger))
                        .child(label),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .id("hotkey-recorder")
                                .track_focus(&focus)
                                .h(rems(1.625))
                                .min_w(rems(7.5))
                                .px_2()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(layout::RADIUS_SM)
                                .border_1()
                                .border_color(if recording {
                                    t.accent
                                } else if taken {
                                    t.danger
                                } else {
                                    t.border_strong
                                })
                                .bg(t.surface_sunken)
                                .text_sm()
                                .when(faint, |this| this.text_color(t.text_tertiary))
                                .child(shown)
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    if !mdm_core::hotkey::supported() {
                                        return;
                                    }
                                    this.recording_hotkey = !this.recording_hotkey;
                                    if this.recording_hotkey {
                                        window.focus(&this.hotkey_focus, cx);
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("hotkey-clear")
                                .label(tr("Clear"))
                                .small()
                                .disabled(
                                    !mdm_core::hotkey::supported()
                                        || (saved.is_empty() && !recording),
                                )
                                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                    this.settings.show_hide_hotkey.clear();
                                    this.recording_hotkey = false;
                                    mdm_core::hotkey::set_taken(false);
                                    this.persist_settings();
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element()
        })
    })
    .keywords([
        "Shortcut",
        "hotkey",
        "keys",
        "General",
        "Cmd",
        "Ctrl",
        "Alt",
    ])
}

/// "Capture downloads from the following browsers:" — every browser of the
/// original's list with its own box — and the two buttons under it.
fn browsers_item(entity: Entity<Shell>) -> SettingItem {
    block_item(
        entity,
        tr("Capture downloads from the following browsers:"),
        vec![
            tr("Browser"),
            "Chrome",
            "Firefox",
            "Safari",
            "Edge",
            "Opera",
            tr("Extension"),
        ],
        |shell, _t, cx| {
            let mut list = v_flex().gap_1();
            for (ix, (name, on)) in shell.settings.browsers.iter().enumerate() {
                let name = name.clone();
                let on = *on;
                list = list.child(
                    Checkbox::new(ElementId::Name(
                        format!("capture-browser-{ix}").into(),
                    ))
                    .label(name)
                    .checked(on)
                    .on_click(cx.listener(move |this, checked: &bool, _window, cx| {
                        if let Some((_, on)) = this.settings.browsers.get_mut(ix) {
                            *on = *checked;
                        }
                        this.persist_settings();
                        cx.notify();
                    })),
                );
            }
            v_flex()
                .gap_3()
                .child(list)
                .child(
                    // "Add browser..." belongs to the extension's own settings
                    // in the original, and is greyed there; so here.
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("browser-test")
                                .label(tr("Test browser integration..."))
                                .small()
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.open_browser_test(window, cx);
                                })),
                        )
                        .child(
                            Button::new("browser-add")
                                .label(tr("Add browser..."))
                                .small()
                                .disabled(true),
                        ),
                )
                .into_any_element()
        },
    )
}

/// "Customize keys to prevent or force downloading with MDM": the Keys...
/// button opens the one switch behind it (Options → General → Keys in the
/// original).
fn keys_item(entity: Entity<Shell>) -> SettingItem {
    block_item(
        entity,
        tr("Customize keys to prevent or force downloading with MDM"),
        vec![tr("Keys..."), "Alt", tr("PDF")],
        |_shell, _t, cx| {
            h_flex()
                .justify_end()
                .child(
                    Button::new("general-keys")
                        .label(tr("Keys..."))
                        .small()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.open_keys_dialog(window, cx);
                        })),
                )
                .into_any_element()
        },
    )
}

/// The browser menu items: the extension's own settings in the original, and
/// greyed there (M8).
fn menu_items_item(entity: Entity<Shell>) -> SettingItem {
    block_item(
        entity,
        tr("Customize MDM menu items in context menu of browsers"),
        vec![tr("Menu"), tr("Context"), tr("Extension")],
        |_shell, _t, _cx| {
            h_flex()
                .justify_end()
                .child(
                    Button::new("general-menu-items")
                        .label(tr("Edit..."))
                        .small()
                        .disabled(true),
                )
                .into_any_element()
        },
    )
}

/// "Customize MDM Download panels in browsers": the download button over
/// videos, its size, its scale and the sites it stays off.
fn panels_item(entity: Entity<Shell>) -> SettingItem {
    block_item(
        entity,
        tr("Customize MDM Download panels in browsers"),
        vec![tr("Download panels"), tr("Video"), tr("Button size")],
        |shell, t, cx| {
            let size = shell.settings.video_panel_size();
            let state = if shell.settings.video_panel {
                tr(size.caption()).to_owned()
            } else {
                tr("Off").to_owned()
            };
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(t.text_tertiary)
                        .child(state),
                )
                .child(
                    Button::new("general-panels")
                        .label(tr("Edit..."))
                        .small()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.open_panels_dialog(window, cx);
                        })),
                )
                .into_any_element()
        },
    )
}


/// Independent items for the remaining simple pages.
pub(crate) fn simple_items(section: Section, entity: Entity<Shell>) -> Vec<SettingItem> {
    match section {
        Section::Downloads => vec![
            speed_item(entity.clone()),
            // #2674: every speed in Kbit/s, Mbit/s or Gbit/s, decimal as
            // lines are sold; the limit stays one typed in KBytes/s.
            switch_item(
                entity.clone(),
                tr("Show download speeds in bits per second (Mbit/s)"),
                vec![tr("speed"), tr("speed limit"), tr("bits"), tr("Mbit"), tr("Downloads")],
                |shell| shell.settings.speed_bits,
                |shell, on| {
                    shell.settings.speed_bits = on;
                    mdm_core::task::set_speed_bits(on);
                },
            ),
            // The original's own switch: a browser's hand-off waits in the Add
            // sheet instead of joining the list and starting at once.
            switch_item(
                entity.clone(),
                tr("Show start download dialog"),
                vec![tr("browser"), tr("dialog"), tr("Add new download")],
                |shell| shell.settings.show_start_dialog,
                |shell, on| shell.settings.show_start_dialog = on,
            ),
            // Only matters with the dialog off; the original greys it while
            // the dialog is on. Here it simply has no effect with it on.
            switch_item(
                entity.clone(),
                tr("Do not start downloading, only add files to the queue"),
                vec![tr("queue"), tr("start")],
                |shell| shell.settings.only_add_to_queue,
                |shell, on| shell.settings.only_add_to_queue = on,
            ),
            switch_item(
                entity.clone(),
                tr("Show download complete dialog"),
                vec![tr("complete"), tr("notification")],
                |shell| shell.settings.show_complete,
                |shell, on| shell.settings.show_complete = on,
            ),
            switch_item(
                entity.clone(),
                tr("Don't show pop-ups while a full-screen app or presentation is running"),
                vec![tr("full screen"), tr("popup"), tr("presentation")],
                |shell| shell.settings.hold_popups,
                |shell, on| shell.settings.hold_popups = on,
            ),
            // MDM's note under the four switches above (#741).
            row_item(
                entity.clone(),
                tr("Note: These settings don't relate to queue processing"),
                vec!["queue"],
                |_shell, _t, _cx| div().into_any_element(),
            ),
            switch_item(
                entity.clone(),
                tr("Start downloading immediately while displaying \"Download File Info\" dialog"),
                vec![tr("early"), tr("start")],
                |shell| shell.settings.start_immediately,
                |shell, on| shell.settings.start_immediately = on,
            ),
            switch_item(
                entity.clone(),
                tr("Show queue selection panel on pressing \"Download Later\" button"),
                vec![tr("queue"), tr("later")],
                |shell| shell.settings.queue_panel_later,
                |shell, on| shell.settings.queue_panel_later = on,
            ),
            switch_item(
                entity.clone(),
                tr("Show queue selection panel on closing batch download dialogs"),
                vec![tr("queue"), tr("batch")],
                |shell| shell.settings.queue_panel_batch,
                |shell, on| shell.settings.queue_panel_batch = on,
            ),
            switch_item(
                entity.clone(),
                tr("Ignore file modification time changes when resuming a download"),
                vec![tr("resume"), tr("time")],
                |shell| shell.settings.ignore_mtime,
                |shell, on| shell.settings.ignore_mtime = on,
            ),
            // Options → Downloads → "Exit MDM when all downloads finish"
            // (#2487): the same box the original puts under the one above.
            described_switch_item(
                entity.clone(),
                tr("Exit MDM when all downloads finish"),
                tr("When a download finishes and nothing else is downloading, waiting in a running queue or waiting for a queue's start time, MDM exits. Torrents that are only sharing don't keep it open, and exiting stops their sharing"),
                vec![tr("exit"), tr("quit"), tr("all downloads"), tr("finish")],
                |shell| shell.settings.exit_when_all_done,
                |shell, on| shell.settings.exit_when_all_done = on,
            ),
            dropdown_item(
                entity.clone(),
                tr("If a duplicate download link is added:"),
                vec![tr("duplicate"), tr("link")],
                vec![
                    (
                        tr("Show a dialog and ask what to do."),
                        "0",
                    ),
                    (
                        tr("Add the duplicate with a numbered file name"),
                        "1",
                    ),
                    (
                        tr("Add the duplicate and overwrite the existing file"),
                        "2",
                    ),
                    (
                        tr("If existing file is complete, show download complete dialog; otherwise resume it."),
                        "3",
                    ),
                ],
                |shell| match shell.settings.duplicate_action {
                    1 => "1",
                    2 => "2",
                    3 => "3",
                    _ => "0",
                },
                |shell, value| shell.settings.duplicate_action = value.parse().unwrap_or(0),
            ),
            // The original's "User-Agent for manually added downloads" and
            // its Automatic box in one row. The switch reads as "use my own
            // User-Agent": on is a custom one, off the engine's automatic one
            // (the setting itself is inverted — empty means automatic). Off
            // also disables the box, which keeps showing the agent in use.
            row_item(
                entity.clone(),
                tr("User-Agent for manually added downloads:"),
                vec!["User-Agent", tr("browser"), tr("Automatic")],
                |shell, _t, cx| {
                    let custom = !shell.settings.user_agent.trim().is_empty();
                    h_flex()
                        .w(rems(24.0))
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Input::new(&shell.user_agent_input).w_full().disabled(!custom)),
                        )
                        .child(
                            Switch::new("custom-user-agent")
                                .accessibility_label(tr("Use a custom User-Agent"))
                                .checked(custom)
                                .on_change(cx.listener(|this, on: &bool, window, cx| {
                                    if *on {
                                        // Start from the one the box shows.
                                        this.settings.user_agent =
                                            this.user_agent_input.read(cx).value().to_string();
                                    } else {
                                        this.settings.user_agent.clear();
                                        let automatic = mdm_engine::agent::automatic();
                                        this.user_agent_input.update(cx, |input, cx| {
                                            input.set_value(automatic, window, cx);
                                        });
                                    }
                                    this.persist_settings();
                                    cx.notify();
                                })),
                        )
                        .into_any_element()
                },
            ),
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
                tc("column", "Average speed"),
                vec![tr("column"), tr("Average speed"), tr("speed")],
                |shell| shell.settings.show_avg_speed,
                |shell, on| {
                    shell.settings.show_avg_speed = on;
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
                |shell, t, cx| {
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
                        // #2895: the program typed in was run, and said it
                        // isn't 7-Zip's command line program.
                        .when(!shell.seven_zip_fault.is_empty(), |this| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(t.danger)
                                    .child(shell.seven_zip_fault.clone()),
                            )
                        })
                        .when(!chosen.is_empty(), |this| {
                            this.child(
                                Button::new("seven-zip-auto")
                                    .label(tr("Find 7-Zip automatically"))
                                    .small()
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        this.settings.seven_zip_path.clear();
                                        this.seven_zip_checked = None;
                                        this.seven_zip_fault.clear();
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
        // File types and Save to are built in `complex_items`: both pages
        // need controls of their own, not a list of one block.
        Section::FileTypes | Section::SaveTo => Vec::new(),
        _ => Vec::new(),
    }
}

/// Independent items for the pages with larger controls.
pub(crate) fn complex_items(
    section: Section,
    entity: Entity<Shell>,
    proxy_mode: ProxyMode,
    save_cat_label: String,
    save_category: &str,
) -> Vec<SettingItem> {
    match section {
        Section::FileTypes => vec![
            block_item(
                entity.clone(),
                tr("Automatically start downloading the following file types:"),
                vec![tr("File types"), tr("Default")],
                |shell, _t, cx| {
                    v_flex()
                        .gap_2()
                        .child(Textarea::new(&shell.auto_types).h(rems(4.0)).w_full())
                        .child(
                            h_flex().justify_end().child(
                                Button::new("auto-types-default")
                                    .label(tr("Default"))
                                    .small()
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        let value = mdm_core::settings::default_auto_types();
                                        this.settings.auto_types = value.clone();
                                        let input = this.auto_types.clone();
                                        input.update(cx, |input, cx| {
                                            input.set_value(&value, window, cx);
                                        });
                                        this.persist_settings();
                                        cx.notify();
                                    })),
                            ),
                        )
                        .into_any_element()
                },
            ),
            block_item(
                entity.clone(),
                tr("Don't start downloading automatically from the following sites:"),
                vec![tr("Default"), tr("(separate names by spaces)")],
                |shell, t, cx| {
                    v_flex()
                        .gap_2()
                        .child(Textarea::new(&shell.excluded_sites).h(rems(3.0)).w_full())
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.text_tertiary)
                                .child(tr("(separate names by spaces)")),
                        )
                        .child(
                            h_flex().justify_end().child(
                                Button::new("excluded-sites-default")
                                    .label(tr("Default"))
                                    .small()
                                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                        let value = mdm_core::settings::default_excluded_sites();
                                        this.settings.excluded_sites = value.clone();
                                        let input = this.excluded_sites.clone();
                                        input.update(cx, |input, cx| {
                                            input.set_value(&value, window, cx);
                                        });
                                        this.persist_settings();
                                        cx.notify();
                                    })),
                            ),
                        )
                        .into_any_element()
                },
            ),
            block_item(
                entity.clone(),
                tr("Don't start downloading automatically from the following addresses:"),
                vec![tr("Edit list ..."), tr("File types")],
                |_shell, _t, cx| {
                    h_flex()
                        .justify_end()
                        .child(
                            Button::new("excluded-addresses-edit")
                                .label(tr("Edit list ..."))
                                .small()
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.open_addresses_dialog(window, cx);
                                })),
                        )
                        .into_any_element()
                },
            ),
            {
                let getter = entity.clone();
                let setter = entity;
                SettingItem::new(
                    tr("Don't take files smaller than (KB, 0 = any size):"),
                    SettingField::input(
                        move |app: &App| {
                            app.read_entity(&getter, |shell, _| {
                                shell.settings.capture_min_kb.to_string()
                            })
                            .into()
                        },
                        move |value: gpui_kit::SharedString, app: &mut App| {
                            app.update_entity(&setter, |shell, cx| {
                                shell.settings.capture_min_kb = value.parse().unwrap_or(0);
                                shell.persist_settings();
                                cx.notify();
                            });
                        },
                    ),
                )
                .keywords([tr("File types"), "KB"])
            },
        ],
        Section::SaveTo => {
            let readonly = super::category_readonly(save_category);
            let tabs_entity = entity.clone();
            let category_tabs = SettingItem::render(move |_options, _window, app| {
                app.update_entity(&tabs_entity, |shell, cx| {
                    let cats = save_categories(&shell.settings);
                    let selected = cats
                        .iter()
                        .position(|(key, _)| key == &shell.save_category)
                        .unwrap_or(0);
                    let labels: Vec<gpui_kit::SharedString> = cats
                        .iter()
                        .map(|(_, label)| label.clone().into())
                        .collect();
                    let bar = TabBar::new("save-category-tabs")
                        .underline()
                        .selected_index(selected)
                        .children(labels.into_iter().map(|label| Tab::new().label(label)))
                        .child(Tab::new().label("+").aria_label(tr("Add category")))
                        .on_click(cx.listener(|this, ix: &usize, _window, cx| {
                            let cats = save_categories(&this.settings);
                            if *ix == cats.len() {
                                this.save_category = super::add_save_category(&mut this.settings);
                            } else if let Some((key, _)) = cats.get(*ix) {
                                this.save_category = key.clone();
                            }
                            this.persist_settings();
                            cx.notify();
                        }));
                    let mut actions: Vec<AnyElement> = Vec::new();
                    if !super::category_readonly(&shell.save_category) {
                        actions.push(
                            Button::new("save-category-delete")
                                .label(tr("Delete category"))
                                .small()
                                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                    let key = this.save_category.clone();
                                    super::remove_save_category(&mut this.settings, &key);
                                    this.save_category = "general".to_owned();
                                    this.persist_settings();
                                    cx.notify();
                                }))
                                .into_any_element(),
                        );
                    }
                    actions.push(
                        Button::new("save-category-restore")
                            .label(tr("Restore the built-in categories"))
                            .small()
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                super::restore_builtin_categories(&mut this.settings);
                                this.save_category = "general".to_owned();
                                this.persist_settings();
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                    bar.suffix(h_flex().gap_2().children(actions)).into_any_element()
                })
            })
            .keywords([tr("Category"), tr("Save to")]);
            let name_getter = entity.clone();
            let name_setter = entity.clone();
            let name_item = SettingItem::new(
                tr("Name:"),
                SettingField::input(
                    move |app: &App| {
                        app.read_entity(&name_getter, |shell, _| {
                            super::save_category_label(&shell.settings, &shell.save_category).into()
                        })
                    },
                    move |value: gpui_kit::SharedString, app: &mut App| {
                        app.update_entity(&name_setter, |shell, cx| {
                            let key = shell.save_category.clone();
                            shell.save_category =
                                super::rename_save_category(&mut shell.settings, &key, &value);
                            shell.persist_settings();
                            cx.notify();
                        });
                    },
                ),
            )
            .disabled(readonly)
            .keywords([tr("Save to"), tr("Name:")]);
            let types_getter = entity.clone();
            let types_setter = entity.clone();
            let types_item = SettingItem::new(
                tr("File types:"),
                SettingField::input(
                    move |app: &App| {
                        app.read_entity(&types_getter, |shell, _| {
                            super::category_types_text(&shell.settings, &shell.save_category).into()
                        })
                    },
                    move |value: gpui_kit::SharedString, app: &mut App| {
                        app.update_entity(&types_setter, |shell, cx| {
                            let key = shell.save_category.clone();
                            super::set_save_category_types(&mut shell.settings, &key, &value);
                            shell.persist_settings();
                            cx.notify();
                        });
                    },
                ),
            )
            .disabled(readonly)
            .keywords([tr("Save to"), tr("File types:")]);
            let sites_getter = entity.clone();
            let sites_setter = entity.clone();
            let sites_item = SettingItem::new(
                tr("Sites:"),
                SettingField::input(
                    move |app: &App| {
                        app.read_entity(&sites_getter, |shell, _| {
                            super::category_sites_text(&shell.settings, &shell.save_category)
                                .into()
                        })
                    },
                    move |value: gpui_kit::SharedString, app: &mut App| {
                        app.update_entity(&sites_setter, |shell, cx| {
                            let key = shell.save_category.clone();
                            super::set_save_category_sites(&mut shell.settings, &key, &value);
                            shell.persist_settings();
                            cx.notify();
                        });
                    },
                ),
            )
            .disabled(readonly)
            .keywords([tr("Save to"), tr("Sites:")]);
            let category = save_cat_label;
            vec![
                category_tabs,
                name_item,
                types_item,
                sites_item,
                {
                    let getter = entity.clone();
                    SettingItem::render(move |_options, window, app| {
                        app.update_entity(&getter, |shell, cx| {
                            let key = shell.save_category.clone();
                            let label = fmt(
                                tr("Default download directory for \"{category}\" category"),
                                &[("category", &save_category_label(&shell.settings, &key))],
                            );
                            let folder = save_category_folder(&shell.settings, &key);
                            let input = shell.save_to_dir.clone();
                            if input.read(cx).value() != folder {
                                let value = folder.clone();
                                input.update(cx, |input, cx| {
                                    input.set_value(value, window, cx);
                                });
                            }
                            let title = label.clone();
                            h_flex()
                                .w_full()
                                .justify_between()
                                .items_center()
                                .gap_3()
                                .child(div().flex_1().min_w_0().text_sm().child(label))
                                .child(Input::new(&input).w(rems(18.0)))
                                .child(
                                    Button::new("save-folder-browse")
                                        .label(tr("Browse"))
                                        .small()
                                        .on_click(cx.listener(move |_, _: &ClickEvent, _window, cx| {
                                            let prompt = title.clone();
                                            cx.spawn(async move |this, cx| {
                                                let picked = cx
                                                    .background_executor()
                                                    .spawn(async move {
                                                        crate::shell::pick_folder(&prompt)
                                                    })
                                                    .await;
                                                if let Some(path) = picked {
                                                    let _ = this.update(cx, |this, cx| {
                                                        let key = this.save_category.clone();
                                                        super::set_save_category_folder(
                                                            &mut this.settings,
                                                            &key,
                                                            &path,
                                                        );
                                                        this.persist_settings();
                                                        cx.notify();
                                                    });
                                                }
                                            })
                                            .detach();
                                        })),
                                )
                                .into_any_element()
                        })
                    })
                },
                named_switch_item(
                    entity.clone(),
                    fmt(
                        tr("Change folder for \"{category}\" category on last selected"),
                        &[("category", &category)],
                    ),
                    vec![tr("Save to"), tr("Folder")],
                    |shell| shell.settings.change_folder_on_last,
                    |shell, on| shell.settings.change_folder_on_last = on,
                ),
                named_switch_item(
                    entity.clone(),
                    fmt(
                        tr("Save every download in \"{category}\" category's folder"),
                        &[("category", &category)],
                    ),
                    vec![tr("Save to"), tr("General")],
                    |shell| shell.settings.one_folder,
                    |shell, on| shell.settings.one_folder = on,
                ),
                named_switch_item(
                    entity.clone(),
                    tr("Set file creation date as provided by the server").to_owned(),
                    vec![tr("Save to"), tr("Date")],
                    |shell| shell.settings.set_creation_date,
                    |shell, on| shell.settings.set_creation_date = on,
                ),
                named_switch_item(
                    entity,
                    tr("Mark downloaded files as coming from the internet").to_owned(),
                    vec![tr("Save to"), "Gatekeeper"],
                    |shell| shell.settings.mark_downloads,
                    |shell, on| shell.settings.mark_downloads = on,
                ),
            ]
        }
        Section::Connection => vec![
            number_item(
                entity.clone(),
                tr("Default max. conn. number"),
                vec![tr("concurrent"), tr("Connection")],
                mdm_core::settings::MIN_CONNECTIONS as f64,
                mdm_core::settings::MAX_CONNECTIONS as f64,
                |shell| shell.settings.connections() as f64,
                |shell, value| shell.settings.max_connections = value,
            ),
            // Options → Connection's "Retries when a download fails" (#2694):
            // the original's tooltip, as the line under the box.
            SettingItem::new(
                tr("Retries when a download fails:"),
                SettingField::number_input(
                    gpui_kit::component::setting::NumberFieldOptions {
                        min: 0.0,
                        max: 20.0,
                        step: 1.0,
                    },
                    {
                        let getter = entity.clone();
                        move |app: &App| app.read_entity(&getter, |shell, _| shell.settings.retry_failed as f64)
                    },
                    {
                        let setter = entity.clone();
                        move |value: f64, app: &mut App| {
                            app.update_entity(&setter, |shell, cx| {
                                shell.settings.retry_failed = value.clamp(0.0, 20.0) as u32;
                                shell.persist_settings();
                                cx.notify();
                            });
                        }
                    },
                ),
            )
            .description(tr(
                "A download that fails because of the network, a busy or unreachable server or a timeout starts again by itself this many times, a short wait apart, and goes on from where it stopped. It keeps its place in its queue meanwhile. Never for a missing file, a refused password or a full disk. 0: off",
            ))
            .keywords([
                tr("Retries when a download fails:"),
                tr("Connection"),
                tr("network"),
            ]),
            block_item(
                entity,
                tr("Site rules"),
                vec![tr("Headers"), tr("Browser-like connection"), "User-Agent", tr("site")],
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
                |shell, on| {
                    // Switched here: the person chose, and is never asked
                    // (#2577).
                    shell.settings.torrent_keep_sharing = on;
                    shell.settings.torrent_share_asked = true;
                    shell.surfaces.share_ask = None;
                    if let Some(hub) = &shell.torrent {
                        hub.apply_sharing(&shell.settings);
                    }
                },
            ),
            switch_item(
                entity.clone(),
                tr("Pause sharing on metered connections (mobile data, hotspots)"),
                vec![tr("Metered"), tr("Sharing"), tr("Torrents")],
                |shell| shell.settings.torrent_metered_pause,
                |shell, on| shell.settings.torrent_metered_pause = on,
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
            // Discussion #2746: stop sharing a finished torrent once enough
            // other seeds have it, counted from trackers and peers met.
            row_item(
                entity.clone(),
                tr("Stop sharing once other seeds reach"),
                vec![tr("Other seeds"), tr("Seed"), tr("Sharing")],
                |shell, t, cx| {
                    let on = shell.settings.torrent_stop_seeds_on;
                    v_flex()
                        .gap_1()
                        .items_end()
                        .child(
                            h_flex()
                                .gap_3()
                                .items_center()
                                .child(
                                    Input::new(&shell.torrent_seeds)
                                        .small()
                                        .w(rems(6.0))
                                        .disabled(!on),
                                )
                                .child(shell.bool_switch_named(
                                    "torrent-stop-seeds",
                                    tr("Stop sharing once other seeds reach"),
                                    on,
                                    cx,
                                    |this, on| this.settings.torrent_stop_seeds_on = on,
                                )),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.text_tertiary)
                                .child(tr(
                                    "Seeds are peers that have the whole torrent. MDM counts them from what the trackers report and from the peers it meets.",
                                )),
                        )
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
            // Protocol encryption (MSE/PE, #2654): the original's own choice of
            // three, as its Torrent settings window has it. Changed here, it
            // applies to the connections made from then on, session or not.
            dropdown_item(
                entity.clone(),
                tr("Encryption:"),
                vec![tr("Encrypt"), "MSE", tr("Peers")],
                vec![
                    (tr("Prefer encrypted connections"), "prefer"),
                    (tr("Require encrypted connections"), "require"),
                    (tr("Off (plain connections only)"), "disabled"),
                ],
                |shell| mdm_core::settings::encryption_choice(shell.settings.torrent_encryption),
                |shell, value| {
                    shell.settings.torrent_encryption = mdm_core::settings::encryption_of(value);
                },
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
                            |this, on| match mdm_core::launch::set_torrent_handlers(
                                on,
                                !this.settings.torrent_no_magnets,
                            ) {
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
            // #2669: magnet links go to another program: the add-on leaves them
            // to the browser, and MDM stops pointing the system at itself for
            // them while .torrent files stay as the switch above has them.
            described_switch_item(
                entity.clone(),
                tr("Leave magnet links to another program"),
                tr("Magnet links from the browser and from other apps go to your other torrent program. .torrent files are not affected."),
                vec![tr("Magnet"), tr("Torrent"), tr("association")],
                |shell| shell.settings.torrent_no_magnets,
                |shell, on| {
                    shell.settings.torrent_no_magnets = on;
                    if shell.settings.torrent_associations {
                        match mdm_core::launch::set_torrent_handlers(true, !on) {
                            Ok(()) => shell.torrent_note.clear(),
                            Err(why) => shell.torrent_note = why,
                        }
                    }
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
                vec![tr("Upload"), tr("Seed"), tr("Transfer rate")],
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
            // #2577: at most half the measured upload speed; on by default.
            // The line under it says what was measured last.
            row_item(
                entity.clone(),
                tr("Use at most half of my upload speed (measured automatically)"),
                vec![tr("Upload"), tr("Speed"), tr("Sharing"), tr("Torrents")],
                |shell, t, cx| {
                    let on = shell.settings.torrent_upload_auto;
                    let measured = shell
                        .settings
                        .torrent_upload_measured
                        .iter()
                        .max_by_key(|m| m.at);
                    let note = match measured {
                        Some(m) if m.bounded => fmt(
                            tr("Measured {speed}, held back by your limit above: your limit applies."),
                            &[("speed", &mdm_core::rate(m.bps))],
                        ),
                        Some(m) => fmt(
                            tr("Measured: {speed}. Torrents upload at most {cap}."),
                            &[
                                ("speed", &mdm_core::rate(m.bps)),
                                (
                                    "cap",
                                    &mdm_core::rate(mdm_core::sharecap::cap_of(m.bps)),
                                ),
                            ],
                        ),
                        None => tr(
                            "Measured for 30 seconds the first time a torrent shares on each network.",
                        )
                        .to_owned(),
                    };
                    v_flex()
                        .gap_1()
                        .items_end()
                        .max_w(rems(24.0))
                        .child(shell.bool_switch_named(
                            "torrent-upload-auto",
                            tr("Use at most half of my upload speed"),
                            on,
                            cx,
                            |this, on| this.settings.torrent_upload_auto = on,
                        ))
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.text_tertiary)
                                .text_right()
                                .child(note),
                        )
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
                entity.clone(),
                tr("Custom trackers"),
                vec![tr("Trackers"), tr("Torrents"), tr("Public")],
                |shell, _t, _cx| {
                    Input::new(&shell.torrent_trackers)
                        .small()
                        .w(rems(18.0))
                        .into_any_element()
                },
            ),
            // Peers banned by hand (#2738/#3071): a peer banned from a
            // torrent's Peers tab lands here; lines removed lift the ban.
            row_item(
                entity.clone(),
                tr("Banned peers"),
                vec![tr("Banned peers"), tr("Peers"), "ban", "block"],
                |_shell, _t, cx| {
                    Button::new("banned-peers-open")
                        .small()
                        .label(tr("Banned peers..."))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.open_banned_peers(window, cx);
                        }))
                        .into_any_element()
                },
            ),
            row_item(
                entity.clone(),
                tr("Add the .torrent files saved in this folder:"),
                vec![tr("Watched folder"), ".torrent", "watch"],
                |shell, _t, cx| {
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Input::new(&shell.torrent_watch_dir).w_full()),
                        )
                        .child(
                            Button::new("torrent-watch-browse")
                                .small()
                                .label(tr("Browse"))
                                .on_click(cx.listener(|_this, _: &ClickEvent, window, cx| {
                                    let prompt = tr("Watched folder for .torrent files").to_string();
                                    cx.spawn_in(window, async move |this, cx| {
                                        let picked = cx
                                            .background_executor()
                                            .spawn(async move { crate::shell::pick_folder(&prompt) })
                                            .await;
                                        if let Some(path) = picked {
                                            let _ = this.update_in(cx, |shell, window, cx| {
                                                shell.torrent_watch_dir.update(cx, |state, cx| {
                                                    state.set_value(&path, window, cx)
                                                });
                                                shell.settings.torrent_watch_dir = path;
                                                shell.persist_settings();
                                                cx.notify();
                                            });
                                        }
                                    })
                                    .detach();
                                })),
                        )
                        .into_any_element()
                },
            ),
            row_item(
                entity,
                tr("Add them without asking (every file, to the Torrents folder)"),
                vec![tr("Watched folder"), ".torrent", "watch"],
                |shell, _t, cx| {
                    h_flex()
                        .gap_3()
                        .items_center()
                        .child(shell.bool_switch_named(
                            "torrent-watch-quiet",
                            tr("Add them without asking (every file, to the Torrents folder)"),
                            shell.settings.torrent_watch_quiet,
                            cx,
                            |this, on| this.settings.torrent_watch_quiet = on,
                        ))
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
            "Export / Import settings",
        ],
        Section::FileTypes => vec![
            "File types",
            "Default",
            "Edit list ...",
            "KB",
        ],
        Section::SaveTo => vec![
            "Save to",
            "Category",
            "New",
            "Edit...",
            "Sites:",
            "Folder",
            "Browse",
            "General",
        ],
        Section::Downloads => vec![
            "Speed limit",
            "Speed",
            "download time",
            "queue",
            "duplicate",
            "User-Agent",
            "progress",
            "complete",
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
            "Watched folder",
            ".torrent",
        ],
        Section::Remote => vec!["Remote control", "remote", "pairing", "port", "phone"],
    }
}
