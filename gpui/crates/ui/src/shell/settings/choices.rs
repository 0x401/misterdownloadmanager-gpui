//! The picked-one-of-several controls a settings page draws: segmented
//! choices, folder picks, step buttons, and the proxy and site-rule fields.

use gpui_kit::component::button::Toggle;
use mdm_core::i18n::t as tr;

use super::*;

impl Shell {
    /// The sound-on-finish boolean, as one switch.

    pub(crate) fn row_limit_choice(
        &self,
        _t: &Tokens,
        id: u64,
        bytes: u64,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = self
            .tasks
            .iter()
            .find(|task| task.id == id)
            .map(|task| task.speed_limit)
            .unwrap_or(0);
        let active = current == bytes;
        let label = if bytes == 0 {
            tr("Follow").to_string()
        } else {
            format!("{} MB/s", bytes / 1_000_000)
        };
        Toggle::new(ElementId::Name(format!("row-speed-{id}-{bytes}").into()))
            .label(label)
            .xsmall()
            .checked(active)
            .on_click(cx.listener(move |this, _: &bool, _window, cx| {
                if let Some(at) = this.tasks.iter().position(|task| task.id == id) {
                    this.tasks[at].speed_limit = bytes;
                    this.apply_limit(at, cx);
                }
            }))
            .into_any_element()
    }
}
