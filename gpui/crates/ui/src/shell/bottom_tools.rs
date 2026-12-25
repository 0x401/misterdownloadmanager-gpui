//! Thunder's two bottom-right tools (计划任务 and 限速下载) plus the extra
//! countdown pill that appears once the scheduled task is armed.

use chrono::{Local, TimeZone as _};
use gpui_kit::assets::IconName;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::Icon;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::Input;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::ButtonVariants as _;
use mdm_core::i18n::t as tr;
use mdm_core::settings::SPEED_CHOICES;
use mdm_core::Status;

use super::controls::*;
use super::*;

impl Shell {
    /// Changes the global concurrency cap and lets waiting downloads take the
    /// freed slots right away.
    pub(crate) fn set_max_active(&mut self, value: u32, cx: &mut Context<Self>) {
        self.settings.max_active = value.clamp(
            mdm_core::settings::MIN_ACTIVE,
            mdm_core::settings::MAX_ACTIVE,
        );
        self.persist_settings();
        self.pump(cx);
        cx.notify();
    }

    /// Changes the global speed cap and pushes it into every live job.
    pub(crate) fn set_global_speed_limit(&mut self, bytes: u64, cx: &mut Context<Self>) {
        self.settings.speed_limit = bytes;
        self.persist_settings();
        let updates: Vec<(u64, Option<u64>)> = self
            .tasks
            .iter()
            .map(|task| (task.id, self.limit_for(task)))
            .collect();
        for (id, limit) in updates {
            let pos = self.jobs().iter().position(|job| job.id() == id);
            if let Some(pos) = pos {
                self.jobs()[pos].set_limit(limit);
            }
        }
        // Torrents, videos and galleries keep their own engines: persist_settings
        // already pushes the torrent session's global cap; update the other two
        // so a live video or gallery slows down at once too.
        let rate = self.settings.speed_limit_bytes();
        if let Some(hub) = &self.video {
            hub.set_speed_limit(rate);
        }
        if let Some(hub) = &self.gallery {
            hub.set_speed_limit(rate);
        }
        self.publish_snapshot();
        cx.notify();
    }

    /// Seconds until the one-shot scheduled task fires, if armed.
    pub(crate) fn schedule_seconds_left(&self) -> Option<u64> {
        let deadline = self.settings.schedule_at?;
        let now = Local::now().timestamp().max(0) as u64;
        Some(deadline.saturating_sub(now))
    }

    fn schedule_target_label(&self) -> Option<String> {
        let deadline = self.settings.schedule_at?;
        let target = Local.timestamp_opt(deadline as i64, 0).single()?;
        Some(target.format("%H:%M").to_string())
    }

    /// Parses the single `HH:MM` field of the scheduled-task popover.
    pub(crate) fn parse_schedule_time(text: &str) -> Option<(u32, u32)> {
        let text = text.trim().replace('：', ":");
        let (hour, minute) = text.split_once(':')?;
        if hour.is_empty() || minute.is_empty() || hour.len() > 2 || minute.len() > 2 {
            return None;
        }
        let hour: u32 = hour.parse().ok()?;
        let minute: u32 = minute.parse().ok()?;
        (hour < 24 && minute < 60).then_some((hour, minute))
    }

    /// The next local occurrence of `hour:minute`: today if still ahead, else
    /// tomorrow, as Unix seconds.
    fn next_deadline_for(hour: u32, minute: u32) -> Option<u64> {
        let now = Local::now();
        let naive = now.date_naive().and_hms_opt(hour, minute, 0)?;
        let target = Local.from_local_datetime(&naive).single()?;
        let target = if target <= now {
            target + chrono::Duration::days(1)
        } else {
            target
        };
        Some(target.timestamp().max(0) as u64)
    }

    fn format_speed(bytes: u64) -> String {
        if bytes >= 1_000_000 {
            format!("{} MB/s", (bytes + 500_000) / 1_000_000)
        } else {
            format!("{} KB/s", bytes.div_ceil(1024))
        }
    }

    pub(crate) fn format_countdown(seconds: u64) -> String {
        let hours = seconds / 3600;
        let minutes = (seconds % 3600) / 60;
        let seconds = seconds % 60;
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    }

    /// Opens the small scheduled-task card, pre-filling the single time field.
    pub(crate) fn open_schedule_popover(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.speed_menu_open = false;
        self.schedule_popover_open = true;
        self.schedule_error = None;
        let value = self.schedule_target_label().unwrap_or_else(|| {
            let next = Local::now() + chrono::Duration::hours(1);
            next.format("%H:00").to_string()
        });
        self.schedule_time
            .update(cx, |state, cx| state.set_value(value, window, cx));
        let focus = self.schedule_time.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        cx.notify();
    }

    /// Reads the `HH:MM` field: arms the one-shot timer or shows a short error.
    pub(crate) fn apply_schedule_input(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let text = self.schedule_time.read(cx).value().to_string();
        let Some((hour, minute)) = Self::parse_schedule_time(&text) else {
            self.schedule_error = Some(tr("Invalid time; enter HH:MM").to_owned());
            cx.notify();
            return;
        };
        let Some(deadline) = Self::next_deadline_for(hour, minute) else {
            self.schedule_error = Some(tr("Invalid time; enter HH:MM").to_owned());
            cx.notify();
            return;
        };
        self.settings.schedule_at = Some(deadline);
        self.schedule_error = None;
        self.schedule_popover_open = false;
        self.schedule_remaining = None;
        self.persist_settings();
        cx.notify();
    }

    pub(crate) fn clear_schedule(&mut self, cx: &mut Context<Self>) {
        self.settings.schedule_at = None;
        self.schedule_remaining = None;
        self.schedule_error = None;
        self.schedule_popover_open = false;
        self.persist_settings();
        cx.notify();
    }

    /// 开始全部任务: every unfinished, untrashed row joins the queue, then the
    /// normal pump starts as many as the concurrency setting allows.
    pub(crate) fn start_all_tasks(&mut self, cx: &mut Context<Self>) {
        for at in 0..self.tasks.len() {
            let task = &mut self.tasks[at];
            if !task.trashed && !task.status.is_active() && task.status != Status::Done {
                task.status = Status::Queued;
            }
        }
        self.persist();
        self.pump(cx);
        cx.notify();
    }

    fn popup_above(
        anchor: Option<Bounds<Pixels>>,
        width: Pixels,
        height: Pixels,
        window_w: Pixels,
        window_h: Pixels,
    ) -> (Pixels, Pixels) {
        match anchor {
            Some(bounds) => {
                let x = (bounds.origin.x + bounds.size.width - width)
                    .min(window_w - width - px(8.))
                    .max(px(8.));
                let y = (bounds.origin.y - height - px(6.)).max(px(8.));
                (x, y)
            }
            None => (
                (window_w - width - px(24.)).max(px(8.)),
                (window_h - height - px(36.)).max(px(8.)),
            ),
        }
    }

    fn tool_pill(id: &'static str, t: &Tokens) -> Stateful<Div> {
        h_flex()
            .id(id)
            .role(Role::Button)
            .h(px(26.))
            .px(px(10.))
            .gap(px(5.))
            .items_center()
            .rounded(px(6.))
            .cursor_pointer()
            .bg(t.neutral_soft)
            .text_size(rems(0.75))
            .text_color(t.text_secondary)
            .hover(move |s| s.bg(t.row_action_hover))
    }

    /// The bottom-right row inside the downloads page: 计划任务 and 限速下载
    /// in Thunder's two slots. Once armed, the 计划任务 label itself becomes
    /// the live countdown instead of adding a third pill.
    pub(crate) fn bottom_tools(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let t = *t;
        let schedule_shell = cx.entity();
        let schedule_pill = match self.schedule_seconds_left() {
            Some(seconds) => Self::tool_pill("bottom-schedule-tool", &t)
                .aria_label(tr("Scheduled task"))
                .bg(t.accent_soft)
                .text_color(t.accent)
                .child(
                    Icon::new(IconName::Clock)
                        .with_size(px(14.))
                        .text_color(t.accent),
                )
                .child(
                    div()
                        .font_semibold()
                        .child(Self::format_countdown(seconds)),
                ),
            None => Self::tool_pill("bottom-schedule-tool", &t)
                .aria_label(tr("Schedule"))
                .child(
                    Icon::new(IconName::Clock)
                        .with_size(px(14.))
                        .text_color(t.text_secondary),
                )
                .child(tr("Schedule")),
        }
        .on_click(move |_, window, cx| {
            schedule_shell.update(cx, |shell, cx| {
                if shell.schedule_popover_open {
                    shell.schedule_popover_open = false;
                    cx.notify();
                } else {
                    shell.open_schedule_popover(window, cx);
                }
            });
        });

        let speed_label = if self.settings.speed_limit > 0 {
            Self::format_speed(self.settings.speed_limit)
        } else {
            String::new()
        };
        let speed_shell = cx.entity();
        let speed_pill = Self::tool_pill("bottom-speed-tool", &t)
            .aria_label(tr("Limit download speed"))
            .child(tr("Limit download speed"))
            .when(!speed_label.is_empty(), |this| {
                this.child(div().text_color(t.accent).child(speed_label))
            })
            .child(
                Icon::new(IconName::ChevronDown)
                    .with_size(px(13.))
                    .text_color(t.text_tertiary),
            )
            .on_click(move |_, _window, cx| {
                speed_shell.update(cx, |shell, cx| {
                    shell.schedule_popover_open = false;
                    shell.speed_menu_open = !shell.speed_menu_open;
                    cx.notify();
                });
            });

        h_flex()
            .absolute()
            .right(px(24.))
            .bottom(px(12.))
            .gap(px(8.))
            .items_center()
            .child(anchored_trigger(
                self.schedule_button_bounds.clone(),
                schedule_pill,
            ))
            .child(anchored_trigger(self.speed_button_bounds.clone(), speed_pill))
            .into_any_element()
    }

    /// 限速下载 dropdown, opened upward from the bottom-right tool.
    pub(crate) fn speed_menu(
        &self,
        t: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
        window_w: Pixels,
        window_h: Pixels,
    ) -> AnyElement {
        let t = *t;
        let max_text_w = max_text_width(
            window,
            SPEED_CHOICES.map(|bytes| {
                if bytes == 0 {
                    tr("Unlimited").to_owned()
                } else {
                    format!("{} MB/s", bytes / 1_000_000)
                }
            }),
            px(14.),
            FontWeight::NORMAL,
        );
        let width = menu_panel_width(
            max_text_w,
            px(58.),
            px(6.),
            px(176.),
            window_w - px(16.),
        );
        let height = px(12. + SPEED_CHOICES.len() as f32 * 40.);
        let (x, y) = Self::popup_above(
            self.speed_button_bounds.get(),
            width,
            height,
            window_w,
            window_h,
        );
        let shell = cx.entity();
        let mut rows: Vec<AnyElement> = Vec::new();
        for bytes in SPEED_CHOICES {
            let row_shell = shell.clone();
            let label = if bytes == 0 {
                tr("Unlimited").to_owned()
            } else {
                format!("{} MB/s", bytes / 1_000_000)
            };
            rows.push(
                check_menu_item(
                    SharedString::from(format!("speed-choice-{bytes}")),
                    &label,
                    self.settings.speed_limit == bytes,
                    &t,
                )
                .on_click(move |_, _, cx| {
                    row_shell.update(cx, |shell, cx| {
                        shell.speed_menu_open = false;
                        shell.set_global_speed_limit(bytes, cx);
                    });
                })
                .into_any_element(),
            );
        }
        let panel = menu_panel(&t, self.dark, width, px(6.), rows);
        dismissible_menu(shell, window_w, window_h, x, y, panel, |shell: &mut Shell| {
            shell.speed_menu_open = false;
        })
    }

    /// The single-field scheduled-task form shown in the bottom-right popover.
    pub(crate) fn schedule_form(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let t = *t;
        let shell = cx.entity();
        let set_shell = shell.clone();
        let cancel_shell = shell.clone();
        let mut form = v_flex()
            .w_full()
            .gap(px(10.))
            .child(
                div()
                    .font_semibold()
                    .text_size(rems(0.875))
                    .child(tr("Schedule")),
            )
            .child(
                div()
                    .text_size(rems(0.75))
                    .text_color(t.text_tertiary)
                    .child(tr("Start all downloads at")),
            )
            .child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.schedule_time).small().w_full()),
                    )
                    .child(
                        Button::new("schedule-time-set")
                            .label(tr("Set"))
                            .small()
                            .primary()
                            .on_click(move |_, window, cx| {
                                set_shell.update(cx, |shell, cx| {
                                    shell.apply_schedule_input(window, cx);
                                });
                            }),
                    ),
            );
        if let Some(error) = &self.schedule_error {
            form = form.child(
                div()
                    .text_size(rems(0.75))
                    .text_color(t.danger)
                    .child(error.clone()),
            );
        }
        if let Some(seconds) = self.schedule_seconds_left() {
            form = form.child(menu_divider(&t, px(0.))).child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(rems(0.75))
                            .text_color(t.text_secondary)
                            .child(format!(
                                "{} {}",
                                tr("Starts in"),
                                Self::format_countdown(seconds)
                            )),
                    )
                    .child(
                        Button::new("schedule-time-clear")
                            .label(tr("Cancel schedule"))
                            .small()
                            .ghost()
                            .on_click(move |_, _window, cx| {
                                cancel_shell.update(cx, |shell, cx| {
                                    shell.clear_schedule(cx);
                                });
                            }),
                    ),
            );
        }
        form.into_any_element()
    }

    /// The scheduled-task card: one time field, a set button, and the current
    /// countdown with a cancel button once armed.
    pub(crate) fn schedule_popover(
        &self,
        t: &Tokens,
        cx: &mut Context<Self>,
        window_w: Pixels,
        window_h: Pixels,
    ) -> AnyElement {
        let t = *t;
        let width = px(272.);
        let active = self.schedule_seconds_left();
        let height = if active.is_some() {
            px(190.)
        } else {
            px(144.)
        };
        let (x, y) = Self::popup_above(
            self.schedule_button_bounds.get(),
            width,
            height,
            window_w,
            window_h,
        );
        let shell = cx.entity();
        let card = v_flex()
            .w(width)
            .p(px(14.))
            .rounded(px(10.))
            .bg(t.surface)
            .border_1()
            .border_color(t.menu_border)
            .shadow(vec![
                BoxShadow::new(
                    px(0.),
                    px(8.),
                    hsla(0., 0., 0., if self.dark { 0.45 } else { 0.12 }),
                )
                .blur_radius(px(24.))
                .spread_radius(px(0.)),
            ])
            .occlude()
            .child(self.schedule_form(&t, cx));
        dismissible_menu(shell, window_w, window_h, x, y, card.into_any_element(), |shell: &mut Shell| {
            shell.schedule_popover_open = false;
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Shell;

    #[test]
    fn schedule_time_accepts_hh_mm() {
        assert_eq!(Shell::parse_schedule_time("23:05"), Some((23, 5)));
        assert_eq!(Shell::parse_schedule_time(" 7：30 "), Some((7, 30)));
        assert_eq!(Shell::parse_schedule_time("24:00"), None);
        assert_eq!(Shell::parse_schedule_time("12:60"), None);
        assert_eq!(Shell::parse_schedule_time("noon"), None);
    }

    #[test]
    fn countdown_reads_hours_minutes_seconds() {
        assert_eq!(Shell::format_countdown(0), "00:00:00");
        assert_eq!(Shell::format_countdown(3661), "01:01:01");
        assert_eq!(Shell::format_countdown(86_399), "23:59:59");
    }
}
