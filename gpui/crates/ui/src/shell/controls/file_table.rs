//! The file table the new-task window's pickers list files in: three columns
//! (name, type, size), a header, and the bordered box it scrolls inside.
//!
//! The torrent, video and picture pickers each drew this table themselves —
//! same 26px rows, same 18px tick, same 327/62/89 columns — and the torrent
//! picker also carried its own copy of the shared header.

use gpui_kit::base::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::Tokens;

use mdm_core::i18n::t as tr;

use super::scroll::ScrollableElement as _;

use super::thunder_check_square;

/// The three column widths of a picker's table: 327 / 62 / 89, as the add
/// window draws them.
#[derive(Clone, Copy)]
pub(crate) struct FileColumns {
    name: Pixels,
    kind: Pixels,
    size: Pixels,
}

impl FileColumns {
    /// 327 / 62 / 89: the add window's pickers.
    pub(crate) fn wide() -> Self {
        Self {
            name: px(327.),
            kind: px(62.),
            size: px(89.),
        }
    }

    /// The table's column labels, one hairline row.
    pub(crate) fn header(&self, t: &Tokens) -> AnyElement {
        let t = *t;
        h_flex()
            .w_full()
            .h(px(28.))
            .flex_shrink_0()
            .items_center()
            .border_b_1()
            .border_color(t.dialog_border)
            .text_size(rems(0.875))
            .text_color(t.text_primary)
            .child(
                div()
                    .w(self.name)
                    .h_full()
                    .flex()
                    .items_center()
                    .pl(px(12.))
                    .child(tr("File name")),
            )
            .child(
                div()
                    .w(self.kind)
                    .h_full()
                    .flex()
                    .items_center()
                    .pl(px(6.))
                    .border_l_1()
                    .border_color(t.dialog_border)
                    .child(tr("Type")),
            )
            .child(
                div()
                    .w(self.size)
                    .h_full()
                    .flex()
                    .items_center()
                    .pl(px(6.))
                    .border_l_1()
                    .border_color(t.dialog_border)
                    .child(tr("Size")),
            )
            .child(div().flex_1())
            .into_any_element()
    }

    /// One file row: the tick, the file-type icon, the name, then the type and
    /// size cells. Callers attach their own click (and right-click) handlers.
    pub(crate) fn row(
        &self,
        t: &Tokens,
        id: ElementId,
        checked: bool,
        icon: &'static str,
        name: impl Into<SharedString>,
        kind: &str,
        size: &str,
    ) -> Stateful<Div> {
        let t = *t;
        let name = name.into();
        let aria = name.to_string();
        h_flex()
            .id(id)
            .role(Role::Button)
            .aria_label(aria)
            .w_full()
            .h(px(26.))
            .items_center()
            .hover(move |s| s.bg(t.neutral_soft))
            .child(
                h_flex()
                    .w(self.name)
                    .h_full()
                    .items_center()
                    .pl(px(8.))
                    .gap(px(6.))
                    .child(
                        div()
                            .w(px(18.))
                            .flex()
                            .justify_center()
                            .child(thunder_check_square(checked, true, &t)),
                    )
                    .child(img(icon).w(px(18.)).h(px(18.)).flex_shrink_0())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(rems(0.875))
                            .text_color(t.text_primary)
                            .child(name),
                    ),
            )
            .child(
                div()
                    .w(self.kind)
                    .pl(px(6.))
                    .text_size(rems(0.875))
                    .text_color(t.text_primary)
                    .child(kind.to_owned()),
            )
            .child(
                div()
                    .w(self.size)
                    .pl(px(6.))
                    .text_size(rems(0.875))
                    .text_color(t.text_primary)
                    .child(size.to_owned()),
            )
            .child(div().flex_1())
    }
}

/// The add window's file table: 480×260, inset from its card's edges. The
/// card is sized around it (see `add_window_size`) and keeps a little slack
/// under it, so the table never stretches and a wrapped name never pushes
/// the folder row off the card.
pub(crate) fn fixed_file_table(
    t: &Tokens,
    top: Pixels,
    header: AnyElement,
    rows: impl IntoElement,
    empty: Option<AnyElement>,
) -> AnyElement {
    div()
        .w(px(480.))
        .h(px(260.))
        .mx(px(20.))
        .mt(top)
        .child(file_table_box(t, header, rows, empty))
        .into_any_element()
}

/// The same box filling the space the card leaves, as the video picker shows.
pub(crate) fn fill_file_table(
    t: &Tokens,
    header: AnyElement,
    rows: impl IntoElement,
    empty: Option<AnyElement>,
) -> AnyElement {
    div()
        .w_full()
        .min_h_0()
        .flex_1()
        .mt(px(4.))
        .child(file_table_box(t, header, rows, empty))
        .into_any_element()
}

/// The "No files" line a picker shows in an empty table.
pub(crate) fn empty_files_note(t: &Tokens) -> AnyElement {
    let t = *t;
    div()
        .w_full()
        .pt(px(24.))
        .flex()
        .justify_center()
        .text_size(rems(0.8125))
        .text_color(t.text_tertiary)
        .child(tr("No files"))
        .into_any_element()
}

fn file_table_box(
    t: &Tokens,
    header: AnyElement,
    rows: impl IntoElement,
    empty: Option<AnyElement>,
) -> AnyElement {
    let t = *t;
    div()
        .w_full()
        .h_full()
        .flex()
        .flex_col()
        .rounded(px(4.))
        .border_1()
        .border_color(t.dialog_border)
        .bg(t.surface)
        .overflow_hidden()
        .child(header)
        .child(
            div()
                .flex_1()
                .min_h_0()
                .overflow_y_scrollbar()
                .when_some(empty, |this, note| this.child(note))
                .child(rows),
        )
        .into_any_element()
}
