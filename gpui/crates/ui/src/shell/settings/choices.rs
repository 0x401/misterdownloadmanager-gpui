//! The picked-one-of-several controls a settings page draws: segmented
//! choices, folder picks, step buttons, and the proxy and site-rule fields.

use gpui_kit_modern::components::switch::Switch;
use gpui_kit_modern::components::toggle::Toggle;
use mdm_core::i18n::t as tr;

use super::*;

impl Shell {
    /// The sound-on-finish boolean, as one switch.

    /// A boolean setting shown as one `Switch`, replacing the old On/Off
    /// button pair. `label` names the setting, so the control has an
    /// accessible name even when it sits beside an existing caption.
    /// A switch whose meaning comes from the row's caption, not its own text.
    /// The caption is announced through `accessibility_label` instead of being
    /// painted twice; the checked state itself stays visible on the track.
    pub(crate) fn bool_switch_named(
        &self,
        id: impl Into<ElementId>,
        name: &str,
        checked: bool,
        cx: &mut Context<Self>,
        set: impl Fn(&mut Self, bool) + 'static,
    ) -> AnyElement {
        Switch::new(id)
            .accessibility_label(name.to_owned())
            .checked(checked)
            .on_change(cx.listener(move |this, on: &bool, _, cx| {
                set(this, *on);
                this.persist_settings();
                cx.notify();
            }))
            .into_any_element()
    }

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
            .selected(active)
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                if let Some(at) = this.tasks.iter().position(|task| task.id == id) {
                    this.tasks[at].speed_limit = bytes;
                    this.apply_limit(at, cx);
                }
            }))
            .into_any_element()
    }
}
