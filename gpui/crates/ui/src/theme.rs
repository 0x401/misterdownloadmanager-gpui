//! The interface's design tokens: one semantic name per role, two sets of
//! values, and the bridge that points `gpui_kit`'s component theme at them.
//!
//! The palette is the app's own (Thunder's sampled greys and its one blue);
//! [`apply`] installs its active half in `gpui_kit::component`, whose controls
//! (buttons, fields, checks, switches) paint from that theme. Everything else
//! in the interface paints from [`of`] directly.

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
    /// A sidebar row under the pointer: darkened a step instead of lightened,
    /// so it never turns white on the grey column.
    pub sidebar_hover: Rgba,
    /// Sidebar navigation labels (the active row uses `accent`).
    pub sidebar_fg: Rgba,
    /// Hairlines between regions.
    pub border: Rgba,
    /// The one visible outline: a focused input, a dragged thing.
    pub border_strong: Rgba,
    /// Names, titles and the active tab.
    pub text_primary: Rgba,
    /// Toolbar headings and pill-button labels: a step softer than primary.
    pub text_label: Rgba,
    /// Secondary values: sizes, statuses, hints.
    pub text_secondary: Rgba,
    /// Captions, inactive tabs, column labels and counts.
    pub text_tertiary: Rgba,
    /// The platform accent: selection, progress, primary buttons.
    pub accent: Rgba,
    /// The accent under the pointer: a primary button's hover.
    pub accent_hover: Rgba,
    /// The accent while a primary button is held.
    pub accent_active: Rgba,
    /// The accent at ~12%: a selected row, an active chip.
    pub accent_soft: Rgba,
    /// Text and glyphs drawn on `accent`.
    pub accent_fg: Rgba,
    pub success: Rgba,
    pub success_soft: Rgba,
    pub danger: Rgba,
    pub danger_soft: Rgba,
    /// Informational blue-grey: alerts, info tags and inline hints.
    pub info: Rgba,
    pub info_soft: Rgba,
    /// Warning amber: rating stars, pending states, caution alerts.
    pub warning: Rgba,
    pub warning_soft: Rgba,
    /// A neutral chip, pill button or hovered row.
    pub neutral_soft: Rgba,
    /// The small count chip beside a download tab.
    pub badge_bg: Rgba,
    /// The unfilled part of a progress bar.
    pub track: Rgba,
    /// The dimming layer between the window and a modal surface.
    pub scrim: Rgba,
    /// The unfilled part of a row's segmented progress bar: a translucent
    /// neutral that works on white, hovered and dark rows alike.
    pub progress_track: Rgba,
    /// A filled piece of that bar: the blue-to-cyan sweep.
    pub progress_from: Rgba,
    pub progress_to: Rgba,
    /// The dark bubble a row button's name appears in.
    pub tooltip_bg: Rgba,
    /// Destructive pill actions: the orange-red `#FF7154`, shared by the
    /// toolbar trash artwork and its label. Toolbar
    /// artwork is raster with its colour baked in, so the text token must use
    /// the same value or the icon and label drift apart.
    pub danger_action: Rgba,
    /// A row action button under the pointer, and the hairline between two
    /// action buttons (one grey serves both roles).
    pub row_action_hover: Rgba,
    /// A selected task row: a very light blue wash (#F0F6FF).
    pub row_selected: Rgba,
    /// The filled part of a paused row's progress bar: neutral grey, not the
    /// blue-to-cyan sweep used while a download is moving.
    pub progress_paused: Rgba,
    /// The veil over the main content behind the right-hand properties panel.
    pub panel_scrim: Rgba,
    /// A row in the right-click menu under the pointer (a #F7F7F7 pill).
    pub menu_hover: Rgba,
    /// A disabled row in the right-click menu.
    pub menu_disabled: Rgba,
    /// The 1px outline around floating menus (#EDEDED in light).
    pub menu_border: Rgba,
    /// The new-task card: a very light grey (#FAFAFA) with white fields.
    pub dialog_card: Rgba,
    /// The grey filled controls in the new-task / BT dialogs (#E0E0E0).
    pub dialog_field: Rgba,
    /// The thin field/table outline in those dialogs (#E5E5E5).
    pub dialog_border: Rgba,
    /// The bright dialog blue (#0A81FF): checkboxes and the primary action.
    pub dialog_accent: Rgba,
    /// A disabled primary-action background in the dialogs (#EDEDED).
    pub dialog_disabled_bg: Rgba,
    /// A disabled type checkbox in the BT dialog (#EDEDED).
    pub dialog_disabled_field: Rgba,
    /// The selected row of the save-folder dropdown (#44ACFE).
    pub dialog_select: Rgba,
    /// The confirmation card: the soft grey Cancel pill.
    pub confirm_cancel_bg: Rgba,
    pub confirm_cancel_hover: Rgba,
    pub confirm_cancel_fg: Rgba,
    /// The confirmation card: the pale red destructive pill.
    pub confirm_danger_bg: Rgba,
    pub confirm_danger_hover: Rgba,
    pub confirm_danger_fg: Rgba,
    /// The confirmation card: the slate-grey subtitle under the title.
    pub confirm_subtitle: Rgba,
    /// The toast pill: white card, hairline edge, slate label.
    pub toast_bg: Rgba,
    pub toast_border: Rgba,
    pub toast_fg: Rgba,
    /// The thumb of a switch or a radio indicator's inner dot.
    pub control_thumb: Rgba,
}

/// Light: white canvas, a cool grey sidebar, one blue accent (`#4E9BFF`).
pub fn light() -> Tokens {
    Tokens {
        canvas: rgb(0xffffff),
        surface: rgb(0xffffff),
        surface_sunken: rgb(0xdededf),
        sidebar_hover: rgb(0xd7d7d9),
        sidebar_fg: rgb(0x1a1a1a),
        border: rgb(0xf2f2f2),
        border_strong: rgb(0xc9cbcf),
        text_primary: rgb(0x1a1a1a),
        text_label: rgb(0x515151),
        text_secondary: rgb(0x727272),
        text_tertiary: rgb(0xb4b4b4),
        accent: rgb(0x4e9bff),
        accent_hover: rgb(0x3d8dff),
        accent_active: rgb(0x2c7bef),
        accent_soft: rgb(0xcfd6e3),
        accent_fg: rgb(0xffffff),
        success: rgb(0x21a45d),
        success_soft: rgb(0xe6f6ec),
        danger: rgb(0xf25555),
        danger_soft: rgb(0xfdecec),
        info: rgb(0x3b82f6),
        info_soft: rgb(0xebf2ff),
        warning: rgb(0xe9a028),
        warning_soft: rgb(0xfdf5e4),
        neutral_soft: rgb(0xf5f5f6),
        badge_bg: rgb(0xf5f5f6),
        track: rgb(0xe9eaec),
        scrim: rgba(0x0000004d),
        progress_track: rgba(0x00000008),
        progress_from: rgb(0x72aeff),
        progress_to: rgb(0x4becff),
        tooltip_bg: rgb(0x2b2b2b),
        danger_action: rgb(0xff7154),
        row_action_hover: rgb(0xdededf),
        row_selected: rgb(0xecf3ff),
        progress_paused: rgb(0xb4b4b4),
        panel_scrim: rgba(0x00000029),
        menu_hover: rgb(0xf3f3f3),
        menu_disabled: rgb(0x8b8b8b),
        menu_border: rgb(0xededed),
        dialog_card: rgb(0xfafafa),
        dialog_field: rgb(0xe0e0e0),
        dialog_border: rgb(0xe5e5e5),
        dialog_accent: rgb(0x0a81ff),
        dialog_disabled_bg: rgb(0xededed),
        dialog_disabled_field: rgb(0xededed),
        dialog_select: rgb(0x44acfe),
        confirm_cancel_bg: rgb(0xf6f6f6),
        confirm_cancel_hover: rgb(0xededed),
        confirm_cancel_fg: rgb(0xa1a1a1),
        confirm_danger_bg: rgb(0xfff2ef),
        confirm_danger_hover: rgb(0xffe8e3),
        confirm_danger_fg: rgb(0xf97660),
        confirm_subtitle: rgb(0x5f5f5f),
        toast_bg: rgb(0xffffff),
        toast_border: rgb(0xededed),
        toast_fg: rgb(0x454d59),
        control_thumb: rgb(0xffffff),
    }
}

/// Dark: a near-black content ground (#1A1A1A on
/// screen), a distinctly lighter charcoal sidebar (#555656), and text that is
/// grey rather than pure white (#BBBBBB names, #919191 values, #6E6E6E
/// captions). The tokens are the sRGB inputs that land on those screen values.
pub fn dark() -> Tokens {
    Tokens {
        canvas: rgb(0x141414),
        surface: rgb(0x1a1a1b),
        surface_sunken: rgb(0x434444),
        sidebar_hover: rgb(0x464747),
        sidebar_fg: rgb(0xbec0c0),
        border: rgb(0x262626),
        border_strong: rgb(0x3a3d44),
        text_primary: rgb(0xaeaeae),
        text_label: rgb(0xaeaeae),
        text_secondary: rgb(0x7f7f7f),
        text_tertiary: rgb(0x5d5d5d),
        accent: rgb(0x4e9bff),
        accent_hover: rgb(0x6aacff),
        accent_active: rgb(0x3c87ee),
        accent_soft: rgb(0x434a57),
        accent_fg: rgb(0xffffff),
        success: rgb(0x5bc98a),
        success_soft: rgb(0x1c2c23),
        danger: rgb(0xff7a7a),
        danger_soft: rgb(0x332020),
        info: rgb(0x6aa8ff),
        info_soft: rgb(0x1b2740),
        warning: rgb(0xf3b74f),
        warning_soft: rgb(0x33280f),
        neutral_soft: rgb(0x1a1a1b),
        badge_bg: rgb(0x292929),
        track: rgb(0x282828),
        scrim: rgba(0x00000080),
        progress_track: rgba(0xffffff0a),
        progress_from: rgb(0x72aeff),
        progress_to: rgb(0x4becff),
        tooltip_bg: rgb(0x3a3a3c),
        danger_action: rgb(0xff7154),
        row_action_hover: rgb(0x2e2f30),
        row_selected: rgb(0x242b37),
        progress_paused: rgb(0x5d5d5d),
        panel_scrim: rgba(0x00000073),
        menu_hover: rgb(0x2e2f30),
        menu_disabled: rgb(0x707070),
        menu_border: rgb(0x2f2f30),
        dialog_card: rgb(0x202021),
        dialog_field: rgb(0x2f2f30),
        dialog_border: rgb(0x3a3b3d),
        dialog_accent: rgb(0x0a81ff),
        dialog_disabled_bg: rgb(0x2c2c2d),
        dialog_disabled_field: rgb(0x2c2c2d),
        dialog_select: rgb(0x0a84ff),
        confirm_cancel_bg: rgb(0x2b2b2c),
        confirm_cancel_hover: rgb(0x353537),
        confirm_cancel_fg: rgb(0x9d9d9f),
        confirm_danger_bg: rgb(0x3a2421),
        confirm_danger_hover: rgb(0x472a26),
        confirm_danger_fg: rgb(0xff8d7a),
        confirm_subtitle: rgb(0x9a9a9a),
        toast_bg: rgb(0x262627),
        toast_border: rgb(0x3a3b3d),
        toast_fg: rgb(0xd0d2d6),
        control_thumb: rgb(0xffffff),
    }
}

/// The set in force for `is_dark`.
pub fn of(is_dark: bool) -> Tokens {
    if is_dark { dark() } else { light() }
}

/// Installs the active palette for both the app's own painting and
/// `gpui_kit`'s component theme, which its controls draw from.
pub fn apply(cx: &mut App, dark: bool) {
    use gpui_kit::component::{Theme as KitTheme, ThemeMode as KitMode};

    let t = of(dark);
    // Loading the mode replaces the palette, so the colors go in a second
    // pass; `update` then keeps the component tokens and the base projection
    // in step and refreshes every window.
    KitTheme::change(
        if dark { KitMode::Dark } else { KitMode::Light },
        None,
        cx,
    );
    KitTheme::update(cx, |theme| {
        // The Thunder geometry the app was built on: 6px control corners, no
        // drop shadows and no focus rings (a focused field shows its outline).
        theme.radius = layout::RADIUS_MD;
        theme.radius_lg = layout::RADIUS_XL;
        theme.shadow = false;
        theme.focus_ring = false;

        let mut c = theme.colors;
        c.background = t.surface.into();
        c.foreground = t.text_primary.into();
        c.border = t.border.into();
        c.input = t.border_strong.into();
        c.muted = t.track.into();
        c.muted_foreground = t.text_tertiary.into();
        c.caret = t.text_primary.into();
        c.selection = t.accent_soft.into();
        c.ring = t.accent.into();
        c.link = t.accent.into();
        c.link_hover = t.accent_hover.into();
        c.link_active = t.accent_active.into();
        c.primary = t.accent.into();
        c.primary_hover = t.accent_hover.into();
        c.primary_active = t.accent_active.into();
        c.primary_foreground = t.accent_fg.into();
        c.accent = t.accent.into();
        c.accent_foreground = t.accent_fg.into();
        c.secondary = t.neutral_soft.into();
        c.secondary_hover = t.track.into();
        c.secondary_active = t.row_action_hover.into();
        c.secondary_foreground = t.text_primary.into();
        c.danger = t.danger.into();
        c.danger_hover = t.danger.into();
        c.danger_active = t.danger.into();
        c.danger_foreground = t.accent_fg.into();
        c.success = t.success.into();
        c.warning = t.warning.into();
        c.info = t.info.into();
        c.button = t.surface.into();
        c.button_hover = t.surface_sunken.into();
        c.button_active = t.surface_sunken.into();
        c.button_foreground = t.text_primary.into();
        c.button_primary = t.accent.into();
        c.button_primary_hover = t.accent_hover.into();
        c.button_primary_active = t.accent_active.into();
        c.button_primary_foreground = t.accent_fg.into();
        c.button_danger = t.danger.into();
        c.button_danger_hover = t.danger.into();
        c.button_danger_active = t.danger.into();
        c.button_danger_foreground = t.accent_fg.into();
        c.popover = t.surface.into();
        c.popover_foreground = t.text_primary.into();
        c.overlay = t.scrim.into();
        c.progress_bar = t.track.into();
        c.switch = t.track.into();
        c.switch_thumb = t.control_thumb.into();
        c.scrollbar = t.surface.into();
        c.scrollbar_thumb = t.border_strong.into();
        c.scrollbar_thumb_hover = t.text_tertiary.into();
        c.list = t.surface.into();
        c.list_hover = t.menu_hover.into();
        c.list_active = t.row_selected.into();
        c.list_active_border = t.accent.into();
        c.list_head = t.surface.into();
        c.list_even = t.surface.into();
        c.tab = t.surface.into();
        c.tab_active = t.surface.into();
        c.tab_active_foreground = t.text_primary.into();
        c.tab_foreground = t.text_secondary.into();
        c.tab_bar = t.surface.into();
        c.tab_bar_segmented = t.neutral_soft.into();
        c.title_bar = t.surface.into();
        c.title_bar_border = t.border.into();
        c.group_box = t.surface.into();
        c.group_box_foreground = t.text_primary.into();
        c.skeleton = t.neutral_soft.into();
        theme.colors = c;
    });
}

/// Sizes, radii and motion. Logical pixels throughout.
pub mod layout {
    use gpui_kit::{Pixels, px};

    // These few values stay in pixels by design (§Zoom, audited exceptions):
    // the radii feed gpui-kit's theme, whose radius field is Pixels-only, and
    // the chrome widths are the window's fixed anchors. All spacing, control
    // geometry and icon sizes inside the windows use rems instead.
    /// The full-height sidebar: 240px.
    pub const SIDEBAR_W: Pixels = px(240.);
    /// One navigation row in the sidebar: 216x48 (12px inset each side).
    pub const SIDEBAR_ROW_W: Pixels = px(216.);
    pub const SIDEBAR_ROW_H: Pixels = px(48.);
    /// One task row: 66px.
    pub const TASK_ROW_H: Pixels = px(66.);
    /// Horizontal inset of the content column (tabs, toolbar, list text):
    /// 40px on both sides of the window.
    pub const CONTENT_PAD_X: Pixels = px(40.);
    pub const CONTENT_PAD_R: Pixels = px(40.);
    /// The list's rules and row hover backgrounds are wider than the text
    /// column: they start 17px right of the sidebar and stop 40px short of
    /// the window's right edge.
    pub const LIST_INSET_L: Pixels = px(17.);
    pub const LIST_INSET_R: Pixels = px(40.);
    /// Column-label inset inside the bordered list strip.
    pub const LIST_PAD_L: Pixels = px(23.);
    /// Row content inset inside the bordered list strip (icon starts here).
    pub const LIST_ROW_PAD_L: Pixels = px(24.);
    /// Right padding inside the name cell: truncated file names stop about
    /// 29px before the size column starts.
    pub const LIST_NAME_PAD_R: Pixels = px(28.);
    /// The list's size lane (turns into row action buttons on hover) and the
    /// wider status lane that holds the segmented progress bar.
    pub const SIZE_COL_W: Pixels = px(200.);
    pub const STATUS_COL_W: Pixels = px(335.);
    /// Corner radii of controls, cards and pills.
    pub const RADIUS_SM: Pixels = px(4.);
    pub const RADIUS_MD: Pixels = px(6.);
    pub const RADIUS_XL: Pixels = px(12.);
}

/// Main-sidebar frosted tint (app-specific, not part of the shared palette).
///
/// Painted over the blurred macOS window backdrop. Over a black desktop the
/// light tint resolves to Thunder's sampled #C5C6C7 (197, 198, 199); the dark
/// tint stays near Thunder's charcoal sidebar over a dark desktop.
pub fn sidebar_bg(dark: bool) -> Rgba {
    if dark {
        rgba(0x28292ad8)
    } else {
        rgba(0xe9eaebd8)
    }
}

/// Unselected main-sidebar label and Lucide icon color: #1A1A1A on the light
/// frosted sidebar, #B2B2B3 on the dark one (sampled from Thunder over black).
pub fn sidebar_fg(dark: bool) -> Rgba {
    if dark {
        rgb(0xb2b2b3)
    } else {
        rgb(0x1a1a1a)
    }
}

/// Brand heading in the main sidebar: dark ink in light mode, Thunder's
/// near-white #ECF6FF in dark mode (unselected rows use [`sidebar_fg`]).
pub fn sidebar_brand_fg(dark: bool) -> Rgba {
    if dark {
        rgb(0xecf6ff)
    } else {
        rgb(0x1a1a1a)
    }
}

/// Selected main-sidebar label and Lucide icon color, sampled from Thunder's
/// selected navigation row (#3F85FF in both light and dark skins).
pub fn sidebar_selected_fg() -> Rgba {
    rgb(0x3f85ff)
}

/// Selected main-sidebar row wash: a 10% blue veil over the frosted sidebar.
/// Over the light #C5C6C7 sidebar on a black desktop it resolves to Thunder's
/// sampled #B8BFCD (184, 191, 205).
pub fn sidebar_selected_bg(_dark: bool) -> Rgba {
    rgba(0x4185ff1a)
}

/// The mode forced from outside: `MDM_DARK` set picks dark whatever the system
/// says. The screenshot harness and quick hands-on checks set it. Unset, the
/// program takes the system's look ([`start_dark`]).
pub fn dark_from_env() -> bool {
    std::env::var_os("MDM_DARK").is_some()
}

/// Whether a window's system appearance is a dark one: macOS's `darkAqua` and
/// its vibrant variant. Every other appearance (light, vibrant light) is light.
pub fn appearance_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// The mode the program starts in and whether it is pinned there: the
/// forced one ([`dark_from_env`]), else the person's saved choice from the
/// sidebar's theme button, else the window's system look. The sidebar's
/// button is app-local; its choice is saved in `gpui.json`.
pub fn start_dark(window: &Window, saved: Option<bool>) -> (bool, bool) {
    let forced = dark_from_env();
    let dark = forced || saved.unwrap_or_else(|| appearance_dark(window.appearance()));
    (dark, forced || saved.is_some())
}

/// Thunder settings window background: #F8F8F8 light, a near-black grey dark.
pub fn settings_bg(dark: bool) -> Rgba {
    if dark { rgb(0x1e1e20) } else { rgb(0xf8f8f8) }
}

/// Thunder settings top title + tab bar: #F1F1F2 light, one step above the body dark.
pub fn settings_bar(dark: bool) -> Rgba {
    if dark { rgb(0x262628) } else { rgb(0xf1f1f2) }
}

/// Selected tab wash in the settings tab bar (a soft Thunder blue).
pub fn settings_tab_selected(dark: bool) -> Rgba {
    if dark { rgba(0x0a81ff33) } else { rgba(0x0a81ff1a) }
}

#[cfg(test)]
mod tests {
    // The glob is left out on purpose: `gpui_kit::test` is a module, and a
    // glob makes it the `#[test]` attribute (recursion limit).
    use super::{appearance_dark, of};
    use gpui_kit::WindowAppearance;
    /// #2529: the system's dark mode is `Dark` (or its vibrant variant), and
    /// only those; anything else is the light design.
    #[test]
    fn a_dark_appearance_is_the_systems_dark_mode() {
        assert!(appearance_dark(WindowAppearance::Dark));
        assert!(appearance_dark(WindowAppearance::VibrantDark));
        assert!(!appearance_dark(WindowAppearance::Light));
        assert!(!appearance_dark(WindowAppearance::VibrantLight));
    }

    #[test]
    fn light_and_dark_palettes_are_distinct() {
        let light = of(false);
        let dark = of(true);
        assert_ne!(light.canvas, dark.canvas);
        assert_ne!(light.text_primary, dark.text_primary);
        assert_ne!(light.surface_sunken, dark.surface_sunken);
        assert_ne!(light.confirm_danger_bg, dark.confirm_danger_bg);
    }
}