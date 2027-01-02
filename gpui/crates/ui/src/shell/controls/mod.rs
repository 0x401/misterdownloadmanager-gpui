//! The shell's own floating pieces: icon buttons with their tooltips, dropdown
//! geometry and cards, the modal card and its buttons, the toast pill, the
//! hover tooltip, the toolbar pills and the scrolling helper.

mod check_square;
mod chip;
mod dialog;
mod file_table;
mod icon_button;
mod menu;
mod pill;
mod scroll;
mod text;
mod toast;
mod tooltip;

use gpui_kit::*;

use crate::shell::Shell;

pub(crate) use check_square::thunder_check_square;
pub(crate) use chip::chip_row;
pub(crate) use dialog::{
    DialogButtonKind, confirm_card_layout, confirm_check_row, dialog_actions, dialog_button,
    modal_card, modal_frame,
};
pub(crate) use file_table::{
    FileColumns, empty_files_note, fill_file_table, fixed_file_table,
};
pub(crate) use icon_button::{IconButton, TipSlot, replace_tip};
pub(crate) use menu::dismissible_menu as dismissible_menu_overlay;
pub(crate) use menu::{
    AnchorBounds, MenuFrame, anchor_bounds, anchored_trigger, check_menu_item, dropdown_box,
    estimated_menu_height, icon_menu_item, menu_card, menu_divider, menu_panel, menu_panel_width,
    menu_row, menu_separator, place_menu,
};
pub(crate) use pill::{pill_button, pill_danger_button};
pub(crate) use scroll::{ScrollableElement, scrollbar_always_overlay, scrollbar_overlay};
pub(crate) use text::max_text_width;
pub(crate) use toast::toast_card;
pub(crate) use tooltip::{HoverTip, tooltip_overlay};

/// Binds the reusable menu backdrop to a shell entity update.
pub(crate) fn dismissible_menu(
    shell: Entity<Shell>,
    window_w: Pixels,
    window_h: Pixels,
    x: Pixels,
    y: Pixels,
    panel: AnyElement,
    dismiss: impl Fn(&mut Shell) + Clone + 'static,
) -> AnyElement {
    let close = dismiss;
    dismissible_menu_overlay(window_w, window_h, x, y, panel, move |_window, cx| {
        shell.update(cx, |shell, cx| {
            close(shell);
            cx.notify();
        });
    })
}
