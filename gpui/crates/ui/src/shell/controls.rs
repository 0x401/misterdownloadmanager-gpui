//! Shared controls lifted out of the individual pages and dialogs:
//! anchored dropdown menus (bounds capture, geometry, panel, rows, overlay)
//! and the Thunder confirmation card/modal pieces.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};

use crate::theme::Tokens;

use super::*;

/// The window bounds a menu trigger last painted at, captured in prepaint so
/// its dropdown can match its width and sit 6px below it.
pub(crate) type AnchorBounds = Rc<Cell<Option<gpui_kit::Bounds<gpui_kit::Pixels>>>>;

pub(crate) fn anchor_bounds() -> AnchorBounds {
    Rc::new(Cell::new(None))
}

/// Wraps a dropdown trigger so its painted bounds feed `anchor`.
pub(crate) fn anchored_trigger(anchor: AnchorBounds, child: impl IntoElement) -> Div {
    div()
        .relative()
        .on_children_prepainted(move |bounds, _window, _cx| {
            if let Some(bounds) = bounds.first() {
                anchor.set(Some(*bounds));
            }
        })
        .child(child)
}

/// Where a dropdown goes: anchored below its trigger with a 6px gap when the
/// trigger's bounds are known, else the supplied window fallback.
/// `min_width` keeps narrow triggers from clipping long menu labels; `align_end`
/// right-aligns a wider menu to the trigger (Thunder's filter menu).
pub(crate) fn dropdown_box(
    anchor: Option<gpui_kit::Bounds<gpui_kit::Pixels>>,
    fallback_width: Pixels,
    fallback_x: Pixels,
    fallback_y: Pixels,
    min_width: Pixels,
    align_end: bool,
    window_w: Pixels,
) -> (Pixels, Pixels, Pixels) {
    let gap = px(6.);
    match anchor {
        Some(bounds) => {
            let width = bounds.size.width.max(min_width);
            let mut x = if align_end {
                bounds.origin.x + bounds.size.width - width
            } else {
                bounds.origin.x
            };
            x = x.min(window_w - width - px(8.)).max(px(8.));
            (width, x, bounds.origin.y + bounds.size.height + gap)
        }
        None => (fallback_width.max(min_width), fallback_x, fallback_y),
    }
}

/// Rows inside every dropdown card share the same inset wrapper so their
/// rounded hover fill stops inside the panel edge.
pub(crate) fn menu_inset_with(child: impl IntoElement, inset: Pixels) -> Div {
    div().w_full().px(inset).child(child)
}

/// The standard 6px inset used by the toolbar dropdowns (+ / sort / filter).
pub(crate) fn menu_inset(child: impl IntoElement) -> Div {
    menu_inset_with(child, px(6.))
}

/// The white rounded menu card shared by +, sort and filter dropdowns.
pub(crate) fn menu_panel(
    t: &Tokens,
    dark: bool,
    width: Pixels,
    pad_y: Pixels,
    rows: Vec<AnyElement>,
) -> AnyElement {
    let t = *t;
    v_flex()
        .w(width)
        .py(pad_y)
        .rounded(px(10.))
        .bg(t.surface)
        .border_1()
        .border_color(t.menu_border)
        .shadow(vec![
            gpui_kit::BoxShadow::new(
                px(0.),
                px(8.),
                gpui_kit::hsla(0., 0., 0., if dark { 0.45 } else { 0.12 }),
            )
            .blur_radius(px(24.))
            .spread_radius(px(0.)),
        ])
        .occlude()
        .children(rows)
        .into_any_element()
}

/// A dotted divider between groups in a dropdown menu.
pub(crate) fn menu_divider(t: &Tokens, inset: Pixels) -> AnyElement {
    div()
        .w_full()
        .px(inset)
        .py(px(5.))
        .child(div().h(px(1.)).w_full().bg(t.border))
        .into_any_element()
}

/// The full-window backdrop and anchored placement for a dropdown. Clicking
/// either mouse button outside the card dismisses it through `dismiss`.
pub(crate) fn dismissible_menu(
    shell: Entity<Shell>,
    window_w: Pixels,
    window_h: Pixels,
    x: Pixels,
    y: Pixels,
    panel: AnyElement,
    dismiss: impl Fn(&mut Shell) + Clone + 'static,
) -> AnyElement {
    let close_left = dismiss.clone();
    let close_right = dismiss;
    let left_shell = shell.clone();
    let right_shell = shell;
    deferred(
        anchored().child(
            div()
                .w(window_w)
                .h(window_h)
                .child(
                    div()
                        .size_full()
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                            let dismiss = close_left.clone();
                            left_shell.update(cx, |shell, cx| {
                                dismiss(shell);
                                cx.notify();
                            });
                        })
                        .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                            let dismiss = close_right.clone();
                            right_shell.update(cx, |shell, cx| {
                                dismiss(shell);
                                cx.notify();
                            });
                        }),
                )
                .child(
                    anchored()
                        .position(point(x, y))
                        .anchor(Anchor::TopLeft)
                        .child(panel),
                ),
        ),
    )
    .into_any_element()
}

/// A checkable row in a dropdown (sort choices, finished filters). Callers
/// attach `.on_click(...)` and put it inside [`menu_inset`].
pub(crate) fn check_menu_item(
    id: gpui_kit::SharedString,
    label: &str,
    checked: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let t = *t;
    let label = label.to_owned();
    let aria = label.clone();
    h_flex()
        .id(id)
        .role(Role::Button)
        .aria_label(aria)
        .w_full()
        .h(px(40.))
        .px(px(16.))
        .gap(px(8.))
        .items_center()
        .cursor_pointer()
        .rounded(px(6.))
        .hover(move |s| s.bg(t.menu_hover))
        .child(
            div()
                .w(px(18.))
                .flex()
                .justify_center()
                .flex_shrink_0()
                .when(checked, |this| {
                    this.child(
                        Icon::new(IconName::Check)
                            .with_size(gpui_kit::component::Size::Size(px(16.)))
                            .text_color(t.accent),
                    )
                }),
        )
        .child(
            div()
                .text_size(rems(0.875))
                .text_color(t.text_primary)
                .child(label),
        )
}

/// An icon + label row in a dropdown (the + menu). Callers attach
/// `.on_click(...)` and put it inside [`menu_inset`].
pub(crate) fn icon_menu_item(
    id: gpui_kit::SharedString,
    icon: &'static str,
    label: &str,
    t: &Tokens,
) -> Stateful<Div> {
    let t = *t;
    let aria = label.to_owned();
    h_flex()
        .id(id)
        .role(Role::Button)
        .aria_label(aria)
        .w_full()
        .h(px(32.))
        .px(px(10.))
        .gap(px(8.))
        .items_center()
        .rounded(px(6.))
        .text_size(rems(0.875))
        .text_color(t.text_primary)
        .cursor_pointer()
        .hover(move |s| s.bg(t.menu_hover))
        .child(img(icon).w(px(24.)).h(px(24.)).flex_shrink_0())
        .child(div().min_w_0().whitespace_nowrap().child(label.to_owned()))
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

/// The Thunder confirmation card's chrome (360×312 white rounded card with
/// soft shadow, icon, title, subtitle, optional check row, flexible gap and
/// bottom action row). Callers add focus/key handling onto the returned card.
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
        .h(px(312.))
        .px(px(27.))
        .pt(px(30.))
        .pb(px(20.))
        .items_center()
        .rounded(px(20.))
        .bg(t.surface)
        .shadow(vec![
            gpui_kit::BoxShadow::new(
                px(0.),
                px(10.),
                gpui_kit::hsla(0., 0., 0., if dark { 0.45 } else { 0.16 }),
            )
            .blur_radius(px(36.))
            .spread_radius(px(0.)),
        ])
        .occlude()
        .child(icon)
        .child(
            div()
                .mt(px(32.))
                .text_size(px(18.))
                .font_semibold()
                .text_color(t.text_primary)
                .child(title),
        )
        .child(
            div()
                .mt(px(3.))
                .text_size(px(15.))
                .text_color(t.confirm_subtitle)
                .child(subtitle),
        );
    if let Some(check) = check {
        card = card.child(check);
    }
    card.child(div().flex_1()).child(actions)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DialogButtonKind {
    Neutral,
    Primary,
    Danger,
}

/// The bottom-row button of a confirmation card: equal-width 32px rounded
/// pills in Thunder's soft grey / accent / pale-red styles.
pub(crate) fn dialog_button(
    id: &'static str,
    label: String,
    kind: DialogButtonKind,
    t: &Tokens,
) -> Stateful<Div> {
    let t = *t;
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
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .bg(bg)
        .text_color(fg)
        .text_size(px(14.))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(label)
}

/// The title and subtitle row wrapper for a confirmation card's check row.
pub(crate) fn confirm_check_row(
    checked: bool,
    label: String,
    t: &Tokens,
) -> Stateful<Div> {
    let t = *t;
    let aria = label.clone();
    h_flex()
        .id("confirm-delete-files")
        .role(Role::Button)
        .aria_label(aria)
        .mt(px(14.))
        .gap(px(8.))
        .items_center()
        .cursor_pointer()
        .child(round_check_circle(checked, &t))
        .child(div().text_size(px(13.)).text_color(t.text_tertiary).child(label))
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
                .with_size(gpui_kit::component::Size::Size(px(11.)))
                .text_color(t.accent_fg),
        );
    } else {
        circle = circle.bg(t.surface).border_1().border_color(t.border_strong);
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

#[cfg(test)]
mod tests {
    use super::dropdown_box;
    use gpui_kit::{Bounds, point, px, size};

    #[test]
    fn dropdown_box_sits_six_px_below_its_trigger() {
        let anchor = gpui_kit::Bounds::new(point(px(100.), px(50.)), size(px(80.), px(34.)));
        // Sort-style menu: trigger width, aligned to its left edge.
        let (w, x, y) = dropdown_box(Some(anchor), px(156.), px(10.), px(20.), px(0.), false, px(1120.));
        assert_eq!((w, x, y), (px(80.), px(100.), px(90.)));
        // Filter-style menu: wider minimum, right-aligned to the trigger.
        let (w, x, y) = dropdown_box(Some(anchor), px(112.), px(10.), px(20.), px(112.), true, px(1120.));
        assert_eq!((w, x, y), (px(112.), px(68.), px(90.)));
        // + menu: fixed 146px card right-aligned to a 40px button.
        let plus = gpui_kit::Bounds::new(point(px(1060.), px(46.)), size(px(40.), px(40.)));
        let (w, x, y) = dropdown_box(Some(plus), px(146.), px(900.), px(112.), px(146.), true, px(1120.));
        assert_eq!((w, x, y), (px(146.), px(954.), px(92.)));
    }
}
