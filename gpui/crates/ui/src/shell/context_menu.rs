//! The Thunder-style right-click menu used by the details panel and dialog
//! file lists. It is a single overlay on the Shell so it can open over any
//! page or dialog and dismiss from one backdrop.

use std::rc::Rc;

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::assets::IconName;
use gpui_kit_modern::Icon;
use gpui_kit_modern::components::menu::menu_inset_with;

use super::controls::dismissible_menu;
use super::*;
use crate::theme::Tokens;

#[derive(Clone)]
pub(crate) struct ContextMenuItem {
    pub(crate) label: String,
    pub(crate) checked: bool,
    pub(crate) action: Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>,
}

impl ContextMenuItem {
    pub(crate) fn new(
        label: impl Into<String>,
        action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            checked: false,
            action: Rc::new(action),
        }
    }
    pub(crate) fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }
}

#[derive(Clone)]
pub(crate) enum ContextMenuRow {
    Separator,
    Item(ContextMenuItem),
}

#[derive(Clone)]
pub(crate) struct ContextMenuState {
    pub(crate) position: Point<Pixels>,
    pub(crate) rows: Vec<ContextMenuRow>,
}

impl Shell {
    pub(crate) fn open_context_menu(
        &mut self,
        position: Point<Pixels>,
        rows: Vec<ContextMenuRow>,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = Some(ContextMenuState { position, rows });
        cx.notify();
    }

    pub(crate) fn context_menu_view(
        &self,
        t: &Tokens,
        cx: &mut Context<Self>,
        window_w: Pixels,
        window_h: Pixels,
    ) -> AnyElement {
        let Some(menu) = self.context_menu.as_ref() else {
            return div().into_any_element();
        };
        let t = *t;
        let item_count = menu
            .rows
            .iter()
            .filter(|row| matches!(row, ContextMenuRow::Item(_)))
            .count();
        let sep_count = menu
            .rows
            .iter()
            .filter(|row| matches!(row, ContextMenuRow::Separator))
            .count();
        let est_h = px(10. + item_count as f32 * 30. + sep_count as f32 * 8.);
        let needed = menu
            .rows
            .iter()
            .filter_map(|row| match row {
                ContextMenuRow::Item(item) => Some(
                    item.label
                        .chars()
                        .map(|c| if c.is_ascii() { 7.6 } else { 13.5 })
                        .sum::<f32>(),
                ),
                ContextMenuRow::Separator => None,
            })
            .fold(0.0_f32, f32::max);
        let width = px((needed + 58.0).clamp(168.0, 292.0));
        let x = menu
            .position
            .x
            .min(window_w - width - px(8.))
            .max(px(8.));
        let y = menu
            .position
            .y
            .min(window_h - est_h - px(8.))
            .max(px(8.));
        let shell = cx.entity();
        let mut children: Vec<AnyElement> = Vec::with_capacity(menu.rows.len());
        for (ix, row) in menu.rows.iter().enumerate() {
            match row {
                ContextMenuRow::Separator => children.push(
                    div()
                        .w_full()
                        .h(px(8.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .w_full()
                                .mx(px(20.))
                                .h(px(1.))
                                .bg(t.border),
                        )
                        .into_any_element(),
                ),
                ContextMenuRow::Item(item) => {
                    let label = item.label.clone();
                    let checked = item.checked;
                    let action = item.action.clone();
                    let close_shell = shell.clone();
                    let row = h_flex()
                        .id(gpui_kit::SharedString::from(format!(
                            "context-menu-item-{ix}"
                        )))
                        .role(Role::Button)
                        .aria_label(label.clone())
                        .w_full()
                        .h(px(30.))
                        .px(px(10.))
                        .gap(px(8.))
                        .rounded(px(6.))
                        .items_center()
                        .text_size(rems(0.875))
                        .text_color(t.text_primary)
                        .cursor_pointer()
                        .hover(move |s| s.bg(t.menu_hover))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(label),
                        )
                        .when(checked, |this| {
                            this.child(
                                Icon::new(IconName::Check)
                                    .with_size(px(14.))
                                    .text_color(t.accent),
                            )
                        })
                        .on_click(move |event, window, cx| {
                            close_shell.update(cx, |shell, cx| {
                                shell.context_menu = None;
                                cx.notify();
                            });
                            action(event, window, cx);
                        });
                    children.push(menu_inset_with(row, px(10.)).into_any_element());
                }
            }
        }
        let panel = v_flex()
            .w(width)
            .py(px(5.))
            .rounded(px(8.))
            .bg(t.surface)
            .border_1()
            .border_color(t.menu_border)
            .shadow(vec![
                gpui_kit::BoxShadow::new(
                    px(0.),
                    px(6.),
                    gpui_kit::hsla(0., 0., 0., if self.dark { 0.45 } else { 0.14 }),
                )
                .blur_radius(px(20.))
                .spread_radius(px(0.)),
            ])
            .occlude()
            .children(children)
            .into_any_element();
        dismissible_menu(
            shell,
            window_w,
            window_h,
            x,
            y,
            panel,
            |shell: &mut Shell| {
                shell.context_menu = None;
            },
        )
    }
}
