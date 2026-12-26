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

/// What `MDM_OUTLINE` asks for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// None.
    Off,
    /// The boxes that were painted (magenta), from the last frame's scene.
    Painted,
    /// Every element's layout box (red, gpui's `DebugBelow`). That flag also
    /// makes gpui print the hovered element's id over it, its own annotation,
    /// so the two come together.
    Layout,
    /// Both.
    Both,
}

/// `MDM_OUTLINE=1` (or anything else) is both; `boxes` is the painted boxes
/// only — the mode without gpui's hover annotation over every control;
/// `layout` is the red boxes only; `0` or nothing turns it off.
pub(crate) fn mode() -> Mode {
    match std::env::var("MDM_OUTLINE").unwrap_or_default().as_str() {
        "" | "0" => Mode::Off,
        "boxes" | "painted" => Mode::Painted,
        "layout" => Mode::Layout,
        _ => Mode::Both,
    }
}

/// Whether this run draws any outline.
pub(crate) fn on() -> bool {
    mode() != Mode::Off
}

/// Whether the red layout boxes (and gpui's hover id over them) are drawn.
/// A release build has no such boxes: gpui compiles them out.
#[cfg_attr(not(debug_assertions), allow(dead_code))]
pub(crate) fn layout() -> bool {
    matches!(mode(), Mode::Layout | Mode::Both)
}

/// Whether the magenta painted boxes are drawn.
pub(crate) fn painted() -> bool {
    matches!(mode(), Mode::Painted | Mode::Both)
}

/// The outline's colour: strong enough to read over both themes' greys, and
/// translucent enough to keep the content under it legible.
#[cfg_attr(not(feature = "outline"), allow(dead_code))]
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