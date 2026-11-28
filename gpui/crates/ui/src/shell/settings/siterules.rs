//! The site-login rules page's rows and their editing state.

use gpui_kit::component::button::Button;
use gpui_kit::component::input::Input;
use mdm_core::i18n::t as tr;

use super::*;

impl Shell {
    pub(crate) fn site_rule_row(
        &self,
        t: &Tokens,
        at: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(inputs) = self.site_inputs.get(at) else {
            return div().into_any_element();
        };
        let on = self
            .settings
            .site_rules
            .get(at)
            .is_some_and(|rule| rule.browser_like);
        h_flex()
            .gap_1()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&inputs.site).small()),
            )
            .child(
                div()
                    .w(px(48.))
                    .child(Input::new(&inputs.connections).small()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&inputs.agent).small()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&inputs.headers).small()),
            )
            .child(
                Button::new(ElementId::Name(format!("site-rule-browser-{at}").into()))
                    .label(tr("Browser-like"))
                    .when(on, |b| b.primary())
                    .when(!on, |b| b.ghost())
                    .small()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        if let Some(rule) = this.settings.site_rules.get_mut(at) {
                            rule.browser_like = !rule.browser_like;
                            this.persist_settings();
                            cx.notify();
                        }
                    })),
            )
            .child(
                div()
                    .w(px(24.))
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(layout::RADIUS_SM)
                    .text_xs()
                    .text_color(t.text_secondary)
                    .hover(|s| s.bg(t.danger_soft).text_color(t.danger))
                    .id(ElementId::Name(format!("site-rule-remove-{at}").into()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        if at < this.settings.site_rules.len() {
                            this.settings.site_rules.remove(at);
                            // Later rows now point at the old indices: rebuild them.
                            let rules = this.settings.site_rules.clone();
                            this.rebuild_site_inputs(&rules, window, cx);
                            this.persist_settings();
                            cx.notify();
                        }
                    }))
                    .child("×"),
            )
            .into_any_element()
    }
    pub(crate) fn add_site_rule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings
            .site_rules
            .push(mdm_core::siterules::SiteRule {
                connections: mdm_core::settings::DEFAULT_CONNECTIONS,
                ..Default::default()
            });
        let at = self.settings.site_rules.len() - 1;
        let inputs = SiteRuleInputs::new(&self.settings.site_rules[at], at, window, cx);
        self.site_inputs.push(inputs);
        self.persist_settings();
        cx.notify();
    }
    pub(crate) fn rebuild_site_inputs(
        &mut self,
        rules: &[mdm_core::siterules::SiteRule],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The removed row's entities must stay alive until new callbacks exist.
        let _old = std::mem::take(&mut self.site_inputs);
        self.site_inputs = rules
            .iter()
            .enumerate()
            .map(|(at, rule)| SiteRuleInputs::new(rule, at, window, cx))
            .collect();
    }
}
