//! The application's theme bridge: the shared design tokens live in the
//! `gpui-kit-modern` crate; this module keeps the app-level appearance helpers
//! and the temporary bridge into the remaining `gpui-component` widgets.

use gpui_kit::*;

pub use gpui_kit_modern::layout;
pub use gpui_kit_modern::theme::{Tokens, of};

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
    // Keep the modern kit's global theme and gpui-base projection in step too,
    // so the app's own components and the remaining kit widgets agree.
    gpui_kit_modern::theme::set_mode(cx, dark);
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
