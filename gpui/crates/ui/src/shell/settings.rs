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
use gpui_kit::base::Selectable as _;
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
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
                            tr("Restore window position"),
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
                                .child(div().w(rems(6.0)).text_xs().text_color(t.text_secondary).child(tr("Launch at startup")))
                                .child(self.on_off_choice(
                                    t,
                                    "launch-startup",
                                    tr("Launch at startup"),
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
                                .child(div().w(rems(6.0)).text_xs().text_color(t.text_secondary).child(tr("Keep private downloads")))
                                .child(self.on_off_choice(
                                    t,
                                    "keep-private",
                                    tr("Keep private downloads"),
                                    self.settings.keep_private_downloads,
                                    cx,
                                    |this, on| this.settings.keep_private_downloads = on,
                                )),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(div().w(rems(6.0)).text_xs().text_color(t.text_secondary).child(tr("Confirm before deleting")))
                                .child(self.on_off_choice(
                                    t,
                                    "confirm-delete",
                                    tr("Confirm before deleting"),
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
            Section::FileTypes => {
                let mut page = v_flex().gap_4().child(setting_group(
                    t,
                    tr("A folder per file type"),
                    tr("Each category can have a folder of its own; Default follows the save folder."),
                    v_flex().gap_2().children(
                        Category::ALL
                            .into_iter()
                            .map(|category| self.rule_row(t, category, cx))
                            .collect::<Vec<_>>(),
                    ),
                ));
                if !self.settings.custom_categories.is_empty() {
                    page = page.child(setting_group(
                        t,
                        tr("Custom categories"),
                        tr("Defined by --categories or MDM_CATEGORIES at launch; their extensions go to the folder they name."),
                        v_flex().gap_2().children(
                            self.settings
                                .custom_categories
                                .iter()
                                .map(|category| {
                                    div()
                                        .text_xs()
                                        .child(format!(
                                            "{}: {} → {}",
                                            category.name,
                                            category.types.join(" "),
                                            category
                                                .folder
                                                .as_ref()
                                                .map(|dir| dir.display().to_string())
                                                .unwrap_or_else(|| tr("Save To").to_string()),
                                        ))
                                        .into_any_element()
                                })
                                .collect::<Vec<_>>(),
                        ),
                    ));
                }
                page.into_any_element()
            }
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
                                .w(rems(2.25))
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
                .child(setting_group(
                    t,
                    tr("Download duration"),
                    tr("Show the time each download actually spent moving bytes as a column in the list."),
                    self.on_off_choice(
                        t,
                        "show-duration",
                        tr("Show Download duration column"),
                        self.settings.show_duration,
                        cx,
                        |this, on| {
                            this.settings.show_duration = on;
                            this.persist_settings();
                        },
                    ),
                ))
                .child(setting_group(
                    t,
                    tr("Video chapters"),
                    tr("Keep a video's chapters in the saved file (needs ffmpeg)."),
                    self.bool_switch(
                        "video-chapters",
                        tr("Embed chapters"),
                        self.settings.video_chapters,
                        cx,
                        |this, on| this.settings.video_chapters = on,
                    ),
                ))
                .child(setting_group(
                    t,
                    tr("Split chapters"),
                    tr("Save one file per chapter instead of one with them all."),
                    self.bool_switch(
                        "video-split-chapters",
                        tr("Split into chapters"),
                        self.settings.video_split_chapters,
                        cx,
                        |this, on| this.settings.video_split_chapters = on,
                    ),
                ))
                .into_any_element(),
            Section::Sounds => v_flex()
                .gap_4()
                .child(setting_group(
                    t,
                    tr("When a download finishes"),
                    tr("A sound plays when a download finishes."),
                    self.sound_choice(t, cx),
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
                            tr("Extract archives"),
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
                            tr("Keep the archive"),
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
                .child(self.helper_group(
                    t,
                    mdm_core::helpers::HelperKind::JsRuntime,
                    tr("Runs JavaScript for sites like YouTube so all video qualities are listed."),
                    cx,
                ))
                .child(self.helper_group(
                    t,
                    mdm_core::helpers::HelperKind::GalleryDl,
                    tr("Downloads the images of a gallery page into one folder."),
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
                                            .w(rems(4.0))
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
                                .w(rems(2.25))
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
                                .child(div().w(rems(3.0)).text_xs().text_color(t.text_tertiary).child(tr("Connection")))
                                .child(div().flex_1().min_w_0().text_xs().text_color(t.text_tertiary).child("User-Agent"))
                                .child(div().flex_1().min_w_0().text_xs().text_color(t.text_tertiary).child(tr("Headers (Name: value, one per line)")))
                                .child(div().w(rems(1.5))),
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
            Section::Logins => self.logins_page(t, cx),
            Section::Accounts => self.accounts_page(t, cx),
            Section::Remote => self.remote_page(t, cx),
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
    /// Remote control and the automation API. Both are off by default: the
    /// first opens a local-network listener, the second lets local programs
    /// list and change downloads.
    pub(crate) fn remote_page(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let api = self.on_off_choice(
            t,
            "automation-api",
            tr("Allow local programs to control downloads"),
            self.settings.automation_api,
            cx,
            |this, on| {
                this.settings.automation_api = on;
                this.persist_settings();
            },
        );
        let remote = self.on_off_choice(
            t,
            "remote-on",
            tr("Serve the remote page on the local network"),
            self.settings.remote_on,
            cx,
            |this, on| {
                this.settings.remote_on = on;
                this.persist_settings();
            },
        );
        let mut page = v_flex().gap_4();
        page = page.child(setting_group(
            t,
            tr("Automation API"),
            tr("The command line, MCP assistants and paired devices use this to list and control downloads. Off by default."),
            api,
        ));
        page = page.child(setting_group(
            t,
            tr("Remote control"),
            tr("Open the page shown here on a phone, then pair it with the code below. The page is served over HTTPS on your local network only."),
            v_flex()
                .gap_2()
                .child(remote)
                .child(self.text_field(t, tr("Port"), &self.remote_port))
                .child(self.text_field(t, tr("Listen address"), &self.remote_listen))
                .child(field(t, tr("Status"), self.remote_status.clone()))
                .child(field(
                    t,
                    tr("Address"),
                    if self.remote_urls.is_empty() {
                        tr("Not listening").to_string()
                    } else {
                        self.remote_urls.join("\n")
                    },
                ))
                .when_some(self.remote_fingerprint.clone(), |this, fp| {
                    this.child(field(t, tr("Certificate fingerprint"), fp))
                }),
        ));
        let pair_enabled = self.settings.remote_on;
        let mut pair_group = v_flex().gap_2().child(
            Button::new("remote-pair")
                .label(tr("Pair a device"))
                .small()
                .disabled(!pair_enabled)
                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                    mdm_core::remote::start_pairing();
                    this.poll_pair(cx);
                })),
        );
        if let Some((code, minutes)) = &self.pair_code {
            pair_group = pair_group.child(
                div()
                    .text_2xl()
                    .font_semibold()
                    .child(data(code)),
            ).child(
                div().text_xs().text_color(t.text_tertiary).child(fmt(
                    tr("Enter this code on the phone within {n} minutes."),
                    &[("n", &minutes.to_string())],
                )),
            );
        }
        if !self.pair_note.is_empty() {
            pair_group = pair_group.child(
                div().text_xs().text_color(t.text_secondary).child(self.pair_note.clone()),
            );
        }
        for device in &self.remote_devices {
            let id = device.id.clone();
            pair_group = pair_group.child(field(
                t,
                tr("Paired device"),
                format!("{} · {}", device.name, id),
            )).child(
                Button::new(ElementId::Name(format!("remote-forget-{id}").into()))
                    .label(tr("Forget"))
                    .small()
                    .ghost()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        mdm_core::remote::remove_device(&id);
                        this.pair_note = tr("Device forgotten.").to_string();
                        cx.notify();
                    })),
            );
        }
        page = page.child(setting_group(
            t,
            tr("Paired devices"),
            tr("A phone or another computer on the local network can add downloads after pairing."),
            pair_group,
        ));
        // Send to device: another MDM we give downloads to, and the ones
        // announced on the local network waiting to be paired with.
        let mut send_group = v_flex().gap_2();
        let peers = mdm_core::remote::peers();
        if peers.is_empty() {
            send_group = send_group.child(
                div()
                    .text_xs()
                    .text_color(t.text_tertiary)
                    .child(tr("No paired device to send to.")),
            );
        }
        for peer in peers {
            let id = peer.id.clone();
            let name = peer.name.clone();
            let url = peer.url.clone();
            send_group = send_group
                .child(field(t, tr("Paired device"), format!("{name} · {url}")))
                .child(
                    Button::new(ElementId::Name(format!("sendto-forget-{id}").into()))
                        .label(tr("Forget"))
                        .small()
                        .ghost()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            mdm_core::remote::forget_peer(&id);
                            this.pair_note = tr("Device forgotten.").to_string();
                            cx.notify();
                        })),
                );
        }
        for device in mdm_core::remote::found() {
            let address = device.urls.into_iter().next().unwrap_or_default();
            if address.is_empty() {
                continue;
            }
            let name = device.name;
            let fill = address.clone();
            send_group = send_group.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().flex_1().min_w_0().text_xs().child(name))
                    .child(
                        Button::new(ElementId::Name(format!("sendto-use-{address}").into()))
                            .label(tr("Use address"))
                            .small()
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.sendto_address.update(cx, |input, cx| {
                                    input.set_value(&fill, window, cx);
                                });
                                cx.notify();
                            })),
                    ),
            );
        }
        send_group = send_group
            .child(self.text_field(t, tr("Address"), &self.sendto_address))
            .child(self.text_field(t, tr("Pairing code"), &self.sendto_code))
            .child(
                Button::new("sendto-pair")
                    .label(tr("Pair with this device"))
                    .small()
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        let address = this.sendto_address.read(cx).value().to_string();
                        let code = this.sendto_code.read(cx).value().to_string();
                        if !address.trim().is_empty() && !code.trim().is_empty() {
                            this.cli_pairing = mdm_core::remote::pair_with(&address, &code);
                            this.cli_paired = Some(tr("Pairing...").to_string());
                        }
                        cx.notify();
                    })),
            )
            .child(self.text_field(t, tr("Send to device"), &self.sendto_device))
            .child(self.text_field(t, tr("Address to send"), &self.sendto_link))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("sendto-selected")
                            .label(tr("Send selected downloads"))
                            .small()
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                let device = this.sendto_device.read(cx).value().to_string();
                                this.send_selection(&device, cx);
                            })),
                    )
                    .child(
                        Button::new("sendto-link")
                            .label(tr("Send this link"))
                            .small()
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                let device = this.sendto_device.read(cx).value().to_string();
                                let url = this.sendto_link.read(cx).value().to_string();
                                if device.trim().is_empty() || url.trim().is_empty() {
                                    return;
                                }
                                if let Some(peer) = mdm_core::remote::peers()
                                    .into_iter()
                                    .find(|p| p.id == device || p.name.eq_ignore_ascii_case(&device))
                                {
                                    this.send_task_to_url(&url, &peer.id);
                                }
                                cx.notify();
                            })),
                    ),
            );
        if let Some(note) = &self.cli_paired {
            send_group = send_group.child(
                div()
                    .text_xs()
                    .text_color(t.text_tertiary)
                    .child(note.clone()),
            );
        }
        if !self.pair_note.is_empty() {
            send_group = send_group.child(
                div()
                    .text_xs()
                    .text_color(t.text_tertiary)
                    .child(self.pair_note.clone()),
            );
        }
        page = page.child(setting_group(
            t,
            tr("Send to device"),
            tr("Pair with another MDM on your network, then hand it downloads or links. A running download is sent when it finishes."),
            send_group,
        ));
        let (aria2_state, aria2_ok) = mdm_core::aria2::status();
        let aria2_on = self.on_off_choice(
            t,
            "aria2-on",
            tr("Answer aria2 RPC calls"),
            self.settings.aria2_on,
            cx,
            |this, on| {
                this.settings.aria2_on = on;
                this.persist_settings();
            },
        );
        let aria2_network = self.on_off_choice(
            t,
            "aria2-network",
            tr("Also listen on the local network"),
            self.settings.aria2_network,
            cx,
            |this, on| {
                this.settings.aria2_network = on;
                this.persist_settings();
            },
        );
        let aria2_pages = self.on_off_choice(
            t,
            "aria2-pages",
            tr("Allow web pages to call it"),
            self.settings.aria2_pages,
            cx,
            |this, on| {
                this.settings.aria2_pages = on;
                this.persist_settings();
            },
        );
        page.child(setting_group(
            t,
            tr("aria2 RPC"),
            tr("Programs made for aria2 (AriaNg, browser add-ons, scripts) can hand their downloads to MDM at the address below. They need the secret."),
            v_flex()
                .gap_2()
                .child(aria2_on)
                .child(self.text_field(t, tr("Port"), &self.aria2_port))
                .child(self.text_field(t, tr("Secret token"), &self.aria2_token))
                .child(
                    Button::new("aria2-new-secret")
                        .label(tr("New secret"))
                        .small()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            let secret = mdm_core::aria2::new_secret();
                            this.settings.aria2_token = secret.clone();
                            this.aria2_token.update(cx, |input, cx| {
                                input.set_value(&secret, window, cx);
                            });
                            this.persist_settings();
                            cx.notify();
                        })),
                )
                .child(aria2_network)
                .child(aria2_pages)
                .child(
                    div()
                        .text_xs()
                        .text_color(if aria2_ok { t.text_tertiary } else { t.danger })
                        .child(aria2_state),
                )
                .child(field(t, tr("Address"), mdm_core::aria2::url())),
        ))
        .into_any_element()
    }

    /// One labelled text field on a settings page.
    fn text_field(
        &self,
        t: &Tokens,
        label: &'static str,
        input: &Entity<InputState>,
    ) -> impl IntoElement {
        v_flex()
            .gap_1()
            .child(div().text_xs().text_color(t.text_tertiary).child(label))
            .child(Input::new(input).small().w_full())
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
            mdm_core::helpers::HelperKind::JsRuntime => &self.helper_runtime_path,
            mdm_core::helpers::HelperKind::GalleryDl => &self.helper_gallery_path,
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
                                .h(rems(1.625))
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
                                    .h(rems(1.625))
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
                        .w(rems(5.625))
                        .px_3()
                        .h(rems(1.625))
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
                                mdm_core::helpers::HelperKind::JsRuntime => {
                                    this.helper_runtime_path.read(cx).value().to_string()
                                }
                                mdm_core::helpers::HelperKind::GalleryDl => {
                                    this.helper_gallery_path.read(cx).value().to_string()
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

    /// Sites Logins: saved site→user/password entries, and a row to add one.
    pub(crate) fn logins_page(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let rows = self
            .settings
            .site_logins
            .iter()
            .enumerate()
            .map(|(ix, entry)| {
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .child(entry.site.clone()),
                    )
                    .child(
                        div()
                            .w(rems(7.0))
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(entry.user.clone()),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("login-del-{ix}").into()))
                            .label(tr("Remove"))
                            .small()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.remove_site_login(ix, cx);
                            })),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        v_flex()
            .gap_4()
            .child(setting_group(
                t,
                tr("Site logins"),
                tr("Needed by sites that ask for a name and password. Use the host, or *.example.com for subdomains, optionally with a path."),
                v_flex()
                    .gap_2()
                    .children(rows)
                    .child(self.proxy_input(t, tr("Site"), &self.login_site))
                    .child(self.proxy_input(t, tr("User"), &self.login_user))
                    .child(self.proxy_input(t, tr("Password"), &self.login_password))
                    .child(
                        Button::new("login-add")
                            .label(tr("Add login"))
                            .small()
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.add_site_login(window, cx);
                            })),
                    ),
            ))
            .into_any_element()
    }

    /// The Debrid accounts page: a switch, the accounts, and the add form.
    pub(crate) fn accounts_page(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        use mdm_core::debrid::ServiceKind;
        let rows = self
            .settings
            .debrid_accounts
            .iter()
            .enumerate()
            .map(|(ix, account)| {
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .child(format!("{} · {}", account.service.name(), account.user)),
                    )
                    .child(
                        div()
                            .w(rems(9.0))
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(account.state.clone()),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("debrid-toggle-{ix}").into()))
                            .label(if account.enabled { tr("Disable") } else { tr("Enable") })
                            .small()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.toggle_debrid(ix, cx);
                            })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("debrid-del-{ix}").into()))
                            .label(tr("Remove"))
                            .small()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.remove_debrid(ix, cx);
                            })),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        let service = ServiceKind::ALL[self.debrid_service.min(4)];
        let state = self.debrid_signin.clone().unwrap_or_default();
        let state_text = match &state {
            mdm_core::debrid::SignInState::Idle => String::new(),
            mdm_core::debrid::SignInState::Starting => tr("Asking the service for a code…").to_string(),
            mdm_core::debrid::SignInState::Waiting { code, page, .. } => {
                format!("{} · {code} · {page}", tr("Type this code at:"))
            }
            mdm_core::debrid::SignInState::Checking => tr("Checking the account…").to_string(),
            mdm_core::debrid::SignInState::Done { user, state, .. } => format!("{user}: {state}"),
            mdm_core::debrid::SignInState::Failed(why) => why.clone(),
        };
        v_flex()
            .gap_4()
            .child(setting_group(
                t,
                tr("Debrid accounts"),
                tr("Your own account at a Debrid service turns a file-host link into a direct download."),
                v_flex()
                    .gap_2()
                    .children(rows)
                    .child(h_flex().gap_1().items_center().children(
                        ServiceKind::ALL.iter().enumerate().map(|(ix, kind)| {
                            Button::new(ElementId::Name(format!("debrid-service-{ix}").into()))
                                .label(kind.name())
                                .small()
                                .selected(ix == self.debrid_service)
                                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                    this.debrid_service = ix;
                                    cx.notify();
                                }))
                                .into_any_element()
                        }).collect::<Vec<_>>(),
                    ))
                    .child(self.proxy_input(t, tr("API key or user:password"), &self.debrid_secret))
                    .child(self.proxy_input(t, tr("Account name (optional)"), &self.debrid_user))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("debrid-check")
                                    .label(tr("Check and add"))
                                    .small()
                                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                        this.add_debrid_key(cx);
                                    })),
                            )
                            .child(
                                Button::new("debrid-code")
                                    .label(tr("Sign in with a code"))
                                    .small()
                                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                        this.debrid_by_code(cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(format!("{} {}", service.token_page(), state_text)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(self.debrid_note.clone()),
                    ),
            ))
            .into_any_element()
    }

    fn persist_debrid(&mut self) {
        self.debrid
            .set_accounts(&self.settings.debrid_accounts, &self.settings.proxy);
        self.persist_settings();
    }

    fn add_site_login(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let site = self.login_site.read(cx).value().to_string();
        let user = self.login_user.read(cx).value().to_string();
        let password = self.login_password.read(cx).value().to_string();
        if site.trim().is_empty() || user.is_empty() {
            self.general_note = tr("Fill in the site and user.").to_string();
            cx.notify();
            return;
        }
        self.settings.site_logins.push(mdm_core::credentials::SiteLogin { site, user, password });
        self.login_site.update(cx, |input, cx| input.set_value("", window, cx));
        self.login_user.update(cx, |input, cx| input.set_value("", window, cx));
        self.login_password.update(cx, |input, cx| input.set_value("", window, cx));
        self.persist_settings();
        cx.notify();
    }

    fn remove_site_login(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix < self.settings.site_logins.len() {
            self.settings.site_logins.remove(ix);
            self.persist_settings();
            cx.notify();
        }
    }

    fn toggle_debrid(&mut self, ix: usize, cx: &mut Context<Self>) {
        if let Some(account) = self.settings.debrid_accounts.get_mut(ix) {
            account.enabled = !account.enabled;
            self.persist_debrid();
            cx.notify();
        }
    }

    fn remove_debrid(&mut self, ix: usize, cx: &mut Context<Self>) {
        if ix < self.settings.debrid_accounts.len() {
            self.settings.debrid_accounts.remove(ix);
            self.persist_debrid();
            cx.notify();
        }
    }

    fn add_debrid_key(&mut self, cx: &mut Context<Self>) {
        use mdm_core::debrid::{Credential, ServiceKind};
        let service = ServiceKind::ALL[self.debrid_service.min(4)];
        let secret = self.debrid_secret.read(cx).value().to_string();
        let credential = if service.signs_in_with_password() {
            let (user, password) = secret.split_once(':').unwrap_or((&secret, ""));
            Credential::Login { user: user.into(), password: password.into() }
        } else {
            Credential::Token { token: secret }
        };
        let id = self.settings.next_debrid_id();
        self.debrid.check_pasted(id, service, credential);
        self.debrid_note = tr("Checking the account…").to_string();
        cx.notify();
    }

    fn debrid_by_code(&mut self, cx: &mut Context<Self>) {
        use mdm_core::debrid::ServiceKind;
        let service = ServiceKind::ALL[self.debrid_service.min(4)];
        if !service.signs_in_by_code() {
            self.debrid_note = tr("This service signs in with its API key.").to_string();
            cx.notify();
            return;
        }
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.debrid.sign_in_by_code(self.settings.next_debrid_id(), service, stop);
        cx.notify();
    }
}
