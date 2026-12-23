//! The Windows title bar: the platform draws no caption on a window whose
//! titlebar `appears_transparent`, so this interface draws one, Thunder-style:
//! the app's icon and name at the start, and the system's minimize, maximize
//! (restore) and close buttons at the end.
//!
//! The bar does not handle the mouse itself: GPUI reports the areas under the
//! pointer to Windows (`WM_NCHITTEST`), and `HTCAPTION`, `HTMINBUTTON`,
//! `HTMAXBUTTON` and `HTCLOSE` are what move the window, maximize or restore
//! it on a double click, minimize it and close it — the system's own behaviour,
//! with the system's own snap layouts on the maximize button.
//!
//! A control must never sit inside the drag area: GPUI answers with the area
//! registered first, and a parent is registered before its children, so a
//! button nested in the drag region would move the window instead of working.
//!
//! The bar takes the colours of what it sits over, as the window's own frame
//! does on macOS: over the main window's sidebar it is the sidebar's grey and
//! carries the caption there, and beside it — over the content column — it is
//! the canvas. A window without a sidebar (the settings window) gets one flat
//! canvas bar.

use gpui_kit::assets::IconName;
use gpui_kit::base::h_flex;
use gpui_kit::*;
use gpui_kit_modern::Icon;

use crate::assets::icon as paths;
use crate::theme::Tokens;

/// The bar's height, in logical pixels.
pub(crate) const TITLE_BAR_H: f32 = 36.0;
/// A window button's width: Windows' own caption buttons are 46 by the
/// caption's height.
const BUTTON_W: f32 = 46.0;

/// Which window buttons a window's bar carries.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Buttons {
    pub(crate) minimize: bool,
    pub(crate) maximize: bool,
}

impl Buttons {
    /// The main window: everything.
    pub(crate) const MAIN: Self = Self {
        minimize: true,
        maximize: true,
    };
    /// A fixed-size window (the settings window): minimize and close.
    pub(crate) const FIXED: Self = Self {
        minimize: true,
        maximize: false,
    };
}

/// One caption button. `close` gives it Windows' red hover.
fn button(icon: IconName, area: WindowControlArea, close: bool, t: &Tokens) -> AnyElement {
    let (hover_bg, hover_fg) = if close {
        (gpui_kit::rgb(0xe81123), gpui_kit::rgb(0xffffff))
    } else {
        (t.neutral_soft, t.text_primary)
    };
    let id = match area {
        WindowControlArea::Min => "mdm-window-minimize",
        WindowControlArea::Max => "mdm-window-maximize",
        WindowControlArea::Close => "mdm-window-close",
        WindowControlArea::Drag => "mdm-window-drag",
    };
    div()
        .id(id)
        .w(px(BUTTON_W))
        .h_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .bg(t.canvas)
        .border_b_1()
        .border_color(t.border)
        .text_color(t.text_secondary)
        .hover(move |style| style.bg(hover_bg).text_color(hover_fg))
        .window_control_area(area)
        .child(Icon::new(icon).with_size(px(14.)))
        .into_any_element()
}

/// The app's icon and name, the caption's start.
fn caption(title: &str, t: &Tokens) -> AnyElement {
    h_flex()
        .min_w_0()
        .items_center()
        .gap(px(8.))
        .child(
            img(paths::APP_ICON)
                .w(px(16.))
                .h(px(16.))
                .rounded(px(4.))
                .flex_shrink_0(),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(rems(0.75))
                .text_color(t.text_secondary)
                .child(title.to_owned()),
        )
        .into_any_element()
}

/// The title bar itself. `sidebar` is the width of the grey sidebar the bar
/// continues at the start — `None` for a window without one.
pub(crate) fn title_bar(
    title: &str,
    t: &Tokens,
    dark: bool,
    maximized: bool,
    buttons: Buttons,
    sidebar: Option<Pixels>,
) -> AnyElement {
    let mut bar = h_flex()
        .id("mdm-titlebar")
        .w_full()
        .h(px(TITLE_BAR_H))
        .flex_shrink_0()
        .items_center();
    match sidebar {
        Some(width) => {
            // The sidebar's grey, with the caption on it, as the window's own
            // frame carries the traffic lights on macOS.
            bar = bar
                .child(
                    h_flex()
                        .id("mdm-title-drag-start")
                        .w(width)
                        .h_full()
                        .flex_shrink_0()
                        .items_center()
                        .pl(px(12.))
                        .pr(px(12.))
                        .bg(crate::theme::sidebar_bg(dark))
                        .window_control_area(WindowControlArea::Drag)
                        .child(caption(title, t)),
                )
                // The content column's canvas beside it, still draggable.
                .child(
                    div()
                        .id("mdm-title-drag")
                        .flex_1()
                        .h_full()
                        .min_w_0()
                        .bg(t.canvas)
                        .border_b_1()
                        .border_color(t.border)
                        .window_control_area(WindowControlArea::Drag),
                );
        }
        None => {
            bar = bar.child(
                h_flex()
                    .id("mdm-title-drag")
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .items_center()
                    .pl(px(12.))
                    .bg(t.canvas)
                    .border_b_1()
                    .border_color(t.border)
                    .window_control_area(WindowControlArea::Drag)
                    .child(caption(title, t)),
            );
        }
    }
    if buttons.minimize {
        bar = bar.child(button(IconName::Minus, WindowControlArea::Min, false, t));
    }
    if buttons.maximize {
        // Windows' own restore glyph: two overlapping squares.
        let icon = if maximized {
            IconName::Copy
        } else {
            IconName::Square
        };
        bar = bar.child(button(icon, WindowControlArea::Max, false, t));
    }
    bar = bar.child(button(IconName::X, WindowControlArea::Close, true, t));
    bar.into_any_element()
}

/// A window's empty drag strip, for the windows that draw their own card
/// without a bar (the New Task window): it covers the card's head except the
/// room its own close button takes, so that button keeps its own area.
pub(crate) fn drag_strip(id: &'static str, height: f32, right_room: f32) -> AnyElement {
    div()
        .id(id)
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .h(px(height))
        .right(px(right_room))
        .window_control_area(WindowControlArea::Drag)
        .into_any_element()
}