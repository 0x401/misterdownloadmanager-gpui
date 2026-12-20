//! Thunder's window frame: one full-height sidebar on the left (traffic lights
//! at its top, brand block, navigation rows, theme and settings at the foot)
//! and the content area beside it. The sidebar is drawn with GPUI primitives
//! because the Thunder geometry (216x48 rows, 240px column) is not the kit
//! Sidebar's; the content area still switches routes the same way.

use gpui_kit::assets::IconName;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit_modern::Icon;
use gpui_kit_modern::components::tooltip::HoverTip;
use mdm_core::i18n::{t as tr, tc};

use crate::assets::icon as paths;
use crate::theme::{self, Tokens, layout};

use super::*;

/// The picture of one sidebar row: a Thunder PNG, or a Lucide glyph from the
/// kit for the routes Thunder has no icon for.
enum NavIcon {
    Thunder(&'static str),
    Lucide(IconName),
}

impl Shell {
    fn sidebar_item(
        &self,
        t: &Tokens,
        id: &'static str,
        label: &'static str,
        icon: NavIcon,
        count: String,
        active: bool,
        route: Route,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let t = *t;
        let selected_fg = theme::sidebar_selected_fg();
        let idle_fg = theme::sidebar_fg(self.dark);
        let entity = cx.entity();
        let icon_el: AnyElement = match icon {
            NavIcon::Thunder(path) => img(path)
                .w(px(26.))
                .h(px(26.))
                .flex_shrink_0()
                .into_any_element(),
            NavIcon::Lucide(name) => Icon::new(name)
                .with_size(px(24.))
                .text_color(if active { selected_fg } else { idle_fg })
                .into_any_element(),
        };
        h_flex()
            .id(id)
            .w(layout::SIDEBAR_ROW_W)
            .h(layout::SIDEBAR_ROW_H)
            .flex_shrink_0()
            .items_center()
            .pl(px(15.))
            .pr(px(15.))
            .gap(px(14.))
            .rounded(px(10.))
            .cursor_pointer()
            .when(active, |this| this.bg(theme::sidebar_selected_bg(self.dark)))
            .when(!active, |this| this.hover(move |s| s.bg(t.sidebar_hover)))
            .on_click(move |_, _, cx| {
                let route = route.clone();
                entity.update(cx, |shell, cx| shell.go(route, cx));
            })
            .child(icon_el)
            .child(
                div()
                    .flex_1()
                    .text_size(rems(0.9375))
                    .font_semibold()
                    .text_color(if active { selected_fg } else { idle_fg })
                    .child(label),
            )
            .when(!count.is_empty() && count != "0", |this| {
                this.child(
                    div()
                        .h(px(18.))
                        .min_w(px(24.))
                        .px(px(6.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .bg(selected_fg)
                        .text_size(rems(0.6875))
                        .text_color(t.accent_fg)
                        .child(count),
                )
            })
    }

    /// The full-height sidebar: 240px of cool grey with the traffic lights at
    /// the top. No account block from Thunder (there are no accounts here):
    /// the app's own icon and name stand where Thunder's avatar does.
    pub(crate) fn sidebar(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let downloads_active = matches!(&self.route, Route::Downloads(_));
        let unfinished = self.count(|s| s != Status::Done);

        let brand = v_flex()
            .items_center()
            .pb(px(20.))
            .child(
                img(paths::APP_ICON)
                    .w(px(64.))
                    .h(px(64.))
                    .rounded(px(14.))
                    .flex_shrink_0(),
            )
            .child(
                div()
                    .mt(px(10.))
                    .text_size(rems(0.875))
                    .font_semibold()
                    .text_color(theme::sidebar_brand_fg(self.dark))
                    .child("Mister Download Manager"),
            )
            .child(
                div()
                    .mt(px(2.))
                    .text_size(rems(0.75))
                    .text_color(t.text_secondary)
                    .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
            );

        let nav = v_flex()
            .w_full()
            .items_center()
            .gap(px(2.))
            .child(self.sidebar_item(
                t,
                "nav-downloads",
                tr("Download"),
                NavIcon::Thunder(if downloads_active {
                    paths::SIDEBAR_DOWNLOAD_SELECTED
                } else if self.dark {
                    paths::SIDEBAR_DOWNLOAD_LIGHT
                } else {
                    paths::SIDEBAR_DOWNLOAD
                }),
                unfinished,
                downloads_active,
                Route::Downloads(View::Unfinished),
                cx,
            ))
            .child(
                self.sidebar_item(
                    t,
                    "nav-queues",
                    tr("Queues"),
                    NavIcon::Lucide(IconName::Inbox),
                    self.tasks
                        .iter()
                        .filter(|task| task.status == Status::Queued)
                        .count()
                        .to_string(),
                    matches!(&self.route, Route::Queues),
                    Route::Queues,
                    cx,
                ),
            )
            .child(self.sidebar_item(
                t,
                "nav-scheduler",
                tr("Scheduler"),
                NavIcon::Lucide(IconName::Calendar),
                String::new(),
                matches!(&self.route, Route::Scheduler),
                Route::Scheduler,
                cx,
            ))
            .child(self.sidebar_item(
                t,
                "nav-statistics",
                tr("Statistics"),
                NavIcon::Lucide(IconName::ChartPie),
                String::new(),
                matches!(&self.route, Route::Statistics),
                Route::Statistics,
                cx,
            ));

        let theme_label = if self.dark {
            tr("Switch to light mode")
        } else {
            tr("Switch to dark mode")
        };
        let theme_icon = if self.dark {
            paths::SIDEBAR_SKIN_LIGHT_LIGHT
        } else {
            paths::SIDEBAR_SKIN_DARK
        };
        let settings_icon = if self.dark {
            paths::SIDEBAR_SETTINGS_LIGHT
        } else {
            paths::SIDEBAR_SETTINGS
        };
        let theme_shell = cx.entity();
        let settings_shell = cx.entity();
        let theme_hover_shell = cx.entity();
        let settings_hover_shell = cx.entity();
        let theme_tip = theme_label.to_owned();
        let settings_label = tc("extension", "Settings");
        let settings_tip = settings_label.to_owned();
        let settings_active = matches!(&self.route, Route::Settings(_));
        // Anchor the tooltips to the buttons' own centres, not the pointer:
        // entering the button from any direction puts the label in the same
        // place above the icon.
        let theme_tip_bounds: std::rc::Rc<std::cell::Cell<Option<gpui_kit::Bounds<Pixels>>>> =
            std::rc::Rc::new(std::cell::Cell::new(None));
        let theme_bounds_cell = theme_tip_bounds.clone();
        let theme_hover_bounds = theme_tip_bounds.clone();
        let theme_click_bounds = theme_tip_bounds.clone();
        let settings_tip_bounds: std::rc::Rc<std::cell::Cell<Option<gpui_kit::Bounds<Pixels>>>> =
            std::rc::Rc::new(std::cell::Cell::new(None));
        let settings_bounds_cell = settings_tip_bounds.clone();

        let footer = h_flex()
            .w_full()
            .justify_center()
            .gap(px(38.))
            .pb(px(22.))
            .child(
                div()
                    .flex_shrink_0()
                    .on_children_prepainted(move |bounds, _window, _cx| {
                        if let Some(bounds) = bounds.first() {
                            theme_bounds_cell.set(Some(*bounds));
                        }
                    })
                    .child(
                div()
                    .id("theme-toggle")
                    .role(Role::Button)
                    .aria_label(theme_label)
                    .w(px(42.))
                    .h(px(42.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(10.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.sidebar_hover))
                    .on_hover(move |hovered, window, cx| {
                        let tip = theme_tip.clone();
                        let bounds = theme_hover_bounds.clone();
                        theme_hover_shell.update(cx, |shell, cx| {
                            if *hovered {
                                let tip = bounds
                                    .get()
                                    .map(|bounds| HoverTip::new(tip.clone(), bounds))
                                    .unwrap_or_else(|| {
                                        HoverTip::at_pointer(
                                            tip.clone(),
                                            window.mouse_position(),
                                            42.0,
                                        )
                                    });
                                shell.sidebar_tip = Some(tip);
                                cx.notify();
                            } else if shell
                                .sidebar_tip
                                .as_ref()
                                .is_some_and(|hover| hover.text.as_ref() == tip)
                            {
                                shell.sidebar_tip = None;
                                cx.notify();
                            }
                        });
                    })
                    .on_click(move |_, window, cx| {
                        let bounds = theme_click_bounds.clone();
                        theme_shell.update(cx, |shell, cx| {
                            shell.dark = !shell.dark;
                            // The person chose: the system's mode no longer
                            // changes this window's (#2529), and the choice is
                            // saved so the next run opens in that mode.
                            shell.dark_pinned = true;
                            shell.settings.dark_mode = Some(shell.dark);
                            theme::apply(cx, shell.dark);
                            if shell.sidebar_tip.is_some() {
                                let next = if shell.dark {
                                    tr("Switch to light mode")
                                } else {
                                    tr("Switch to dark mode")
                                };
                                let tip = bounds
                                    .get()
                                    .map(|bounds| HoverTip::new(next.to_owned(), bounds))
                                    .unwrap_or_else(|| {
                                        HoverTip::at_pointer(
                                            next.to_owned(),
                                            window.mouse_position(),
                                            42.0,
                                        )
                                    });
                                shell.sidebar_tip = Some(tip);
                            }
                            shell.persist_settings();
                            cx.notify();
                        });
                    })
                    .child(img(theme_icon).w(px(26.)).h(px(26.))),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .on_children_prepainted(move |bounds, _window, _cx| {
                        if let Some(bounds) = bounds.first() {
                            settings_bounds_cell.set(Some(*bounds));
                        }
                    })
                    .child(
                div()
                    .id("nav-settings-foot")
                    .role(Role::Button)
                    .aria_label(settings_label)
                    .w(px(42.))
                    .h(px(42.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(10.))
                    .when(settings_active, |this| {
                        this.bg(theme::sidebar_selected_bg(self.dark))
                    })
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.sidebar_hover))
                    .on_hover(move |hovered, window, cx| {
                        let tip = settings_tip.clone();
                        let bounds = settings_tip_bounds.clone();
                        settings_hover_shell.update(cx, |shell, cx| {
                            if *hovered {
                                let tip = bounds
                                    .get()
                                    .map(|bounds| HoverTip::new(tip.clone(), bounds))
                                    .unwrap_or_else(|| {
                                        HoverTip::at_pointer(
                                            tip.clone(),
                                            window.mouse_position(),
                                            42.0,
                                        )
                                    });
                                shell.sidebar_tip = Some(tip);
                                cx.notify();
                            } else if shell
                                .sidebar_tip
                                .as_ref()
                                .is_some_and(|hover| hover.text.as_ref() == tip)
                            {
                                shell.sidebar_tip = None;
                                cx.notify();
                            }
                        });
                    })
                    .on_click(move |_, _, cx| {
                        settings_shell.update(cx, |shell, cx| {
                            shell.go(Route::Settings(Section::General), cx);
                        });
                    })
                    .child(img(settings_icon).w(px(26.)).h(px(26.))),
                    ),
            );

        v_flex()
            .w(layout::SIDEBAR_W)
            .h_full()
            .flex_shrink_0()
            .items_center()
            .bg(theme::sidebar_bg(self.dark))
            .text_color(t.text_primary)
            // The transparent native titlebar covers the top strip; this keeps
            // the brand block below the traffic lights (Thunder's avatar starts
            // at 46px).
            .child(div().h(px(46.)).w_full().flex_shrink_0())
            .child(brand)
            .child(nav)
            .child(div().flex_1())
            .child(footer)
    }

    pub(crate) fn content(
        &self,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match &self.route {
            Route::Settings(section) => self.settings(*section, window, cx).into_any_element(),
            Route::Downloads(view) => self
                .downloads(t, view.clone(), window, cx)
                .into_any_element(),
            Route::Queues => self.queue_page(t, cx).into_any_element(),
            Route::Scheduler => self.schedule_page(t, cx).into_any_element(),
            Route::Statistics => self.stats_page(t, cx).into_any_element(),
        }
    }
}
