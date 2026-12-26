//! Development outlines for [GPUI](https://crates.io/crates/gpui) applications.
//!
//! Reviewing a screen's structure — what sits where, what is misaligned, which
//! box is a pixel off — is hard when the interface is quiet: a card with no
//! border, a row that is only a layout of pieces, a field that draws nothing
//! until it is focused. This crate draws a 1px outline over what is there, in
//! two complementary halves:
//!
//! - **painted boxes** (magenta): every rect the window drew — a background, a
//!   border — stroked again on top of the content, from gpui's scene of the
//!   frame before. Needs the `painted` feature (gpui's `bench-support`).
//! - **layout boxes** (red): every element's own bounds, stroked under its
//!   background by gpui's `DebugBelow` — so it shows exactly the transparent
//!   containers the first half cannot see. Debug builds only, as gpui compiles
//!   it out otherwise. That flag also makes gpui print the hovered element's id
//!   over it, which comes with the territory.
//!
//! Nothing here changes layout: the overlay is an absolutely positioned canvas
//! drawn last, and with the mode off it is an empty element.
//!
//! # Use
//!
//! ```ignore
//! use gpui_outline::Mode;
//!
//! // Once, where the view is built (a `Context<_>` of any view type):
//! gpui_outline::setup(cx, Mode::from_process_env());
//!
//! // Last child of that view's root, so it paints above everything:
//! div().size_full()
//!     .child(app_content)
//!     .child(gpui_outline::overlay())
//! ```
//!
//! `GPUI_OUTLINE=1` (or `all`) is both halves, `boxes` the painted boxes only
//! — the mode without gpui's hover id over every control — `layout` the red
//! boxes only, and `0` or nothing turns the whole thing off. An application that
//! would rather name the switch itself passes `Mode::from_env("…")` instead.

use gpui::*;

/// What to draw.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    /// Nothing.
    #[default]
    Off,
    /// The boxes that were painted (magenta), from the last frame's scene.
    Painted,
    /// Every element's layout box (red), gpui's `DebugBelow`.
    Layout,
    /// Both.
    Both,
}

/// The variable [`Mode::from_process_env`] reads. An application that wants its
/// own name for the switch calls [`Mode::from_env`] with it.
pub const ENV: &str = "GPUI_OUTLINE";

impl Mode {
    /// This crate's own switch, [`ENV`]: what an application without opinions
    /// about naming uses.
    pub fn from_process_env() -> Mode {
        Mode::from_env(ENV)
    }

    /// The same from a variable of the application's choosing, so the switch can
    /// carry the application's name instead.
    ///
    /// `1` or anything unrecognised is both halves; `boxes` / `painted` the
    /// painted boxes only; `layout` the layout boxes only; `0` or an unset
    /// variable is off.
    pub fn from_env(var: &str) -> Mode {
        match std::env::var(var).unwrap_or_default().as_str() {
            "" | "0" => Mode::Off,
            "boxes" | "painted" => Mode::Painted,
            "layout" => Mode::Layout,
            _ => Mode::Both,
        }
    }

    /// Anything at all.
    pub fn on(self) -> bool {
        self != Mode::Off
    }

    /// The red layout boxes.
    pub fn is_layout(self) -> bool {
        matches!(self, Mode::Layout | Mode::Both)
    }

    /// The magenta painted boxes.
    pub fn is_painted(self) -> bool {
        matches!(self, Mode::Painted | Mode::Both)
    }
}

/// The mode this process was set up with, so that [`overlay`] needs no context
/// of its own. One process, one mode: they are a debugging aid, not a feature
/// of the interface.
static MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn stored() -> Mode {
    match MODE.load(std::sync::atomic::Ordering::Relaxed) {
        1 => Mode::Painted,
        2 => Mode::Layout,
        3 => Mode::Both,
        _ => Mode::Off,
    }
}

/// Whether this build can draw the painted half at all (`painted` feature).
pub const fn painted_built_in() -> bool {
    cfg!(feature = "painted")
}

/// Turns the outlines on for this application, from the view that owns the
/// window (its `Context` is what spawns the redraws the painted half needs).
///
/// Call it once, where the view is constructed: it stores the mode, sets gpui's
/// `DebugBelow` for the layout half, and — with the painted half on — keeps the
/// window redrawing ten times a second, because that half reads the frame
/// before and the outlines would otherwise stay on the screen the view left.
///
/// Returns the mode it applied, so a caller can report it.
pub fn setup<V: 'static>(cx: &mut Context<V>, mode: Mode) -> Mode {
    let code = match mode {
        Mode::Off => 0,
        Mode::Painted => 1,
        Mode::Layout => 2,
        Mode::Both => 3,
    };
    MODE.store(code, std::sync::atomic::Ordering::Relaxed);
    if mode == Mode::Off {
        return mode;
    }

    // The layout half is gpui's own: setting the global strokes every element's
    // bounds (under its background) and, with it, prints the hovered element's
    // id. Release builds have none of that code.
    if mode.is_layout() {
        #[cfg(debug_assertions)]
        cx.set_global(DebugBelow);
    }

    if mode.is_painted() {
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
                "gpui-outline: layout boxes only — build with the `painted` feature to \
                 stroke the painted boxes too"
            );
        }
    }
    mode
}

/// Whether any outline is on.
pub fn on() -> bool {
    stored().on()
}

/// The overlay element: an absolute, full-size canvas that strokes the previous
/// frame's rects, clipped to each rect's own content mask. Put it last among the
/// root view's children so it paints above them; with the mode off it is an
/// empty element that takes no space.
#[cfg(feature = "painted")]
pub fn overlay() -> AnyElement {
    let mode = stored();
    if !mode.is_painted() {
        return div().into_any_element();
    }
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            if !mode.is_painted() {
                return;
            }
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

/// Without the `painted` feature gpui hands out no scene, so there is nothing to
/// stroke.
#[cfg(not(feature = "painted"))]
pub fn overlay() -> AnyElement {
    div().into_any_element()
}

/// The outline's colour: strong enough to read over both themes' greys, and
/// translucent enough to keep the content under it legible.
#[cfg_attr(not(feature = "painted"), allow(dead_code))]
fn ink() -> Hsla {
    rgba(0xff2bd699).into()
}

/// Is this quad one of the outlines drawn last frame?
#[cfg(feature = "painted")]
fn is_ours(quad: &Quad, scale: f32) -> bool {
    let ink = ink();
    let same = |color: Hsla| {
        (color.h - ink.h).abs() < 0.01
            && (color.s - ink.s).abs() < 0.01
            && (color.l - ink.l).abs() < 0.01
    };
    // A stroke is either kept as one bordered quad, or — for a plain 1px
    // border, as ours is — split by gpui into four filled strips.
    let as_border =
        quad.border_widths == Edges::all(ScaledPixels(scale)) && same(quad.border_color);
    let as_strip = quad.border_widths == Edges::default()
        && quad.background.as_solid().is_some_and(same);
    as_border || as_strip
}