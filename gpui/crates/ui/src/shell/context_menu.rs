//! The Thunder-style right-click menu used by the details panel and dialog
//! file lists. It is a single overlay on the Shell so it can open over any
//! page or dialog and dismiss from one backdrop.

use std::rc::Rc;


use super::controls::{
    MenuFrame, dismissible_menu, estimated_menu_height, max_text_width, menu_card,
    menu_panel_width, menu_row, menu_separator, place_menu,
};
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
        window: &Window,
        cx: &mut Context<Self>,
        window_w: Pixels,
        window_h: Pixels,
    ) -> AnyElement {
        let Some(menu) = self.context_menu.as_ref() else {
            return div().into_any_element();
        };
        let t = *t;
        let items = menu
            .rows
            .iter()
            .filter(|row| matches!(row, ContextMenuRow::Item(_)))
            .count();
        let separators = menu
            .rows
            .iter()
            .filter(|row| matches!(row, ContextMenuRow::Separator))
            .count();
        let height = estimated_menu_height(items, separators);
        let max_text_w = max_text_width(
            window,
            menu.rows.iter().filter_map(|row| match row {
                ContextMenuRow::Item(item) => Some(item.label.as_str()),
                ContextMenuRow::Separator => None,
            }),
            px(14.),
            FontWeight::NORMAL,
        );
        let width = menu_panel_width(max_text_w, px(50.), px(6.), px(168.), window_w - px(16.));
        let at = place_menu(menu.position, width, height, window_w, window_h, px(0.));
        let shell = cx.entity();
        let mut rows: Vec<AnyElement> = Vec::with_capacity(menu.rows.len());
        for (ix, row) in menu.rows.iter().enumerate() {
            match row {
                ContextMenuRow::Separator => {
                    rows.push(menu_separator(&t, px(8.), px(20.)));
                }
                ContextMenuRow::Item(item) => {
                    let action = item.action.clone();
                    let close_shell = shell.clone();
                    rows.push(menu_row(
                        &t,
                        ElementId::Name(gpui_kit::SharedString::from(format!(
                            "context-menu-item-{ix}"
                        ))),
                        item.label.clone(),
                        true,
                        item.checked,
                        px(10.),
                        move |event, window, cx| {
                            close_shell.update(cx, |shell, cx| {
                                shell.context_menu = None;
                                cx.notify();
                            });
                            action(event, window, cx);
                        },
                    ));
                }
            }
        }
        let panel = menu_card(&t, self.dark, width, px(6.), MenuFrame::context(), rows);
        dismissible_menu(
            shell,
            window_w,
            window_h,
            at.x,
            at.y,
            panel,
            |shell: &mut Shell| {
                shell.context_menu = None;
            },
        )
    }
}
