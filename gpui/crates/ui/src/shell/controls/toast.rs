//! Thunder's top-centre status toast: a white pill with a status glyph.

use gpui_kit::assets::IconName;
use gpui_kit::base::h_flex;
use gpui_kit::component::Icon;
use gpui_kit::component::Sizable as _;
use gpui_kit::*;

use crate::shell::ToastKind;
use crate::theme::Tokens;

/// The toast pill: 46px minimum height, white card, hairline edge, slate label.
pub(crate) fn toast_card(
    text: impl Into<SharedString>,
    kind: ToastKind,
    t: &Tokens,
    dark: bool,
) -> AnyElement {
    let text: SharedString = text.into();
    let (name, color) = match kind {
        ToastKind::Success => (IconName::CircleCheck, t.success),
        ToastKind::Failure => (IconName::CircleX, t.danger),
    };
    h_flex()
        .min_h(px(46.))
        .py(px(8.))
        .pl(px(20.))
        .pr(px(22.))
        .gap(px(7.))
        .items_center()
        .rounded_full()
        .bg(t.toast_bg)
        .border_1()
        .border_color(t.toast_border)
        .shadow(vec![
            BoxShadow::new(
                px(0.),
                px(3.),
                hsla(0., 0., 0., if dark { 0.35 } else { 0.06 }),
            )
            .blur_radius(px(10.))
            .spread_radius(px(0.)),
        ])
        .occlude()
        .child(
            div()
                .size(px(24.))
                .flex_shrink_0()
                .child(Icon::new(name).with_size(px(24.)).text_color(color)),
        )
        .child(
            div()
                .max_w(px(520.))
                .min_w_0()
                .text_size(px(16.))
                .text_color(t.toast_fg)
                .line_clamp(3)
                .child(text),
        )
        .into_any_element()
}
