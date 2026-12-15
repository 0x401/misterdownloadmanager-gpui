//! The window's own frame: the title bar, the sidebar, and the content area
//! that swaps a route into place.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::Input;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::sidebar::{
    Sidebar, SidebarFooter, SidebarGroup, SidebarItem, SidebarMenu, SidebarMenuItem,
};
use gpui_kit::component::{h_flex, Collapsible, TitleBar};
use mdm_core::i18n::{t as tr, tc};

use crate::theme::{self, layout, Tokens};

use super::*;

/// A `Sidebar` takes one child type; this shell has both plain menus and
/// grouped ones. The adapter keeps both in the same component without
/// inventing new visuals.
#[derive(Clone)]
enum SidebarSection {
    Menu(SidebarMenu),
    Item(SidebarMenuItem),
    Group(SidebarGroup<SidebarMenu>),
}

impl Collapsible for SidebarSection {
    fn collapsed(mut self, collapsed: bool) -> Self {
        match &mut self {
            Self::Menu(menu) => *menu = menu.clone().collapsed(collapsed),
            Self::Item(item) => *item = item.clone().collapsed(collapsed),
            Self::Group(group) => *group = group.clone().collapsed(collapsed),
        }
        self
    }

    fn is_collapsed(&self) -> bool {
        match self {
            Self::Menu(menu) => menu.is_collapsed(),
            Self::Item(item) => item.is_collapsed(),
            Self::Group(group) => group.is_collapsed(),
        }
    }
}

impl SidebarItem for SidebarSection {
    fn render(
        self,
        id: impl Into<ElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement {
        match self {
            Self::Menu(menu) => menu.render(id, window, cx).into_any_element(),
            Self::Item(item) => item.render(id, window, cx).into_any_element(),
            Self::Group(group) => group.render(id, window, cx).into_any_element(),
        }
    }
}

/// One navigation row. `SidebarMenuItem` supplies the row geometry, selection
/// and keyboard behavior; the suffix carries this app's count and the click
/// routes back into the shell entity.
fn nav_item(
    shell: Entity<Shell>,
    key: impl Into<String>,
    label: impl Into<String>,
    trailing: String,
    active: bool,
    route: Route,
    t: Tokens,
) -> SidebarMenuItem {
    let target = shell.clone();
    let key = key.into();
    let label = gpui_kit::SharedString::from(label.into());
    SidebarMenuItem::new(label.clone())
        .accessibility_label(label)
        .active(active)
        .suffix(move |_, _| {
            Label::new(trailing.clone())
                .id(format!("{key}-count"))
                .text_xs()
                .text_color(t.text_tertiary)
        })
        .on_click(move |_, _, app: &mut App| {
            let route = route.clone();
            app.update_entity(&target, |this, cx| this.go(route, cx));
        })
}

/// One entry of the sidebar's category menu. It acts on the row that was
/// right-clicked, not on whatever page happens to be open.
fn category_menu_item(
    menu: PopupMenu,
    label: &'static str,
    enabled: bool,
    shell: Entity<Shell>,
    action: CategoryAction,
    key: String,
) -> PopupMenu {
    menu.item(
        PopupMenuItem::new(label)
            .disabled(!enabled)
            .on_click(move |_, window, app| {
                let key = key.clone();
                let _ = app.update_entity(&shell, |shell, cx| {
                    shell.category_menu_do(action, key, window, cx)
                });
            }),
    )
}

/// A category row with the original's right-click menu: Browse, Properties,
/// Add category and Delete (greyed for a category that cannot be edited).
fn nav_category_item(
    shell: Entity<Shell>,
    view: View,
    key: String,
    label: String,
    editable: bool,
    count: String,
    active: bool,
    t: Tokens,
) -> SidebarMenuItem {
    let menu_shell = shell.clone();
    let route = Route::Downloads(view.clone());
    nav_item(shell, view.key(), label, count, active, route, t).context_menu(
        move |menu, _window, _app| {
            let menu = category_menu_item(
                menu,
                tc("menu", "Browse"),
                true,
                menu_shell.clone(),
                CategoryAction::Browse,
                key.clone(),
            );
            let menu = category_menu_item(
                menu,
                tc("menu", "Properties"),
                true,
                menu_shell.clone(),
                CategoryAction::Properties,
                key.clone(),
            );
            let menu = menu.separator();
            let menu = category_menu_item(
                menu,
                tc("menu", "Add category"),
                true,
                menu_shell.clone(),
                CategoryAction::Add,
                key.clone(),
            );
            category_menu_item(
                menu,
                tc("menu", "Delete"),
                editable,
                menu_shell.clone(),
                CategoryAction::Delete,
                key.clone(),
            )
        },
    )
}

impl Shell {
    pub(crate) fn title_bar(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        TitleBar::new()
            .bg(t.canvas)
            .text_color(t.text_primary)
            .border_color(t.border)
            .child(
                h_flex()
                    .flex_1()
                    .gap_3()
                    .items_center()
                    // TitleBar reserves space for the traffic lights on the
                    // left but not on the right; keep the action aligned with
                    // the content's own right gutter.
                    .pr_4()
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
                            .small()
                            .icon(IconName::Plus)
                            .label(tr("New"))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.open_add(window, cx);
                            })),
                    ),
            )
    }
    /// The navigation column. `Sidebar` owns its geometry, theme colors,
    /// scrolling and selected-row states; this shell only supplies the rows.
    /// Its foot holds the appearance switch and the build version; Settings
    /// itself swaps the content area rather than the sidebar.
    pub(crate) fn sidebar(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let downloads = matches!(&self.route, Route::Downloads(_));
        let views = [View::All, View::Unfinished, View::Done, View::Failed]
            .into_iter()
            .map(|view| {
                let count = match &view {
                    View::All => self.count(|_| true),
                    View::Unfinished => self.count(|s| s != Status::Done),
                    View::Done => self.count(|s| s == Status::Done),
                    View::Failed => self.count(|s| s == Status::Failed),
                    View::Category(_) | View::Custom(_) => {
                        unreachable!("the four top views are listed above")
                    }
                };
                nav_item(
                    entity.clone(),
                    view.key(),
                    view.label(),
                    count,
                    downloads && self.view() == view,
                    Route::Downloads(view),
                    *t,
                )
            });
        // A submenu owns its open state via a keyed window state: the caret
        // handles keyboard focus and ARIA, and a click on the row toggles too.
        let categories = SidebarMenuItem::new(tr("Category"))
            .accessibility_label(tr("Category"))
            .default_open(true)
            .click_to_toggle(true)
            .children({
                let mut rows: Vec<SidebarMenuItem> = Vec::new();
                for category in Category::ALL {
                    if self.settings.builtin_deleted(category.key()) {
                        continue;
                    }
                    let count = self
                        .tasks
                        .iter()
                        .filter(|task| task.category == category)
                        .count()
                        .to_string();
                    let view = View::Category(category);
                    let label = self.settings.category_name(category);
                    let active = downloads && self.view() == view;
                    rows.push(nav_category_item(
                        entity.clone(),
                        view,
                        category.key().to_owned(),
                        label,
                        category.editable(),
                        count,
                        active,
                        *t,
                    ));
                }
                for custom in &self.settings.custom_categories {
                    let count = self
                        .tasks
                        .iter()
                        .filter(|task| {
                            let ext = task
                                .name
                                .rsplit_once('.')
                                .map(|(_, e)| e.to_ascii_lowercase())
                                .unwrap_or_default();
                            custom.types.iter().any(|t| t == &ext)
                        })
                        .count()
                        .to_string();
                    let view = View::Custom(custom.name.clone());
                    let active = downloads && self.view() == view;
                    rows.push(nav_category_item(
                        entity.clone(),
                        view,
                        custom.name.clone(),
                        custom.name.clone(),
                        true,
                        count,
                        active,
                        *t,
                    ));
                }
                rows
            });
        let queues = [
            nav_item(
                entity.clone(),
                "queues",
                tr("Queues"),
                self.tasks
                    .iter()
                    .filter(|task| task.status == Status::Queued)
                    .count()
                    .to_string(),
                matches!(&self.route, Route::Queues),
                Route::Queues,
                *t,
            ),
            nav_item(
                entity.clone(),
                "scheduler",
                tr("Scheduler"),
                match self.settings.schedule.start_at {
                    Some((h, m, _)) => format!("{h:02}:{m:02}"),
                    None => tr("Off").to_string(),
                },
                matches!(&self.route, Route::Scheduler),
                Route::Scheduler,
                *t,
            ),
            nav_item(
                entity.clone(),
                "statistics",
                tr("Statistics"),
                String::new(),
                matches!(&self.route, Route::Statistics),
                Route::Statistics,
                *t,
            ),
        ];
        let settings = nav_item(
            entity.clone(),
            "settings",
            tc("extension", "Settings"),
            "⌘,".into(),
            matches!(&self.route, Route::Settings(_)),
            Route::Settings(Section::General),
            *t,
        );

        Sidebar::<SidebarSection>::new("shell-sidebar")
            .w(layout::SIDEBAR_W)
            .collapsible(false)
            .child(SidebarSection::Menu(SidebarMenu::new().children(views)))
            .child(SidebarSection::Item(categories))
            .child(SidebarSection::Group(
                SidebarGroup::new(tc("column", "Queue")).child(SidebarMenu::new().children(queues)),
            ))
            .child(SidebarSection::Menu(SidebarMenu::new().child(settings)))
            .footer(
                SidebarFooter::new().child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_2()
                        .child({
                            // The label names the change, not the current mode: a
                            // button says what pressing it does. It is an icon-only
                            // button here; the name stays as its tooltip and
                            // accessible label.
                            let label = if self.dark {
                                tr("Switch to light mode")
                            } else {
                                tr("Switch to dark mode")
                            };
                            Button::new("theme-toggle")
                                .ghost()
                                .icon(if self.dark {
                                    IconName::Sun
                                } else {
                                    IconName::Moon
                                })
                                .tooltip(label)
                                .accessibility_label(label)
                                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                    this.dark = !this.dark;
                                    // The person chose: the system's mode no
                                    // longer changes this window's (#2529).
                                    this.dark_pinned = true;
                                    theme::apply(cx, this.dark);
                                    cx.notify();
                                }))
                        })
                        .child(
                            Label::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                .id("app-version")
                                .text_xs()
                                .text_color(t.text_tertiary),
                        ),
                ),
            )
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

#[cfg(test)]
mod tests {
    #[test]
    fn the_window_frame_uses_kit_components() {
        let source = include_str!("chrome.rs");
        assert!(source.contains("TitleBar::new()"));
        assert!(source.contains("Input::new(&self.search)"));
        assert!(source.contains("Button::new(\"new-download\")"));
        assert!(source.contains(".pr_4()"));
        assert!(source.contains("Sidebar::<SidebarSection>::new(\"shell-sidebar\")"));
        assert!(source.contains("SidebarMenu::new().children(views)"));
        assert!(source.contains("SidebarSection::Item(categories)"));
        assert!(source.contains("SidebarMenuItem::new(tr(\"Category\"))"));
        assert!(source.contains(".default_open(true)"));
        assert!(source.contains(".click_to_toggle(true)"));
        assert!(source.contains("SidebarGroup::new(tc(\"column\", \"Queue\"))"));
        assert!(source.contains("SidebarMenuItem::new(label)"));
        assert!(source.contains("SidebarFooter::new()"));
        assert!(source.contains("SidebarFooter::new().child(\n                    h_flex()"));
        assert!(source.contains("Button::new(\"theme-toggle\")"));
        assert!(!source.contains("\n                                .label(label)"));
        assert!(source.contains("Label::new(\"Mister Download Manager\")"));
        assert!(source.contains("Label::new(format!(\"v{}\""));
    }
}
