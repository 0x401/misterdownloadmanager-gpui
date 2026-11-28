//! The design tokens: one semantic name per role, two sets of values.
//!
//! Mister Download Manager's own palette, designed from scratch (PLAN.md §2.4).
//! There are exactly two modes — light and dark — and no theme files, no
//! per-role overrides, no importers. A view asks [`of`] for the active set and
//! paints from it; nothing else in the code base should name a colour.

use gpui_kit::*;

/// The colours a view may use. Sizes, radii and motion live in [`layout`].
#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    /// The window's own background.
    pub canvas: Rgba,
    /// A raised surface: rows, cards, the settings content area.
    pub surface: Rgba,
    /// A recessed surface: the sidebar, the settings section column.
    pub surface_sunken: Rgba,
    /// Hairlines between regions.
    pub border: Rgba,
    /// The one visible outline: a focused input, a dragged thing.
    pub border_strong: Rgba,
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub text_tertiary: Rgba,
    /// The platform accent: selection, progress, primary buttons.
    pub accent: Rgba,
    /// The accent at ~12%: a selected row, an active chip.
    pub accent_soft: Rgba,
    /// Text and glyphs drawn on `accent`.
    pub accent_fg: Rgba,
    pub success: Rgba,
    pub success_soft: Rgba,
    pub danger: Rgba,
    pub danger_soft: Rgba,
    /// A neutral chip: waiting, paused.
    pub neutral_soft: Rgba,
    /// The unfilled part of a progress bar.
    pub track: Rgba,
}

/// Light: white paper, cool grey structure, one blue accent.
pub fn light() -> Tokens {
    Tokens {
        canvas: rgb(0xffffff),
        surface: rgb(0xffffff),
        surface_sunken: rgb(0xf5f6f8),
        border: rgb(0xe3e5e9),
        border_strong: rgb(0xb9bec7),
        text_primary: rgb(0x16181d),
        text_secondary: rgb(0x5b6270),
        text_tertiary: rgb(0x8a909c),
        accent: rgb(0x185fa5),
        accent_soft: rgb(0xe6f1fb),
        accent_fg: rgb(0xffffff),
        success: rgb(0x3b6d11),
        success_soft: rgb(0xeaf3de),
        danger: rgb(0xa32d2d),
        danger_soft: rgb(0xfcebeb),
        neutral_soft: rgb(0xf0f2f5),
        track: rgb(0xe8eaee),
    }
}

/// Dark: near-black paper, borders carried by lightness steps, the accent
/// lifted so it still reads on a dark ground.
pub fn dark() -> Tokens {
    Tokens {
        canvas: rgb(0x17191e),
        surface: rgb(0x1b1e24),
        surface_sunken: rgb(0x14161a),
        border: rgb(0x2a2e36),
        border_strong: rgb(0x3d434e),
        text_primary: rgb(0xeceef2),
        text_secondary: rgb(0xa2a9b6),
        text_tertiary: rgb(0x6f7683),
        accent: rgb(0x4c8dff),
        accent_soft: rgb(0x1b2a44),
        accent_fg: rgb(0xffffff),
        success: rgb(0x6ec177),
        success_soft: rgb(0x1d2b1f),
        danger: rgb(0xf08080),
        danger_soft: rgb(0x2e1c1c),
        neutral_soft: rgb(0x252931),
        track: rgb(0x2a2e36),
    }
}

/// The set in force for `is_dark`.
pub fn of(is_dark: bool) -> Tokens {
    if is_dark { dark() } else { light() }
}

/// Sizes, radii and motion. Logical pixels throughout.
pub mod layout {
    use gpui_kit::{Pixels, px};

    /// The unified title bar: traffic lights, search, speed, New.
    pub const TITLE_H: Pixels = px(56.);
    pub const SIDEBAR_W: Pixels = px(196.);
    /// The settings section column, beside the sidebar (PLAN.md §2.2).

    pub const RADIUS_SM: Pixels = px(4.);
    pub const RADIUS_MD: Pixels = px(6.);
    pub const RADIUS_XL: Pixels = px(12.);
}

/// Points gpui-kit's table colours at this design's tokens, so its row
/// separators, header band and header text read like the rest of the window
/// instead of the component's own greys.
pub fn dress_table(cx: &mut App, t: &Tokens) {
    let theme = gpui_kit::component::Theme::global_mut(cx);
    theme.colors.table_row_border = t.border.into();
    theme.colors.table_head = t.surface_sunken.into();
    theme.colors.table_head_foreground = t.text_tertiary.into();
    theme.colors.table_even = t.surface.into();
    theme.colors.border = t.border.into();
}
