//! The two pages beside the list: the queue's running order and the
//! scheduler's times.

use gpui_kit::base::Selectable as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::{h_flex, v_flex};
use mdm_core::i18n::{fmt, t as tr};
use mdm_core::{Status, Task, bytes};

use crate::theme::{Tokens, layout};

use super::*;

/// One line of the queue page: where it is in line, and what it is.
pub(crate) fn queue_row(t: &Tokens, task: &Task, position: Option<usize>) -> AnyElement {
    h_flex()
        .h(rems(1.875))
        .px_2()
        .gap_3()
        .items_center()
        .rounded(layout::RADIUS_MD)
        .border_1()
        .border_color(t.border)
        .child(
            div()
                .w(rems(1.25))
                .flex_shrink_0()
                .text_xs()
                .text_color(t.text_tertiary)
                .child(match position {
                    Some(at) => at.to_string(),
                    None => "▶".to_string(),
                }),
        )
        .child(
            div()
                .w(rems(1.375))
                .flex_shrink_0()
                .text_xs()
                .text_color(if task.priority > 0 {
                    t.accent
                } else {
                    t.text_tertiary
                })
                .child(if task.priority > 0 { "↑" } else { "·" }),
        )
        .child(div().flex_1().min_w_0().truncate().child(task.name.clone()))
        .child(
            div()
                .flex_shrink_0()
                .text_xs()
                .text_color(t.text_tertiary)
                .child(
                    task.size
                        .map(bytes)
                        .unwrap_or_else(|| tr("size unknown").into()),
                ),
        )
        .into_any_element()
}

/// A scheduler card. Past the kit's Settings breakpoint the title and hint sit
/// on the left with the control on the right; below it they stack. The control
/// is built before the container query and owned by the returned element, so
/// it can be moved into either branch.
fn schedule_group(
    t: Tokens,
    title: &'static str,
    hint: &'static str,
    control: impl IntoElement,
    wide: bool,
) -> AnyElement {
    let info = v_flex()
        .gap_1()
        .min_w_0()
        .child(div().font_semibold().child(title))
        .child(
            div()
                .text_xs()
                .text_color(t.text_tertiary)
                .child(hint),
        );
    let card = v_flex()
        .w_full()
        .gap_2()
        .p_4()
        .rounded(layout::RADIUS_XL)
        .border_1()
        .border_color(t.border)
        .bg(t.surface);
    if wide {
        card.h_flex()
            .items_center()
            .justify_between()
            .gap_4()
            .child(info.flex_1())
            .child(div().flex_shrink_0().child(control))
            .into_any_element()
    } else {
        card.child(info).child(control).into_any_element()
    }
}

impl Shell {
    /// A waiting row with a button to raise or lower its priority.
    pub(crate) fn waiting_row(
        &self,
        t: &Tokens,
        task: &Task,
        position: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = task.id;
        h_flex()
            .gap_1()
            .items_center()
            .child(queue_row(t, task, Some(position)))
            .child(
                Button::new(ElementId::Name(format!("priority-{id}").into()))
                    .label(if task.priority > 0 { "↓" } else { "↑" })
                    .xsmall()
                    .ghost()
                    .tooltip(tr("Toggle priority"))
                    .accessibility_label(tr("Toggle priority"))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        if let Some(at) = this.tasks.iter().position(|task| task.id == id) {
                            let task = &mut this.tasks[at];
                            // Two levels: normal and high. Within a level the
                            // queue stays FIFO, so only the flag changes.
                            task.priority = if task.priority == 0 { 1 } else { 0 };
                            this.persist();
                            cx.notify();
                        }
                    })),
            )
            .into_any_element()
    }
    /// The scheduler's page: the times the queue runs by itself.
    pub(crate) fn schedule_page(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let days = self.settings.schedule.days;
        let start = self.settings.schedule.start_at;
        let stop = self.settings.schedule.stop_at;
        let t = *t;

        // The container query's callback owns its elements, so it cannot borrow
        // the shell. Build the controls up front; their listeners already hold
        // their own entity handle.
        let toggle = self.schedule_toggle(&t, cx);
        let start_control = self.time_row(&t, Which::Start, start, cx);
        let stop_control = h_flex()
            .gap_2()
            .items_center()
            .child(self.time_row(&t, Which::Stop, stop, cx))
            .when(stop.is_some(), |this| {
                this.child(
                    Button::new("stop-clear")
                        .label(tr("Not set"))
                        .ghost()
                        .small()
                        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                            this.settings.schedule.stop_at = None;
                            this.persist_settings();
                            cx.notify();
                        })),
                )
            });
        let days_control = h_flex().gap_1().flex_wrap().children(
            (0..7)
                .map(|day| self.weekday_chip(&t, day, days[day], cx))
                .collect::<Vec<_>>(),
        );

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                h_flex()
                    .h(rems(2.75))
                    .px_4()
                    .items_center()
                    .border_b_1()
                    .border_color(t.border)
                    .child(div().font_semibold().child(tr("Scheduler"))),
            )
            .child(
                v_flex().p_6().child(container_query(move |size, _, _| {
                    // Same rule as the kit's Settings page: enough room puts
                    // the control on the right, otherwise it stacks below.
                    let wide = size.width > px(480.);
                    v_flex()
                        .w_full()
                        .gap_4()
                        .child(schedule_group(
                            t,
                            tr("Run a queue on a schedule"),
                            tr("At that time the queue's downloads start, and they all stop again at the stop time."),
                            toggle,
                            wide,
                        ))
                        .child(schedule_group(
                            t,
                            tr("Start"),
                            tr("The queue starts at this time every day."),
                            start_control,
                            wide,
                        ))
                        .child(schedule_group(
                            t,
                            tr("Stop"),
                            tr("Stop the downloads at that time; empty runs on."),
                            stop_control,
                            wide,
                        ))
                        .child(schedule_group(
                            t,
                            tr("Days"),
                            tr("Only on these days."),
                            days_control,
                            wide,
                        ))
                })),
            )
    }
    /// The schedule's on/off state as a single `Switch`. The caption beside
    /// it names the setting, so the control announces that name to assistive
    /// technology and is reachable by Tab and Space (§Forms, §Accessibility).
    pub(crate) fn schedule_toggle(&self, _t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let on = self.settings.schedule.start_at.is_some();
        self.bool_switch_named(
            "schedule-on",
            tr("Run a queue on a schedule"),
            on,
            cx,
            |this, on| {
                this.settings.schedule.start_at = if on { Some((23, 0, 0)) } else { None };
            },
        )
    }
    pub(crate) fn time_row(
        &self,
        t: &Tokens,
        which: Which,
        value: Option<(u8, u8, u8)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some((hour, minute, _)) = value else {
            return div()
                .text_xs()
                .text_color(t.text_tertiary)
                .child(tr("Not set"))
                .into_any_element();
        };
        h_flex()
            .gap_2()
            .items_center()
            .child(self.time_step(t, which, -30, "−30", cx))
            .child(
                div()
                    .w(rems(3.5))
                    .flex()
                    .justify_center()
                    .text_size(rems(0.9375))
                    .font_semibold()
                    .child(format!("{hour:02}:{minute:02}")),
            )
            .child(self.time_step(t, which, 30, "＋30", cx))
            .into_any_element()
    }
    pub(crate) fn time_step(
        &self,
        _t: &Tokens,
        which: Which,
        minutes: i32,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        Button::new(ElementId::Name(
            format!("time-{label}-{}", which.label()).into(),
        ))
        .label(label)
        .xsmall()
        .ghost()
        .accessibility_label(label)
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            this.bump_schedule(which, minutes);
            this.persist_settings();
            cx.notify();
        }))
        .into_any_element()
    }
    pub(crate) fn bump_schedule(&mut self, which: Which, minutes: i32) {
        let schedule = &mut self.settings.schedule;
        let slot = match which {
            Which::Start => &mut schedule.start_at,
            Which::Stop => &mut schedule.stop_at,
        };
        let (hour, minute, _) = slot.unwrap_or((23, 0, 0));
        let total = (i32::from(hour) * 60 + i32::from(minute) + minutes).rem_euclid(24 * 60);
        *slot = Some(((total / 60) as u8, (total % 60) as u8, 0));
    }
    pub(crate) fn weekday_chip(
        &self,
        _t: &Tokens,
        day: usize,
        on: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = weekday_label(day);
        Button::new(ElementId::Name(format!("day-{day}").into()))
            .label(name)
            .xsmall()
            .selected(on)
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.settings.schedule.days[day] = !this.settings.schedule.days[day];
                this.persist_settings();
                cx.notify();
            }))
            .into_any_element()
    }
    /// The queue as its own page: what is waiting, in the order it will start.
    pub(crate) fn queue_page(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let mut waiting: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|task| task.status == Status::Queued)
            .collect();
        waiting.sort_by_key(|task| (std::cmp::Reverse(task.priority), task.added, task.id));
        let running: Vec<&Task> = self
            .tasks
            .iter()
            .filter(|task| task.status.is_active())
            .collect();

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                h_flex()
                    .h(rems(2.75))
                    .px_4()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(t.border)
                    .child(div().font_semibold().child(tc("column", "Queue")))
                    .child(div().text_xs().text_color(t.text_tertiary).child(fmt(
                        tr("{active} at a time · {waiting} waiting"),
                        &[
                            ("active", &data(self.settings.active())),
                            ("waiting", &data(waiting.len())),
                        ],
                    ))),
            )
            .child(
                v_flex()
                    .p_4()
                    .gap_3()
                    .child(nav_group(t, tr("Downloading")))
                    .child(if running.is_empty() {
                        div()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(tr("Nothing is downloading"))
                            .into_any_element()
                    } else {
                        v_flex()
                            .gap_1()
                            .children(running.into_iter().map(|task| queue_row(t, task, None)))
                            .into_any_element()
                    })
                    .child(nav_group(t, tr("Waiting")))
                    .child(if waiting.is_empty() {
                        div()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(tr("The queue is empty"))
                            .into_any_element()
                    } else {
                        v_flex()
                            .gap_1()
                            .children(
                                waiting
                                    .into_iter()
                                    .enumerate()
                                    .map(|(at, task)| self.waiting_row(t, task, at + 1, cx))
                                    .collect::<Vec<_>>(),
                            )
                            .into_any_element()
                    }),
            )
    }
}
