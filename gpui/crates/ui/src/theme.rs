//! The application's theme bridge: the shared design tokens live in the
//! `gpui-kit-modern` crate; this module keeps the app-level appearance helpers
//! and the active theme installation.

use gpui_kit::*;

pub use gpui_kit_modern::layout;
pub use gpui_kit_modern::theme::{Tokens, of};

/// Installs the active design tokens for both the modern kit and the
/// `gpui-base` controls it projects into.
pub fn apply(cx: &mut App, dark: bool) {
    gpui_kit_modern::theme::set_mode(cx, dark);
}

/// Main-sidebar frosted tint (app-specific, not part of `gpui-kit-modern`).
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
