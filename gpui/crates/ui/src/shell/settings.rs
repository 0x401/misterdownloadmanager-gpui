//! The settings views: three columns (sections, page, content) and every
//! page's controls. A submodule of the shell, so it reads and writes the same
//! [`Shell`] state as the list without owning a second window.
//!
//! Methods here are `impl Shell` in another module of the same crate; they
//! read and write the same Shell fields as the ones left behind.

use super::{
    Density, ProxyToggle, Section, Shell, SiteRuleInputs, data, field, home_dir, pill,
    query_host_status,
};
use crate::theme::{Tokens, layout};
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::setting::{SettingField, SettingItem};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
// The look-up is `tr`, not `t`: in this crate `t` is the theme's tokens.
use mdm_core::Category;
use mdm_core::i18n::{self, fmt, t as tr, tc};
use mdm_core::settings::{ProxyMode, StartupView};

mod choices;
mod items;
mod siterules;

// The page's own building blocks, for the pages that stayed here.
pub(crate) use items::*;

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
        use gpui_kit::component::setting::{SelectIndex, SettingGroup, SettingPage, Settings};
        let shell = cx.entity();
        let selected = Section::ALL.iter().position(|s| *s == section).unwrap_or(0);
        let pages = Section::ALL.into_iter().map(|which| {
            let entity = shell.clone();
            if which == Section::Sounds {
                let getter = entity.clone();
                let setter = entity.clone();
                return SettingPage::new(which.label()).group(
                    SettingGroup::new()
                        .title(tr("When a download finishes"))
                        .item(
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
                return SettingPage::new(which.label())
                    .groups(items.into_iter().map(|item| SettingGroup::new().item(item)));
            }
            let fallback_entity = entity.clone();
            SettingPage::new(which.label()).group(
                SettingGroup::new().item(
                    SettingItem::render(move |_options, _window, app| {
                        app.update_entity(&fallback_entity, |shell, cx| {
                            let t = shell.tokens();
                            shell.page(&t, which, cx).into_any_element()
                        })
                    })
                    .keywords(
                        std::iter::once(which.label())
                            .chain(section_keywords(which).into_iter())
                            .collect::<Vec<_>>(),
                    ),
                ),
            )
        });
        let settings = Settings::new("mdm-settings")
            .pages(pages)
            .default_selected_index(SelectIndex {
                page_ix: selected,
                group_ix: None,
            });
        gpui_kit::RenderOnce::render(settings, window, cx)
    }
    pub(crate) fn page(&self, t: &Tokens, section: Section, cx: &mut Context<Self>) -> AnyElement {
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
                                .text_size(rems(0.9375))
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
                                .text_size(rems(0.9375))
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
                                .child(if busy {
                                    tr("Installing…")
                                } else {
                                    tr("Install / Update")
                                }),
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
                                    .on_click(cx.listener(
                                        move |this, _: &ClickEvent, _window, cx| {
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
                                        },
                                    ))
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
                                mdm_core::helpers::HelperKind::YtDlp => {
                                    this.helper_ytdlp_path.read(cx).value().to_string()
                                }
                                mdm_core::helpers::HelperKind::Ffmpeg => {
                                    this.helper_ffmpeg_path.read(cx).value().to_string()
                                }
                            };
                            if path.is_empty() {
                                this.helper_status = tr("Fill in the program's path first").into();
                            } else if let Some(hub) = &this.video {
                                this.helper_status = hub
                                    .choose_helper(kind, path.into())
                                    .map(|v| {
                                        fmt(
                                            tr("{name} {version} is the program now"),
                                            &[("name", tr(name)), ("version", &data(v))],
                                        )
                                    })
                                    .unwrap_or_else(|e| {
                                        fmt(tr("Could not set it: {why}"), &[("why", &data(e))])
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
