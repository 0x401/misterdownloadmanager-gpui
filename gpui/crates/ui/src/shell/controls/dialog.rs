//! Modal frames, confirmation cards and their buttons/checks.

use gpui_kit::assets::IconName;
use gpui_kit::base::{FocusTrapElement as _, StyledExt as _, h_flex, v_flex};
use gpui_kit::component::Icon;
use gpui_kit::component::Sizable as _;
use gpui_kit::*;

use crate::theme::{Tokens, layout};

/// A centred modal dialog: the scrim that dismisses it, and the card it
/// centres, already sized, rounded, bordered and focus-trapped.
///
/// Every dialog in the windows is this frame with a different body, so the
/// body is filled in through `card` — the builders it may still need
/// (`capture_key_down`, conditional children) stay at the call site.
pub(crate) fn modal_card(
    t: &Tokens,
    scrim_id: &'static str,
    on_scrim: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    width: impl Into<Length> + Clone,
    gap: impl Into<DefiniteLength> + Clone,
    focus: &FocusHandle,
    trap: &'static str,
    card: impl FnOnce(Div) -> Div,
) -> AnyElement {
    let t = *t;
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .absolute()
                .inset_0()
                .bg(t.scrim)
                .id(scrim_id)
                .occlude()
                .on_click(on_scrim),
        )
        .child(
            card(
                v_flex()
                    .w(width)
                    .p_5()
                    .gap(gap)
                    .rounded(layout::RADIUS_XL)
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border_strong)
                    .occlude(),
            )
            .track_focus(focus)
            .focus_trap(trap, focus),
        )
        .into_any_element()
}

/// A centred modal layer with a click-to-dismiss scrim and one card.
pub(crate) fn modal_frame(
    t: &Tokens,
    scrim_id: &'static str,
    on_scrim_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    card: impl IntoElement,
) -> AnyElement {
    let t = *t;
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .absolute()
                .inset_0()
                .bg(t.scrim)
                .id(scrim_id)
                .occlude()
                .on_click(on_scrim_click),
        )
        .child(card)
        .into_any_element()
}

/// The confirmation card chrome (360×312 rounded card with soft shadow, icon,
/// title, subtitle, optional check row, flexible gap and bottom action row).
pub(crate) fn confirm_card_layout(
    t: &Tokens,
    dark: bool,
    icon: AnyElement,
    title: String,
    subtitle: String,
    check: Option<AnyElement>,
    actions: AnyElement,
) -> Div {
    let t = *t;
    let mut card = v_flex()
        .w(px(360.))
        .min_h(px(312.))
        .px(px(27.))
        .pt(px(30.))
        .pb(px(20.))
        .items_center()
        .rounded(px(20.))
        .bg(t.surface)
        .shadow(vec![
            BoxShadow::new(
                px(0.),
                px(10.),
                hsla(0., 0., 0., if dark { 0.45 } else { 0.16 }),
            )
            .blur_radius(px(36.))
            .spread_radius(px(0.)),
        ])
        .occlude()
        .child(icon)
        .child(
            div()
                .mt(px(22.))
                .w_full()
                .text_center()
                .text_size(px(18.))
                .font_semibold()
                .text_color(t.text_primary)
                .child(title),
        )
        .child(
            div()
                .mt(px(5.))
                .w_full()
                .text_center()
                .text_size(px(15.))
                .text_color(t.confirm_subtitle)
                .child(subtitle),
        );
    if let Some(check) = check {
        card = card.child(check);
    }
    card.child(div().min_h(px(16.)).flex_1())
        .child(div().w_full().flex_shrink_0().child(actions))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DialogButtonKind {
    Neutral,
    Primary,
    Danger,
}

/// A bottom-row button of a confirmation card: equal-width 32px rounded
/// pills in soft grey / accent / pale-red styles.
pub(crate) fn dialog_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: DialogButtonKind,
    t: &Tokens,
) -> Stateful<Div> {
    let t = *t;
    let label = label.into();
    let (bg, hover, fg) = match kind {
        DialogButtonKind::Neutral => (
            t.confirm_cancel_bg,
            t.confirm_cancel_hover,
            t.confirm_cancel_fg,
        ),
        DialogButtonKind::Primary => (t.accent, t.accent_hover, t.accent_fg),
        DialogButtonKind::Danger => (
            t.confirm_danger_bg,
            t.confirm_danger_hover,
            t.confirm_danger_fg,
        ),
    };
    let aria = label.clone();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(aria)
        .flex_1()
        .h(px(32.))
        .px(px(12.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .bg(bg)
        .text_color(fg)
        .text_size(px(14.))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(div().whitespace_nowrap().child(label))
}

/// The label row for a confirmation card's check option.
pub(crate) fn confirm_check_row(
    id: impl Into<ElementId>,
    checked: bool,
    label: impl Into<SharedString>,
    t: &Tokens,
) -> Stateful<Div> {
    let t = *t;
    let label = label.into();
    let aria = label.clone();
    h_flex()
        .id(id)
        .role(Role::Button)
        .aria_label(aria)
        .mt(px(14.))
        .gap(px(8.))
        .items_center()
        .cursor_pointer()
        .child(round_check_circle(checked, &t))
        .child(
            div()
                .text_size(px(13.))
                .text_color(t.text_tertiary)
                .child(label),
        )
}

/// The 16px round blue check used on confirmation cards.
pub(crate) fn round_check_circle(checked: bool, t: &Tokens) -> AnyElement {
    let mut circle = div()
        .w(px(16.))
        .h(px(16.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center();
    if checked {
        circle = circle.bg(t.accent).child(
            Icon::new(IconName::Check)
                .with_size(px(11.))
                .text_color(t.accent_fg),
        );
    } else {
        circle = circle
            .bg(t.surface)
            .border_1()
            .border_color(t.border_strong);
    }
    circle.into_any_element()
}

/// Standard footer action row for a confirmation card (two equal buttons).
pub(crate) fn dialog_actions(cancel: impl IntoElement, confirm: impl IntoElement) -> AnyElement {
    h_flex()
        .w_full()
        .gap(px(8.))
        .child(cancel)
        .child(confirm)
        .into_any_element()
}
