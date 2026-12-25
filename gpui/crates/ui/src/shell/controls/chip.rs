//! A wrapping row of toggle chips.

use gpui_kit::base::h_flex;
use gpui_kit::*;

/// Lays a set of toggle chips out left to right, wrapping, 6px apart.
///
/// The row is layout only: each chip keeps its own click handler, whereas a
/// group widget would take the clicks over for its own (absent) callback.
pub(crate) fn chip_row(children: impl IntoIterator<Item = impl IntoElement>) -> impl IntoElement {
    h_flex()
        .flex_wrap()
        .items_center()
        .gap(px(6.))
        .children(children)
}
