//! Shared dropdown and modal controls now live in `gpui-kit-modern`; this
//! module re-exports them for the shell and keeps the thin `Shell`-bound
//! dismiss adapter used by the existing menus.

use gpui_kit::*;

use crate::shell::Shell;

pub(crate) use gpui_kit_modern::components::dialog::{
    DialogButtonKind, confirm_card_layout, confirm_check_row, dialog_actions, dialog_button,
    modal_frame,
};
use gpui_kit_modern::components::menu::dismissible_menu as dismissible_menu_overlay;
pub(crate) use gpui_kit_modern::components::menu::{
    AnchorBounds, anchor_bounds, anchored_trigger, check_menu_item, dropdown_box, icon_menu_item,
    menu_divider, menu_inset, menu_inset_with, menu_panel,
};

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
