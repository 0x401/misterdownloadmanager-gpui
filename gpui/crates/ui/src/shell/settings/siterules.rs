//! The site-login rules page: its table and their editing state.

use gpui_kit::component::button::Button;
use gpui_kit::component::input::Input;
use mdm_core::i18n::t as tr;

use super::*;

/// The table's fixed columns (the site, User-Agent and headers columns share
/// what is left): a connection count, the rule's two choices, and its ×.
const CONN_W: f32 = 52.;
/// The "User-Agent" caption that starts a row's second line.
const LABEL_W: f32 = 68.;
const FLAG_W: f32 = 76.;
const REMOVE_W: f32 = 24.;

impl Shell {
    /// The site rules, as the new-task window's file table: a header naming each
    /// column, then a row per rule. Empty, the table says so in a line of its
    /// own.
    pub(crate) fn site_rules_table(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let t = *t;
        let mut rows = v_flex().w_full();
        for at in 0..self.settings.site_rules.len() {
            rows = rows.child(self.site_rule_row(&t, at, cx));
        }
        div()
            .w_full()
            .flex()
            .flex_col()
            .rounded(px(4.))
            .border_1()
            .border_color(t.border)
            .bg(t.surface)
            .overflow_hidden()
            .child(self.site_rules_header(&t))
            .when(self.settings.site_rules.is_empty(), |this| {
                this.child(
                    div()
                        .w_full()
                        .h(px(44.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(rems(0.8125))
                        .text_color(t.text_tertiary)
                        .child(tr("No site rules yet")),
                )
            })
            .child(rows)
            .into_any_element()
    }

    /// The table's header: the same columns as a row, named.
    fn site_rules_header(&self, t: &Tokens) -> AnyElement {
        let t = *t;
        let cell = |width: Option<Pixels>, text: &str| {
            let mut c = div().h_full().flex().items_center();
            c = match width {
                Some(width) => c.w(width),
                None => c.flex_1().min_w_0(),
            };
            c.child(div().truncate().child(text.to_owned()))
                .into_any_element()
        };
        h_flex()
            .w_full()
            .h(px(28.))
            .flex_shrink_0()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .border_b_1()
            .border_color(t.border)
            .text_size(rems(0.8125))
            .text_color(t.text_secondary)
            .child(cell(None, tr("Site")))
            .child(cell(Some(px(CONN_W)), tr("Connection")))
            .child(cell(Some(px(FLAG_W)), tr("Browser-like")))
            .child(cell(Some(px(FLAG_W)), tr("http credentials")))
            .child(div().w(px(REMOVE_W)))
            .into_any_element()
    }

    pub(crate) fn site_rule_row(&self, t: &Tokens, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(inputs) = self.site_inputs.get(at) else {
            return div().into_any_element();
        };
        let rule = self.settings.site_rules.get(at);
        let browser_like = rule.is_some_and(|rule| rule.browser_like);
        let http_too = rule.is_some_and(|rule| rule.http_too);
        let t = *t;
        v_flex()
            .w_full()
            .gap(px(6.))
            .px(px(8.))
            .py(px(6.))
            .border_b_1()
            .border_color(t.border)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&inputs.site).small()),
                    )
                    .child(
                        div()
                            .w(px(CONN_W))
                            .child(Input::new(&inputs.connections).small()),
                    )
                    .child(self.site_rule_flag(&t, at, Flag::BrowserLike, browser_like, cx))
                    .child(self.site_rule_flag(&t, at, Flag::HttpToo, http_too, cx))
                    .child(
                        Button::new(ElementId::Name(format!("site-rule-remove-{at}").into()))
                            .label("×")
                            .xsmall()
                            .ghost()
                            .danger()
                            .tooltip(tr("Remove rule"))
                            .accessibility_label(tr("Remove rule"))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                if at < this.settings.site_rules.len() {
                                    let removed = this.settings.site_rules.remove(at);
                                    this.settings
                                        .conn_exceptions
                                        .retain(|(site, _)| *site != removed.site);
                                    // Later rows now point at the old indices: rebuild them.
                                    this.rebuild_site_inputs(window, cx);
                                    this.persist_settings();
                                    cx.notify();
                                }
                            })),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .w(px(LABEL_W))
                            .flex_shrink_0()
                            .text_size(rems(0.75))
                            .text_color(t.text_tertiary)
                            .child("User-Agent"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&inputs.agent).small()),
                    )
                    .child(
                        div()
                            .w(px(px(28.).into()))
                            .flex_shrink_0()
                            .text_size(rems(0.75))
                            .text_color(t.text_tertiary)
                            .child(tr("Headers")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&inputs.headers).small()),
                    ),
            )
            .into_any_element()
    }

    /// One of a rule's two choices, as the table's check mark.
    fn site_rule_flag(
        &self,
        t: &Tokens,
        at: usize,
        flag: Flag,
        checked: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *t;
        div()
            .id(SharedString::from(format!("site-rule-flag-{at}-{flag:?}")))
            .w(px(FLAG_W))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                if let Some(rule) = this.settings.site_rules.get_mut(at) {
                    match flag {
                        Flag::BrowserLike => rule.browser_like = !rule.browser_like,
                        Flag::HttpToo => rule.http_too = !rule.http_too,
                    }
                    this.persist_settings();
                    cx.notify();
                }
            }))
            .child(crate::shell::overlays::thunder_check_square(checked, true, &t))
            .into_any_element()
    }

    pub(crate) fn add_site_rule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings
            .site_rules
            .push(mdm_ipc::siterules::SiteRule::default());
        let at = self.settings.site_rules.len() - 1;
        let rule = self.settings.site_rules[at].clone();
        let connections = mdm_core::settings::DEFAULT_CONNECTIONS;
        self.settings
            .conn_exceptions
            .push((rule.site.clone(), connections));
        let inputs = SiteRuleInputs::new(&rule, connections, at, window, cx);
        self.site_inputs.push(inputs);
        self.persist_settings();
        cx.notify();
    }

    pub(crate) fn rebuild_site_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The removed row's entities must stay alive until new callbacks exist.
        let _old = std::mem::take(&mut self.site_inputs);
        let rules = self.settings.site_rules.clone();
        self.site_inputs = rules
            .iter()
            .enumerate()
            .map(|(at, rule)| {
                let connections = self
                    .settings
                    .conn_exceptions
                    .iter()
                    .find(|(site, _)| *site == rule.site)
                    .map_or(0, |(_, n)| *n);
                SiteRuleInputs::new(rule, connections, at, window, cx)
            })
            .collect();
    }
}

/// Which of a rule's two choices a check mark stands for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Flag {
    /// Ask these sites the way a browser connects (`SiteRule::browser_like`).
    BrowserLike,
    /// The rule's credentials go to unprotected (http) addresses too
    /// (`SiteRule::http_too`).
    HttpToo,
}