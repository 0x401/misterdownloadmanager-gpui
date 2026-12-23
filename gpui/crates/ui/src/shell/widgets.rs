//! The few pieces several pages share: a key/value line, a status chip, and
//! the group heading used by the queues page.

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
