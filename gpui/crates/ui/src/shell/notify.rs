//! Transient notices. The old notification cards are drawn as Thunder's
//! top-centre toast pill, so every message in the window looks the same.

use gpui_kit::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoticeKind {
    Info,
    Warning,
    Error,
}

#[derive(Clone)]
pub(crate) struct Notification {
    pub(crate) kind: NoticeKind,
    pub(crate) text: String,
    pub(crate) title: Option<String>,
}

impl Notification {
    fn new(kind: NoticeKind, text: impl Into<String>) -> Self {
        Self { kind, text: text.into(), title: None }
    }
    pub(crate) fn info(text: impl Into<String>) -> Self { Self::new(NoticeKind::Info, text) }
    pub(crate) fn warning(text: impl Into<String>) -> Self { Self::new(NoticeKind::Warning, text) }
    pub(crate) fn error(text: impl Into<String>) -> Self { Self::new(NoticeKind::Error, text) }
    pub(crate) fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }
}

impl super::Shell {
    pub(crate) fn show_notification(
        &mut self,
        note: Notification,
        cx: &mut Context<Self>,
    ) {
        let text = match note.title {
            Some(title) if !title.is_empty() => format!("{title} · {}", note.text),
            _ => note.text,
        };
        let kind = match note.kind {
            NoticeKind::Info => super::ToastKind::Success,
            NoticeKind::Warning | NoticeKind::Error => super::ToastKind::Failure,
        };
        self.show_toast(text, kind, cx);
    }
}
