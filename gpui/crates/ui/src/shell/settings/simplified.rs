//! The Thunder-style settings window: five top tabs drawn from all fourteen
//! original settings sections, grouped into wider categories. Shown in its
//! own borderless, fixed-size window while `Settings.simple_settings` is on;
//! every control reads and writes the same `Settings` fields as the advanced
//! pages.

use gpui_kit::assets::IconName;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit_modern::Icon;
use gpui_kit_modern::components::button::Button;
use gpui_kit_modern::components::checkbox::Checkbox;
use gpui_kit_modern::components::input::{TextArea as Textarea, TextInput as Input};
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

/// The four sound events, in `Settings::sounds` order.
const SIMPLE_SOUND_EVENTS: [&str; 4] = [
    "Download complete",
    "Download failed",
    "Queue processing started",
    "Queue processing stopped/finished",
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
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(12.))
                .children(rows),
        )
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

fn field_block(
    t: &Tokens,
    label: impl Into<SharedString>,
    control: impl IntoElement,
) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(4.))
        .child(
            div()
                .text_size(rems(0.75))
                .text_color(t.text_secondary)
                .child(label.into()),
        )
        .child(control)
        .into_any_element()
}

fn input_row(
    t: &Tokens,
    label: impl Into<SharedString>,
    input: &Entity<InputState>,
    width: f32,
) -> AnyElement {
    labeled_row(
        t,
        label,
        Input::new(input)
            .small()
            .w(px(width))
            .into_any_element(),
    )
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

fn radio_choice<F>(
    cx: &mut Context<Shell>,
    id: String,
    label: impl Into<SharedString>,
    checked: bool,
    pick: F,
) -> AnyElement
where
    F: Fn(&mut Shell) + 'static,
{
    Radio::new(ElementId::Name(id.into()))
        .label(label)
        .checked(checked)
        .text_size(rems(0.8125))
        .on_click(cx.listener(move |this, checked: &bool, _window, cx| {
            if *checked {
                pick(this);
                this.persist_settings();
                cx.notify();
            }
        }))
        .into_any_element()
}

fn choice_chip<F>(
    cx: &mut Context<Shell>,
    t: &Tokens,
    id: String,
    label: impl Into<SharedString>,
    selected: bool,
    pick: F,
) -> AnyElement
where
    F: Fn(&mut Shell) + 'static,
{
    let t = *t;
    let label = label.into();
    div()
        .id(SharedString::from(id))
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
            pick(this);
            this.persist_settings();
            cx.notify();
        }))
        .child(label)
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
    /// settings dialogs it can open, rendered on this window's overlay layer.
    pub(crate) fn settings_window_content(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens();
        let dialog = self
            .surfaces
            .settings_dialog
            .as_ref()
            .map(|dialog| self.settings_dialog_view(&t, dialog, cx));
        let toast = self.toast.as_ref().map(|toast| self.toast_view(&t, toast));
        v_flex()
            .relative()
            .size_full()
            .w_full()
            .h_full()
            .text_color(t.text_primary)
            .text_size(rems(0.8125))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if this.recording_hotkey {
                    let keys = &event.keystroke;
                    let ctrl = keys.modifiers.control;
                    let alt = keys.modifiers.alt;
                    let shift = keys.modifiers.shift;
                    let cmd = keys.modifiers.platform;
                    let key = keys.key.as_str();
                    cx.stop_propagation();
                    if !(ctrl || alt || shift || cmd) {
                        match key {
                            "escape" => this.recording_hotkey = false,
                            "backspace" | "delete" => {
                                this.settings.show_hide_hotkey.clear();
                                this.recording_hotkey = false;
                                this.persist_settings();
                            }
                            _ => {}
                        }
                        cx.notify();
                        return;
                    }
                    let Some(code) = mdm_core::hotkey::KeyCode::from_keystroke(key) else {
                        return;
                    };
                    let shortcut = mdm_core::hotkey::Shortcut {
                        ctrl,
                        alt,
                        shift,
                        cmd,
                        key: code,
                    };
                    if shortcut.is_allowed() {
                        this.settings.show_hide_hotkey = shortcut.canonical();
                        this.recording_hotkey = false;
                        this.persist_settings();
                    }
                    cx.notify();
                    return;
                }
                if event.keystroke.key == "escape" && this.surfaces.settings_dialog.is_some() {
                    this.surfaces.settings_dialog = None;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _window, cx| {
                    if this.recording_hotkey {
                        this.recording_hotkey = false;
                        cx.notify();
                    }
                }),
            )
            .child(self.simplified_settings(cx))
            .when_some(toast, |this, toast| this.child(toast))
            .when_some(dialog, |this, dialog| this.child(dialog))
            .into_any_element()
    }

    pub(crate) fn simplified_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.tokens();
        let dark = self.dark;
        let tab = self.simple_tab;
        let tabs = h_flex()
            .w_full()
            .h(px(56.))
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
                        SharedString::from(format!(
                            "simple-settings-scrollbar-{}",
                            tab.index()
                        )),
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
            .pt(px(20.))
            .pb(px(28.))
            .gap(px(16.))
            .children(children)
            .into_any_element()
    }

    /// A compact Thunder-style line for "Enable + input" rows (sharing limits,
    /// upload cap, incoming port, etc).
    fn toggle_with_input(
        &self,
        cx: &mut Context<Self>,
        id: &'static str,
        label: impl Into<SharedString>,
        checked: bool,
        input: &Entity<InputState>,
        unit: Option<&'static str>,
        set: impl Fn(&mut Shell, bool) + 'static,
    ) -> AnyElement {
        let t = self.tokens();
        let input = Input::new(input).small().w(px(64.)).disabled(!checked);
        v_flex()
            .gap(px(6.))
            .child(
                Checkbox::new(id)
                    .label(label)
                    .checked(checked)
                    .text_size(rems(0.8125))
                    .on_click(cx.listener(move |this, value: &bool, _window, cx| {
                        set(this, *value);
                        this.persist_settings();
                        cx.notify();
                    })),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap(px(8.))
                    .child(input.into_any_element())
                    .when_some(unit, |this, unit| {
                        this.child(
                            div()
                                .text_size(rems(0.75))
                                .text_color(t.text_secondary)
                                .child(unit),
                        )
                    }),
            )
            .into_any_element()
    }

    /// 通用：原常规基础项 + 托盘/快捷键 + 声音 + 语言 + 设置页面切换。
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
        let confirm_delete = check_row(
            cx,
            "simple-confirm-delete",
            tr("Confirm before deleting downloads"),
            self.settings.confirm_delete,
            |this, on| this.settings.confirm_delete = on,
        );
        let delete_for_good = check_row(
            cx,
            "simple-delete-for-good",
            if cfg!(windows) {
                tr("Delete files for good, without the Recycle Bin")
            } else {
                tr("Delete files for good, without the Trash")
            },
            self.settings.delete_for_good,
            |this, on| this.settings.delete_for_good = on,
        );
        let keep_private = check_row(
            cx,
            "simple-keep-private",
            tr("Keep private-window downloads in the list"),
            self.settings.keep_private_downloads,
            |this, on| this.settings.keep_private_downloads = on,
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
        let tray_panel = check_row(
            cx,
            "simple-tray-panel",
            tr("Show downloads when the notification area icon is clicked"),
            self.settings.tray_panel,
            |this, on| {
                this.settings.tray_panel = on;
                this.publish_snapshot();
            },
        );
        let hotkey = self.simple_hotkey_row(&t, cx);

        let sound_rows = self.simple_sound_rows(&t, cx);

        let lang_current = self.settings.lang.clone();
        let mut lang_rows = vec![radio_choice(
            cx,
            "simple-lang-system".to_owned(),
            tr("System default"),
            lang_current.is_none(),
            |this| {
                this.settings.lang = None;
                i18n::set_lang(None);
            },
        )];
        for (_, code, name) in i18n::languages() {
            let code = code.to_owned();
            let checked = lang_current.as_deref() == Some(code.as_str());
            lang_rows.push(radio_choice(
                cx,
                format!("simple-lang-{code}"),
                name.to_owned(),
                checked,
                move |this| {
                    this.settings.lang = Some(code.clone());
                    i18n::set_lang(Some(&code));
                },
            ));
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
                vec![
                    launch,
                    stats,
                    clipboard,
                    confirm_delete,
                    delete_for_good,
                    keep_private,
                ],
            ),
            divider(&t),
            form_group(
                &t,
                tr("System tray"),
                vec![minimize, close_to_tray, tray_panel, hotkey],
            ),
            divider(&t),
            form_group(&t, tr("Sounds"), sound_rows),
            divider(&t),
            form_group(&t, tr("Language"), lang_rows),
            divider(&t),
            form_group(&t, tr("Settings page"), vec![advanced_mode]),
        ])
    }

    fn simple_hotkey_row(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let focus = self.hotkey_focus.clone();
        let recording = self.recording_hotkey;
        let supported = mdm_core::hotkey::supported();
        let saved = self.settings.show_hide_hotkey.clone();
        let shown = if !supported {
            tr("Windows and macOS").to_owned()
        } else if recording {
            tr("Press keys...").to_owned()
        } else if saved.is_empty() {
            tr("None").to_owned()
        } else {
            mdm_core::hotkey::Shortcut::parse(&saved).map_or(saved.clone(), |s| s.display())
        };
        let taken = supported && !recording && !saved.is_empty() && mdm_core::hotkey::taken();
        let label = if taken {
            tr("This shortcut is already in use")
        } else {
            tr("Shortcut to show or hide window:")
        };
        let faint = !supported || recording || saved.is_empty();
        let recorder = h_flex()
            .gap(px(8.))
            .items_center()
            .child(
                div()
                    .id("simple-hotkey-recorder")
                    .track_focus(&focus)
                    .h(px(26.))
                    .min_w(px(128.))
                    .px(px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .border_1()
                    .border_color(if recording {
                        t.accent
                    } else if taken {
                        t.danger
                    } else {
                        t.border_strong.opacity(0.55)
                    })
                    .bg(t.surface)
                    .text_size(rems(0.8125))
                    .when(faint, |this| this.text_color(t.text_tertiary))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        if !mdm_core::hotkey::supported() {
                            return;
                        }
                        this.recording_hotkey = !this.recording_hotkey;
                        if this.recording_hotkey {
                            window.focus(&this.hotkey_focus, cx);
                        }
                        cx.notify();
                    }))
                    .child(shown),
            )
            .child(
                Button::new("simple-hotkey-clear")
                    .label(tr("Clear"))
                    .small()
                    .disabled(!supported || (saved.is_empty() && !recording))
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        this.settings.show_hide_hotkey.clear();
                        this.recording_hotkey = false;
                        mdm_core::hotkey::set_taken(false);
                        this.persist_settings();
                        cx.notify();
                    })),
            );
        v_flex()
            .gap(px(6.))
            .child(
                div()
                    .text_size(rems(0.8125))
                    .when(taken, |this| this.text_color(t.danger))
                    .child(label),
            )
            .child(recorder)
            .into_any_element()
    }

    fn simple_sound_rows(&self, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = *t;
        SIMPLE_SOUND_EVENTS
            .iter()
            .enumerate()
            .map(|(index, event)| {
                let (on, file) = self.settings.sounds[index].clone();
                let checkbox = Checkbox::new(ElementId::Name(
                    format!("simple-sound-on-{index}").into(),
                ))
                .label(tr(event))
                .checked(on)
                .text_size(rems(0.8125))
                .on_click(cx.listener(move |this, value: &bool, _window, cx| {
                    this.settings.sounds[index].0 = *value;
                    this.persist_settings();
                    cx.notify();
                }))
                .into_any_element();
                let mut row = v_flex().gap(px(6.)).child(checkbox);
                if on {
                    let shown = std::path::Path::new(&file)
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
                    let choose = Button::new(ElementId::Name(
                        format!("simple-choose-sound-{index}").into(),
                    ))
                    .label(tr("Choose sound"))
                    .small()
                    .on_click(cx.listener(move |_this, _: &ClickEvent, _window, cx| {
                        cx.spawn(async move |this, cx| {
                            let picked = cx
                                .background_executor()
                                .spawn(async move { crate::shell::pick_sound_file() })
                                .await;
                            if let Some(path) = picked {
                                let _ = this.update(cx, |shell, cx| {
                                    shell.settings.sounds[index] = (true, path);
                                    shell.persist_settings();
                                    cx.notify();
                                });
                            }
                        })
                        .detach();
                    }));
                    let mut controls = h_flex().items_center().gap(px(8.)).child(field).child(choose);
                    if !file.is_empty() {
                        controls = controls.child(
                            Button::new(ElementId::Name(
                                format!("simple-remove-sound-{index}").into(),
                            ))
                            .label(tr("Remove"))
                            .small()
                            .ghost()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.settings.sounds[index] = (false, String::new());
                                this.persist_settings();
                                cx.notify();
                            })),
                        );
                    }
                    row = row.child(controls);
                }
                row.into_any_element()
            })
            .collect()
    }

    /// 下载：原下载 + 文件类型 + 下载位置 + 压缩包（保存类别编辑器仍在高级页）。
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
        let speed_bits = check_row(
            cx,
            "simple-speed-bits",
            tr("Show download speeds in bits per second (Mbit/s)"),
            self.settings.speed_bits,
            |this, on| {
                this.settings.speed_bits = on;
                mdm_core::task::set_speed_bits(on);
            },
        );
        let only_add = check_row(
            cx,
            "simple-only-add-to-queue",
            tr("Do not start downloading, only add files to the queue"),
            self.settings.only_add_to_queue,
            |this, on| this.settings.only_add_to_queue = on,
        );
        let hold_popups = check_row(
            cx,
            "simple-hold-popups",
            tr("Don't show pop-ups while a full-screen app or presentation is running"),
            self.settings.hold_popups,
            |this, on| this.settings.hold_popups = on,
        );
        let start_immediately = check_row(
            cx,
            "simple-start-immediately",
            tr("Start downloading immediately while displaying \"Download File Info\" dialog"),
            self.settings.start_immediately,
            |this, on| this.settings.start_immediately = on,
        );
        let ignore_mtime = check_row(
            cx,
            "simple-ignore-mtime",
            tr("Ignore file modification time changes when resuming a download"),
            self.settings.ignore_mtime,
            |this, on| this.settings.ignore_mtime = on,
        );
        let exit_when_done = check_row(
            cx,
            "simple-exit-when-done",
            tr("Exit MDM when all downloads finish"),
            self.settings.exit_when_all_done,
            |this, on| this.settings.exit_when_all_done = on,
        );
        let duration_col = check_row(
            cx,
            "simple-show-duration",
            tc("column", "Download duration"),
            self.settings.show_duration,
            |this, on| this.settings.show_duration = on,
        );
        let avg_col = check_row(
            cx,
            "simple-show-avg-speed",
            tc("column", "Average speed"),
            self.settings.show_avg_speed,
            |this, on| this.settings.show_avg_speed = on,
        );
        let chapters = check_row(
            cx,
            "simple-video-chapters",
            tr("Embed chapters"),
            self.settings.video_chapters,
            |this, on| this.settings.video_chapters = on,
        );
        let split_chapters = check_row(
            cx,
            "simple-video-split-chapters",
            tr("Split into chapters"),
            self.settings.video_split_chapters,
            |this, on| this.settings.video_split_chapters = on,
        );

        let duplicate_options: [(&str, u8); 4] = [
            ("Show a dialog and ask what to do.", 0),
            ("Add the duplicate with a numbered file name", 1),
            ("Add the duplicate and overwrite the existing file", 2),
            (
                "If existing file is complete, show download complete dialog; otherwise resume it.",
                3,
            ),
        ];
        let current_duplicate = self.settings.duplicate_action;
        let duplicate_rows = duplicate_options
            .iter()
            .map(|(label, value)| {
                let value = *value;
                radio_choice(
                    cx,
                    format!("simple-duplicate-{value}"),
                    tr(label),
                    current_duplicate == value,
                    move |this| this.settings.duplicate_action = value,
                )
            })
            .collect::<Vec<_>>();

        let custom_agent = !self.settings.user_agent.trim().is_empty();
        let agent_check = Checkbox::new("simple-custom-user-agent")
            .label(tr("Use a custom User-Agent"))
            .checked(custom_agent)
            .text_size(rems(0.8125))
            .on_click(cx.listener(|this, on: &bool, window, cx| {
                if *on {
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
            }))
            .into_any_element();
        let agent_input = Input::new(&self.user_agent_input)
            .small()
            .w_full()
            .disabled(!custom_agent)
            .into_any_element();
        let agent_block = v_flex()
            .w_full()
            .gap(px(6.))
            .child(agent_check)
            .child(agent_input)
            .into_any_element();

        let location = self.simple_download_location(&t, cx);
        let change_last = check_row(
            cx,
            "simple-change-folder-last",
            tr("Change folder to the last used folder"),
            self.settings.change_folder_on_last,
            |this, on| this.settings.change_folder_on_last = on,
        );
        let one_folder = check_row(
            cx,
            "simple-one-folder",
            tr("Save every download in the general folder"),
            self.settings.one_folder,
            |this, on| this.settings.one_folder = on,
        );
        let creation_date = check_row(
            cx,
            "simple-set-creation-date",
            tr("Set file creation date as provided by the server"),
            self.settings.set_creation_date,
            |this, on| this.settings.set_creation_date = on,
        );
        let mark_downloads = check_row(
            cx,
            "simple-mark-downloads",
            tr("Mark downloaded files as coming from the internet"),
            self.settings.mark_downloads,
            |this, on| this.settings.mark_downloads = on,
        );

        // 文件类型
        let auto_types_reset = Button::new("simple-auto-types-default")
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
            }));
        let auto_types = field_block(
            &t,
            tr("Automatically start downloading the following file types:"),
            v_flex()
                .gap(px(6.))
                .child(Textarea::new(&self.auto_types).h(rems(4.0)).w_full())
                .child(h_flex().w_full().justify_end().child(auto_types_reset)),
        );
        let excluded_sites_reset = Button::new("simple-excluded-sites-default")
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
            }));
        let excluded_sites = field_block(
            &t,
            tr("Don't start downloading automatically from the following sites:"),
            v_flex()
                .gap(px(6.))
                .child(Textarea::new(&self.excluded_sites).h(rems(3.0)).w_full())
                .child(
                    div()
                        .text_size(rems(0.75))
                        .text_color(t.text_tertiary)
                        .child(tr("(separate names by spaces)")),
                )
                .child(h_flex().w_full().justify_end().child(excluded_sites_reset)),
        );
        let excluded_addresses = labeled_row(
            &t,
            tr("Don't start downloading automatically from the following addresses:"),
            Button::new("simple-excluded-addresses-edit")
                .label(tr("Edit list ..."))
                .small()
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.open_addresses_dialog(window, cx);
                }))
                .into_any_element(),
        );
        let min_capture = input_row(
            &t,
            tr("Don't take files smaller than (KB, 0 = any size):"),
            &self.capture_min_kb_input,
            96.,
        );

        // 压缩包
        let auto_extract = check_row(
            cx,
            "simple-auto-extract",
            tr("Extract archives when their download completes"),
            self.settings.auto_extract,
            |this, on| this.settings.auto_extract = on,
        );
        let remove_archives = check_row(
            cx,
            "simple-keep-archive",
            tr("Then move the archives to the Trash"),
            !self.settings.keep_archive,
            |this, on| this.settings.keep_archive = !on,
        );
        let extract_options: [(&str, u8); 3] = [
            ("Into a folder named after it, when it holds several things", 0),
            ("Always into a folder named after it", 1),
            ("Straight into the archive's folder", 2),
        ];
        let extract_subfolder = extract_options
            .iter()
            .map(|(label, value)| {
                let value = *value;
                radio_choice(
                    cx,
                    format!("simple-extract-subfolder-{value}"),
                    tr(label),
                    self.settings.extract_subfolder == value,
                    move |this| this.settings.extract_subfolder = value,
                )
            })
            .collect::<Vec<_>>();
        let test_archives = check_row(
            cx,
            "simple-test-archives",
            tr("Test archives when their download completes"),
            self.settings.test_archives,
            |this, on| this.settings.test_archives = on,
        );
        let gb_choices = [1u32, 2, 4, 8, 16, 32]
            .into_iter()
            .map(|gb| {
                choice_chip(
                    cx,
                    &t,
                    format!("simple-test-archives-gb-{gb}"),
                    format!("{gb} GB"),
                    self.settings.test_archives_gb == gb,
                    move |this| this.settings.test_archives_gb = gb,
                )
            })
            .collect::<Vec<_>>();
        let test_gb = v_flex()
            .w_full()
            .gap(px(6.))
            .child(
                div()
                    .text_size(rems(0.8125))
                    .text_color(t.text_primary)
                    .child(tr("Test archives up to")),
            )
            .child(h_flex().gap(px(6.)).flex_wrap().children(gb_choices))
            .into_any_element();
        let chosen_zip = self.settings.seven_zip_path.trim().to_owned();
        let zip_program = if chosen_zip.is_empty() {
            mdm_core::extract::seven_zip()
        } else {
            Some(std::path::PathBuf::from(&chosen_zip))
        };
        let zip_status = match &zip_program {
            Some(path) => fmt(
                tr("7z and RAR archives are extracted by 7-Zip ({path})."),
                &[("path", &data(path.display()))],
            ),
            None => tr("7z and RAR archives need 7-Zip (7-zip.org), which isn't installed.")
                .to_string(),
        };
        let mut zip_block = v_flex()
            .w_full()
            .gap(px(6.))
            .child(
                div()
                    .text_size(rems(0.75))
                    .text_color(t.text_secondary)
                    .child(zip_status),
            )
            .child(Input::new(&self.seven_zip_path).small().w_full());
        if !self.seven_zip_fault.is_empty() {
            zip_block = zip_block.child(
                div()
                    .text_size(rems(0.75))
                    .text_color(t.danger)
                    .child(self.seven_zip_fault.clone()),
            );
        }
        if !chosen_zip.is_empty() {
            zip_block = zip_block.child(
                h_flex().w_full().justify_end().child(
                    Button::new("simple-seven-zip-auto")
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
                ),
            );
        }
        let zip_field = field_block(&t, "7-Zip", zip_block);
        let archive_passwords = field_block(
            &t,
            tr("Archive passwords"),
            Textarea::new(&self.archive_passwords)
                .h(rems(3.5))
                .w_full(),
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
                    speed_bits,
                    only_add,
                    hold_popups,
                    start_immediately,
                    ignore_mtime,
                    exit_when_done,
                    duration_col,
                    avg_col,
                    chapters,
                    split_chapters,
                    field_block(&t, tr("If a duplicate download link is added:"), v_flex().gap(px(6.)).children(duplicate_rows)),
                    field_block(&t, tr("User-Agent for manually added downloads:"), agent_block),
                ],
            ),
            divider(&t),
            form_group(
                &t,
                tr("Download location"),
                vec![location, change_last, one_folder, creation_date, mark_downloads],
            ),
            divider(&t),
            self.simple_save_categories(&t, cx),
            divider(&t),
            form_group(
                &t,
                tr("File types"),
                vec![auto_types, excluded_sites, excluded_addresses, min_capture],
            ),
            divider(&t),
            form_group(
                &t,
                tr("Archives"),
                vec![
                    auto_extract,
                    remove_archives,
                    field_block(
                        &t,
                        tr("What an archive holds goes:"),
                        v_flex().gap(px(6.)).children(extract_subfolder),
                    ),
                    test_archives,
                    test_gb,
                    zip_field,
                    archive_passwords,
                ],
            ),
        ])
    }

    /// 网络与账号：原连接 + 代理 + 站点登录 + 账户。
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

        // Site rules
        let mut rule_rows = vec![
            h_flex()
                .w_full()
                .gap(px(6.))
                .text_size(rems(0.7))
                .text_color(t.text_tertiary)
                .child(div().flex_1().min_w_0().child(tr("Site")))
                .child(div().w(px(66.)).child(tr("Connection")))
                .child(div().flex_1().min_w_0().child("User-Agent"))
                .child(div().flex_1().min_w_0().child(tr("Headers")))
                .child(div().w(px(52.)).child(""))
                .child(div().w(px(22.)).child(""))
                .into_any_element(),
        ];
        for at in 0..self.settings.site_rules.len() {
            rule_rows.push(self.site_rule_row(&t, at, cx));
        }
        rule_rows.push(
            h_flex().w_full().justify_end().child(
                Button::new("simple-site-rule-add")
                    .label(tr("Add a rule"))
                    .small()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.add_site_rule(window, cx);
                    })),
            )
            .into_any_element(),
        );

        // Proxy
        let proxy_mode = self.settings.proxy.mode;
        let proxy_modes: [(ProxyMode, &str); 4] = [
            (ProxyMode::None, "No proxy/socks"),
            (ProxyMode::System, "Use system settings"),
            (ProxyMode::Manual, "Manual proxy/socks configuration"),
            (ProxyMode::Pac, "Use automatic configuration script"),
        ];
        let mut proxy_rows = proxy_modes
            .iter()
            .map(|(mode, label)| {
                let mode = *mode;
                radio_choice(
                    cx,
                    format!("simple-proxy-mode-{mode:?}"),
                    tr(label),
                    proxy_mode == mode,
                    move |this| {
                        this.settings.proxy.mode = mode;
                    },
                )
            })
            .collect::<Vec<_>>();
        if proxy_mode == ProxyMode::Manual {
            proxy_rows.push(input_row(&t, tr("Address"), &self.proxy_url, 220.));
            proxy_rows.push(input_row(&t, tr("UserName"), &self.proxy_user, 220.));
            proxy_rows.push(input_row(&t, tr("Password"), &self.proxy_password, 220.));
            proxy_rows.push(
                h_flex()
                    .gap(px(14.))
                    .items_center()
                    .child(
                        div()
                            .text_size(rems(0.75))
                            .text_color(t.text_secondary)
                            .child(tr("Type")),
                    )
                    .child(check_row(
                        cx,
                        "simple-proxy-http",
                        "HTTP",
                        self.settings.proxy.http,
                        |this, on| this.settings.proxy.http = on,
                    ))
                    .child(check_row(
                        cx,
                        "simple-proxy-https",
                        "HTTPS",
                        self.settings.proxy.https,
                        |this, on| this.settings.proxy.https = on,
                    ))
                    .into_any_element(),
            );
        }
        if proxy_mode == ProxyMode::Pac {
            proxy_rows.push(input_row(&t, tr("Script"), &self.proxy_script, 220.));
        }

        // Site logins
        let mut login_rows: Vec<AnyElement> = self
            .settings
            .site_logins
            .iter()
            .enumerate()
            .map(|(ix, entry)| {
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .items_center()
                    .child(div().flex_1().min_w_0().truncate().child(entry.site.clone()))
                    .child(
                        div()
                            .w(px(100.))
                            .truncate()
                            .text_size(rems(0.75))
                            .text_color(t.text_secondary)
                            .child(entry.user.clone()),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("simple-login-del-{ix}").into()))
                            .label(tr("Remove"))
                            .small()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.remove_site_login(ix, cx);
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        login_rows.push(input_row(&t, tr("Site/path"), &self.login_site, 220.));
        login_rows.push(input_row(&t, tr("User"), &self.login_user, 220.));
        login_rows.push(input_row(&t, tr("Password"), &self.login_password, 220.));
        if !self.general_note.is_empty() {
            login_rows.push(
                div()
                    .text_size(rems(0.75))
                    .text_color(t.danger)
                    .child(self.general_note.clone())
                    .into_any_element(),
            );
        }
        login_rows.push(
            h_flex().w_full().justify_end().child(
                Button::new("simple-login-add")
                    .label(tr("New"))
                    .small()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.add_site_login(window, cx);
                    })),
            )
            .into_any_element(),
        );

        // Video cookies
        let browsers = mdm_tools::proc::cookie_browsers();
        let choice = self.settings.video_cookies.clone();
        let from_file = choice == mdm_core::settings::VIDEO_COOKIES_FILE;
        let mut cookie_buttons = vec![
            Button::new("simple-cookie-off")
                .small()
                .selected(choice.is_empty())
                .label(tr("Off"))
                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                    this.settings.video_cookies.clear();
                    this.persist_settings();
                    cx.notify();
                }))
                .into_any_element(),
        ];
        for browser in &browsers {
            let name = *browser;
            cookie_buttons.push(
                Button::new(ElementId::Name(format!("simple-cookie-browser-{name}").into()))
                    .small()
                    .selected(choice == name)
                    .label(mdm_core::settings::cookie_browser_label(name))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.settings.video_cookies = name.to_owned();
                        this.persist_settings();
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        cookie_buttons.push(
            Button::new("simple-cookie-from-file")
                .small()
                .selected(from_file)
                .label(tr("From a file:"))
                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                    this.settings.video_cookies = mdm_core::settings::VIDEO_COOKIES_FILE.to_owned();
                    this.persist_settings();
                    cx.notify();
                }))
                .into_any_element(),
        );
        let mut cookie_rows = vec![
            h_flex()
                .w_full()
                .gap(px(6.))
                .flex_wrap()
                .children(cookie_buttons)
                .into_any_element(),
        ];
        if from_file {
            cookie_rows.push(
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        Input::new(&self.video_cookie_file)
                            .small()
                            .flex_1()
                            .min_w_0(),
                    )
                    .child(
                        Button::new("simple-cookie-file-pick")
                            .small()
                            .label(tr("Browse..."))
                            .on_click(cx.listener(|_this, _: &ClickEvent, window, cx| {
                                let prompt = tr("Choose the cookie file").to_string();
                                cx.spawn_in(window, async move |this, cx| {
                                    let picked = cx
                                        .background_executor()
                                        .spawn(async move {
                                            crate::shell::pick_cookie_file(&prompt)
                                        })
                                        .await;
                                    if let Some(path) = picked {
                                        let _ = this.update_in(cx, |shell, window, cx| {
                                            shell.video_cookie_file.update(cx, |state, cx| {
                                                state.set_value(&path, window, cx)
                                            });
                                            shell.settings.video_cookies_file = path;
                                            shell.persist_settings();
                                            cx.notify();
                                        });
                                    }
                                })
                                .detach();
                            })),
                    )
                    .into_any_element(),
            );
            if self.settings.video_cookies_file.trim().is_empty() {
                cookie_rows.push(
                    div()
                        .text_size(rems(0.75))
                        .text_color(t.danger)
                        .child(tr("Choose the cookie file: until then, no cookies are used."))
                        .into_any_element(),
                );
            }
        } else if !choice.is_empty() {
            cookie_rows.push(input_row(
                &t,
                tr("From browser:"),
                &self.video_cookie_profile,
                220.,
            ));
        }

        // Debrid accounts
        use mdm_core::debrid::ServiceKind;
        let mut account_rows: Vec<AnyElement> = self
            .settings
            .debrid_accounts
            .iter()
            .enumerate()
            .map(|(ix, account)| {
                h_flex()
                    .w_full()
                    .gap(px(6.))
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(rems(0.75))
                            .child(format!("{} · {}", account.service.name(), account.user)),
                    )
                    .child(
                        div()
                            .w(px(86.))
                            .truncate()
                            .text_size(rems(0.7))
                            .text_color(t.text_tertiary)
                            .child(account.state.clone()),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("simple-debrid-toggle-{ix}").into()))
                            .label(if account.enabled {
                                tr("Turn off")
                            } else {
                                tr("Turn on")
                            })
                            .small()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.toggle_debrid(ix, cx);
                            })),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("simple-debrid-del-{ix}").into()))
                            .label(tr("Remove"))
                            .small()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.remove_debrid(ix, cx);
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        let service = ServiceKind::ALL[self.debrid_service.min(4)];
        let state = self.debrid_signin.clone().unwrap_or_default();
        let state_text = match &state {
            mdm_core::debrid::SignInState::Idle => String::new(),
            mdm_core::debrid::SignInState::Starting => tr("Asking the service...").to_string(),
            mdm_core::debrid::SignInState::Waiting { code, page, .. } => {
                format!("{} · {code} · {page}", tr("Type this code at:"))
            }
            mdm_core::debrid::SignInState::Checking => tr("Asking the service...").to_string(),
            mdm_core::debrid::SignInState::Done { user, state, .. } => format!("{user}: {state}"),
            mdm_core::debrid::SignInState::Failed(why) => why.clone(),
        };
        let service_buttons = ServiceKind::ALL
            .iter()
            .enumerate()
            .map(|(ix, kind)| {
                Button::new(ElementId::Name(format!("simple-debrid-service-{ix}").into()))
                    .label(kind.name())
                    .small()
                    .selected(ix == self.debrid_service)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.debrid_service = ix;
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        account_rows.push(
            h_flex()
                .w_full()
                .gap(px(4.))
                .flex_wrap()
                .children(service_buttons)
                .into_any_element(),
        );
        account_rows.push(input_row(
            &t,
            tr("API key or user:password"),
            &self.debrid_secret,
            220.,
        ));
        account_rows.push(input_row(
            &t,
            tr("Account name (optional)"),
            &self.debrid_user,
            220.,
        ));
        account_rows.push(
            h_flex()
                .w_full()
                .gap(px(8.))
                .justify_end()
                .child(
                    Button::new("simple-debrid-check")
                        .label(tr("Check and add"))
                        .small()
                        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                            this.add_debrid_key(cx);
                        })),
                )
                .child(
                    Button::new("simple-debrid-code")
                        .label(tr("Sign in in the browser"))
                        .small()
                        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                            this.debrid_by_code(cx);
                        })),
                )
                .into_any_element(),
        );
        if !service.token_page().trim().is_empty() || !state_text.is_empty() {
            account_rows.push(
                div()
                    .text_size(rems(0.75))
                    .text_color(t.text_tertiary)
                    .child(format!("{} {}", service.token_page(), state_text))
                    .into_any_element(),
            );
        }
        if !self.debrid_note.is_empty() {
            account_rows.push(
                div()
                    .text_size(rems(0.75))
                    .text_color(t.text_tertiary)
                    .child(self.debrid_note.clone())
                    .into_any_element(),
            );
        }

        self.simple_page(vec![
            form_group(
                &t,
                tr("Connection"),
                vec![
                    labeled_row(&t, tr("Maximum connections per download"), connections),
                    labeled_row(&t, tr("Retries when a download fails"), retries),
                ],
            ),
            divider(&t),
            form_group(&t, tr("Site rules"), rule_rows),
            divider(&t),
            form_group(&t, tr("Proxy / Socks"), proxy_rows),
            divider(&t),
            form_group(
                &t,
                tr("User names and passwords for servers/sites"),
                login_rows,
            ),
            divider(&t),
            form_group(&t, tr("Cookies for video sites"), cookie_rows),
            divider(&t),
            form_group(&t, tr("Debrid service accounts"), account_rows),
        ])
    }

    /// 种子：整个原种子分区。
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
        let metered = check_row(
            cx,
            "simple-torrent-metered",
            tr("Pause sharing on metered connections (mobile data, hotspots)"),
            self.settings.torrent_metered_pause,
            |this, on| this.settings.torrent_metered_pause = on,
        );
        let stop_ratio = self.toggle_with_input(
            cx,
            "simple-torrent-stop-ratio",
            tr("Stop sharing at a share ratio of"),
            self.settings.torrent_stop_ratio_on,
            &self.torrent_ratio,
            None,
            |this, on| this.settings.torrent_stop_ratio_on = on,
        );
        let stop_minutes = self.toggle_with_input(
            cx,
            "simple-torrent-stop-minutes",
            tr("Stop sharing after sharing for"),
            self.settings.torrent_stop_minutes_on,
            &self.torrent_minutes,
            Some(tr("minutes")),
            |this, on| this.settings.torrent_stop_minutes_on = on,
        );
        let stop_seeds = self.toggle_with_input(
            cx,
            "simple-torrent-stop-seeds",
            tr("Stop sharing once other seeds reach"),
            self.settings.torrent_stop_seeds_on,
            &self.torrent_seeds,
            None,
            |this, on| this.settings.torrent_stop_seeds_on = on,
        );
        let stop_idle = check_row(
            cx,
            "simple-torrent-stop-idle",
            tr("Stop the torrent engine when no torrent is running"),
            self.settings.torrent_stop_idle,
            |this, on| this.settings.torrent_stop_idle = on,
        );
        let upload_limit = self.toggle_with_input(
            cx,
            "simple-torrent-upload",
            tr("Limit uploading for all torrents to"),
            self.settings.torrent_upload_on,
            &self.torrent_upload,
            Some(tr("KBytes/sec")),
            |this, on| this.settings.torrent_upload_on = on,
        );
        let upload_auto = check_row(
            cx,
            "simple-torrent-upload-auto",
            tr("Use at most half of my upload speed"),
            self.settings.torrent_upload_auto,
            |this, on| this.settings.torrent_upload_auto = on,
        );
        let measured = self
            .settings
            .torrent_upload_measured
            .iter()
            .max_by_key(|m| m.at);
        let measured_note = match measured {
            Some(m) if m.bounded => fmt(
                tr("Measured {speed}, held back by your limit above: your limit applies."),
                &[("speed", &mdm_core::rate(m.bps))],
            ),
            Some(m) => fmt(
                tr("Measured: {speed}. Torrents upload at most {cap}."),
                &[
                    ("speed", &mdm_core::rate(m.bps)),
                    ("cap", &mdm_core::rate(mdm_core::sharecap::cap_of(m.bps))),
                ],
            ),
            None => tr(
                "Measured for 30 seconds the first time a torrent shares on each network.",
            )
            .to_owned(),
        };

        let incoming = self.toggle_with_input(
            cx,
            "simple-torrent-incoming",
            tr("Accept incoming connections"),
            self.settings.torrent_incoming,
            &self.torrent_port,
            Some(tr("Port:")),
            |this, on| this.settings.torrent_incoming = on,
        );
        let upnp = check_row(
            cx,
            "simple-torrent-upnp",
            tr("Map the port on the router (UPnP)"),
            self.settings.torrent_upnp,
            |this, on| this.settings.torrent_upnp = on,
        );
        let utp = check_row(
            cx,
            "simple-torrent-utp",
            tr("Connect over uTP too (UDP)"),
            self.settings.torrent_utp,
            |this, on| this.settings.torrent_utp = on,
        );
        let dht = check_row(
            cx,
            "simple-torrent-dht",
            tr("Find peers through the DHT"),
            self.settings.torrent_dht,
            |this, on| this.settings.torrent_dht = on,
        );
        let lsd = check_row(
            cx,
            "simple-torrent-lsd",
            tr("Find peers on the local network"),
            self.settings.torrent_lsd,
            |this, on| this.settings.torrent_lsd = on,
        );
        let proxy = check_row(
            cx,
            "simple-torrent-proxy",
            tr("Use the proxy (Network & accounts → Proxy / Socks, SOCKS5)"),
            self.settings.torrent_proxy,
            |this, on| this.settings.torrent_proxy = on,
        );
        let enc_current = mdm_core::settings::encryption_choice(self.settings.torrent_encryption);
        let enc_choices: [(&str, &str); 3] = [
            ("prefer", "Prefer encrypted connections"),
            ("require", "Require encrypted connections"),
            ("disabled", "Off (plain connections only)"),
        ];
        let encryption_rows = enc_choices
            .iter()
            .map(|(value, label)| {
                let value = *value;
                radio_choice(
                    cx,
                    format!("simple-torrent-enc-{value}"),
                    tr(label),
                    enc_current == value,
                    move |this| {
                        this.settings.torrent_encryption =
                            mdm_core::settings::encryption_of(value)
                    },
                )
            })
            .collect::<Vec<_>>();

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
                        .text_size(rems(0.75))
                        .text_color(t.danger)
                        .child(self.torrent_note.clone()),
                )
            })
            .into_any_element();
        let no_magnets = check_row(
            cx,
            "simple-torrent-no-magnets",
            tr("Leave magnet links to another program"),
            self.settings.torrent_no_magnets,
            |this, on| {
                this.settings.torrent_no_magnets = on;
                if this.settings.torrent_associations {
                    match mdm_core::launch::set_torrent_handlers(true, !on) {
                        Ok(()) => this.torrent_note.clear(),
                        Err(why) => this.torrent_note = why,
                    }
                }
            },
        );

        let watch_dir = h_flex()
            .w_full()
            .gap(px(8.))
            .items_center()
            .child(Input::new(&self.torrent_watch_dir).small().flex_1().min_w_0())
            .child(
                Button::new("simple-torrent-watch-browse")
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
            .into_any_element();
        let watch_block = v_flex()
            .w_full()
            .gap(px(6.))
            .child(
                div()
                    .text_size(rems(0.8125))
                    .child(tr("Add the .torrent files saved in this folder:")),
            )
            .child(watch_dir)
            .child(check_row(
                cx,
                "simple-torrent-watch-quiet",
                tr("Add them without asking (every file, to the Torrents folder)"),
                self.settings.torrent_watch_quiet,
                |this, on| this.settings.torrent_watch_quiet = on,
            ))
            .into_any_element();

        self.simple_page(vec![
            form_group(
                &t,
                tr("Torrents"),
                vec![
                    keep_sharing,
                    metered,
                    stop_ratio,
                    stop_minutes,
                    stop_seeds,
                    stop_idle,
                    upload_limit,
                    upload_auto,
                    div()
                        .text_size(rems(0.75))
                        .text_color(t.text_tertiary)
                        .child(measured_note)
                        .into_any_element(),
                ],
            ),
            divider(&t),
            form_group(
                &t,
                tr("Connection"),
                vec![
                    incoming,
                    upnp,
                    utp,
                    dht,
                    lsd,
                    proxy,
                    field_block(
                        &t,
                        tr("Encryption:"),
                        v_flex().gap(px(6.)).children(encryption_rows),
                    ),
                    associations,
                    no_magnets,
                ],
            ),
            divider(&t),
            form_group(
                &t,
                tr("Torrents"),
                vec![
                    watch_block,
                    input_row(&t, tr("Block the addresses in this list (P2P or eMule format):"), &self.torrent_blocklist, 220.),
                    input_row(&t, tr("Custom trackers"), &self.torrent_trackers, 220.),
                    labeled_row(
                        &t,
                        tr("Banned peers"),
                        Button::new("simple-banned-peers-open")
                            .small()
                            .label(tr("Banned peers..."))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.open_banned_peers(window, cx);
                            }))
                            .into_any_element(),
                    ),
                ],
            ),
        ])
    }

    /// 浏览器与工具：原常规里的浏览器/下载面板/按键 + 帮助程序 + 远程控制/aria2。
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

        let primary_keys: Vec<&str> = SIMPLE_BROWSERS.iter().map(|(_, key)| *key).collect();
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
        // The rest of the browser list stays reachable as compact checkboxes.
        let others: Vec<(usize, String, bool)> = self
            .settings
            .browsers
            .iter()
            .enumerate()
            .filter(|(_, (name, _))| !primary_keys.contains(&name.as_str()))
            .map(|(ix, (name, on))| (ix, name.clone(), *on))
            .collect();
        if !others.is_empty() {
            rows.push(divider(&t));
            rows.push(
                div()
                    .text_size(rems(0.75))
                    .text_color(t.text_secondary)
                    .child(tr("Other browsers"))
                    .into_any_element(),
            );
            let mut cols: [Vec<AnyElement>; 2] = [Vec::new(), Vec::new()];
            for (i, (ix, name, on)) in others.into_iter().enumerate() {
                let checkbox = Checkbox::new(ElementId::Name(
                    format!("simple-browser-other-{ix}").into(),
                ))
                .label(name)
                .checked(on)
                .text_size(rems(0.75))
                .on_click(cx.listener(move |this, checked: &bool, _window, cx| {
                    if let Some((_, value)) = this.settings.browsers.get_mut(ix) {
                        *value = *checked;
                    }
                    this.persist_settings();
                    cx.notify();
                }))
                .into_any_element();
                cols[i % 2].push(checkbox);
            }
            rows.push(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(px(12.))
                    .child(v_flex().flex_1().min_w_0().gap(px(6.)).children(cols[0].drain(..)))
                    .child(v_flex().flex_1().min_w_0().gap(px(6.)).children(cols[1].drain(..)))
                    .into_any_element(),
            );
        }

        let show_start = check_row(
            cx,
            "simple-show-start-dialog",
            tr("Show the new task dialog before a browser download starts"),
            self.settings.show_start_dialog,
            |this, on| this.settings.show_start_dialog = on,
        );
        let panel_state = if self.settings.video_panel {
            tr(self.settings.video_panel_size().caption()).to_owned()
        } else {
            tr("Off").to_owned()
        };
        let browser_actions = form_group(
            &t,
            tr("Task confirmation"),
            vec![
                show_start,
                labeled_row(
                    &t,
                    tr("Customize keys to prevent or force downloading with MDM"),
                    Button::new("simple-general-keys")
                        .label(tr("Keys..."))
                        .small()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.open_keys_dialog(window, cx);
                        }))
                        .into_any_element(),
                ),
                labeled_row(
                    &t,
                    format!("{} · {}", tr("Customize MDM Download panels in browsers"), panel_state),
                    Button::new("simple-general-panels")
                        .label(tr("Edit..."))
                        .small()
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.open_panels_dialog(window, cx);
                        }))
                        .into_any_element(),
                ),
                h_flex()
                    .w_full()
                    .justify_end()
                    .child(
                        Button::new("simple-browser-test")
                            .label(tr("Test browser integration..."))
                            .small()
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.open_browser_test(window, cx);
                            })),
                    )
                    .into_any_element(),
            ],
        );

        // Helpers
        let helpers = [
            mdm_core::helpers::HelperKind::YtDlp,
            mdm_core::helpers::HelperKind::Ffmpeg,
            mdm_core::helpers::HelperKind::JsRuntime,
            mdm_core::helpers::HelperKind::GalleryDl,
        ]
        .into_iter()
        .map(|kind| {
            v_flex()
                .w_full()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(rems(0.8125))
                        .font_weight(FontWeight::MEDIUM)
                        .child(kind.label()),
                )
                .child(self.helper_group(&t, kind, cx))
                .into_any_element()
        })
        .collect::<Vec<_>>();

        // Export / Import settings
        let transfer = form_group(
            &t,
            tr("Export / Import settings"),
            vec![
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .flex_wrap()
                    .child(
                        Button::new("simple-settings-export-file")
                            .label(tr("Export to a file..."))
                            .small()
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.export_settings_file(window, cx);
                            })),
                    )
                    .child(
                        Button::new("simple-settings-copy-text")
                            .label(tr("Copy as text"))
                            .small()
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.copy_settings_text(window, cx);
                            })),
                    )
                    .child(
                        Button::new("simple-settings-import-file")
                            .label(tr("Import from a file..."))
                            .small()
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.import_settings_file(window, cx);
                            })),
                    )
                    .child(
                        Button::new("simple-settings-paste-text")
                            .label(tr("Paste text"))
                            .small()
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.paste_settings_text(window, cx);
                            })),
                    )
                    .into_any_element(),
                div()
                    .text_size(rems(0.7))
                    .text_color(t.text_tertiary)
                    .child(tr(
                        "Never included: passwords and sign-ins (they stay in the system's keychain), addresses that carry a sign-in or a private key, the download list, and what belongs to this computer, such as window positions and trusted certificates.",
                    ))
                    .into_any_element(),
            ],
        );

        let mut children = vec![
            intro,
            divider(&t),
            form_group(&t, tr("Browsers"), rows),
            divider(&t),
            browser_actions,
            divider(&t),
            form_group(&t, tr("Helpers"), helpers),
            divider(&t),
            transfer,
        ];
        children.extend(self.simple_remote_groups(&t, cx));
        self.simple_page(children)
    }

    fn simple_remote_groups(&self, t: &Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = *t;
        let mut out = Vec::new();
        let api = check_row(
            cx,
            "simple-automation-api",
            tr("Allow local programs to control downloads"),
            self.settings.automation_api,
            |this, on| this.settings.automation_api = on,
        );
        out.push(divider(&t));
        out.push(form_group(&t, tr("Automation API"), vec![api]));

        let remote_on = check_row(
            cx,
            "simple-remote-on",
            tr("Let phones and computers on the local network control MDM"),
            self.settings.remote_on,
            |this, on| this.settings.remote_on = on,
        );
        let remote_field = |label: &'static str, value: String| {
            labeled_row(
                &t,
                tr(label),
                div()
                    .max_w(px(270.))
                    .truncate()
                    .text_size(rems(0.75))
                    .text_color(t.text_secondary)
                    .child(value)
                    .into_any_element(),
            )
        };
        let mut remote_rows = vec![
            remote_on,
            input_row(&t, tr("Port"), &self.remote_port, 90.),
            input_row(&t, tr("Listen on:"), &self.remote_listen, 200.),
            remote_field("Status", self.remote_status.clone()),
            remote_field(
                "Address",
                if self.remote_urls.is_empty() {
                    tr("Not listening").to_string()
                } else {
                    self.remote_urls.join("  ")
                },
            ),
        ];
        if let Some(fp) = &self.remote_fingerprint {
            remote_rows.push(remote_field("Certificate (SHA-256)", fp.clone()));
        }
        out.push(divider(&t));
        out.push(form_group(&t, tr("Remote control"), remote_rows));

        let mut pair_rows: Vec<AnyElement> = vec![h_flex()
            .w_full()
            .justify_end()
            .child(
                Button::new("simple-remote-pair")
                    .label(tr("Pair a device"))
                    .small()
                    .disabled(!self.settings.remote_on)
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        mdm_core::remote::start_pairing();
                        this.poll_pair(cx);
                    })),
            )
            .into_any_element()];
        if let Some((code, minutes)) = &self.pair_code {
            pair_rows.push(
                div()
                    .w_full()
                    .text_center()
                    .text_2xl()
                    .font_semibold()
                    .child(code.clone())
                    .into_any_element(),
            );
            pair_rows.push(
                div()
                    .w_full()
                    .text_size(rems(0.75))
                    .text_color(t.text_tertiary)
                    .child(fmt(
                        tr("Waiting for the device. The code works for {time}."),
                        &[("time", &format!("{minutes}:00"))],
                    ))
                    .into_any_element(),
            );
        }
        if !self.pair_note.is_empty() {
            pair_rows.push(
                div()
                    .text_size(rems(0.75))
                    .text_color(t.text_secondary)
                    .child(self.pair_note.clone())
                    .into_any_element(),
            );
        }
        for device in &self.remote_devices {
            let id = device.id.clone();
            pair_rows.push(
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(rems(0.75))
                            .child(format!("{} · {}", device.name, id)),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("simple-remote-forget-{id}").into()))
                            .label(tc("extension", "Forget"))
                            .small()
                            .ghost()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                mdm_core::remote::remove_device(&id);
                                this.pair_note = tr("Device forgotten.").to_string();
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            );
        }
        out.push(divider(&t));
        out.push(form_group(&t, tr("Paired devices"), pair_rows));

        let mut send_rows: Vec<AnyElement> = Vec::new();
        let peers = mdm_core::remote::peers();
        if peers.is_empty() {
            send_rows.push(
                div()
                    .text_size(rems(0.75))
                    .text_color(t.text_tertiary)
                    .child(tr("No paired device to send to."))
                    .into_any_element(),
            );
        }
        for peer in peers {
            let id = peer.id.clone();
            send_rows.push(
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(rems(0.75))
                            .child(format!("{} · {}", peer.name, peer.url)),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("simple-sendto-forget-{id}").into()))
                            .label(tc("extension", "Forget"))
                            .small()
                            .ghost()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                mdm_core::remote::forget_peer(&id);
                                this.pair_note = tr("Device forgotten.").to_string();
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            );
        }
        for device in mdm_core::remote::found() {
            let address = device.urls.into_iter().next().unwrap_or_default();
            if address.is_empty() {
                continue;
            }
            let fill = address.clone();
            send_rows.push(
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(rems(0.75))
                            .child(device.name),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("simple-sendto-use-{address}").into()))
                            .label(tr("Use address"))
                            .small()
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.sendto_address.update(cx, |input, cx| {
                                    input.set_value(&fill, window, cx);
                                });
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            );
        }
        send_rows.push(input_row(&t, tr("Address"), &self.sendto_address, 220.));
        send_rows.push(input_row(&t, tr("Pairing code"), &self.sendto_code, 160.));
        send_rows.push(
            h_flex().w_full().justify_end().child(
                Button::new("simple-sendto-pair")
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
            .into_any_element(),
        );
        send_rows.push(input_row(&t, tr("Send to device"), &self.sendto_device, 200.));
        send_rows.push(input_row(&t, tr("Address to send"), &self.sendto_link, 220.));
        send_rows.push(
            h_flex()
                .w_full()
                .gap(px(8.))
                .justify_end()
                .child(
                    Button::new("simple-sendto-selected")
                        .label(tr("Send selected downloads"))
                        .small()
                        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                            let device = this.sendto_device.read(cx).value().to_string();
                            this.send_selection(&device, cx);
                        })),
                )
                .child(
                    Button::new("simple-sendto-link")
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
                )
                .into_any_element(),
        );
        if let Some(note) = &self.cli_paired {
            send_rows.push(
                div()
                    .text_size(rems(0.75))
                    .text_color(t.text_tertiary)
                    .child(note.clone())
                    .into_any_element(),
            );
        }
        if !self.pair_note.is_empty() {
            send_rows.push(
                div()
                    .text_size(rems(0.75))
                    .text_color(t.text_tertiary)
                    .child(self.pair_note.clone())
                    .into_any_element(),
            );
        }
        out.push(divider(&t));
        out.push(form_group(&t, tr("Send to device"), send_rows));

        let (aria2_state, aria2_ok) = mdm_core::aria2::status();
        let aria2_on = check_row(
            cx,
            "simple-aria2-on",
            tr("Answer aria2 RPC calls"),
            self.settings.aria2_on,
            |this, on| this.settings.aria2_on = on,
        );
        let aria2_network = check_row(
            cx,
            "simple-aria2-network",
            tr("Also listen on the local network"),
            self.settings.aria2_network,
            |this, on| this.settings.aria2_network = on,
        );
        let aria2_pages = check_row(
            cx,
            "simple-aria2-pages",
            tr("Allow web pages to call it"),
            self.settings.aria2_pages,
            |this, on| this.settings.aria2_pages = on,
        );
        let aria2_rows = vec![
            aria2_on,
            input_row(&t, tr("Port"), &self.aria2_port, 90.),
            input_row(&t, tr("Secret token"), &self.aria2_token, 220.),
            h_flex().w_full().justify_end().child(
                Button::new("simple-aria2-new-secret")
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
            .into_any_element(),
            aria2_network,
            aria2_pages,
            div()
                .text_size(rems(0.75))
                .text_color(if aria2_ok { t.text_tertiary } else { t.danger })
                .child(aria2_state)
                .into_any_element(),
            labeled_row(
                &t,
                tr("Address"),
                div()
                    .text_size(rems(0.75))
                    .text_color(t.text_secondary)
                    .child(mdm_core::aria2::url())
                    .into_any_element(),
            ),
        ];
        out.push(divider(&t));
        out.push(form_group(&t, tr("aria2 RPC"), aria2_rows));
        out
    }

    /// 保存到：类别标签 + 新建/删除/恢复 + 名称、文件类型、站点、目录。
    fn simple_save_categories(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let t = *t;
        let cats = save_categories(&self.settings);
        let mut tabs = Vec::new();
        for (key, label) in &cats {
            let selected = key == &self.save_category;
            let key_click = key.clone();
            tabs.push(
                div()
                    .id(SharedString::from(format!("simple-save-cat-{key}")))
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
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.save_category = key_click.clone();
                        this.sync_save_category_inputs(window, cx);
                        cx.notify();
                    }))
                    .child(label.clone())
                    .into_any_element(),
            );
        }
        tabs.push(
            div()
                .id("simple-save-cat-add")
                .role(Role::Button)
                .aria_label(tr("Add category"))
                .h(px(24.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(5.))
                .border_1()
                .border_color(t.border_strong.opacity(0.45))
                .bg(t.surface)
                .text_size(rems(0.75))
                .text_color(t.text_secondary)
                .cursor_pointer()
                .hover(move |s| s.border_color(t.dialog_accent))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.save_category = add_save_category(&mut this.settings);
                    this.persist_settings();
                    this.sync_save_category_inputs(window, cx);
                    cx.notify();
                }))
                .child("+")
                .into_any_element(),
        );
        let readonly = category_readonly(&self.save_category);
        let mut actions: Vec<AnyElement> = Vec::new();
        if !readonly {
            actions.push(
                Button::new("simple-save-cat-delete")
                    .label(tr("Delete category"))
                    .small()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        let key = this.save_category.clone();
                        remove_save_category(&mut this.settings, &key);
                        this.save_category = "general".to_owned();
                        this.persist_settings();
                        this.sync_save_category_inputs(window, cx);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        actions.push(
            Button::new("simple-save-cat-restore")
                .label(tr("Restore the built-in categories"))
                .small()
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    restore_builtin_categories(&mut this.settings);
                    this.save_category = "general".to_owned();
                    this.persist_settings();
                    this.sync_save_category_inputs(window, cx);
                    cx.notify();
                }))
                .into_any_element(),
        );
                let folder_label = fmt(
            tr("Default download directory for \"{category}\" category"),
            &[("category", &save_category_label(&self.settings, &self.save_category))],
        );
        let folder_prompt = folder_label.clone();
        let folder_row = h_flex()
            .w_full()
            .gap(px(8.))
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(rems(0.8125))
                    .child(folder_label),
            )
            .child(Input::new(&self.save_to_dir).small().w(px(170.)))
            .child(
                Button::new("simple-save-cat-folder")
                    .label(tr("Browse"))
                    .small()
                    .on_click(cx.listener(move |_this, _: &ClickEvent, _window, cx| {
                        let prompt = folder_prompt.clone();
                        cx.spawn(async move |this, cx| {
                            let picked = cx
                                .background_executor()
                                .spawn(async move { crate::shell::pick_folder(&prompt) })
                                .await;
                            if let Some(path) = picked {
                                let _ = this.update(cx, |this, cx| {
                                    let key = this.save_category.clone();
                                    set_save_category_folder(&mut this.settings, &key, &path);
                                    this.persist_settings();
                                    cx.notify();
                                });
                            }
                        })
                        .detach();
                    })),
            );
        form_group(
            &t,
            tr("Save to"),
            vec![
                h_flex().w_full().gap(px(6.)).flex_wrap().children(tabs).into_any_element(),
                h_flex().w_full().gap(px(8.)).justify_end().children(actions).into_any_element(),
                labeled_row(
                    &t,
                    tr("Name:"),
                    Input::new(&self.save_cat_name_input)
                        .small()
                        .w(px(220.))
                        .disabled(readonly)
                        .into_any_element(),
                ),
                labeled_row(
                    &t,
                    tr("File types:"),
                    Input::new(&self.save_cat_types_input)
                        .small()
                        .w(px(220.))
                        .disabled(readonly)
                        .into_any_element(),
                ),
                labeled_row(
                    &t,
                    tr("Sites:"),
                    Input::new(&self.save_cat_sites_input)
                        .small()
                        .w(px(220.))
                        .disabled(readonly)
                        .into_any_element(),
                ),
                folder_row.into_any_element(),
            ],
        )
    }

    fn sync_save_category_inputs(&self, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.save_category.clone();
        let name = save_category_label(&self.settings, &key);
        let types = category_types_text(&self.settings, &key);
        let sites = category_sites_text(&self.settings, &key);
        let folder = save_category_folder(&self.settings, &key);
        self.save_cat_name_input.update(cx, |input, cx| {
            input.set_value(&name, window, cx);
        });
        self.save_cat_types_input.update(cx, |input, cx| {
            input.set_value(&types, window, cx);
        });
        self.save_cat_sites_input.update(cx, |input, cx| {
            input.set_value(&sites, window, cx);
        });
        self.save_to_dir.update(cx, |input, cx| {
            input.set_value(&folder, window, cx);
        });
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
                            super::set_save_category_folder(
                                &mut shell.settings,
                                "general",
                                &path,
                            );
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

        v_flex()
            .gap(px(10.))
            .children(rows)
            .into_any_element()
    }
}
