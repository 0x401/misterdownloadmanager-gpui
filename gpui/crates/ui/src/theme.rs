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
