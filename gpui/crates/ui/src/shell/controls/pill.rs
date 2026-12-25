//! Thunder's toolbar pills: the compact 32px button with a leading icon.

use gpui_kit::base::StyledExt as _;
use gpui_kit::component::Icon;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::Tokens;

/// Visual variant of a toolbar pill button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ButtonVariant {
    Neutral,
    Danger,
}

/// A compact 32px toolbar pill with an optional leading icon.
///
/// Disabled buttons drop pointer/hover feedback and paint at 45% opacity.
/// Callers attach `.on_click(...)` only when enabled.
pub(crate) fn pill_button_with_variant(
    id: &'static str,
    icon: impl Into<Icon>,
    label: impl Into<SharedString>,
    enabled: bool,
    variant: ButtonVariant,
    t: &Tokens,
) -> Stateful<Div> {
    let t = *t;
    let label: SharedString = label.into();
    let fg = match variant {
        ButtonVariant::Neutral => t.text_label,
        ButtonVariant::Danger => t.danger_action,
    };
    let bg = t.neutral_soft;
    let hover = t.track;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex_shrink_0()
        .h(px(32.))
        .px(px(10.))
        .ml(px(8.))
        .flex()
        .items_center()
        .gap(px(4.))
        .rounded(px(8.))
        .bg(bg)
        .text_size(rems(0.875))
        .font_semibold()
        .text_color(fg)
        .when(enabled, |this| {
            this.cursor_pointer().hover(move |s| s.bg(hover))
        })
        .when(!enabled, |this| this.opacity(0.45))
        .child(icon.into().with_size(px(16.)).text_color(fg))
        .child(div().whitespace_nowrap().child(label))
}

/// The default neutral toolbar pill.
pub(crate) fn pill_button(
    id: &'static str,
    icon: impl Into<Icon>,
    label: impl Into<SharedString>,
    enabled: bool,
    t: &Tokens,
) -> Stateful<Div> {
    pill_button_with_variant(id, icon, label, enabled, ButtonVariant::Neutral, t)
}

/// A destructive pill action written in the orange-red danger foreground.
pub(crate) fn pill_danger_button(
    id: &'static str,
    icon: impl Into<Icon>,
    label: impl Into<SharedString>,
    enabled: bool,
    t: &Tokens,
) -> Stateful<Div> {
    pill_button_with_variant(id, icon, label, enabled, ButtonVariant::Danger, t)
}
