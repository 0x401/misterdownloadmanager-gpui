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
    /// A sidebar row under the pointer: Thunder darkens it a step instead of
    /// lightening it, so it never turns white on the grey column.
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
    /// A filled piece of that bar: Thunder's blue-to-cyan sweep.
    pub progress_from: Rgba,
    pub progress_to: Rgba,
    /// The dark bubble a row button's name appears in.
    pub tooltip_bg: Rgba,
    /// Destructive pill actions (清空回收站): Thunder's orange-red.
    pub danger_action: Rgba,
    /// A row action button under the pointer, and the hairline between two
    /// action buttons (Thunder uses the same grey for both).
    pub row_action_hover: Rgba,
    /// A selected task row: Thunder's very light blue wash (#F0F6FF).
    pub row_selected: Rgba,
    /// The filled part of a paused row's progress bar: neutral grey, not the
    /// blue-to-cyan sweep used while a download is moving.
    pub progress_paused: Rgba,
    /// The veil over the main content behind the right-hand properties panel.
    pub panel_scrim: Rgba,
    /// A row in the right-click menu under the pointer (Thunder's #F7F7F7 pill).
    pub menu_hover: Rgba,
    /// A disabled row in the right-click menu.
    pub menu_disabled: Rgba,
    /// The 1px outline around floating menus (Thunder's #EDEDED light card edge).
    pub menu_border: Rgba,
    /// Thunder's 新建任务 card: a very light grey (#FAFAFA) with white fields.
    pub dialog_card: Rgba,
    /// The grey filled controls in the new-task / BT dialogs (#E0E0E0).
    pub dialog_field: Rgba,
    /// The thin field/table outline in those dialogs (#E5E5E5).
    pub dialog_border: Rgba,
    /// Thunder's bright dialog blue (#0A81FF): checkboxes and 立即下载.
    pub dialog_accent: Rgba,
    /// A disabled 立即下载 button background in the dialogs (#EDEDED).
    pub dialog_disabled_bg: Rgba,
    /// A disabled type checkbox in the BT dialog (#EDEDED).
    pub dialog_disabled_field: Rgba,
    /// The selected row of the save-folder dropdown (macOS/Thunder #44ACFE).
    pub dialog_select: Rgba,
    /// Thunder confirmation card: the soft grey Cancel pill.
    pub confirm_cancel_bg: Rgba,
    pub confirm_cancel_hover: Rgba,
    pub confirm_cancel_fg: Rgba,
    /// Thunder confirmation card: the pale red destructive pill.
    pub confirm_danger_bg: Rgba,
    pub confirm_danger_hover: Rgba,
    pub confirm_danger_fg: Rgba,
    /// Thunder confirmation card: the slate-grey subtitle under the title.
    pub confirm_subtitle: Rgba,
    /// Thunder toast pill: white card, hairline edge, slate label.
    pub toast_bg: Rgba,
    pub toast_border: Rgba,
    pub toast_fg: Rgba,
}

/// Light: Thunder's palette — white canvas, a cool grey sidebar, one blue
/// accent (`#4E9BFF`, taken from the reference screenshots).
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
        neutral_soft: rgb(0xf5f5f6),
        badge_bg: rgb(0xf5f5f6),
        track: rgb(0xe9eaec),
        scrim: rgba(0x0000004d),
        progress_track: rgba(0x00000008),
        progress_from: rgb(0x72aeff),
        progress_to: rgb(0x4becff),
        tooltip_bg: rgb(0x2b2b2b),
        danger_action: rgb(0xff7a58),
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
    }
}

/// Dark: Thunder's dark skin — a near-black content ground (#1A1A1A on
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
        neutral_soft: rgb(0x1a1a1b),
        badge_bg: rgb(0x292929),
        track: rgb(0x282828),
        scrim: rgba(0x00000080),
        progress_track: rgba(0xffffff0a),
        progress_from: rgb(0x72aeff),
        progress_to: rgb(0x4becff),
        tooltip_bg: rgb(0x3a3a3c),
        danger_action: rgb(0xff8a6a),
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
    }
}

/// The set in force for `is_dark`.
pub fn of(is_dark: bool) -> Tokens {
    if is_dark {
        dark()
    } else {
        light()
    }
}

/// Sizes, radii and motion. Logical pixels throughout.
pub mod layout {
    use gpui_kit::{px, Pixels};

    // These few values stay in pixels by design (§Zoom, audited exceptions):
    // the radii feed gpui-kit's theme, whose radius field is Pixels-only, and
    // the chrome widths are the window's fixed anchors. All spacing, control
    // geometry and icon sizes inside the windows use rems instead.
    /// The full-height sidebar: 240px, Thunder's measured width.
    pub const SIDEBAR_W: Pixels = px(240.);
    /// One navigation row in the sidebar: 216x48 (12px inset each side).
    pub const SIDEBAR_ROW_W: Pixels = px(216.);
    pub const SIDEBAR_ROW_H: Pixels = px(48.);
    /// One download row: 66px, the height Thunder gives its task rows.
    pub const TASK_ROW_H: Pixels = px(66.);
    /// Horizontal inset of the content column (tabs, toolbar, list text),
    /// Thunder's measured 40px on both sides of the window.
    pub const CONTENT_PAD_X: Pixels = px(40.);
    pub const CONTENT_PAD_R: Pixels = px(40.);
    /// The list's rules and row hover backgrounds are wider than the text
    /// column: they start 17px right of the sidebar and stop 40px short of
    /// the window's right edge (measured on Thunder).
    pub const LIST_INSET_L: Pixels = px(17.);
    pub const LIST_INSET_R: Pixels = px(40.);
    /// Column-label inset inside the bordered list strip.
    pub const LIST_PAD_L: Pixels = px(23.);
    /// Row content inset inside the bordered list strip (icon starts here).
    pub const LIST_ROW_PAD_L: Pixels = px(24.);
    /// Right padding inside the name cell: Thunder's truncated file names stop
    /// about 29px before the size column starts.
    pub const LIST_NAME_PAD_R: Pixels = px(28.);
    /// The list's size lane (turns into row action buttons on hover) and the
    /// wider status lane that holds the segmented progress bar.
    pub const SIZE_COL_W: Pixels = px(200.);
    pub const STATUS_COL_W: Pixels = px(335.);
    /// The settings section column, beside the sidebar (PLAN.md §2.2).

    pub const RADIUS_SM: Pixels = px(4.);
    pub const RADIUS_MD: Pixels = px(6.);
    pub const RADIUS_XL: Pixels = px(12.);
}

/// Points gpui-kit's own component theme at this design, so a menu, a dialog,
/// an input or the table paints with the same palette as the rest of the
/// window instead of the component library's own greys.
///
/// `Theme::update` is the write path that keeps `colors`, its renderable
/// `tokens` and the base projection in step; it also refreshes every window,
/// which is why this runs when the mode changes rather than on every frame.
pub fn apply(cx: &mut App, dark: bool) {
    use gpui_kit::component::{Theme, ThemeMode};

    let t = of(dark);
    let wanted = if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    if Theme::global(cx).mode != wanted {
        // Loading a mode replaces the colours, so the palette goes in after it.
        Theme::update(cx, |theme| theme.mode = wanted);
    }
    Theme::update(cx, |theme| {
        theme.radius = layout::RADIUS_MD;
        let c = &mut theme.colors;
        c.background = t.canvas.into();
        c.foreground = t.text_primary.into();
        c.border = t.border.into();
        c.input = t.border.into();
        c.ring = t.accent.into();
        c.muted = t.neutral_soft.into();
        c.muted_foreground = t.text_secondary.into();
        c.popover = t.surface.into();
        c.popover_foreground = t.text_primary.into();

        c.primary = t.accent.into();
        c.primary_hover = t.accent_hover.into();
        c.primary_active = t.accent_active.into();
        c.primary_foreground = t.accent_fg.into();
        c.accent = t.accent.into();
        c.accent_foreground = t.accent_fg.into();

        c.danger = t.danger.into();
        c.danger_foreground = t.accent_fg.into();
        c.success = t.success.into();
        c.success_foreground = t.accent_fg.into();

        c.button = t.surface.into();
        c.button_hover = t.surface_sunken.into();
        c.button_active = t.surface_sunken.into();
        c.button_foreground = t.text_primary.into();
        c.button_primary = t.accent.into();
        c.button_primary_hover = t.accent_hover.into();
        c.button_primary_active = t.accent_active.into();
        c.button_primary_foreground = t.accent_fg.into();
        c.button_secondary = t.surface_sunken.into();
        c.button_secondary_hover = t.neutral_soft.into();
        c.button_secondary_active = t.neutral_soft.into();
        c.button_secondary_foreground = t.text_primary.into();
        c.button_danger = t.danger.into();
        c.button_danger_hover = t.danger.into();
        c.button_danger_active = t.danger.into();
        c.button_danger_foreground = t.accent_fg.into();

        c.sidebar = t.surface_sunken.into();
        c.sidebar_foreground = t.text_secondary.into();
        c.sidebar_border = t.border.into();
        c.sidebar_accent = t.accent_soft.into();
        c.sidebar_accent_foreground = t.accent.into();
        c.title_bar = t.canvas.into();
        c.title_bar_border = t.border.into();
        c.status_bar = t.surface_sunken.into();
        c.status_bar_border = t.border.into();

        c.table = t.surface.into();
        c.table_even = t.surface.into();
        c.table_head = t.surface_sunken.into();
        c.table_head_foreground = t.text_tertiary.into();
        c.table_row_border = t.border.into();
        c.table_hover = t.neutral_soft.into();
        c.table_active = t.accent_soft.into();
        c.table_active_border = t.accent.into();
        c.list = t.surface.into();
        c.list_even = t.surface.into();
        c.list_head = t.surface_sunken.into();
        c.list_hover = t.neutral_soft.into();
        c.list_active = t.accent_soft.into();
        c.list_active_border = t.accent.into();
        c.list_highlight_foreground = t.text_primary.into();

        c.tab = t.canvas.into();
        c.tab_bar = t.surface_sunken.into();
        c.tab_active = t.surface.into();
        c.tab_active_foreground = t.text_primary.into();
        c.tab_foreground = t.text_secondary.into();
        c.tab_bar_segmented = t.surface_sunken.into();

        c.selection = t.accent_soft.into();
        c.progress_bar = t.accent.into();
        c.skeleton = t.neutral_soft.into();
        c.group_box = t.surface.into();
        c.group_box_foreground = t.text_primary.into();
        c.description_list_label = t.surface_sunken.into();
        c.description_list_label_foreground = t.text_secondary.into();
        c.scrollbar_thumb = t.border_strong.into();
        c.scrollbar_thumb_hover = t.text_tertiary.into();
    });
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

/// The mode the program starts in: the forced one ([`dark_from_env`]), else
/// the system's look as the window reports it.
///
/// Upstream follows the system's Dark Mode and so does this build (#2529): the
/// window opens in the system's mode and stays with it while it runs, until
/// the title bar's toggle picks one (see `shell`'s appearance observer).
pub fn start_dark(window: &Window) -> bool {
    dark_from_env() || appearance_dark(window.appearance())
}

#[cfg(test)]
mod tests {
    // The glob is left out on purpose: `gpui_kit::test` is a module, and a
    // glob makes it the `#[test]` attribute (recursion limit).
    use super::appearance_dark;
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
}
