//! Anchored dropdown geometry, menu panels, rows and dividers.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::Icon;
use gpui_kit::component::Sizable as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::Tokens;

/// The window bounds a menu trigger last painted at, captured in prepaint so
/// its dropdown can match its width and sit 6px below it.
pub(crate) type AnchorBounds = Rc<Cell<Option<Bounds<Pixels>>>>;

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
/// trigger's bounds are known, else the supplied fallback.
pub(crate) fn dropdown_box(
    anchor: Option<Bounds<Pixels>>,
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

/// Width a menu card needs so its widest label never touches or overflows the
/// card edge: measured label width + the row's fixed chrome + card padding on
/// both sides + a small allowance for card borders (`.border_1()`) and glyph
/// rounding, at least `min_width` and never wider than `max_width`.
pub(crate) fn menu_panel_width(
    text_width: Pixels,
    row_chrome: Pixels,
    panel_h_pad: Pixels,
    min_width: Pixels,
    max_width: Pixels,
) -> Pixels {
    let upper = max_width.max(px(80.));
    let lower = min_width.min(upper);
    // Extra slack covers a 1px border on each side and keeps a few px of
    // breathing room so a 1-2px rounding difference never triggers an ellipsis.
    (text_width + row_chrome + panel_h_pad * 2. + px(10.))
        .max(lower)
        .min(upper)
}

/// A menu card's corners and drop shadow. The dropdowns and the two
/// right-click menus were drawn 2px apart in radius and 4px in shadow; each
/// keeps its own numbers here so the merge changes nothing on screen.
#[derive(Clone, Copy)]
pub(crate) struct MenuFrame {
    radius: Pixels,
    /// Shadow y offset, blur radius and the light-mode alpha.
    shadow: (Pixels, Pixels, f32),
}

impl MenuFrame {
    /// The anchored dropdowns (the `+` menu, sort, filters, save to, speed).
    pub(crate) fn dropdown() -> Self {
        Self {
            radius: px(10.),
            shadow: (px(8.), px(24.), 0.12),
        }
    }

    /// The right-click menus (a row's commands, the list's).
    pub(crate) fn context() -> Self {
        Self {
            radius: px(8.),
            shadow: (px(6.), px(20.), 0.14),
        }
    }
}

/// The floating menu card shared by every menu. `pad` is applied equally on
/// all four sides, so the first and last row hover fills keep the same inset
/// as the left and right edges.
pub(crate) fn menu_card(
    t: &Tokens,
    dark: bool,
    width: Pixels,
    pad: Pixels,
    frame: MenuFrame,
    rows: Vec<AnyElement>,
) -> AnyElement {
    let t = *t;
    let (shadow_y, blur, light) = frame.shadow;
    v_flex()
        .w(width)
        .p(pad)
        .rounded(frame.radius)
        .bg(t.surface)
        .border_1()
        .border_color(t.menu_border)
        .shadow(vec![
            BoxShadow::new(
                px(0.),
                shadow_y,
                hsla(0., 0., 0., if dark { 0.45 } else { light }),
            )
            .blur_radius(blur)
            .spread_radius(px(0.)),
        ])
        .occlude()
        .children(rows)
        .into_any_element()
}

/// The dropdown card: [`MenuFrame::dropdown`] with the app's 6px inner pad.
pub(crate) fn menu_panel(
    t: &Tokens,
    dark: bool,
    width: Pixels,
    pad: Pixels,
    rows: Vec<AnyElement>,
) -> AnyElement {
    menu_card(t, dark, width, pad, MenuFrame::dropdown(), rows)
}

/// One action row of a right-click menu: 30px high, its label, an optional
/// trailing tick. `inset` is the row's own horizontal padding, which the row
/// menu (7px) and the details/file-list menu (10px) set differently.
pub(crate) fn menu_row(
    t: &Tokens,
    id: ElementId,
    label: impl Into<SharedString>,
    enabled: bool,
    checked: bool,
    inset: Pixels,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let t = *t;
    let label = label.into();
    let aria = label.to_string();
    h_flex()
        .id(id)
        .role(Role::Button)
        .aria_label(aria)
        .relative()
        .w_full()
        .h(px(30.))
        .px(inset)
        .gap(px(8.))
        .rounded(px(6.))
        .items_center()
        .text_size(rems(0.875))
        .when(enabled, move |this| {
            this.cursor_pointer()
                .text_color(t.text_primary)
                .hover(move |s| s.bg(t.menu_hover))
                .on_click(on_click)
        })
        .when(!enabled, |this| this.text_color(t.menu_disabled))
        .child(div().flex_1().min_w_0().truncate().child(label))
        .when(checked, |this| {
            this.child(
                Icon::new(IconName::Check)
                    .with_size(px(14.))
                    .text_color(t.accent),
            )
        })
        .into_any_element()
}

/// A right-click menu's height before it is measured: its rows at 30px, its
/// separators at 8px, and the card's 6px pad top and bottom.
pub(crate) fn estimated_menu_height(rows: usize, separators: usize) -> Pixels {
    px(12. + rows as f32 * 30. + separators as f32 * 8.)
}

/// Where a right-click menu's card goes: at the pointer, pulled inside the
/// window's 8px edge, and `lift` above it (the row menu opens 5px higher).
pub(crate) fn place_menu(
    position: Point<Pixels>,
    width: Pixels,
    height: Pixels,
    window_w: Pixels,
    window_h: Pixels,
    lift: Pixels,
) -> Point<Pixels> {
    point(
        position.x.min(window_w - width - px(8.)).max(px(8.)),
        (position.y - lift)
            .min(window_h - height - px(8.))
            .max(px(8.)),
    )
}

/// The separator line between groups in a right-click menu: a short block
/// with the hairline inset from the card's edges.
pub(crate) fn menu_separator(t: &Tokens, height: Pixels, inset: Pixels) -> AnyElement {
    let t = *t;
    div()
        .w_full()
        .h(height)
        .flex()
        .items_center()
        .justify_center()
        .child(div().w_full().mx(inset).h(px(1.)).bg(t.border))
        .into_any_element()
}

/// A hairline divider between groups in a dropdown menu.
pub(crate) fn menu_divider(t: &Tokens, inset: Pixels) -> AnyElement {
    div()
        .w_full()
        .px(inset)
        .py(px(5.))
        .child(div().h(px(1.)).w_full().bg(t.border))
        .into_any_element()
}

/// The full-window backdrop and anchored placement for a dropdown. Clicking
/// either mouse button outside the card dismisses it through `on_dismiss`.
pub(crate) fn dismissible_menu(
    window_w: Pixels,
    window_h: Pixels,
    x: Pixels,
    y: Pixels,
    panel: AnyElement,
    on_dismiss: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let on_dismiss = Rc::new(on_dismiss);
    let close_left = on_dismiss.clone();
    let close_right = on_dismiss;
    deferred(
        anchored().child(
            div()
                .w(window_w)
                .h(window_h)
                .child(
                    div()
                        .size_full()
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            (close_left)(window, cx);
                        })
                        .on_mouse_down(MouseButton::Right, move |_, window, cx| {
                            (close_right)(window, cx);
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

/// A checkable row in a dropdown. Callers attach `.on_click(...)` and pass it
/// directly to [`menu_panel`] (which supplies uniform padding on all sides).
pub(crate) fn check_menu_item(
    id: impl Into<ElementId>,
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
                            .with_size(px(16.))
                            .text_color(t.accent),
                    )
                }),
        )
        .child(
            div()
                .flex_shrink_0()
                .whitespace_nowrap()
                .text_size(rems(0.875))
                .text_color(t.text_primary)
                .child(label),
        )
}

/// An icon + label row in a dropdown. Callers attach `.on_click(...)` and pass
/// it directly to [`menu_panel`] (which supplies uniform padding on all sides).
pub(crate) fn icon_menu_item(
    id: impl Into<ElementId>,
    icon: impl Into<SharedString>,
    label: impl Into<SharedString>,
    t: &Tokens,
) -> Stateful<Div> {
    let t = *t;
    let icon = icon.into();
    let label = label.into();
    let aria = label.to_string();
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
        .child(
            Icon::default()
                .path(icon)
                .with_size(px(16.))
                .text_color(t.text_primary),
        )
        .child(div().whitespace_nowrap().child(label))
}

#[cfg(test)]
mod tests {
    use super::dropdown_box;
    use gpui_kit::{Bounds, point, px, size};

    #[test]
    fn menu_panel_width_adapts_to_text_and_respects_bounds() {
        use super::menu_panel_width;
        // Short text keeps the design minimum.
        assert_eq!(
            menu_panel_width(px(60.), px(44.), px(6.), px(146.), px(600.)),
            px(146.)
        );
        // Longer English label expands the card to fit text + chrome + padding.
        assert_eq!(
            menu_panel_width(px(130.), px(44.), px(6.), px(146.), px(600.)),
            px(196.)
        );
        // Never exceeds the window's safe width.
        assert_eq!(
            menu_panel_width(px(900.), px(44.), px(6.), px(146.), px(640.)),
            px(640.)
        );
    }

    #[test]
    fn dropdown_box_sits_six_px_below_its_trigger() {
        let anchor = Bounds::new(point(px(100.), px(50.)), size(px(80.), px(34.)));
        let (w, x, y) = dropdown_box(
            Some(anchor),
            px(156.),
            px(10.),
            px(20.),
            px(0.),
            false,
            px(1120.),
        );
        assert_eq!((w, x, y), (px(80.), px(100.), px(90.)));

        let (w, x, y) = dropdown_box(
            Some(anchor),
            px(112.),
            px(10.),
            px(20.),
            px(112.),
            true,
            px(1120.),
        );
        assert_eq!((w, x, y), (px(112.), px(68.), px(90.)));

        let plus = Bounds::new(point(px(1060.), px(46.)), size(px(40.), px(40.)));
        let (w, x, y) = dropdown_box(
            Some(plus),
            px(146.),
            px(900.),
            px(112.),
            px(146.),
            true,
            px(1120.),
        );
        assert_eq!((w, x, y), (px(146.), px(954.), px(92.)));
    }
}
