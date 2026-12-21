//! The simplified `Route::Queues` and `Route::Scheduler` pages.
//!
//! Both routes stay first-class so the richer queue manager and scheduler can
//! grow back here later; today each renders the one control the simplified
//! product keeps. The sidebar stays hidden until those fuller features return.

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit_modern::components::button::Button;
use mdm_core::i18n::t as tr;

use crate::theme::{Tokens, layout};

use super::*;

impl Shell {
    fn route_page_header(t: &Tokens, title: &'static str) -> AnyElement {
        h_flex()
            .h(rems(2.75))
            .px_4()
            .items_center()
            .border_b_1()
            .border_color(t.border)
            .child(div().font_semibold().child(title))
            .into_any_element()
    }

    /// `Route::Queues`: the single concurrency setting that the simplified
    /// queue is made of, sharing its control with Settings → Downloads.
    pub(crate) fn queue_page(
        &self,
        t: &Tokens,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = *t;
        let value = self.settings.active() as u32;
        let min = mdm_core::settings::MIN_ACTIVE;
        let max = mdm_core::settings::MAX_ACTIVE;
        let minus_shell = cx.entity();
        let plus_shell = cx.entity();
        let stepper = h_flex()
            .gap(px(6.))
            .items_center()
            .child(
                Button::new("queue-max-minus")
                    .label("−")
                    .small()
                    .ghost()
                    .disabled(value <= min)
                    .accessibility_label(tr("Decrease"))
                    .on_click(move |_, _, cx| {
                        minus_shell.update(cx, |shell, cx| {
                            shell.set_max_active(value.saturating_sub(1), cx);
                        });
                    }),
            )
            .child(
                div()
                    .w(px(44.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(t.dialog_border)
                    .bg(t.surface)
                    .font_semibold()
                    .child(value.to_string()),
            )
            .child(
                Button::new("queue-max-plus")
                    .label("＋")
                    .small()
                    .ghost()
                    .disabled(value >= max)
                    .accessibility_label(tr("Increase"))
                    .on_click(move |_, _, cx| {
                        plus_shell.update(cx, |shell, cx| {
                            shell.set_max_active(value.saturating_add(1), cx);
                        });
                    }),
            );
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(t.canvas)
            .child(Self::route_page_header(&t, tr("Queue")))
            .child(v_flex().p_6().child(
                v_flex()
                    .w_full()
                    .max_w(px(560.))
                    .p_4()
                    .rounded(layout::RADIUS_XL)
                    .border_1()
                    .border_color(t.border)
                    .bg(t.surface)
                    .child(
                        h_flex()
                            .gap_4()
                            .items_center()
                            .justify_between()
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap_1()
                                    .child(
                                        div()
                                            .font_semibold()
                                            .child(tr("Maximum number of simultaneous downloads")),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(t.text_tertiary)
                                            .child(tr(
                                                "Unfinished downloads start in the order they were added.",
                                            )),
                                    ),
                            )
                            .child(stepper),
                    ),
            ))
    }

    /// `Route::Scheduler`: the same single HH:MM deadline and countdown the
    /// bottom-right popover edits, kept on its own route for future expansion.
    pub(crate) fn schedule_page(
        &self,
        t: &Tokens,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = *t;
        let form = self.schedule_form(&t, cx);
        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(t.canvas)
            .child(Self::route_page_header(&t, tr("Schedule")))
            .child(
                v_flex().p_6().child(
                    v_flex()
                        .w(px(420.))
                        .p(px(14.))
                        .rounded(layout::RADIUS_XL)
                        .border_1()
                        .border_color(t.border)
                        .bg(t.surface)
                        .child(form),
                ),
            )
    }
}
