//! The picked-one-of-several controls a settings page draws: segmented
//! choices, folder picks, step buttons, and the proxy and site-rule fields.

use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::switch::Switch;
use mdm_core::Category;
use mdm_core::i18n::t as tr;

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
                    .w(rems(4.0))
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
        _t: &Tokens,
        category: Category,
        target: Option<std::path::PathBuf>,
        label: &'static str,
        active: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        Button::new(ElementId::Name(
            format!("rule-{}-{label}", category.label()).into(),
        ))
        .label(label)
        .small()
        .selected(active)
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            this.settings.set_rule(category, target.clone());
            this.persist_settings();
            cx.notify();
        }))
        .into_any_element()
    }
    /// One event on Options → Sounds: its switch, the file it plays, and the
    /// buttons that pick or clear that file.
    pub(crate) fn sound_row(
        &self,
        t: &Tokens,
        index: usize,
        event: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (on, file) = self.settings.sounds[index].clone();
        let shown = std::path::Path::new(&file)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        h_flex()
            .gap_3()
            .items_center()
            .child(
                div().flex_1().min_w_0().child(
                    Switch::new(ElementId::Name(format!("sound-on-{index}").into()))
                        .label(tr(event))
                        .checked(on)
                        .on_change(cx.listener(move |this, on: &bool, _, cx| {
                            this.settings.sounds[index].0 = *on;
                            this.persist_settings();
                            cx.notify();
                        })),
                ),
            )
            .child(
                div()
                    .w(rems(10.0))
                    .flex_shrink_0()
                    .truncate()
                    .text_xs()
                    .text_color(if file.is_empty() {
                        t.text_tertiary
                    } else {
                        t.text_secondary
                    })
                    .child(if file.is_empty() {
                        "—".to_owned()
                    } else {
                        shown
                    }),
            )
            .child(
                Button::new(ElementId::Name(format!("sound-pick-{index}").into()))
                    .label(tr("Browse..."))
                    .small()
                    .on_click(cx.listener(move |_this, _: &ClickEvent, _window, cx| {
                        cx.spawn(async move |this, cx| {
                            let picked = cx
                                .background_executor()
                                .spawn(async { crate::shell::pick_sound_file() })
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
                    })),
            )
            .when(!file.is_empty(), |this| {
                this.child(
                    Button::new(ElementId::Name(format!("sound-clear-{index}").into()))
                        .label(tr("Remove"))
                        .small()
                        .ghost()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            this.settings.sounds[index] = (false, String::new());
                            this.persist_settings();
                            cx.notify();
                        })),
                )
            })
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
                    .w(rems(4.0))
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(t.text_tertiary)
                    .child(label),
            )
            .child(div().flex_1().min_w_0().child(Input::new(input).w_full()))
            .into_any_element()
    }
    /// A boolean that takes effect as soon as it changes. A controlled
    /// `Switch` carries its own checked state, focus ring, keyboard activation
    /// and accessible name — a primary/ghost pair only looked selected and
    /// could not be reached by Tab (§Forms, §Interaction states).
    pub(crate) fn bool_switch(
        &self,
        id: &'static str,
        label: &str,
        checked: bool,
        cx: &mut Context<Self>,
        set: impl Fn(&mut Self, bool) + 'static,
    ) -> AnyElement {
        Switch::new(id)
            .label(label.to_owned())
            .checked(checked)
            .on_change(cx.listener(move |this, on: &bool, _, cx| {
                set(this, *on);
                this.persist_settings();
                cx.notify();
            }))
            .into_any_element()
    }

    pub(crate) fn folder_choice(
        &self,
        _t: &Tokens,
        label: &'static str,
        target: std::path::PathBuf,
        active: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        Button::new(ElementId::Name(format!("folder-{label}").into()))
            .label(label)
            .small()
            .selected(active)
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.settings.save_to = target.clone();
                this.persist_settings();
                cx.notify();
            }))
            .into_any_element()
    }
    /// The sound-on-finish boolean, as one switch.

    /// A boolean setting shown as one `Switch`, replacing the old On/Off
    /// button pair. `label` names the setting, so the control has an
    /// accessible name even when it sits beside an existing caption.
    /// A switch whose meaning comes from the row's caption, not its own text.
    /// The caption is announced through `accessibility_label` instead of being
    /// painted twice; the checked state itself stays visible on the track.
    pub(crate) fn bool_switch_named(
        &self,
        id: impl Into<ElementId>,
        name: &str,
        checked: bool,
        cx: &mut Context<Self>,
        set: impl Fn(&mut Self, bool) + 'static,
    ) -> AnyElement {
        Switch::new(id)
            .accessibility_label(name.to_owned())
            .checked(checked)
            .on_change(cx.listener(move |this, on: &bool, _, cx| {
                set(this, *on);
                this.persist_settings();
                cx.notify();
            }))
            .into_any_element()
    }

    pub(crate) fn on_off_choice(
        &self,
        _t: &Tokens,
        id: &'static str,
        label: &str,
        active_value: bool,
        cx: &mut Context<Self>,
        set: impl Fn(&mut Self, bool) + 'static,
    ) -> AnyElement {
        self.bool_switch_named(id, label, active_value, cx, set)
    }
    pub(crate) fn row_limit_choice(
        &self,
        _t: &Tokens,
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
        Button::new(ElementId::Name(format!("row-speed-{id}-{bytes}").into()))
            .label(label)
            .xsmall()
            .selected(active)
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                if let Some(at) = this.tasks.iter().position(|task| task.id == id) {
                    this.tasks[at].speed_limit = bytes;
                    this.apply_limit(at, cx);
                }
            }))
            .into_any_element()
    }
    pub(crate) fn host_button(&self, _t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let registered = self.host_registered;
        let label = if registered {
            tr("Remove")
        } else {
            tr("Register")
        };
        // Its width is the label's: "Remove" is wider than "Register", and a
        // fixed width cut one of them short.
        Button::new("host-toggle")
            .label(label)
            .primary()
            .small()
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
}
