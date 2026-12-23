//! The global shortcut that shows or hides the window (Options → General),
//! set with two keys (one modifier and one key, `Cmd+U`, `Alt+Space`) or
//! three (`Cmd+Shift+M`, `Ctrl+Alt+D`).
//!
//! The parsing, the text and the platform key codes live here so both the
//! settings page and the program that registers the shortcut agree on what a
//! saved string means. Registering it is the platform's own (in the desktop
//! crate): this module never touches the system.

use std::sync::atomic::{AtomicBool, Ordering};

/// Whether this system can take a global shortcut. The program that registers
/// it says the same; a page on a system that can't greys its box, as the
/// original greys it on Linux.
pub fn supported() -> bool {
    cfg!(any(target_os = "macos", windows))
}

/// One of the keys a shortcut may end with: its name, the codes each system
/// wants, and the other spellings `parse` reads for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyCode {
    name: &'static str,
    carbon: u32,
    win32: u32,
    aliases: &'static [&'static str],
}

impl KeyCode {
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// Carbon's `kVK_*` virtual key code (`<HIToolbox/Events.h>`).
    pub fn carbon_vk(&self) -> u32 {
        self.carbon
    }

    /// Windows' `VK_*` virtual-key code (`WinUser.h`).
    pub fn win32_vk(&self) -> u32 {
        self.win32
    }

    /// The key `token` names (its own name, an alias, in any case).
    pub fn parse(token: &str) -> Option<&'static KeyCode> {
        let token = token.trim().to_ascii_uppercase();
        KEYS.iter().find(|key| {
            key.name.to_ascii_uppercase() == token
                || key
                    .aliases
                    .iter()
                    .any(|alias| alias.to_ascii_uppercase() == token)
        })
    }

    /// The key a GPUI keystroke names (`a`, `f1`, `space`, `pageup`…), if it is
    /// one a shortcut may use.
    pub fn from_keystroke(name: &str) -> Option<&'static KeyCode> {
        let name = name.trim();
        let one_char = name.chars().count() == 1;
        KEYS.iter().find(|key| {
            if one_char {
                key.name.eq_ignore_ascii_case(name)
            } else {
                key.name.eq_ignore_ascii_case(name)
                    || key
                        .aliases
                        .iter()
                        .any(|alias| alias.eq_ignore_ascii_case(name))
            }
        })
    }
}

/// Every key a shortcut may use, with its codes. The order is the recorder's
/// own; nothing reads it.
pub const KEYS: &[KeyCode] = &[
    key("A", 0x00, 0x41, &[]),
    key("B", 0x0B, 0x42, &[]),
    key("C", 0x08, 0x43, &[]),
    key("D", 0x02, 0x44, &[]),
    key("E", 0x0E, 0x45, &[]),
    key("F", 0x03, 0x46, &[]),
    key("G", 0x05, 0x47, &[]),
    key("H", 0x04, 0x48, &[]),
    key("I", 0x22, 0x49, &[]),
    key("J", 0x26, 0x4A, &[]),
    key("K", 0x28, 0x4B, &[]),
    key("L", 0x25, 0x4C, &[]),
    key("M", 0x2E, 0x4D, &[]),
    key("N", 0x2D, 0x4E, &[]),
    key("O", 0x1F, 0x4F, &[]),
    key("P", 0x23, 0x50, &[]),
    key("Q", 0x0C, 0x51, &[]),
    key("R", 0x0F, 0x52, &[]),
    key("S", 0x01, 0x53, &[]),
    key("T", 0x11, 0x54, &[]),
    key("U", 0x20, 0x55, &[]),
    key("V", 0x09, 0x56, &[]),
    key("W", 0x0D, 0x57, &[]),
    key("X", 0x07, 0x58, &[]),
    key("Y", 0x10, 0x59, &[]),
    key("Z", 0x06, 0x5A, &[]),
    key("0", 0x1D, 0x30, &[]),
    key("1", 0x12, 0x31, &[]),
    key("2", 0x13, 0x32, &[]),
    key("3", 0x14, 0x33, &[]),
    key("4", 0x15, 0x34, &[]),
    key("5", 0x17, 0x35, &[]),
    key("6", 0x16, 0x36, &[]),
    key("7", 0x1A, 0x37, &[]),
    key("8", 0x1C, 0x38, &[]),
    key("9", 0x19, 0x39, &[]),
    key("F1", 0x7A, 0x70, &[]),
    key("F2", 0x78, 0x71, &[]),
    key("F3", 0x63, 0x72, &[]),
    key("F4", 0x76, 0x73, &[]),
    key("F5", 0x60, 0x74, &[]),
    key("F6", 0x61, 0x75, &[]),
    key("F7", 0x62, 0x76, &[]),
    key("F8", 0x64, 0x77, &[]),
    key("F9", 0x65, 0x78, &[]),
    key("F10", 0x6D, 0x79, &[]),
    key("F11", 0x67, 0x7A, &[]),
    key("F12", 0x6F, 0x7B, &[]),
    key("Space", 0x31, 0x20, &[]),
    key("Tab", 0x30, 0x09, &[]),
    key("Enter", 0x24, 0x0D, &["Return"]),
    key("`", 0x32, 0xC0, &["Backquote", "Grave"]),
    key("-", 0x1B, 0xBD, &["Minus"]),
    key("=", 0x18, 0xBB, &["Equals", "Plus"]),
    key("[", 0x21, 0xDB, &["BracketLeft", "OpenBracket"]),
    key("]", 0x1E, 0xDD, &["BracketRight", "CloseBracket"]),
    key("\\", 0x2A, 0xDC, &["Backslash"]),
    key(";", 0x29, 0xBA, &["Semicolon"]),
    key("'", 0x27, 0xDE, &["Quote", "Apostrophe"]),
    key(",", 0x2B, 0xBC, &["Comma"]),
    key(".", 0x2F, 0xBE, &["Period"]),
    key("/", 0x2C, 0xBF, &["Slash"]),
    key("Up", 0x7E, 0x26, &["ArrowUp"]),
    key("Down", 0x7D, 0x28, &["ArrowDown"]),
    key("Left", 0x7B, 0x25, &["ArrowLeft"]),
    key("Right", 0x7C, 0x27, &["ArrowRight"]),
    key("Home", 0x73, 0x24, &[]),
    key("End", 0x77, 0x23, &[]),
    key("PageUp", 0x74, 0x21, &["PgUp"]),
    key("PageDown", 0x79, 0x22, &["PgDn"]),
];

const fn key(
    name: &'static str,
    carbon: u32,
    win32: u32,
    aliases: &'static [&'static str],
) -> KeyCode {
    KeyCode {
        name,
        carbon,
        win32,
        aliases,
    }
}

/// A global key combination: its modifiers and its main key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool,
    pub key: &'static KeyCode,
}

impl Shortcut {
    /// How many modifiers it holds: 1 is a two-key combination, 2 a three-key.
    pub fn modifier_count(self) -> usize {
        usize::from(self.ctrl)
            + usize::from(self.alt)
            + usize::from(self.shift)
            + usize::from(self.cmd)
    }

    /// Whether it may be taken system-wide: never `Shift` alone (it would
    /// swallow shifted keys everywhere), and never the everyday one-modifier
    /// editing shortcuts of `A`, `C`, `V`, `X` and `Z`.
    pub fn is_allowed(self) -> bool {
        if !(self.ctrl || self.alt || self.cmd) {
            return false;
        }
        let one_modifier_edit = !self.alt && !self.shift && (self.ctrl != self.cmd);
        !(one_modifier_edit && matches!(self.key.name, "A" | "C" | "V" | "X" | "Z"))
    }

    /// A saved combination such as `Cmd+U`, `Cmd+Shift+M` or `Alt+Space`.
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let (mut ctrl, mut alt, mut shift, mut cmd) = (false, false, false, false);
        let mut main = None;
        for part in trimmed.split('+').map(str::trim).filter(|s| !s.is_empty()) {
            match part.to_ascii_uppercase().as_str() {
                "CTRL" | "CONTROL" | "⌃" => ctrl = true,
                "ALT" | "OPTION" | "OPT" | "⌥" => alt = true,
                "SHIFT" | "⇧" => shift = true,
                "CMD" | "COMMAND" | "SUPER" | "WIN" | "META" | "⌘" => cmd = true,
                _ => {
                    if main.is_some() {
                        return None;
                    }
                    main = Some(KeyCode::parse(part)?);
                }
            }
        }
        let shortcut = Shortcut {
            ctrl,
            alt,
            shift,
            cmd,
            key: main?,
        };
        shortcut.is_allowed().then_some(shortcut)
    }

    /// The string the settings keep: `Ctrl`, `Alt`, `Shift`, `Cmd` and the key,
    /// in that order.
    pub fn canonical(self) -> String {
        let mut parts = Vec::with_capacity(5);
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.cmd {
            parts.push("Cmd");
        }
        parts.push(self.key.name);
        parts.join("+")
    }

    /// The text in the settings' box: the modifiers by the names the system
    /// shows (`Cmd` and `Option` on a Mac, `Super` elsewhere).
    pub fn display(self) -> String {
        let mut parts = Vec::with_capacity(5);
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push(if cfg!(target_os = "macos") {
                "Option"
            } else {
                "Alt"
            });
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.cmd {
            parts.push(if cfg!(target_os = "macos") {
                "Cmd"
            } else {
                "Super"
            });
        }
        parts.push(self.key.name);
        parts.join("+")
    }

    /// Carbon's modifier mask (`cmdKey`, `shiftKey`, `optionKey`,
    /// `controlKey`).
    pub fn carbon_modifiers(self) -> u32 {
        const CMD_KEY: u32 = 1 << 8;
        const SHIFT_KEY: u32 = 1 << 9;
        const OPTION_KEY: u32 = 1 << 11;
        const CONTROL_KEY: u32 = 1 << 12;
        let mut mask = 0;
        if self.cmd {
            mask |= CMD_KEY;
        }
        if self.shift {
            mask |= SHIFT_KEY;
        }
        if self.alt {
            mask |= OPTION_KEY;
        }
        if self.ctrl {
            mask |= CONTROL_KEY;
        }
        mask
    }

    /// Windows' `MOD_*` mask, with `MOD_NOREPEAT` (one press, one toggle).
    pub fn win32_modifiers(self) -> u32 {
        const MOD_ALT: u32 = 0x0001;
        const MOD_CONTROL: u32 = 0x0002;
        const MOD_SHIFT: u32 = 0x0004;
        const MOD_WIN: u32 = 0x0008;
        const MOD_NOREPEAT: u32 = 0x4000;
        let mut mask = MOD_NOREPEAT;
        if self.alt {
            mask |= MOD_ALT;
        }
        if self.ctrl {
            mask |= MOD_CONTROL;
        }
        if self.shift {
            mask |= MOD_SHIFT;
        }
        if self.cmd {
            mask |= MOD_WIN;
        }
        mask
    }
}

/// The combination the recorder shows while the modifiers are held, before a
/// main key is pressed (`Cmd+Shift+...`), None when none is held.
pub fn pending_preview(ctrl: bool, alt: bool, shift: bool, cmd: bool) -> Option<String> {
    if !(ctrl || alt || shift || cmd) {
        return None;
    }
    let mut parts = Vec::with_capacity(4);
    if ctrl {
        parts.push("Ctrl");
    }
    if alt {
        parts.push(if cfg!(target_os = "macos") {
            "Option"
        } else {
            "Alt"
        });
    }
    if shift {
        parts.push("Shift");
    }
    if cmd {
        parts.push(if cfg!(target_os = "macos") {
            "Cmd"
        } else {
            "Super"
        });
    }
    Some(format!("{}+...", parts.join("+")))
}

/// Why the last registration failed, when it did: another program already
/// holds the combination. Written by the program that registers the shortcut,
/// read by the settings page that shows it.
static TAKEN: AtomicBool = AtomicBool::new(false);

/// Records that the combination could not be registered: another program has
/// it.
pub fn set_taken(taken: bool) {
    TAKEN.store(taken, Ordering::SeqCst);
}

/// Whether the saved combination could not be registered because another
/// program holds it.
pub fn taken() -> bool {
    TAKEN.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::{Shortcut, pending_preview};

    /// A two-key and a three-key combination both parse, and say themselves
    /// back the same way.
    #[test]
    fn shortcuts_parse_and_say_themselves_back() {
        let two = Shortcut::parse("Cmd+U").expect("a two-key combination");
        assert_eq!(two.modifier_count(), 1);
        assert_eq!(two.canonical(), "Cmd+U");
        assert_eq!(two.key.carbon_vk(), 0x20, "U");
        assert_eq!(two.carbon_modifiers(), 1 << 8, "cmdKey");

        let three = Shortcut::parse("cmd + shift + m");
        assert_eq!(
            three.map(Shortcut::canonical).as_deref(),
            Some("Shift+Cmd+M")
        );

        // Its own text parses back: a saved shortcut never drifts.
        let saved = Shortcut::parse("Alt+Space").expect("alt and space");
        assert_eq!(Shortcut::parse(&saved.display()), Some(saved));
    }

    /// What a global shortcut may not be: no real modifier, or an everyday
    /// editing key.
    #[test]
    fn unsafe_combinations_are_refused() {
        for refused in ["U", "Shift+U", "Cmd+A", "Ctrl+C", "Cmd+V", "Cmd+X", "Cmd+Z"] {
            assert_eq!(Shortcut::parse(refused), None, "{refused}");
        }
        assert!(
            Shortcut::parse("Cmd+Shift+A").is_some(),
            "shift makes it safe"
        );
        assert!(Shortcut::parse("Ctrl+Alt+D").is_some());
    }

    /// The recorder's live text names the modifiers held, then `...`.
    #[test]
    fn held_modifiers_read_as_a_prefix() {
        assert_eq!(pending_preview(false, false, false, false), None);
        assert!(pending_preview(true, false, true, false).is_some_and(|s| s.ends_with("...")));
    }
}
