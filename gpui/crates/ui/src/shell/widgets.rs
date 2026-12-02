//! The few pieces several pages share: a key/value line, a status chip, and
//! the group heading used by the queues page.

use gpui_kit::component::h_flex;
use gpui_kit::component::label::Label;
use mdm_core::Status;
use mdm_core::i18n::t as tr;

use crate::theme::Tokens;

use super::*;

pub(crate) fn status_look(t: &Tokens, status: Status) -> (&'static str, Rgba, Rgba) {
    match status {
        Status::Running => (tr("Downloading"), t.accent_soft, t.accent),
        Status::Connecting => (tr("Connecting..."), t.accent_soft, t.accent),
        Status::Done => (tr("Finished"), t.success_soft, t.success),
        Status::Queued => (tr("Queued"), t.neutral_soft, t.text_secondary),
        Status::Paused => (tr("Paused"), t.neutral_soft, t.text_secondary),
        Status::Failed => (tr("Connection lost"), t.danger_soft, t.danger),
    }
}
pub(crate) fn nav_group(t: &Tokens, label: &'static str) -> impl IntoElement {
    h_flex()
        .h(rems(1.75))
        .px_2()
        .items_center()
        .child(
            Label::new(label)
                .id(label)
                .text_color(t.text_secondary),
        )
}

pub(crate) fn field(t: &Tokens, name: &'static str, value: String) -> impl IntoElement {
    h_flex()
        .justify_between()
        .items_center()
        .gap_3()
        .child(
            div()
                .flex_shrink_0()
                .text_xs()
                .text_color(t.text_tertiary)
                .child(name),
        )
        .child(div().min_w_0().truncate().text_xs().child(value))
}
