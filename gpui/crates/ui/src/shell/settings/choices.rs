//! The picked-one-of-several controls a settings page draws: segmented
//! choices, folder picks, step buttons, and the proxy and site-rule fields.

use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputState};
use mdm_core::Category;
use mdm_core::i18n::t as tr;
use mdm_core::settings::{ProxyMode, StartupView};

use super::*;

impl Shell {
    pub(crate) fn rule_row(
        &self,
        t: &Tokens,
        category: Category,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
    pub(crate) fn rule_chip(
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
    pub(crate) fn rule_chip_active(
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
    pub(crate) fn startup_choice(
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
    pub(crate) fn proxy_mode(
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
    pub(crate) fn proxy_input(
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
    pub(crate) fn proxy_toggle(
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
    pub(crate) fn folder_choice(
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
    pub(crate) fn sound_choice(&self, t: &Tokens, on: bool, cx: &mut Context<Self>) -> AnyElement {
        self.on_off_choice(
            t,
            "sound",
            on,
            self.settings.sound_on_done,
            cx,
            |this, on| {
                this.settings.sound_on_done = on;
            },
        )
    }
    pub(crate) fn on_off_choice(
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
    pub(crate) fn active_step(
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
    pub(crate) fn speed_choice(
        &self,
        t: &Tokens,
        bytes: u64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
    pub(crate) fn host_button(&self, _t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let registered = self.host_registered;
        let label = if registered {
            tr("Remove")
        } else {
            tr("Register")
        };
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
    pub(crate) fn toggle_browser_host(&mut self, register: bool, cx: &mut Context<Self>) {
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
    pub(crate) fn step_button(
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
            .id(ElementId::Name(format!("conn-{by}").into()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                let next = this.settings.connections() as i32 + by;
                this.settings.max_connections = next.clamp(
                    mdm_core::settings::MIN_CONNECTIONS as i32,
                    mdm_core::settings::MAX_CONNECTIONS as i32,
                ) as u32;
                this.persist_settings();
                cx.notify();
            }))
            .child(glyph)
            .into_any_element()
    }
    pub(crate) fn theme_choice(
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
    pub(crate) fn density_choice(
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
