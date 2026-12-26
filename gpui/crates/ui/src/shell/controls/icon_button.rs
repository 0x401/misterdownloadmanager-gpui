//! A square icon button: its Thunder hit box, aria label and hover tooltip.
//!
//! Every hoverable icon in the windows — the toolbar circles, the row actions,
//! the sidebar's theme and settings feet, the search popup's locate — is the
//! same four things: a fixed square, a hover fill, an accessible name, and a
//! tooltip anchored to the button's own centre. Writing them by hand meant
//! five copies of the same `on_prepaint` + `on_hover` plumbing.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::shell::Shell;

use super::tooltip::HoverTip;

/// Which tooltip layer a button writes to. The page's own layer is drawn
/// inside the content column; the sidebar's sits beside it, outside that
/// column, so its buttons need the window-level layer instead.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TipSlot {
    Page,
    Sidebar,
}

/// The corner shape of the button.
#[derive(Clone, Copy)]
enum Radius {
    Px(Pixels),
    Full,
}

/// The tooltip slot's storage on the shell.
fn slot_mut(shell: &mut Shell, slot: TipSlot) -> &mut Option<HoverTip> {
    match slot {
        TipSlot::Page => &mut shell.hover_tip,
        TipSlot::Sidebar => &mut shell.sidebar_tip,
    }
}

fn slot_ref(shell: &Shell, slot: TipSlot) -> &Option<HoverTip> {
    match slot {
        TipSlot::Page => &shell.hover_tip,
        TipSlot::Sidebar => &shell.sidebar_tip,
    }
}

/// Keeps a visible tooltip in step when the button's own label changed under
/// the pointer (the theme switch flips between two labels on click).
pub(crate) fn replace_tip(
    shell: &mut Shell,
    slot: TipSlot,
    old: &str,
    new: impl Into<SharedString>,
) {
    if let Some(tip) = slot_mut(shell, slot)
        && tip.text.as_ref() == old
    {
        tip.text = new.into();
    }
}

/// One icon button. Defaults are the row-action box: 30px square, 6px corners,
/// an 18px glyph and no fill until hovered.
pub(crate) struct IconButton {
    id: ElementId,
    icon: IconName,
    size: Pixels,
    icon_size: Pixels,
    radius: Radius,
    fg: Option<Hsla>,
    bg: Option<Hsla>,
    border: Option<Hsla>,
    hover_bg: Option<Hsla>,
    aria: Option<SharedString>,
    tip: Option<(Entity<Shell>, TipSlot, SharedString)>,
}

impl IconButton {
    pub(crate) fn new(id: impl Into<ElementId>, icon: IconName) -> Self {
        Self {
            id: id.into(),
            icon,
            size: px(30.),
            icon_size: px(18.),
            radius: Radius::Px(px(6.)),
            fg: None,
            bg: None,
            border: None,
            hover_bg: None,
            aria: None,
            tip: None,
        }
    }

    /// The square's side; the glyph keeps its own size unless set separately.
    pub(crate) fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    pub(crate) fn icon_size(mut self, size: Pixels) -> Self {
        self.icon_size = size;
        self
    }

    pub(crate) fn radius(mut self, radius: Pixels) -> Self {
        self.radius = Radius::Px(radius);
        self
    }

    /// A fully round button (the content header's search and new-task circles).
    pub(crate) fn circle(mut self) -> Self {
        self.radius = Radius::Full;
        self
    }

    pub(crate) fn text_color(mut self, color: impl Into<Hsla>) -> Self {
        self.fg = Some(color.into());
        self
    }

    /// A fill at rest. Buttons without one stay transparent until hovered.
    pub(crate) fn bg(mut self, color: impl Into<Hsla>) -> Self {
        self.bg = Some(color.into());
        self
    }

    pub(crate) fn border_color(mut self, color: impl Into<Hsla>) -> Self {
        self.border = Some(color.into());
        self
    }

    pub(crate) fn hover_bg(mut self, color: impl Into<Hsla>) -> Self {
        self.hover_bg = Some(color.into());
        self
    }

    /// The name assistive technology reads; the tooltip's text by default.
    pub(crate) fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria = Some(label.into());
        self
    }

    /// A tooltip anchored to this button's own centre, in the given layer.
    pub(crate) fn tooltip(
        mut self,
        shell: &Entity<Shell>,
        slot: TipSlot,
        text: impl Into<SharedString>,
    ) -> Self {
        let text = text.into();
        if self.aria.is_none() {
            self.aria = Some(text.clone());
        }
        self.tip = Some((shell.clone(), slot, text));
        self
    }

    pub(crate) fn on_click(
        self,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        let size = self.size;
        let size_f32: f32 = size.into();
        let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::new(Cell::new(None));
        let hover_bounds = bounds.clone();
        let tip = self.tip;
        let fg = self.fg;

        div()
            .id(self.id)
            .role(Role::Button)
            .when_some(self.aria, |this, label| this.aria_label(label))
            .flex_shrink_0()
            .w(size)
            .h(size)
            .flex()
            .items_center()
            .justify_center()
            .map(|this| match self.radius {
                Radius::Px(radius) => this.rounded(radius),
                Radius::Full => this.rounded_full(),
            })
            .when_some(self.bg, |this, color| this.bg(color))
            .when_some(self.border, |this, color| {
                this.border_1().border_color(color)
            })
            .when_some(self.hover_bg, |this, color| {
                this.cursor_pointer().hover(move |s| s.bg(color))
            })
            .on_prepaint(move |painted, _window, _cx| bounds.set(Some(painted)))
            .when_some(tip, |this, (shell, slot, text)| {
                this.on_hover(move |hovered, window, cx| {
                    let text = text.clone();
                    shell.update(cx, |shell, cx| {
                        if *hovered {
                            let tip = hover_bounds
                                .get()
                                .map(|bounds| HoverTip::new(text.clone(), bounds))
                                .unwrap_or_else(|| {
                                    HoverTip::at_pointer(
                                        text.clone(),
                                        window.mouse_position(),
                                        size_f32,
                                    )
                                });
                            *slot_mut(shell, slot) = Some(tip);
                        } else if slot_ref(shell, slot)
                            .as_ref()
                            .is_some_and(|hover| hover.text.as_ref() == text.as_ref())
                        {
                            *slot_mut(shell, slot) = None;
                        }
                        cx.notify();
                    });
                })
            })
            .on_click(on_click)
            .child(
                Icon::new(self.icon)
                    .with_size(self.icon_size)
                    .when_some(fg, |icon, color| icon.text_color(color)),
            )
    }
}
