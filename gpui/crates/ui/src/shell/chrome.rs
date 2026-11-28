//! The window's own frame: the title bar, the sidebar, and the content area
//! that swaps a route into place.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Icon, TitleBar, h_flex, v_flex};
use mdm_core::i18n::{t as tr, tc};

use crate::theme::{self, Tokens, layout};

use super::*;

impl Shell {
    pub(crate) fn title_bar(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        TitleBar::new()
            .h(layout::TITLE_H)
            .bg(t.canvas)
            .text_color(t.text_primary)
            .border_color(t.border)
            .child(
                h_flex()
                    .flex_1()
                    .gap_3()
                    .items_center()
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_semibold()
                            .child("Mister Download Manager"),
                    )
                    .child(
                        div()
                            .w(px(280.))
                            .flex_shrink_0()
                            .child(Input::new(&self.search).w_full().small()),
                    )
                    .child(div().flex_1())
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .gap_1()
                            .items_center()
                            .text_color(t.accent)
                            .child(Icon::new(IconName::ArrowDown))
                            .child(rate(self.total_rate())),
                    )
                    .child(
                        Button::new("new-download")
                            .icon(IconName::Plus)
                            .label(tr("New"))
                            .primary()
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.open_add(window, cx);
                            })),
                    )
                    .child({
                        // The label names the change, not the current mode: a
                        // button says what pressing it does.
                        let label = if self.dark {
                            tr("Switch to light mode")
                        } else {
                            tr("Switch to dark mode")
                        };
                        Button::new("theme-toggle")
                            .icon(if self.dark {
                                IconName::Sun
                            } else {
                                IconName::Moon
                            })
                            .ghost()
                            .tooltip(label)
                            .accessibility_label(label)
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.dark = !this.dark;
                                theme::apply(cx, this.dark);
                                cx.notify();
                            }))
                    }),
            )
    }
    /// The navigation column. Its foot holds Settings, which swaps the content
    /// area for the settings rather than the sidebar itself.
    pub(crate) fn sidebar(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .w(layout::SIDEBAR_W)
            .h_full()
            .flex_shrink_0()
            .bg(t.surface_sunken)
            .border_r_1()
            .border_color(t.border)
            .p_2()
            .gap_0p5()
            .child(self.nav_filter(t, View::All, self.count(|_| true), cx))
            .child(self.nav_filter(t, View::Unfinished, self.count(|s| s != Status::Done), cx))
            .child(self.nav_filter(t, View::Done, self.count(|s| s == Status::Done), cx))
            .child(self.nav_filter(t, View::Failed, self.count(|s| s == Status::Failed), cx))
            .child(divider(t))
            .child(nav_group(t, tr("Category")))
            .children(
                Category::ALL
                    .into_iter()
                    .map(|category| {
                        let n = self
                            .tasks
                            .iter()
                            .filter(|task| task.category == category)
                            .count();
                        self.nav_filter(t, View::Category(category), n.to_string(), cx)
                    })
                    .collect::<Vec<_>>(),
            )
            .child(nav_group(t, tc("column", "Queue")))
            .child(
                self.nav_row(
                    t,
                    "queues",
                    tr("Queues"),
                    self.tasks
                        .iter()
                        .filter(|task| task.status == Status::Queued)
                        .count()
                        .to_string(),
                    matches!(self.route, Route::Queues),
                    cx,
                    Route::Queues,
                ),
            )
            .child(self.nav_row(
                t,
                "scheduler",
                tr("Scheduler"),
                match self.settings.schedule.start_at {
                    Some((h, m, _)) => format!("{h:02}:{m:02}"),
                    None => tr("Off").to_string(),
                },
                matches!(self.route, Route::Scheduler),
                cx,
                Route::Scheduler,
            ))
            .child(divider(t))
            .child(self.nav_row(
                t,
                "settings",
                tc("extension", "Settings"),
                "⌘,".into(),
                matches!(self.route, Route::Settings(_)),
                cx,
                Route::Settings(Section::General),
            ))
    }
    /// A sidebar row that chooses which downloads the list shows.
    pub(crate) fn nav_filter(
        &self,
        t: &Tokens,
        view: View,
        trailing: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let active = self.view() == view && matches!(self.route, Route::Downloads(_));
        let indented = matches!(view, View::Category(_));
        h_flex()
            .h(px(if indented { 28. } else { 30. }))
            .when(indented, |this| this.pl(px(20.)))
            .when(!indented, |this| this.px_2())
            .when(indented, |this| this.pr_2())
            .rounded(layout::RADIUS_MD)
            .justify_between()
            .items_center()
            .when(active, |this| this.bg(t.accent_soft).text_color(t.accent))
            .when(!active, |this| this.text_color(t.text_secondary))
            .hover(|s| s.bg(t.accent_soft))
            .id(view.key())
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.go(Route::Downloads(view), cx);
            }))
            .child(div().child(view.label()))
            .child(div().text_xs().text_color(t.text_tertiary).child(trailing))
            .into_any_element()
    }
    pub(crate) fn nav_row(
        &self,
        t: &Tokens,
        key: &'static str,
        label: &'static str,
        trailing: String,
        active: bool,
        cx: &mut Context<Self>,
        route: Route,
    ) -> impl IntoElement {
        h_flex()
            .h(px(30.))
            .px_2()
            .rounded(layout::RADIUS_MD)
            .justify_between()
            .items_center()
            .when(active, |this| this.bg(t.accent_soft).text_color(t.accent))
            .when(!active, |this| this.text_color(t.text_secondary))
            .hover(|s| s.bg(t.accent_soft))
            .id(key)
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.go(route, cx);
            }))
            .child(div().child(label))
            .child(div().text_xs().text_color(t.text_tertiary).child(trailing))
    }
    pub(crate) fn content(
        &self,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match self.route {
            Route::Settings(section) => self.settings(section, window, cx).into_any_element(),
            Route::Downloads(view) => self.downloads(t, view, cx).into_any_element(),
            Route::Queues => self.queue_page(t, cx).into_any_element(),
            Route::Scheduler => self.schedule_page(t, cx).into_any_element(),
        }
    }
}
