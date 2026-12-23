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
use gpui_kit::Rgba;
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
        .w_full()
        .child(
            div()
                .text_xs()
                .text_color(t.text_tertiary)
                .child(label),
        )
        .child(
            div()
                .text_xs()
                .text_color(t.text_secondary)
                .child(value),
        )
        .into_any_element()
}

fn panel(
    t: &Tokens,
    title: impl Into<String>,
    trailing: Option<AnyElement>,
    body: AnyElement,
) -> AnyElement {
    v_flex()
        .w_full()
        .min_w_0()
        .gap_3()
        .p_4()
        .rounded(layout::RADIUS_XL)
        .bg(t.neutral_soft)
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(t.text_primary)
                        .child(title.into()),
                )
                .when_some(trailing, |this, trailing| this.child(trailing)),
        )
        .child(body)
        .into_any_element()
}

fn half(child: AnyElement) -> AnyElement {
    div().flex_1().min_w_0().child(child).into_any_element()
}

/// Dot + title row on KPI / outcome cards: centres the 7px dot inside the
/// label's first 16px line box so it aligns with the first line's text centre
/// even when a long label wraps to a second line.
fn card_dot_label(t: &Tokens, label: &str, accent: Rgba) -> AnyElement {
    h_flex()
        .items_start()
        .gap_2()
        .child(
            div()
                .h(px(16.))
                .w(px(7.))
                .flex_shrink_0()
                .flex()
                .items_center()
                .child(div().w(px(7.)).h(px(7.)).rounded_full().bg(accent)),
        )
        .child(
            div()
                .min_w_0()
                .text_xs()
                .line_height(px(16.))
                .text_color(t.text_secondary)
                .child(label.to_owned()),
        )
        .into_any_element()
}

fn kpi_card(t: &Tokens, label: &str, value: String, accent: Rgba) -> AnyElement {
    v_flex()
        .flex_1()
        .min_w_0()
        .gap(px(10.))
        .p_4()
        .rounded(layout::RADIUS_XL)
        .bg(t.neutral_soft)
        .child(card_dot_label(t, label, accent))
        .child(
            div()
                .text_size(rems(1.25))
                .font_semibold()
                .text_color(t.text_primary)
                .child(value),
        )
        .into_any_element()
}

fn outcome_card(t: &Tokens, label: &str, count: u64, total: u64, accent: Rgba) -> AnyElement {
    let share = if total == 0 {
        "—".to_owned()
    } else {
        percent(count as f64 / total as f64, 0)
    };
    v_flex()
        .flex_1()
        .min_w_0()
        .gap(px(10.))
        .p_4()
        .rounded(layout::RADIUS_XL)
        .bg(t.neutral_soft)
        .child(card_dot_label(t, label, accent))
        .child(
            h_flex()
                .items_baseline()
                .gap_2()
                .child(
                    div()
                        .text_size(rems(1.25))
                        .font_semibold()
                        .text_color(t.text_primary)
                        .child(integer(count)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(t.text_tertiary)
                        .child(share),
                ),
        )
        .into_any_element()
}

fn bar_row(
    t: &Tokens,
    label: String,
    bytes: u64,
    files: u64,
    share: f32,
    color: Rgba,
    show_files: bool,
) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(5.))
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .gap_3()
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap_2()
                        .child(div().w(px(6.)).h(px(6.)).rounded_full().bg(color).flex_shrink_0())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(t.text_primary)
                                .child(label),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .flex_shrink_0()
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.text_secondary)
                                .child(mdm_core::bytes(bytes)),
                        )
                        .when(show_files, |this| {
                            this.child(
                                div()
                                    .w(rems(5.0))
                                    .text_right()
                                    .text_xs()
                                    .text_color(t.text_tertiary)
                                    .child(mdm_core::stats::files_text(files)),
                            )
                        }),
                ),
        )
        .child(
            div()
                .w_full()
                .h(px(6.))
                .rounded_full()
                .bg(t.track)
                .child(
                    div()
                        .h(px(6.))
                        .rounded_full()
                        .w(relative(if bytes > 0 { share.max(0.02) } else { 0.0 }))
                        .bg(color),
                ),
        )
        .into_any_element()
}

fn bar_list(
    t: &Tokens,
    rows: &[(String, u64, u64)],
    max: u64,
    color: Rgba,
    show_files: bool,
) -> AnyElement {
    if rows.is_empty() {
        return div()
            .text_xs()
            .text_color(t.text_tertiary)
            .child(tr("None yet"))
            .into_any_element();
    }
    let mut list = v_flex().w_full().gap_3();
    for (name, bytes, files) in rows {
        let share = if max > 0 {
            *bytes as f32 / max as f32
        } else {
            0.0
        };
        list = list.child(bar_row(
            t,
            name.clone(),
            *bytes,
            *files,
            share,
            color,
            show_files,
        ));
    }
    list.into_any_element()
}

fn kind_color(t: &Tokens, kind: mdm_core::stats::Kind) -> Rgba {
    use mdm_core::stats::Kind;
    match kind {
        Kind::File => t.accent,
        Kind::Video => t.success,
        Kind::Torrent => t.danger_action,
        Kind::Ftp => t.text_secondary,
        Kind::Gallery => t.progress_from,
    }
}

/// Horizontal segmented bar whose outer ends (and every segment's ends) are
/// full pill caps separated by a thin 2px gap. Giving each segment its own
/// `rounded_full` keeps both outer ends rounded even when a tiny trailing
/// segment is only a couple of pixels wide; `flex_grow` on a zero basis divides
/// width after subtracting the gaps so segments fill the row exactly.
fn segmented_bar(_t: &Tokens, height: Pixels, segments: Vec<(Rgba, f32)>) -> AnyElement {
    // One continuous bar: segments touch edge-to-edge (no gaps) and share a
    // single rounded outer silhouette. Clipping each segment's vertical strip
    // to that stadium analytically keeps full outer radii even when the first
    // or last segment is only a pixel wide.
    let items: Vec<(Rgba, f32)> = segments
        .into_iter()
        .filter(|(_, s)| *s > 0.0 && s.is_finite())
        .collect();
    canvas(
        move |_bounds, _window, _cx| items,
        move |bounds, items, window, _cx| {
            let w: f32 = bounds.size.width.into();
            let h: f32 = bounds.size.height.into();
            let total: f32 = items.iter().map(|(_, s)| *s).sum();
            if w <= 0. || h <= 0. || total <= 0. || items.is_empty() {
                return;
            }
            let ox: f32 = bounds.origin.x.into();
            let oy: f32 = bounds.origin.y.into();
            let r = (h / 2.).min(w / 2.);
            let y_top = |x: f32| -> f32 {
                if x < r {
                    let d = r - x;
                    r - (r * r - d * d).max(0.).sqrt()
                } else if x > w - r {
                    let d = x - (w - r);
                    r - (r * r - d * d).max(0.).sqrt()
                } else {
                    0.
                }
            };
            let n = items.len();
            let mut cursor = 0.0f32;
            for (i, (color, share)) in items.iter().enumerate() {
                let sx = cursor;
                cursor += (*share / total) * w;
                // Slight interior overlap (painted over by the next segment)
                // avoids hairline antialiasing seams along vertical cuts.
                let ex = if i + 1 == n {
                    w
                } else {
                    (cursor + 0.4).min(w)
                };
                let mut xs = vec![sx, ex];
                if sx < r && ex > 0. {
                    for step in 0..=48 {
                        let t = step as f32 / 48.0;
                        let ang = std::f32::consts::PI - t * std::f32::consts::FRAC_PI_2;
                        let x = r + r * ang.cos();
                        if x > sx && x < ex {
                            xs.push(x);
                        }
                    }
                }
                if ex > w - r && sx < w {
                    for step in 0..=48 {
                        let t = step as f32 / 48.0;
                        let ang = std::f32::consts::FRAC_PI_2 - t * std::f32::consts::FRAC_PI_2;
                        let x = (w - r) + r * ang.cos();
                        if x > sx && x < ex {
                            xs.push(x);
                        }
                    }
                }
                xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                xs.dedup_by(|a, b| (*a - *b).abs() < 0.001);
                let mut pts = Vec::with_capacity(xs.len() * 2);
                for &x in &xs {
                    pts.push(Point {
                        x: px(ox + x),
                        y: px(oy + y_top(x)),
                    });
                }
                for &x in xs.iter().rev() {
                    pts.push(Point {
                        x: px(ox + x),
                        y: px(oy + h - y_top(x)),
                    });
                }
                let mut builder = gpui_kit::PathBuilder::fill();
                builder.add_polygon(&pts, true);
                if let Ok(path) = builder.build() {
                    window.paint_path(path, *color);
                }
            }
        },
    )
    .w_full()
    .h(height)
    .into_any_element()
}

fn kind_breakdown(t: &Tokens, s: &Summary) -> AnyElement {
    let total: u64 = s.kinds.iter().map(|(_, b, _)| *b).sum();
    if total == 0 {
        return div()
            .text_xs()
            .text_color(t.text_tertiary)
            .child(tr("None yet"))
            .into_any_element();
    }
    let segs: Vec<(Rgba, f32)> = s
        .kinds
        .iter()
        .filter(|(_, bytes, _)| *bytes > 0)
        .map(|(kind, bytes, _)| (kind_color(t, *kind), *bytes as f32 / total as f32))
        .collect();
    let stack = segmented_bar(t, px(12.), segs);
    let mut legend = v_flex().w_full().gap_2().pt_1();
    for (kind, bytes, files) in &s.kinds {
        let share = *bytes as f64 / total as f64;
        legend = legend.child(
            h_flex()
                .w_full()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .w(px(7.))
                        .h(px(7.))
                        .rounded_full()
                        .bg(kind_color(t, *kind))
                        .flex_shrink_0(),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(t.text_primary)
                        .child(kind.label().to_owned()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(t.text_secondary)
                        .child(mdm_core::bytes(*bytes)),
                )
                .child(
                    div()
                        .w(rems(3.2))
                        .text_right()
                        .text_xs()
                        .text_color(t.text_tertiary)
                        .child(percent(share, 0)),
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
    v_flex().w_full().gap_3().child(stack).child(legend).into_any_element()
}

fn date_axis(t: &Tokens, over: &[(chrono::NaiveDate, u64)], period: Period) -> AnyElement {
    let fmt_date = |d: chrono::NaiveDate| {
        if period.by_month() {
            d.format("%Y-%m").to_string()
        } else {
            d.format("%m-%d").to_string()
        }
    };
    match over {
        [] => div().into_any_element(),
        [one] => h_flex()
            .w_full()
            .justify_center()
            .text_size(rems(0.6875))
            .text_color(t.text_tertiary)
            .child(fmt_date(one.0))
            .into_any_element(),
        [first, .., last] => h_flex()
            .w_full()
            .justify_between()
            .text_size(rems(0.6875))
            .text_color(t.text_tertiary)
            .child(fmt_date(first.0))
            .child(fmt_date(over[over.len() / 2].0))
            .child(fmt_date(last.0))
            .into_any_element(),
    }
}

fn activity_panel(t: &Tokens, s: &Summary, period: Period) -> AnyElement {
    let title = if period.by_month() {
        tr("Data per month")
    } else {
        tr("Data per day")
    };
    let max = s.over_time.iter().map(|d| d.1).max().unwrap_or(0);
    let trailing = (max > 0).then(|| {
        div()
            .text_xs()
            .text_color(t.text_tertiary)
            .child(fmt(tr("Most: {size}"), &[("size", &data(mdm_core::bytes(max)))]))
            .into_any_element()
    });
    if s.files == 0 && s.failed == 0 && s.cancelled == 0 {
        return panel(
            t,
            title,
            None,
            div()
                .py_2()
                .text_xs()
                .text_color(t.text_tertiary)
                .child(tr(
                    "Nothing recorded in this period yet. Downloads count here once they finish, fail or are removed before finishing.",
                ))
                .into_any_element(),
        );
    }
    let y_axis = v_flex()
        .w(px(56.))
        .h(px(148.))
        .flex_shrink_0()
        .justify_between()
        .items_end()
        .text_size(rems(0.625))
        .text_color(t.text_tertiary)
        .child(mdm_core::bytes(max))
        .child(mdm_core::bytes(max / 2))
        .child(mdm_core::bytes(0));
    let mut bars = h_flex()
        .absolute()
        .inset_0()
        .items_end()
        .gap(px(2.));
    for (_, value) in &s.over_time {
        let share = if max == 0 {
            0.0
        } else {
            *value as f32 / max as f32
        };
        let bar = if *value > 0 {
            div()
                .w_full()
                .h(relative(share.max(0.02)))
                .rounded_t(px(3.))
                .bg(t.accent)
        } else {
            div().w_full().h(px(2.)).rounded_t(px(2.)).bg(t.track)
        };
        bars = bars.child(
            div()
                .flex_1()
                .min_w(px(1.))
                .h_full()
                .flex()
                .items_end()
                .justify_center()
                .child(bar),
        );
    }
    let grid = div()
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .justify_between()
        .child(div().w_full().h(px(1.)).bg(t.border_strong.opacity(0.35)))
        .child(div().w_full().h(px(1.)).bg(t.border_strong.opacity(0.2)))
        .child(div().w_full().h(px(1.)).bg(t.border_strong.opacity(0.2)))
        .child(div().w_full().h(px(1.)).bg(t.border_strong.opacity(0.35)));
    let plot = div().relative().w_full().h(px(148.)).child(grid).child(bars);
    let body = h_flex()
        .w_full()
        .items_start()
        .gap_2()
        .child(y_axis)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_2()
                .child(plot)
                .child(date_axis(t, &s.over_time, period)),
        )
        .into_any_element();
    panel(t, title, trailing, body)
}

fn sites_panel(t: &Tokens, s: &Summary, limit: usize) -> AnyElement {
    if s.sites.is_empty() {
        return div()
            .text_xs()
            .text_color(t.text_tertiary)
            .child(tr("None yet"))
            .into_any_element();
    }
    let max = s.sites.first().map(|site| site.bytes).unwrap_or(0);
    let mut list = v_flex().w_full().gap_3();
    for (rank, site) in s.sites.iter().take(limit).enumerate() {
        let share = if max > 0 {
            site.bytes as f32 / max as f32
        } else {
            0.0
        };
        list = list.child(
            v_flex()
                .w_full()
                .gap(px(5.))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .w(px(18.))
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(t.text_tertiary)
                                .child(format!("{}.", rank + 1)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(t.text_primary)
                                .child(site.host.clone()),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(t.text_tertiary)
                                .child(mdm_core::stats::files_text(site.files)),
                        )
                        .child(
                            div()
                                .w(rems(5.0))
                                .text_right()
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(t.text_secondary)
                                .child(mdm_core::bytes(site.bytes)),
                        )
                        .child(
                            div()
                                .w(rems(5.2))
                                .text_right()
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(t.text_tertiary)
                                .child(mdm_core::stats::speed_text(site.speed)),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(6.))
                        .rounded_full()
                        .bg(t.track)
                        .child(
                            div()
                                .h(px(6.))
                                .rounded_full()
                                .w(relative(if site.bytes > 0 { share.max(0.02) } else { 0.0 }))
                                .bg(t.accent),
                        ),
                ),
        );
    }
    list.into_any_element()
}

fn summary_tab(t: &Tokens, s: &Summary, period: Period) -> AnyElement {
    let total = s.files + s.failed + s.cancelled;
    let success = if total == 0 {
        "—".to_owned()
    } else {
        percent(s.files as f64 / total as f64, 0)
    };
    let active = if s.active_ms == 0 {
        "—".to_owned()
    } else {
        mdm_core::task::time_taken(s.active_ms)
    };
    let speed = s
        .speed
        .map(|bps| mdm_core::stats::speed_text(Some(bps)))
        .unwrap_or_else(|| "—".to_owned());
    let kpis = h_flex()
        .w_full()
        .items_stretch()
        .gap_3()
        .child(kpi_card(t, tr("Downloaded data"), mdm_core::bytes(s.bytes), t.accent))
        .child(kpi_card(t, tr("Finished downloads"), integer(s.files), t.success))
        .child(kpi_card(t, tr("Active time"), active, t.progress_from))
        .child(kpi_card(t, tr("Average speed"), speed, t.danger_action))
        .child(kpi_card(t, tr("Success rate"), success, t.accent_hover));
    let mut body = v_flex().w_full().gap_4().child(kpis);
    body = body.child(activity_panel(t, s, period));
    if total > 0 {
        let cats: Vec<(String, u64, u64)> = s
            .categories
            .iter()
            .take(5)
            .map(|(key, b, n)| (Summary::category_label(key), *b, *n))
            .collect();
        let max_cat = cats.iter().map(|(_, b, _)| *b).max().unwrap_or(0);
        body = body.child(
            h_flex()
                .w_full()
                .items_start()
                .gap_4()
                .child(half(panel(
                    t,
                    tr("By kind"),
                    None,
                    kind_breakdown(t, s),
                )))
                .child(half(panel(
                    t,
                    tr("By category"),
                    None,
                    bar_list(t, &cats, max_cat, t.accent, true),
                ))),
        );
        body = body.child(panel(
            t,
            tr("Top sites"),
            Some(
                div()
                    .text_xs()
                    .text_color(t.text_tertiary)
                    .child(tr("Average speed"))
                    .into_any_element(),
            ),
            sites_panel(t, s, 3),
        ));
    }
    body.into_any_element()
}

fn sources_tab(t: &Tokens, s: &Summary) -> AnyElement {
    let cats: Vec<(String, u64, u64)> = s
        .categories
        .iter()
        .take(7)
        .map(|(key, b, n)| (Summary::category_label(key), *b, *n))
        .collect();
    let max_cat = cats.iter().map(|(_, b, _)| *b).max().unwrap_or(0);
    let kind_list = kind_breakdown(t, s);
    v_flex()
        .w_full()
        .gap_4()
        .child(
            h_flex()
                .w_full()
                .items_start()
                .gap_4()
                .child(half(panel(
                    t,
                    tr("By category"),
                    None,
                    bar_list(t, &cats, max_cat, t.accent, true),
                )))
                .child(half(panel(t, tr("By kind"), None, kind_list))),
        )
        .child(panel(
            t,
            tr("Top sites"),
            Some(
                div()
                    .text_xs()
                    .text_color(t.text_tertiary)
                    .child(tr("Average speed"))
                    .into_any_element(),
            ),
            sites_panel(t, s, 5),
        ))
        .into_any_element()
}

fn reason_rows(t: &Tokens, s: &Summary) -> AnyElement {
    if s.reasons.is_empty() {
        return div()
            .text_xs()
            .text_color(t.text_tertiary)
            .child(tr("None yet"))
            .into_any_element();
    }
    let max = s.reasons.iter().map(|(_, n)| *n).max().unwrap_or(0);
    let mut list = v_flex().w_full().gap_3();
    for (key, n) in &s.reasons {
        let share = if max > 0 { *n as f32 / max as f32 } else { 0.0 };
        list = list.child(
            v_flex()
                .w_full()
                .gap(px(5.))
                .child(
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
                                .text_color(t.text_primary)
                                .child(mdm_core::stats::reason_text(key)),
                        )
                        .child(div().text_xs().text_color(t.text_secondary).child(integer(*n))),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(6.))
                        .rounded_full()
                        .bg(t.track)
                        .child(
                            div()
                                .h(px(6.))
                                .rounded_full()
                                .w(relative(share.max(0.02)))
                                .bg(t.danger.opacity(0.85)),
                        ),
                ),
        );
    }
    list.into_any_element()
}

fn reliability_tab(t: &Tokens, s: &Summary) -> AnyElement {
    let total = s.files + s.failed + s.cancelled;
    let none = tr("None yet").to_owned();
    let outcome_share = |n: u64| {
        if total == 0 {
            "—".to_owned()
        } else {
            percent(n as f64 / total as f64, 0)
        }
    };
    let segs: Vec<(Rgba, f32)> = [
        (t.success, s.files as f32 / total.max(1) as f32),
        (t.danger, s.failed as f32 / total.max(1) as f32),
        (t.progress_paused, s.cancelled as f32 / total.max(1) as f32),
    ]
    .into_iter()
    .filter(|(_, share)| *share > 0.0)
    .collect();
    let stack = segmented_bar(t, px(14.), segs);
    let legend = h_flex()
        .w_full()
        .items_center()
        .gap_4()
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .child(div().w(px(7.)).h(px(7.)).rounded_full().bg(t.success))
                .child(div().text_xs().text_color(t.text_secondary).child(format!("{} {}", tr("Finished"), outcome_share(s.files)))),
        )
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .child(div().w(px(7.)).h(px(7.)).rounded_full().bg(t.danger))
                .child(div().text_xs().text_color(t.text_secondary).child(format!("{} {}", tr("Failed"), outcome_share(s.failed)))),
        )
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .child(div().w(px(7.)).h(px(7.)).rounded_full().bg(t.progress_paused))
                .child(div().text_xs().text_color(t.text_secondary).child(format!("{} {}", tr("Removed before finishing"), outcome_share(s.cancelled)))),
        );
    let records = v_flex()
        .w_full()
        .gap_3()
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
                .map(|(d, b)| format!("{}, {}", d.format("%Y-%m-%d"), mdm_core::bytes(b)))
                .unwrap_or_else(|| none.clone()),
        ))
        .into_any_element();
    v_flex()
        .w_full()
        .gap_4()
        .child(
            h_flex()
                .w_full()
                .items_stretch()
                .gap_3()
                .child(outcome_card(t, tr("Finished"), s.files, total, t.success))
                .child(outcome_card(t, tr("Failed"), s.failed, total, t.danger))
                .child(outcome_card(
                    t,
                    tr("Removed before finishing"),
                    s.cancelled,
                    total,
                    t.progress_paused,
                )),
        )
        .child(panel(
            t,
            tr("Outcome"),
            None,
            v_flex().w_full().gap_3().child(stack).child(legend).into_any_element(),
        ))
        .child(
            h_flex()
                .w_full()
                .items_start()
                .gap_4()
                .child(half(panel(
                    t,
                    tr("Most common failure reasons"),
                    None,
                    reason_rows(t, s),
                )))
                .child(half(panel(t, tr("Records"), None, records))),
        )
        .into_any_element()
}
