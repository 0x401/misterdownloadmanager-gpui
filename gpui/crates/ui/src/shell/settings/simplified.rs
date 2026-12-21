//! The Thunder-style settings window: five top tabs drawn from all fourteen
//! original settings sections, grouped into wider categories. Shown in its
//! own window while `Settings.simple_settings` is on; every control reads and
//! writes the same `Settings` fields as the advanced pages.

use gpui_kit::assets::IconName;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit_modern::Icon;
use gpui_kit_modern::components::button::Button;
use gpui_kit_modern::components::checkbox::Checkbox;
use gpui_kit_modern::components::radio::Radio;
use gpui_kit_modern::components::scroll::scrollbar_overlay;
use mdm_core::i18n::{t as tr, tc};

use super::*;

/// The five big tabs of the standalone settings window, merging the original
/// fourteen themes in the order Thunder's tab bar reads.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SimpleTab {
    /// 原：常规 + 区域 + 声音（含下载完成提示）
    General,
    /// 原：下载 + 文件类型 + 保存到 + 压缩包
    Downloads,
    /// 原：连接 + 代理 / SOCKS + 站点登录 + 账户
    Network,
    /// 原：种子
    Torrents,
    /// 原：常规中的浏览器/扩展项 + 帮助程序 + 远程控制
    BrowserTools,
}

impl SimpleTab {
    pub(crate) const ALL: [SimpleTab; 5] = [
        SimpleTab::General,
        SimpleTab::Downloads,
        SimpleTab::Network,
        SimpleTab::Torrents,
        SimpleTab::BrowserTools,
    ];

    pub(crate) fn index(self) -> usize {
        SimpleTab::ALL
            .iter()
            .position(|tab| *tab == self)
            .unwrap_or(0)
    }

    /// The original settings section a caller asks for, folded into the big
    /// tab that now holds it.
    pub(crate) fn from_section(section: Section) -> SimpleTab {
        match section {
            Section::General | Section::Regional | Section::Sounds => SimpleTab::General,
            Section::Downloads | Section::FileTypes | Section::SaveTo | Section::Archives => {
                SimpleTab::Downloads
            }
            Section::Connection | Section::Proxy | Section::Logins | Section::Accounts => {
                SimpleTab::Network
            }
            Section::Torrents => SimpleTab::Torrents,
            Section::Helpers | Section::Remote => SimpleTab::BrowserTools,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            SimpleTab::General => tc("simplified", "General"),
            SimpleTab::Downloads => tr("Downloads"),
            SimpleTab::Network => tr("Network & accounts"),
            SimpleTab::Torrents => tr("Torrents"),
            SimpleTab::BrowserTools => tr("Browser & tools"),
        }
    }

    fn icon(self) -> IconName {
        match self {
            SimpleTab::General => IconName::Settings,
            SimpleTab::Downloads => IconName::ArrowDown,
            SimpleTab::Network => IconName::Network,
            SimpleTab::Torrents => IconName::HardDrive,
            SimpleTab::BrowserTools => IconName::Settings2,
        }
    }
}

/// Browser rows on the Browser & tools tab: Thunder's three browsers mapped
/// to the capture entries in `Settings.browsers`.
const SIMPLE_BROWSERS: [(&str, &str); 3] = [
    ("Safari", "Apple Safari"),
    ("Google Chrome", "Google Chrome"),
    ("Microsoft Edge", "Microsoft Edge"),
];

fn divider(t: &Tokens) -> AnyElement {
    div()
        .w_full()
        .h(px(1.))
        .bg(t.border_strong.opacity(0.25))
        .into_any_element()
}

fn form_group(t: &Tokens, title: impl Into<SharedString>, rows: Vec<AnyElement>) -> AnyElement {
    h_flex()
        .w_full()
        .items_start()
        .gap(px(16.))
        .child(
            div()
                .w(px(124.))
                .flex_shrink_0()
                .pt(px(1.))
                .text_right()
                .text_size(rems(0.8125))
                .font_semibold()
                .text_color(t.text_primary)
                .child(title.into()),
        )
        .child(v_flex().flex_1().min_w_0().gap(px(12.)).children(rows))
        .into_any_element()
}

fn labeled_row(t: &Tokens, label: impl Into<SharedString>, control: AnyElement) -> AnyElement {
    h_flex()
        .w_full()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(rems(0.8125))
                .text_color(t.text_primary)
                .child(label.into()),
        )
        .child(control)
        .into_any_element()
}

fn check_row<F>(
    cx: &mut Context<Shell>,
    id: &'static str,
    label: impl Into<SharedString>,
    checked: bool,
    set: F,
) -> AnyElement
where
    F: Fn(&mut Shell, bool) + 'static,
{
    Checkbox::new(id)
        .label(label)
        .checked(checked)
        .text_size(rems(0.8125))
        .on_click(cx.listener(move |this, checked: &bool, _window, cx| {
            set(this, *checked);
            this.persist_settings();
            cx.notify();
        }))
        .into_any_element()
}

fn set_simple_max_active(this: &mut Shell, value: u32, cx: &mut Context<Shell>) {
    this.set_max_active(value, cx);
}

fn set_simple_max_connections(this: &mut Shell, value: u32, _cx: &mut Context<Shell>) {
    this.settings.max_connections = value.clamp(
        mdm_core::settings::MIN_CONNECTIONS,
        mdm_core::settings::MAX_CONNECTIONS,
    );
    this.persist_settings();
}

fn set_simple_retry_failed(this: &mut Shell, value: u32, _cx: &mut Context<Shell>) {
    this.settings.retry_failed = value.min(20);
    this.persist_settings();
}

fn simple_stepper_button(
    t: &Tokens,
    cx: &mut Context<Shell>,
    id: String,
    icon: IconName,
    enabled: bool,
    next: u32,
    set: fn(&mut Shell, u32, &mut Context<Shell>),
) -> AnyElement {
    let t = *t;
    div()
        .id(SharedString::from(id))
        .role(Role::Button)
        .w_full()
        .h(px(11.))
        .flex()
        .items_center()
        .justify_center()
        .when(enabled, move |this| {
            this.cursor_pointer()
                .hover(move |s| s.bg(t.neutral_soft))
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    set(this, next, cx);
                    cx.notify();
                }))
        })
        .child(
            Icon::new(icon)
                .with_size(px(10.))
                .text_color(t.dialog_accent.opacity(if enabled { 1.0 } else { 0.35 })),
        )
        .into_any_element()
}

/// Thunder-style compact number stepper: a white value box with stacked blue
/// chevrons on the right.
fn simple_number_stepper(
    t: &Tokens,
    cx: &mut Context<Shell>,
    id_prefix: &str,
    value: u32,
    min: u32,
    max: u32,
    set: fn(&mut Shell, u32, &mut Context<Shell>),
) -> AnyElement {
    let down = simple_stepper_button(
        t,
        cx,
        format!("{id_prefix}-down"),
        IconName::ChevronDown,
        value > min,
        value.saturating_sub(1),
        set,
    );
    let up = simple_stepper_button(
        t,
        cx,
        format!("{id_prefix}-up"),
        IconName::ChevronUp,
        value < max,
        value + 1,
        set,
    );

    h_flex()
        .w(px(96.))
        .h(px(26.))
        .flex_shrink_0()
        .rounded(px(5.))
        .border_1()
        .border_color(t.border_strong.opacity(0.55))
        .bg(t.surface)
        .overflow_hidden()
        .child(
            div()
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(rems(0.8125))
                .text_color(t.text_primary)
                .child(value.to_string()),
        )
        .child(
            v_flex()
                .w(px(22.))
                .h_full()
                .flex_shrink_0()
                .border_l_1()
                .border_color(t.border)
                .child(up)
                .child(down),
        )
        .into_any_element()
}

impl Shell {
    pub(crate) fn simple_tab_label(&self) -> &'static str {
        self.simple_tab.label()
    }

    /// Root of the standalone settings window: the simplified page plus the
    /// settings dialogs it can open (currently the browser integration test),
    /// which otherwise live on the main window's overlay layer.
    pub(crate) fn settings_window_content(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens();
        let dialog = self
            .surfaces
            .settings_dialog
            .as_ref()
            .map(|dialog| self.settings_dialog_view(&t, dialog, cx));
        v_flex()
            .relative()
            .size_full()
            .w_full()
            .h_full()
            .text_color(t.text_primary)
            .text_size(rems(0.8125))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" && this.surfaces.settings_dialog.is_some() {
                    this.surfaces.settings_dialog = None;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(self.simplified_settings(cx))
            .when_some(dialog, |this, dialog| this.child(dialog))
            .into_any_element()
    }

    pub(crate) fn simplified_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens();
        let dark = self.dark;
        let tab = self.simple_tab;
        let tabs = h_flex()
            .w_full()
            .h(px(54.))
            .justify_center()
            .items_center()
            .gap(px(10.))
            .children(SimpleTab::ALL.into_iter().map(|which| {
                let active = which == tab;
                let selected_bg = crate::theme::settings_tab_selected(dark);
                v_flex()
                    .id(SharedString::from(format!("simple-tab-{}", which.index())))
                    .role(Role::Button)
                    .aria_label(which.label())
                    .h(px(46.))
                    .min_w(px(64.))
                    .px(px(8.))
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .gap(px(1.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .when(active, move |this| this.bg(selected_bg))
                    .when(!active, move |this| {
                        this.hover(move |s| s.bg(t.neutral_soft))
                    })
                    .child(
                        Icon::new(which.icon())
                            .with_size(px(18.))
                            .text_color(if active { t.accent } else { t.text_secondary }),
                    )
                    .child(
                        div()
                            .text_size(rems(0.6875))
                            .text_color(if active { t.accent } else { t.text_secondary })
                            .child(which.label()),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        if this.simple_tab != which {
                            this.simple_tab = which;
                            this.simple_scroll = ScrollHandle::default();
                            cx.notify();
                        }
                    }))
            }));

        let body = match tab {
            SimpleTab::General => self.simple_general_page(&t, cx),
            SimpleTab::Downloads => self.simple_downloads_page(&t, cx),
            SimpleTab::Network => self.simple_network_page(&t, cx),
            SimpleTab::Torrents => self.simple_torrents_page(&t, cx),
            SimpleTab::BrowserTools => self.simple_browsers_page(&t, cx),
        };

        v_flex()
            .size_full()
            .min_w_0()
            .bg(crate::theme::settings_bg(dark))
            .child(
                v_flex()
                    .w_full()
                    .flex_shrink_0()
                    .bg(crate::theme::settings_bar(dark))
                    .border_b_1()
                    .border_color(t.border)
                    .child(tabs),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .w_full()
                    .child(
                        v_flex()
                            .id(SharedString::from(format!(
                                "simple-settings-scroll-{}",
                                tab.index()
                            )))
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.simple_scroll)
                            .child(body),
                    )
                    .child(scrollbar_overlay(
                        SharedString::from(format!("simple-settings-scrollbar-{}", tab.index())),
                        &self.simple_scroll,
                    )),
            )
            .into_any_element()
    }

    fn simple_page(&self, children: Vec<AnyElement>) -> AnyElement {
        v_flex()
            .w_full()
            .max_w(px(580.))
            .mx_auto()
            .px(px(20.))
            .pt(px(18.))
            .pb(px(28.))
            .gap(px(16.))
            .children(children)
            .into_any_element()
    }

    /// 通用：原常规基础项 + 托盘 + 声音 + 设置页面切换。
    fn simple_general_page(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let t = *t;
        let portable = mdm_core::store::portable_dir().is_some();

        let launch = Checkbox::new("simple-launch-startup")
            .label(tr("Launch Mister Download Manager on startup"))
            .checked(!portable && self.settings.launch_on_startup)
            .disabled(portable)
            .text_size(rems(0.8125))
            .on_click(cx.listener(|this, on: &bool, _window, cx| {
                if mdm_core::launch::set(*on).is_ok() {
                    this.settings.launch_on_startup = *on;
                    this.persist_settings();
                }
                cx.notify();
            }))
            .into_any_element();
        let stats = check_row(
            cx,
            "simple-stats-record",
            tr("Keep download statistics"),
            self.settings.stats_record,
            |this, on| this.settings.stats_record = on,
        );
        let clipboard = check_row(
            cx,
            "simple-clipboard-autostart",
            tr("Offer to download links copied to the clipboard"),
            self.settings.clipboard_autostart,
            |this, on| this.settings.clipboard_autostart = on,
        );

        let minimize = check_row(
            cx,
            "simple-minimize-to-tray",
            tr("Minimize to the notification area"),
            self.settings.minimize_to_tray,
            |this, on| this.settings.minimize_to_tray = on,
        );
        let close_to_tray = check_row(
            cx,
            "simple-close-to-tray",
            tr("Keep running when closing the window"),
            self.settings.close_to_tray,
            |this, on| this.settings.close_to_tray = on,
        );

        let sound_on = self.settings.sounds[0].0;
        let sound_file = self.settings.sounds[0].1.clone();
        let play_sound = check_row(
            cx,
            "simple-done-sound",
            tr("Play a sound when a download finishes"),
            sound_on,
            |this, on| this.settings.sounds[0].0 = on,
        );
        let mut sound_rows = vec![play_sound];
        if sound_on {
            let shown = std::path::Path::new(&sound_file)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let field = h_flex()
                .w(px(178.))
                .h(px(26.))
                .flex_shrink_0()
                .px(px(8.))
                .items_center()
                .rounded(px(5.))
                .border_1()
                .border_color(t.border_strong.opacity(0.55))
                .bg(t.surface)
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .truncate()
                        .text_size(rems(0.8125))
                        .text_color(if shown.is_empty() {
                            t.text_tertiary
                        } else {
                            t.text_primary
                        })
                        .child(if shown.is_empty() {
                            tr("No sound chosen").to_owned()
                        } else {
                            shown
                        }),
                );
            let choose = Button::new("simple-choose-done-sound")
                .label(tr("Choose sound"))
                .small()
                .on_click(cx.listener(|_this, _: &ClickEvent, _window, cx| {
                    cx.spawn(async move |this, cx| {
                        let picked = cx
                            .background_executor()
                            .spawn(async move { crate::shell::pick_sound_file() })
                            .await;
                        if let Some(path) = picked {
                            let _ = this.update(cx, |shell, cx| {
                                shell.settings.sounds[0] = (true, path);
                                shell.persist_settings();
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                }));
            sound_rows.push(
                h_flex()
                    .items_center()
                    .gap(px(8.))
                    .child(field)
                    .child(choose)
                    .into_any_element(),
            );
        }

        let advanced_mode = Checkbox::new("simple-use-advanced")
            .label(tr("Use advanced settings page"))
            .checked(!self.settings.simple_settings)
            .text_size(rems(0.8125))
            .on_click(cx.listener(|this, checked: &bool, _window, cx| {
                if *checked {
                    this.settings.simple_settings = false;
                    this.persist_settings();
                    this.go(Route::Settings(Section::General), cx);
                    // Close after this event finishes: removing the window
                    // whose listener is running cannot happen mid-update.
                    cx.defer(|cx| {
                        crate::settings_window::close(cx);
                        crate::settings_window::activate_main(cx);
                        cx.activate(true);
                    });
                    cx.notify();
                }
            }))
            .into_any_element();

        self.simple_page(vec![
            form_group(
                &t,
                tc("simplified", "General"),
                vec![launch, stats, clipboard],
            ),
            divider(&t),
            form_group(&t, tr("System tray"), vec![minimize, close_to_tray]),
            divider(&t),
            form_group(&t, tr("Sounds"), sound_rows),
            divider(&t),
            form_group(&t, tr("Settings page"), vec![advanced_mode]),
        ])
    }

    /// 下载：原下载 + 保存到（文件类型/压缩包后续迁入）。
    fn simple_downloads_page(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let t = *t;
        let active = self.settings.active() as u32;
        let max_active = simple_number_stepper(
            &t,
            cx,
            "simple-max-active",
            active,
            mdm_core::settings::MIN_ACTIVE,
            mdm_core::settings::MAX_ACTIVE,
            set_simple_max_active,
        );
        let mode = self.simple_download_mode(&t, cx);
        let auto_parse = check_row(
            cx,
            "simple-add-auto-parse",
            tr("Automatically parse torrent, video and gallery links in the new task dialog"),
            self.settings.add_auto_parse,
            |this, on| this.settings.add_auto_parse = on,
        );
        let complete = check_row(
            cx,
            "simple-show-complete",
            tr("Show download complete dialog"),
            self.settings.show_complete,
            |this, on| this.settings.show_complete = on,
        );

        let location = self.simple_download_location(&t, cx);
        let change_last = check_row(
            cx,
            "simple-change-folder-last",
            tr("Change folder to the last used folder"),
            self.settings.change_folder_on_last,
            |this, on| this.settings.change_folder_on_last = on,
        );

        self.simple_page(vec![
            form_group(
                &t,
                tr("Downloads"),
                vec![
                    labeled_row(
                        &t,
                        tr("Maximum number of simultaneous downloads"),
                        max_active,
                    ),
                    mode,
                    auto_parse,
                    complete,
                ],
            ),
            divider(&t),
            form_group(&t, tr("Download location"), vec![location, change_last]),
        ])
    }

    /// 网络与账号：原连接 + 代理 + 站点登录 + 账户（当前先迁入连接设置）。
    fn simple_network_page(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let t = *t;
        let connections = simple_number_stepper(
            &t,
            cx,
            "simple-max-connections",
            self.settings.connections() as u32,
            mdm_core::settings::MIN_CONNECTIONS,
            mdm_core::settings::MAX_CONNECTIONS,
            set_simple_max_connections,
        );
        let retries = simple_number_stepper(
            &t,
            cx,
            "simple-retry-failed",
            self.settings.retry_failed,
            0,
            20,
            set_simple_retry_failed,
        );

        self.simple_page(vec![form_group(
            &t,
            tr("Connection"),
            vec![
                labeled_row(&t, tr("Maximum connections per download"), connections),
                labeled_row(&t, tr("Retries when a download fails"), retries),
            ],
        )])
    }

    /// 种子：原种子分区。分享和关联项先迁入。
    fn simple_torrents_page(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let t = *t;
        let keep_sharing = check_row(
            cx,
            "simple-torrent-keep-sharing",
            tr("Keep sharing torrents after they finish"),
            self.settings.torrent_keep_sharing,
            |this, on| {
                this.settings.torrent_keep_sharing = on;
                this.settings.torrent_share_asked = true;
                this.surfaces.share_ask = None;
                if let Some(hub) = &this.torrent {
                    hub.apply_sharing(&this.settings);
                }
            },
        );
        let stop_idle = check_row(
            cx,
            "simple-torrent-stop-idle",
            tr("Stop the torrent engine when no torrent is running"),
            self.settings.torrent_stop_idle,
            |this, on| this.settings.torrent_stop_idle = on,
        );

        let on = self.settings.torrent_associations;
        let associations_box = Checkbox::new("simple-torrent-associations")
            .label(tr(
                "Open magnet links and .torrent files with Mister Download Manager",
            ))
            .checked(on)
            .text_size(rems(0.8125))
            .on_click(cx.listener(|this, checked: &bool, _window, cx| {
                match mdm_core::launch::set_torrent_handlers(
                    *checked,
                    !this.settings.torrent_no_magnets,
                ) {
                    Ok(()) => {
                        this.settings.torrent_associations = *checked;
                        this.torrent_note.clear();
                        this.persist_settings();
                    }
                    Err(why) => this.torrent_note = why,
                }
                cx.notify();
            }))
            .into_any_element();
        let associations = v_flex()
            .gap(px(4.))
            .child(associations_box)
            .when(!self.torrent_note.is_empty(), |this| {
                this.child(
                    div()
                        .text_xs()
                        .text_color(t.danger)
                        .child(self.torrent_note.clone()),
                )
            })
            .into_any_element();

        self.simple_page(vec![form_group(
            &t,
            tr("Torrents"),
            vec![keep_sharing, stop_idle, associations],
        )])
    }

    fn simple_download_location(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let path = self.settings.save_to.clone();
        let shown = path
            .file_name()
            .filter(|name| !name.is_empty())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());

        let field = h_flex()
            .w(px(178.))
            .h(px(26.))
            .flex_shrink_0()
            .px(px(8.))
            .gap(px(6.))
            .items_center()
            .rounded(px(5.))
            .border_1()
            .border_color(t.border_strong.opacity(0.55))
            .bg(t.surface)
            .child(
                Icon::new(IconName::Folder)
                    .with_size(px(14.))
                    .text_color(t.text_secondary),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(rems(0.8125))
                    .text_color(t.text_primary)
                    .child(shown),
            );

        let choose = Button::new("simple-choose-save-folder")
            .label(tr("Select save folder"))
            .small()
            .on_click(cx.listener(|_this, _: &ClickEvent, _window, cx| {
                let prompt = tr("Select save folder").to_string();
                cx.spawn(async move |this, cx| {
                    let picked = cx
                        .background_executor()
                        .spawn(async move { crate::shell::pick_folder(&prompt) })
                        .await;
                    if let Some(path) = picked {
                        let _ = this.update(cx, |shell, cx| {
                            super::set_save_category_folder(&mut shell.settings, "general", &path);
                            shell.persist_settings();
                            cx.notify();
                        });
                    }
                })
                .detach();
            }));

        h_flex()
            .w_full()
            .items_center()
            .gap(px(8.))
            .child(field)
            .child(choose)
            .into_any_element()
    }

    fn simple_download_mode(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let t = *t;
        let limit = self.settings.speed_limit;

        let unlimited = Radio::new("simple-speed-unlimited")
            .label(tr("No speed limit"))
            .checked(limit == 0)
            .text_size(rems(0.8125))
            .on_click(cx.listener(|this, checked: &bool, _window, cx| {
                if *checked {
                    this.set_global_speed_limit(0, cx);
                }
            }))
            .into_any_element();

        let limited = Radio::new("simple-speed-limited")
            .label(tr("Limit download speed"))
            .checked(limit > 0)
            .text_size(rems(0.8125))
            .on_click(cx.listener(|this, checked: &bool, _window, cx| {
                if *checked {
                    let current = this.settings.speed_limit;
                    let rate = if current > 0 { current } else { 1_000_000 };
                    this.set_global_speed_limit(rate, cx);
                }
            }))
            .into_any_element();

        let mut rows = vec![
            v_flex()
                .gap(px(8.))
                .child(unlimited)
                .child(limited)
                .into_any_element(),
        ];
        if limit > 0 {
            let chips = mdm_core::settings::SPEED_CHOICES
                .iter()
                .copied()
                .filter(|bytes| *bytes > 0)
                .map(|bytes| {
                    let selected = limit == bytes;
                    let label = format!("{} MB/s", bytes / 1_000_000);
                    div()
                        .id(SharedString::from(format!("simple-speed-{bytes}")))
                        .role(Role::Button)
                        .aria_label(label.clone())
                        .h(px(24.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .rounded(px(5.))
                        .border_1()
                        .border_color(if selected {
                            t.dialog_accent
                        } else {
                            t.border_strong.opacity(0.45)
                        })
                        .bg(if selected { t.accent_soft } else { t.surface })
                        .text_size(rems(0.75))
                        .text_color(if selected {
                            t.dialog_accent
                        } else {
                            t.text_secondary
                        })
                        .cursor_pointer()
                        .hover(move |s| s.border_color(t.dialog_accent))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            this.set_global_speed_limit(bytes, cx);
                        }))
                        .child(label)
                        .into_any_element()
                })
                .collect::<Vec<_>>();
            rows.push(h_flex().gap(px(6.)).children(chips).into_any_element());
        }

        v_flex().gap(px(10.)).children(rows).into_any_element()
    }

    fn simple_browsers_page(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let t = *t;
        let integration = check_row(
            cx,
            "simple-browser-integration",
            tr("Allow the browser extension to take over downloads"),
            self.settings.advanced_integration,
            |this, on| this.settings.advanced_integration = on,
        );
        let intro = form_group(&t, tr("Browser extension"), vec![integration]);

        let mut rows: Vec<AnyElement> = Vec::new();
        for (ix, (display, key)) in SIMPLE_BROWSERS.iter().enumerate() {
            let on = self
                .settings
                .browsers
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, on)| *on)
                .unwrap_or(false);
            let key = (*key).to_owned();
            let button = Button::new(ElementId::Name(
                format!("simple-browser-toggle-{ix}").into(),
            ))
            .label(if on { tr("Enabled") } else { tr("Enable") })
            .small()
            .selected(on)
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                if let Some((_, value)) = this
                    .settings
                    .browsers
                    .iter_mut()
                    .find(|(name, _)| name == &key)
                {
                    *value = !*value;
                }
                this.persist_settings();
                cx.notify();
            }));

            let row = h_flex()
                .w_full()
                .h(px(40.))
                .items_center()
                .gap(px(10.))
                .child(
                    div().w(px(26.)).flex().justify_center().child(
                        Icon::new(IconName::Globe)
                            .with_size(px(20.))
                            .text_color(t.text_secondary),
                    ),
                )
                .child(
                    div()
                        .w(px(112.))
                        .flex_shrink_0()
                        .text_size(rems(0.8125))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.text_primary)
                        .child((*display).to_owned()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(rems(0.75))
                        .text_color(t.text_secondary)
                        .child(if on {
                            tr("Download capture is on")
                        } else {
                            tr("Download capture is off")
                        }),
                )
                .child(button)
                .into_any_element();
            if ix > 0 {
                rows.push(divider(&t));
            }
            rows.push(row);
        }

        let show_start = check_row(
            cx,
            "simple-show-start-dialog",
            tr("Show the new task dialog before a browser download starts"),
            self.settings.show_start_dialog,
            |this, on| this.settings.show_start_dialog = on,
        );
        let confirm_group = form_group(&t, tr("Task confirmation"), vec![show_start]);

        let test = h_flex().w_full().justify_end().child(
            Button::new("simple-browser-test")
                .label(tr("Test browser integration..."))
                .small()
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.open_browser_test(window, cx);
                })),
        );

        self.simple_page(vec![
            intro,
            divider(&t),
            v_flex()
                .w_full()
                .gap(px(8.))
                .children(rows)
                .into_any_element(),
            divider(&t),
            confirm_group,
            test.into_any_element(),
        ])
    }
}
