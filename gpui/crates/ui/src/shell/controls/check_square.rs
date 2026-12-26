//! Thunder's square tick: the 18px checkbox the file lists and the pickers
//! draw inside their rows.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::*;

use crate::theme::Tokens;

pub(crate) fn thunder_check_square(checked: bool, enabled: bool, t: &Tokens) -> AnyElement {
    let mut square = div()
        .w(px(18.))
        .h(px(18.))
        .rounded(px(4.))
        .flex()
        .items_center()
        .justify_center();
    if checked {
        square = square.bg(t.dialog_accent).child(
            Icon::new(IconName::Check)
                .with_size(px(12.))
                .text_color(t.accent_fg),
        );
    } else if enabled {
        square = square
            .bg(t.surface)
            .border_1()
            .border_color(t.dialog_border);
    } else {
        square = square.bg(t.dialog_disabled_field);
    }
    square.into_any_element()
}
