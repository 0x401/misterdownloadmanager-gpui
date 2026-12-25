//! The shell's own floating pieces: dropdown geometry and cards, the modal
//! card and its buttons, the toast pill, the hover tooltip, the toolbar pills
//! and the scrolling helper.
//!
//! The interactive controls themselves — push buttons, fields, checks,
//! switches, radios, toggles — come from `gpui_kit`'s component library. What
//! lives here is the Thunder chrome around them: the app paints it from its
//! own tokens, so the menus, dialogs and toasts keep Thunder's geometry.

mod chip;
mod dialog;
mod menu;
mod pill;
mod scroll;
mod text;
mod toast;
mod tooltip;

use gpui_kit::*;

use crate::shell::Shell;

pub(crate) use chip::chip_row;
pub(crate) use dialog::{
    DialogButtonKind, confirm_card_layout, confirm_check_row, dialog_actions, dialog_button,
    modal_frame,
};
pub(crate) use menu::dismissible_menu as dismissible_menu_overlay;
pub(crate) use menu::{
    AnchorBounds, anchor_bounds, anchored_trigger, check_menu_item, dropdown_box, icon_menu_item,
    menu_divider, menu_panel, menu_panel_width,
};
pub(crate) use pill::{pill_button, pill_danger_button};
pub(crate) use scroll::{ScrollableElement, scrollbar_overlay};
pub(crate) use text::{max_text_width, measure_text_width};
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
