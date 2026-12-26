//! The few pieces several pages share: a key/value line, a status chip, the
//! group heading used by the queues page, and the shortcut box's key taking.

use mdm_core::Status;
use mdm_core::i18n::t as tr;

use crate::theme::Tokens;

use super::*;

pub(crate) fn status_look(t: &Tokens, status: Status) -> (&'static str, Rgba, Rgba) {
    match status {
        Status::Running => (tr("Downloading"), t.accent_soft, t.accent),
        Status::Connecting => (tr("Connecting..."), t.accent_soft, t.accent),
        Status::Done => (tr("Finished"), t.success_soft, t.success),
        Status::Queued => (tr("Queued"), t.neutral_soft, t.text_secondary),
        Status::Paused => (tr("Paused"), t.neutral_soft, t.text_secondary),
        Status::Failed => (tr("Error"), t.danger_soft, t.danger),
    }
}

/// What the shortcut box does with the next key it sees while it records.
pub(crate) enum HotkeyRecording {
    /// Not a shortcut: the box keeps waiting.
    Keep,
    /// Escape: the recording stops, the old shortcut stays.
    Cancel,
    /// Backspace or Delete: the shortcut is cleared.
    Clear,
    /// A combination worth keeping, already in its canonical spelling.
    Set(String),
}

/// The one reading of a key while the shortcut box records: a bare Escape
/// cancels, a bare Backspace clears, any other bare key is ignored, and a
/// combination becomes the shortcut when it is allowed.
pub(crate) fn recorded_shortcut(event: &KeyDownEvent) -> HotkeyRecording {
    let keys = &event.keystroke;
    let ctrl = keys.modifiers.control;
    let alt = keys.modifiers.alt;
    let shift = keys.modifiers.shift;
    let cmd = keys.modifiers.platform;
    let key = keys.key.as_str();
    if !(ctrl || alt || shift || cmd) {
        return match key {
            "escape" => HotkeyRecording::Cancel,
            "backspace" | "delete" => HotkeyRecording::Clear,
            _ => HotkeyRecording::Keep,
        };
    }
    let Some(code) = mdm_core::hotkey::KeyCode::from_keystroke(key) else {
        return HotkeyRecording::Keep;
    };
    let shortcut = mdm_core::hotkey::Shortcut {
        ctrl,
        alt,
        shift,
        cmd,
        key: code,
    };
    if shortcut.is_allowed() {
        HotkeyRecording::Set(shortcut.canonical())
    } else {
        HotkeyRecording::Keep
    }
}
