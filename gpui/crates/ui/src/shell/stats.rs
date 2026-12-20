//! Downloads → Statistics (#2434, #3055): how much, how fast, from where and
//! how reliably MDM downloaded, from its own statistics record (`stats.rs`),
//! for a period: today, the last 7 or 30 days, this year or all time. The
//! record is read off the window's thread when the page opens; nothing in it
//! leaves the computer. Reset statistics... empties the record (after a
//! question); with the record off (Options → General → Keep download
//! statistics), the page says so and offers to turn it on.

use gpui_kit_modern::components::button::Button;
use gpui_kit_modern::components::tabs::{Tab, TabBar};
use gpui_kit::base::{h_flex, v_flex};
use mdm_core::i18n::{fmt, integer, t as tr, tn, percent};
use mdm_core::stats::{Period, Record, Summary};

use crate::theme::{Tokens, layout};

use super::*;

impl Shell {
    /// Reads the statistics record for the page (or keeps an empty one and
    /// says why it couldn't be read).
    pub(crate) fn load_stats(&mut self) {
        self.stats_error = None;
        self.stats_note = None;
        self.stats_reset_ask = false;
        match mdm_core::stats::path() {
            Some(path) => match mdm_core::stats::read(&path) {
                Ok(record) => self.stats = record,
                Err(e) => {
                    self.stats = Record::default();
                    self.stats_error = Some(fmt(
                        tr("The statistics couldn't be read: {error}"),
                        &[("error", &data(e))],
                    ));
                }
            },
            None => self.stats = Record::default(),
        }
    }

    /// Empties the record and reads it again: the note says it was reset (or
    /// why it couldn't be).
    pub(crate) fn reset_stats(&mut self) {
        self.stats_reset_ask = false;
        let note = match mdm_core::stats::reset() {
            Ok(()) => tr("The statistics were reset.").to_owned(),
            Err(e) => fmt(
                tr("The statistics couldn't be reset: {error}"),
                &[("error", &data(e))],
            ),
        };
        self.load_stats();
        self.stats_note = Some(note);
    }

    /// Writes the statistics record's lines (#2434) for downloads that just
    /// finished or failed.
    pub(crate) fn record_stats(&self, finished: &[u64], failed: &[u64]) {
        use mdm_core::stats::{Entry, Outcome};
        if finished.is_empty() && failed.is_empty() {
            return;
        }
        let now = i64::try_from(mdm_core::task::now_seconds()).unwrap_or(0);
        let lines: Vec<Entry> = finished
            .iter()
            .map(|id| (id, Outcome::Finished))
            .chain(failed.iter().map(|id| (id, Outcome::Failed)))
            .filter_map(|(id, o)| {
                self.tasks
                    .iter()
                    .find(|task| task.id == *id)
                    .map(|task| Entry::of(task, o, now))
            })
            .collect();
        mdm_core::stats::record(self.settings.stats_record, lines);
    }

    /// Writes a cancelled line for a row removed before it finished, with
    /// something downloaded (#2434).
    pub(crate) fn record_cancelled(&self, task: &mdm_core::Task) {
        if !mdm_core::stats::counts_cancelled(task) {
            return;
        }
        let now = i64::try_from(mdm_core::task::now_seconds()).unwrap_or(0);
        let entry = mdm_core::stats::Entry::of(task, mdm_core::stats::Outcome::Cancelled, now);
        mdm_core::stats::record(self.settings.stats_record, vec![entry]);
    }

    pub(crate) fn stats_page(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let t = *t;
        let period = self.stats_period;
        let summary = Summary::of(&self.stats.entries, period, &chrono::Local::now());
        let can_reset = !self.stats.entries.is_empty() && !self.stats_reset_ask;

        let periods = TabBar::new("stats-periods")
            .outline()
            .small()
            .children(Period::ALL.iter().map(|p| {
                Tab::new().small().label(p.label())
            }))
            .selected_index(
                Period::ALL
                    .iter()
                    .position(|p| *p == period)
                    .unwrap_or(2),
            )
            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                if let Some(p) = Period::ALL.get(*ix) {
                    this.stats_period = *p;
                    cx.notify();
                }
            }));

        let tabs = TabBar::new("stats-tabs")
            .outline()
            .small()
            .child(Tab::new().small().label(tr("Summary")))
            .child(Tab::new().small().label(tr("Where from")))
            .child(Tab::new().small().label(tr("Reliability")))
            .selected_index(self.stats_tab.min(2))
            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                this.stats_tab = (*ix).min(2);
                cx.notify();
            }));

        let body: AnyElement = match self.stats_tab.min(2) {
            0 => summary_tab(&t, &summary, period),
            1 => sources_tab(&t, &summary),
            _ => reliability_tab(&t, &summary),
        };

        let footer = if let Some(error) = &self.stats_error {
            error.clone()
        } else if let Some(note) = &self.stats_note {
            note.clone()
        } else if self.stats.skipped > 0 {
            tn(
                self.stats.skipped as u64,
                "{n} lines of the record couldn't be read and are left out.",
                "{n} lines of the record couldn't be read and are left out.",
            )
        } else {
            tr("Kept on this computer only.").to_owned()
        };

        let page = v_flex()
            .size_full()
            .gap_4()
            .p_6()
            .overflow_y_scrollbar()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .text_lg()
                            .font_semibold()
                            .child(tr("Statistics")),
                    )
                    .child(
                        h_flex()
                            .gap_3()
                            .items_center()
                            .child(div().text_xs().text_color(t.text_tertiary).child(tr("Period:")))
                            .child(periods),
                    ),
            )
            .when(!self.settings.stats_record, |this| {
                this.child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .gap_3()
                        .p_3()
                        .rounded(layout::RADIUS_XL)
                        .bg(t.neutral_soft)
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.text_secondary)
                                .child(tr("Statistics are off: new downloads aren't counted.")),
                        )
                        .child(
                            Button::new("stats-turn-on")
                                .label(tr("Turn on"))
                                .small()
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.settings.stats_record = true;
                                    this.persist_settings();
                                    cx.notify();
                                })),
                        ),
                )
            })
            .child(tabs)
            .child(body)
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap_3()
                    .pt_2()
                    .when(self.stats_error.is_none() && self.stats_reset_ask, |this| {
                        this.child(
                            v_flex()
                                .gap_2()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(t.text_secondary)
                                        .child(tr(
                                            "Delete every download counted in the statistics, for all periods? This can't be undone. The downloads in the list and their files stay as they are.",
                                        )),
                                )
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .child(
                                            Button::new("stats-reset-no")
                                                .label(tr("Cancel"))
                                                .ghost()
                                                .small()
                                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                                    this.stats_reset_ask = false;
                                                    cx.notify();
                                                })),
                                        )
                                        .child(
                                            Button::new("stats-reset-yes")
                                                .label(tr("Yes"))
                                                .danger()
                                                .small()
                                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                                    this.reset_stats();
                                                    cx.notify();
                                                })),
                                        ),
                                ),
                        )
                    })
                    .when(!(self.stats_error.is_none() && self.stats_reset_ask), |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(if self.stats_error.is_some() {
                                    t.danger
                                } else {
                                    t.text_tertiary
                                })
                                .child(footer),
                        )
                    })
                    .when(!self.stats_reset_ask, |this| {
                        this.child(
                            Button::new("stats-reset")
                                .label(tr("Reset statistics..."))
                                .ghost()
                                .small()
                                .disabled(!can_reset)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.stats_reset_ask = true;
                                    cx.notify();
                                })),
                        )
                    }),
            );
        page.into_any_element()
    }
}

fn stat_row(t: &Tokens, label: String, value: String) -> AnyElement {
    h_flex()
        .justify_between()
        .items_center()
        .gap_4()
        .child(
            div()
                .text_xs()
                .text_color(t.text_tertiary)
                .child(label),
        )
        .child(
            div()
                .text_sm()
                .child(value),
        )
        .into_any_element()
}

fn summary_tab(t: &Tokens, s: &Summary, period: Period) -> AnyElement {
    let mut body = v_flex().gap_2().w_full();
    body = body
        .child(stat_row(
            t,
            tr("Data downloaded:").to_owned(),
            mdm_core::bytes(s.bytes),
        ))
        .child(stat_row(
            t,
            tr("Files finished:").to_owned(),
            integer(s.files),
        ))
        .child(stat_row(
            t,
            tr("Time spent downloading:").to_owned(),
            mdm_core::task::time_taken(s.active_ms),
        ))
        .child(stat_row(
            t,
            tr("Average speed:").to_owned(),
            mdm_core::stats::speed_text(s.speed),
        ));
    if s.files == 0 && s.failed == 0 && s.cancelled == 0 {
        body = body.child(
            div()
                .pt_3()
                .text_xs()
                .text_color(t.text_tertiary)
                .child(tr(
                    "Nothing recorded in this period yet. Downloads count here once they finish, fail or are removed before finishing.",
                )),
        );
        return body.into_any_element();
    }
    let title = if period.by_month() {
        tr("Data per month")
    } else {
        tr("Data per day")
    };
    let max = s.over_time.iter().map(|d| d.1).max().unwrap_or(0);
    let mut chart = h_flex()
        .items_end()
        .gap_px()
        .h(rems(6.0))
        .w_full()
        .pt_2();
    for (_, value) in &s.over_time {
        let share = if max == 0 {
            0.0
        } else {
            *value as f32 / max as f32
        };
        chart = chart.child(
            div()
                .flex_1()
                .min_w(px(1.0))
                .h_full()
                .flex()
                .items_end()
                .child(
                    div()
                        .w_full()
                        .h(relative(share.max(if *value > 0 { 0.02 } else { 0.0 })))
                        .rounded_t(px(2.0))
                        .bg(if *value > 0 { t.accent } else { t.track }),
                ),
        );
    }
    body = body
        .child(
            h_flex()
                .justify_between()
                .items_center()
                .pt_3()
                .child(div().text_xs().font_semibold().child(title))
                .when(max > 0, |this| {
                    this.child(
                        div()
                            .text_xs()
                            .text_color(t.text_tertiary)
                            .child(fmt(tr("Most: {size}"), &[("size", &data(mdm_core::bytes(max)))])),
                    )
                }),
        )
        .child(chart);
    if let (Some(first), Some(last)) = (s.over_time.first(), s.over_time.last()) {
        body = body.child(
            h_flex()
                .justify_between()
                .text_xs()
                .text_color(t.text_tertiary)
                .child(first.0.format("%Y-%m-%d").to_string())
                .child(last.0.format("%Y-%m-%d").to_string()),
        );
    }
    body.into_any_element()
}

fn list_rows(t: &Tokens, rows: &[(String, u64, u64)]) -> AnyElement {
    let mut list = v_flex().gap_1().w_full();
    if rows.is_empty() {
        return div()
            .text_xs()
            .text_color(t.text_tertiary)
            .child(tr("None yet"))
            .into_any_element();
    }
    for (name, bytes, files) in rows {
        list = list.child(
            h_flex()
                .justify_between()
                .items_center()
                .gap_3()
                .child(div().flex_1().min_w_0().truncate().text_xs().child(name.clone()))
                .child(
                    div()
                        .w(rems(5.0))
                        .text_right()
                        .text_xs()
                        .child(mdm_core::bytes(*bytes)),
                )
                .child(
                    div()
                        .w(rems(5.0))
                        .text_right()
                        .text_xs()
                        .text_color(t.text_tertiary)
                        .child(mdm_core::stats::files_text(*files)),
                ),
        );
    }
    list.into_any_element()
}

fn sources_tab(t: &Tokens, s: &Summary) -> AnyElement {
    let cats: Vec<(String, u64, u64)> = s
        .categories
        .iter()
        .take(7)
        .map(|(key, b, n)| (Summary::category_label(key), *b, *n))
        .collect();
    let kinds: Vec<(String, u64, u64)> = s
        .kinds
        .iter()
        .map(|(k, b, n)| (k.label().to_owned(), *b, *n))
        .collect();
    let mut sites = v_flex().gap_1().w_full();
    if s.sites.is_empty() {
        sites = sites.child(
            div()
                .text_xs()
                .text_color(t.text_tertiary)
                .child(tr("None yet")),
        );
    }
    for site in &s.sites {
        sites = sites.child(
            h_flex()
                .justify_between()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .child(site.host.clone()),
                )
                .child(
                    div()
                        .w(rems(5.0))
                        .text_right()
                        .text_xs()
                        .child(mdm_core::bytes(site.bytes)),
                )
                .child(
                    div()
                        .w(rems(4.0))
                        .text_right()
                        .text_xs()
                        .text_color(t.text_tertiary)
                        .child(mdm_core::stats::files_text(site.files)),
                )
                .child(
                    div()
                        .w(rems(5.5))
                        .text_right()
                        .text_xs()
                        .text_color(t.text_tertiary)
                        .child(mdm_core::stats::speed_text(site.speed)),
                ),
        );
    }
    h_flex()
        .w_full()
        .items_start()
        .gap_6()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_2()
                .child(div().text_xs().font_semibold().child(tr("By category")))
                .child(list_rows(t, &cats))
                .child(
                    div()
                        .pt_2()
                        .text_xs()
                        .font_semibold()
                        .child(tr("By kind")),
                )
                .child(list_rows(t, &kinds)),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_2()
                .child(
                    h_flex()
                        .justify_between()
                        .child(div().text_xs().font_semibold().child(tr("Top sites")))
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.text_tertiary)
                                .child(tr("Average speed")),
                        ),
                )
                .child(sites),
        )
        .into_any_element()
}

fn reliability_tab(t: &Tokens, s: &Summary) -> AnyElement {
    let total = s.files + s.failed + s.cancelled;
    let share = |n: u64| {
        if total == 0 {
            String::new()
        } else {
            format!(" ({})", percent(n as f64 / total as f64, 0))
        }
    };
    let none = tr("None yet").to_owned();
    let mut reasons = v_flex().gap_1().w_full();
    if s.reasons.is_empty() {
        reasons = reasons.child(
            div()
                .text_xs()
                .text_color(t.text_tertiary)
                .child(tr("None yet")),
        );
    }
    for (key, n) in &s.reasons {
        reasons = reasons.child(
            h_flex()
                .justify_between()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .child(mdm_core::stats::reason_text(key)),
                )
                .child(div().text_xs().child(integer(*n))),
        );
    }
    v_flex()
        .w_full()
        .gap_2()
        .child(stat_row(
            t,
            tr("Finished:").to_owned(),
            format!("{}{}", integer(s.files), share(s.files)),
        ))
        .child(stat_row(
            t,
            tr("Failed:").to_owned(),
            format!("{}{}", integer(s.failed), share(s.failed)),
        ))
        .child(stat_row(
            t,
            tr("Removed before finishing:").to_owned(),
            format!("{}{}", integer(s.cancelled), share(s.cancelled)),
        ))
        .child(
            div()
                .pt_2()
                .text_xs()
                .font_semibold()
                .child(tr("Most common failure reasons")),
        )
        .child(reasons)
        .child(
            div()
                .pt_2()
                .text_xs()
                .font_semibold()
                .child(tr("Records")),
        )
        .child(stat_row(
            t,
            tr("Largest file:").to_owned(),
            s.largest.map(mdm_core::bytes).unwrap_or_else(|| none.clone()),
        ))
        .child(stat_row(
            t,
            tr("Fastest download:").to_owned(),
            mdm_core::stats::speed_text(s.fastest),
        ))
        .child(stat_row(
            t,
            tr("Busiest day:").to_owned(),
            s.busiest
                .map(|(d, b)| {
                    format!("{}, {}", d.format("%Y-%m-%d"), mdm_core::bytes(b))
                })
                .unwrap_or_else(|| none.clone()),
        ))
        .into_any_element()
}
