//! `MDM_OUTLINE=1`: a 1px outline over every box a window painted.
//!
//! A review tool, not part of the interface: it draws nothing of its own and
//! changes no layout, it only strokes what the window already drew — every
//! background and border, each in the rect it was painted in and under the clip
//! it was painted under. A control that draws nothing gets no outline, which is
//! the answer itself for a box that should be there and is not.
//!
//! The rects come from gpui's scene of the frame just rendered
//! (`Window::rendered_scene`). gpui hands that out only with its
//! `bench-support` feature, so this build's `outline` feature turns it on
//! (`cargo build --features outline`); without it `overlay` draws nothing and
//! the rest of the app is untouched.

use gpui_kit::*;

/// Whether this run draws the outlines.
pub(crate) fn on() -> bool {
    std::env::var("MDM_OUTLINE").is_ok_and(|v| !v.is_empty() && v != "0")
}

/// The outline's colour: strong enough to read over both themes' greys, and
/// translucent enough to keep the content under it legible.
pub(crate) fn ink() -> Hsla {
    rgba(0xff2bd699).into()
}

/// Whether this build can draw them at all.
pub(crate) fn built_in() -> bool {
    cfg!(feature = "outline")
}

/// The overlay element: an absolute, full-size canvas that strokes the previous
/// frame's quads. Put it last among a window's children so it paints on top.
#[cfg(feature = "outline")]
pub(crate) fn overlay() -> AnyElement {
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            // The scene is in the window's scaled pixels; painting is in its
            // logical ones.
            let scale = window.scale_factor().max(0.5);
            let boxes: Vec<(Bounds<Pixels>, ContentMask<Pixels>)> = window
                .rendered_scene()
                .quads
                .iter()
                // The last frame's own strokes are quads too: stroking them
                // again would add a layer a frame, for ever. One with this
                // colour, no fill and a 1px edge is ours.
                .filter(|quad| !is_ours(quad, scale))
                .map(|quad| {
                    let at = |origin: Point<ScaledPixels>, extent: Size<ScaledPixels>| Bounds {
                        origin: point(px(origin.x.0 / scale), px(origin.y.0 / scale)),
                        size: size(px(extent.width.0 / scale), px(extent.height.0 / scale)),
                    };
                    (
                        at(quad.bounds.origin, quad.bounds.size),
                        ContentMask {
                            bounds: at(
                                quad.content_mask.bounds.origin,
                                quad.content_mask.bounds.size,
                            ),
                        },
                    )
                })
                .collect();
            for (bounds, mask) in boxes {
                window.with_content_mask(Some(mask), |window| {
                    window.paint_quad(outline(bounds, ink(), BorderStyle::default()));
                });
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

/// Is this quad one of the outlines drawn last frame?
#[cfg(feature = "outline")]
fn is_ours(quad: &Quad, scale: f32) -> bool {
    let ink = ink();
    let same = |color: Hsla| {
        (color.h - ink.h).abs() < 0.01
            && (color.s - ink.s).abs() < 0.01
            && (color.l - ink.l).abs() < 0.01
    };
    // A stroke is either kept as one bordered quad, or — for a plain 1px
    // border, as ours is — split by gpui into four filled strips.
    let as_border = quad.border_widths == Edges::all(ScaledPixels(scale))
        && same(quad.border_color);
    let as_strip = quad.border_widths == Edges::default()
        && quad.background.as_solid().is_some_and(same);
    as_border || as_strip
}

/// Without the `outline` feature gpui hands out no scene, so there is nothing
/// to stroke.
#[cfg(not(feature = "outline"))]
pub(crate) fn overlay() -> AnyElement {
    div().into_any_element()
}