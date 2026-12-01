//! The window's own frame: the title bar, the sidebar, and the content area
//! that swaps a route into place.

use gpui_kit::assets::IconName;
use gpui_kit::base::Selectable as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::Input;
use gpui_kit::component::label::Label;
use gpui_kit::component::{TitleBar, h_flex, v_flex};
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
                        Label::new("Mister Download Manager")
                            .id("app-title")
                            .flex_shrink_0()
                            .font_semibold(),
                    )
                    .child(
                        div()
                            .w(rems(17.5))
                            .flex_shrink_0()
                            .child(Input::new(&self.search).w_full().small()),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("new-download")
                            .icon(IconName::Plus)
                            .label(tr("New"))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.open_add(window, cx);
                            })),
                    ),
            )
    }
    /// The navigation column. Its foot holds the appearance switch and the
    /// build version; Settings itself swaps the content area rather than the
    /// sidebar.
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
            .child(div().flex_1().min_h_0())
            .child(divider(t))
            .child(
                v_flex()
                    .gap_1()
                    .child({
                        // The label names the change, not the current mode: a
                        // button says what pressing it does.
                        let label = if self.dark {
                            tr("Switch to light mode")
                        } else {
                            tr("Switch to dark mode")
                        };
                        Button::new("theme-toggle")
                            .ghost()
                            .w_full()
                            .icon(if self.dark {
                                IconName::Sun
                            } else {
                                IconName::Moon
                            })
                            .label(label)
                            .tooltip(label)
                            .accessibility_label(label)
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.dark = !this.dark;
                                theme::apply(cx, this.dark);
                                cx.notify();
                            }))
                    })
                    .child(
                        Label::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                            .id("app-version")
                            .px_2()
                            .text_xs()
                            .text_color(t.text_tertiary),
                    ),
            )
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
        // The Button supplies semantics, focus and keyboard activation; the
        // row it holds keeps the list's layout — label left, count right.
        Button::new(view.key())
            .ghost()
            .selected(active)
            .w_full()
            .accessibility_label(view.label())
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.go(Route::Downloads(view), cx);
            }))
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .when(indented, |this| this.pl(rems(1.25)))
                    .child(Label::new(view.label()).id(view.key()))
                    .child(
                        Label::new(trailing)
                            .id(format!("{}-count", view.key()))
                            .text_xs()
                            .text_color(t.text_tertiary),
                    ),
            )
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
        Button::new(key)
            .ghost()
            .selected(active)
            .w_full()
            .accessibility_label(label)
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.go(route, cx);
            }))
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .child(Label::new(label).id(key))
                    .child(
                        Label::new(trailing)
                            .id(format!("{key}-count"))
                            .text_xs()
                            .text_color(t.text_tertiary),
                    ),
            )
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

#[cfg(test)]
mod tests {
    #[test]
    fn the_window_frame_uses_kit_components() {
        let source = include_str!("chrome.rs");
        assert!(source.contains("TitleBar::new()"));
        assert!(source.contains("Input::new(&self.search)"));
        assert!(source.contains("Button::new(\"new-download\")"));
        assert!(source.contains("Button::new(view.key())"));
        assert!(source.contains("Button::new(key)"));
        assert!(source.contains("Label::new(\"Mister Download Manager\")"));
        assert!(source.contains("Label::new(format!(\"v{}\""));
    }
}
