//! Development outlines for [GPUI](https://crates.io/crates/gpui) applications:
//! a 1px stroke over the boxes a screen is made of, so its structure can be
//! reviewed at a glance instead of element by element.
//!
//! Two layers, drawn together, in one mode:
//!
//! - **every element's box**, from gpui's own `DebugBelow`: the transparent
//!   containers that paint nothing included. gpui draws this one and its colour
//!   is fixed (red); debug builds only.
//! - **every box that was painted**, stroked again above the content from the
//!   last frame's scene, in the colour you choose. Needs the `painted` feature
//!   (gpui's `bench-support`).
//!
//! Nothing here changes layout: the second layer is an absolutely positioned
//! canvas drawn last, and with no colour chosen nothing is drawn at all.
//!
//! # Use
//!
//! ```ignore
//! // Once, where the view is built (a `Context<_>` of any view type):
//! // `Some(colour)` outlines, `None` draws nothing.
//! gpui_outline::setup(cx, gpui_outline::from_env("MYAPP_OUTLINE"));
//!
//! // Last child of that view's root, so the painted layer sits above it:
//! div().size_full()
//!     .child(app_content)
//!     .child(gpui_outline::overlay())
//! ```
//!
//! `MYAPP_OUTLINE=1` outlines in the default magenta, `MYAPP_OUTLINE=#1f8fff`
//! in that colour, and `0` or nothing turns the outlines off.

use gpui::*;
use std::sync::Mutex;

/// The colour the outlines are drawn in when none is chosen: a magenta strong
/// enough to read over light and dark backgrounds, translucent enough to keep
/// what it strokes legible.
pub fn default_color() -> Hsla {
    rgba(0xff2bd699).into()
}

/// The chosen colour, or `None` when the outlines are off. One process, one
/// choice: they are a debugging aid, not a feature of the interface.
static COLOR: Mutex<Option<Hsla>> = Mutex::new(None);

fn chosen() -> Option<Hsla> {
    *COLOR.lock().unwrap()
}

/// Turns the outlines on in `colour`, or off with `None`.
///
/// Call it once, where the view is constructed. On: gpui is told to stroke every
/// element's layout box (`DebugBelow` — debug builds only, its colour is gpui's
/// red, and it prints the hovered element's id as gpui does), and with the
/// `painted` feature the window keeps repainting ten times a second so the
/// coloured layer follows the interface instead of the frame it was left on.
///
/// Returns what it applied, so a caller can report it.
pub fn setup<V: 'static>(cx: &mut Context<V>, colour: Option<Hsla>) -> Option<Hsla> {
    *COLOR.lock().unwrap() = colour;

    // gpui's `remove_global` panics when there is no such global, and "off" is
    // the ordinary launch: ask first.
    #[cfg(debug_assertions)]
    if colour.is_some() {
        cx.set_global(DebugBelow);
    } else if cx.has_global::<DebugBelow>() {
        cx.remove_global::<DebugBelow>();
    }

    if colour.is_none() {
        return None;
    }

    if painted_built_in() {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(100))
                .await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        })
        .detach();
    } else {
        eprintln!(
            "gpui-outline: layout boxes only — build with the `painted` feature to stroke the \
             painted boxes in the chosen colour too"
        );
    }
    colour
}

/// Whether the outlines are on.
pub fn active() -> bool {
    chosen().is_some()
}

/// Whether this build can draw the coloured layer at all (`painted` feature).
pub const fn painted_built_in() -> bool {
    cfg!(feature = "painted")
}

/// The outlines as an application's switch asks for them, so the switch can
/// carry the application's name: unset, empty or `0` is off; `#rrggbb` (the `#`
/// optional) is that colour; anything else — `1` — is [`default_color`].
pub fn from_env(var: &str) -> Option<Hsla> {
    let value = std::env::var(var).unwrap_or_default();
    match value.trim() {
        "" | "0" => None,
        value => Some(parse_hex(value).unwrap_or_else(default_color)),
    }
}

/// `#rrggbb` or `rrggbb`, fully opaque.
fn parse_hex(value: &str) -> Option<Hsla> {
    let digits = value.strip_prefix('#').unwrap_or(value);
    if digits.len() != 6 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let rgb = u32::from_str_radix(digits, 16).ok()?;
    Some(rgba(rgb << 8 | 0xff).into())
}

/// The coloured layer: an absolute, full-size canvas that strokes the previous
/// frame's rects, clipped to each rect's own content mask. Put it last among the
/// root view's children so it paints above them; with the outlines off it is an
/// empty element that takes no space.
#[cfg(feature = "painted")]
pub fn overlay() -> AnyElement {
    if chosen().is_none() {
        return div().into_any_element();
    }
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let Some(colour) = chosen() else {
                return;
            };
            // The scene is in the window's scaled pixels; painting is in its
            // logical ones.
            let scale = window.scale_factor().max(0.5);
            let boxes: Vec<(Bounds<Pixels>, ContentMask<Pixels>)> = window
                .rendered_scene()
                .quads
                .iter()
                // The last frame's own strokes are quads too: stroking them
                // again would add a layer a frame, for ever. One in this colour,
                // no fill and a 1px edge is ours.
                .filter(|quad| !is_ours(quad, colour, scale))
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
                    window.paint_quad(outline(bounds, colour, BorderStyle::default()));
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

/// Without the `painted` feature gpui hands out no scene, so there is nothing to
/// stroke in colour.
#[cfg(not(feature = "painted"))]
pub fn overlay() -> AnyElement {
    div().into_any_element()
}

/// Is this quad one of the outlines drawn last frame?
#[cfg(feature = "painted")]
fn is_ours(quad: &Quad, colour: Hsla, scale: f32) -> bool {
    let same = |other: Hsla| {
        (other.h - colour.h).abs() < 0.01
            && (other.s - colour.s).abs() < 0.01
            && (other.l - colour.l).abs() < 0.01
    };
    // A stroke is either kept as one bordered quad, or — for a plain 1px
    // border, as ours is — split by gpui into four filled strips.
    let as_border =
        quad.border_widths == Edges::all(ScaledPixels(scale)) && same(quad.border_color);
    let as_strip =
        quad.border_widths == Edges::default() && quad.background.as_solid().is_some_and(same);
    as_border || as_strip
}