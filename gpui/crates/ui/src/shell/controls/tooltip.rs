//! Hover tooltip bubble and trigger-anchored positioning.
//!
//! The trigger (a button, an icon action) captures its prepaint bounds and
//! hands them to the application-level tooltip state as a [`HoverTip`]. The
//! bubble is then centred over the trigger with a fixed six-pixel gap above
//! it, clamped to the window's edges, and painted in the deferred layer so it
//! is never clipped by a list or a floating card.

use gpui_kit::*;

use crate::theme::Tokens;

/// Height of the dark tooltip pill in logical pixels.
pub(crate) const TOOLTIP_HEIGHT: f32 = 24.;
/// Fixed gap between the trigger's top edge and the tooltip's bottom edge.
pub(crate) const TOOLTIP_GAP: f32 = 6.;
/// Minimum distance kept from the window's left and right edges.
pub(crate) const TOOLTIP_EDGE: f32 = 8.;

/// The text and trigger bounds that make one hover tooltip.
#[derive(Clone, Debug)]
pub(crate) struct HoverTip {
    pub(crate) text: SharedString,
    /// The trigger's bounds in window coordinates.
    pub(crate) bounds: Bounds<Pixels>,
}

impl HoverTip {
    pub(crate) fn new(text: impl Into<SharedString>, bounds: Bounds<Pixels>) -> Self {
        Self {
            text: text.into(),
            bounds,
        }
    }

    /// Fallback when a trigger's bounds were not captured yet: centre a square
    /// trigger of `trigger_size` on the pointer.
    pub(crate) fn at_pointer(
        text: impl Into<SharedString>,
        pointer: Point<Pixels>,
        trigger_size: f32,
    ) -> Self {
        let half = trigger_size / 2.0;
        Self::new(
            text,
            Bounds::new(
                point(pointer.x - px(half), pointer.y - px(half)),
                size(px(trigger_size), px(trigger_size)),
            ),
        )
    }
}

/// Estimated width of the tooltip pill for a piece of text: ASCII glyphs are
/// narrower than CJK glyphs, plus the horizontal padding.
pub(crate) fn tooltip_width(text: &str) -> f32 {
    text.chars()
        .map(|c| if c.is_ascii() { 6.5 } else { 12.0 })
        .sum::<f32>()
        + 18.0
}

/// Where the bubble's top-left corner goes for a trigger's bounds: centred
/// horizontally, a fixed [`TOOLTIP_GAP`] above the trigger, clamped inside the
/// window. A fixed trigger-based position means entering the trigger from any
/// direction leaves the tooltip in the same place.
pub(crate) fn tooltip_position(
    bounds: Bounds<Pixels>,
    width: Pixels,
    window_width: Pixels,
) -> Point<Pixels> {
    let center_x = bounds.origin.x + bounds.size.width / 2.0;
    let max_x = (window_width - width - px(TOOLTIP_EDGE)).max(px(TOOLTIP_EDGE));
    let x = (center_x - width / 2.0).max(px(TOOLTIP_EDGE)).min(max_x);
    let y = (bounds.origin.y - px(TOOLTIP_GAP + TOOLTIP_HEIGHT)).max(px(TOOLTIP_EDGE));
    point(x, y)
}

/// The shared dark tooltip pill: 24px tall, 4px rounded, 12px text.
pub(crate) fn tooltip_bubble(text: impl Into<SharedString>, t: &Tokens) -> AnyElement {
    div()
        .h(px(TOOLTIP_HEIGHT))
        .px(px(9.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .bg(t.tooltip_bg)
        .text_size(rems(0.75))
        .text_color(t.accent_fg)
        .child(text.into())
        .into_any_element()
}

/// A ready-to-mount deferred tooltip overlay for a window of `window_width`.
pub(crate) fn tooltip_overlay(tip: &HoverTip, t: &Tokens, window_width: Pixels) -> AnyElement {
    let width = px(tooltip_width(tip.text.as_ref()));
    let at = tooltip_position(tip.bounds, width, window_width);
    deferred(
        anchored()
            .position(at)
            .anchor(Anchor::TopLeft)
            .child(tooltip_bubble(tip.text.clone(), t)),
    )
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{TOOLTIP_EDGE, TOOLTIP_GAP, TOOLTIP_HEIGHT, tooltip_position};
    use gpui_kit::{Bounds, point, px, size};

    #[test]
    fn bubble_sits_a_fixed_gap_above_the_trigger() {
        let bounds = Bounds::new(point(px(100.), px(200.)), size(px(42.), px(42.)));
        let at = tooltip_position(bounds, px(80.), px(1120.));
        assert_eq!(at.y, px(200. - TOOLTIP_GAP - TOOLTIP_HEIGHT));
        assert_eq!(at.x, px(100. + 21. - 40.));
    }

    #[test]
    fn bubble_never_leaves_the_window() {
        let left = Bounds::new(point(px(2.), px(40.)), size(px(30.), px(30.)));
        let at = tooltip_position(left, px(120.), px(1120.));
        assert_eq!(at.x, px(TOOLTIP_EDGE));
        let right = Bounds::new(point(px(1090.), px(40.)), size(px(30.), px(30.)));
        let at = tooltip_position(right, px(120.), px(1120.));
        assert_eq!(at.x, px(1120. - 120. - TOOLTIP_EDGE));
        let top = Bounds::new(point(px(100.), px(10.)), size(px(30.), px(30.)));
        assert_eq!(
            tooltip_position(top, px(80.), px(1120.)).y,
            px(TOOLTIP_EDGE)
        );
    }
}
