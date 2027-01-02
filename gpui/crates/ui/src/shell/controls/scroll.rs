//! Vertical scrollbars for elements built with `gpui-base`'s scroll primitives.

use std::panic::Location;

use gpui_kit::base::{
    InteractiveElementExt as _, ScrollBounce, Scrollbar, ScrollbarAxis, ScrollbarHandle,
    ScrollbarMode, StyledExt as _,
};
use gpui_kit::*;

/// Paints the base vertical scrollbar over a `relative()` parent that holds
/// the scrolling element. The parent must be the scroll area's visual bounds.
/// Works for any gpui-base scroll handle, including a `uniform_list`'s
/// `UniformListScrollHandle`.
pub(crate) fn scrollbar_overlay<H: ScrollbarHandle + Clone>(
    id: impl Into<ElementId>,
    handle: &H,
) -> AnyElement {
    div()
        .absolute()
        .inset_0()
        .child(
            Scrollbar::new(handle)
                .id(id)
                .axis(ScrollbarAxis::Vertical)
                .styles(|s| s.thumb(|t| t.radius(px(8.))))
                .viewport_from_layout(),
        )
        .into_any_element()
}

/// Like [`scrollbar_overlay`], but keeps the scrollbar visible whenever the
/// content overflows instead of fading out after scrolling: the download
/// list's own scrollbar.
pub(crate) fn scrollbar_always_overlay<H: ScrollbarHandle + Clone>(
    id: impl Into<ElementId>,
    handle: &H,
) -> AnyElement {
    div()
        .absolute()
        .inset_0()
        .child(
            Scrollbar::new(handle)
                .id(id)
                .axis(ScrollbarAxis::Vertical)
                .mode(ScrollbarMode::Always)
                .styles(|s| s.thumb(|t| t.radius(px(8.))))
                .viewport_from_layout(),
        )
        .into_any_element()
}

#[track_caller]
fn caller_id() -> ElementId {
    ElementId::CodeLocation(*Location::caller())
}

/// Adds a vertical scrollbar to an element that scrolls its own content.
pub(crate) trait ScrollableElement:
    InteractiveElement + Styled + ParentElement + Element
{
    /// Makes the element vertically scrollable and overlays a scrollbar.
    #[track_caller]
    fn overflow_y_scrollbar(self) -> Scrollable<Self>
    where
        Self: Sized,
    {
        Scrollable {
            id: caller_id(),
            element: self,
        }
    }
}

impl<E: InteractiveElement + Styled + ParentElement + Element> ScrollableElement for E {}

/// The scroll area wrapper returned by [`ScrollableElement::overflow_y_scrollbar`].
#[derive(IntoElement)]
pub(crate) struct Scrollable<E: InteractiveElement + Styled + ParentElement + Element> {
    id: ElementId,
    element: E,
}

impl<E> Styled for Scrollable<E>
where
    E: InteractiveElement + Styled + ParentElement + Element,
{
    fn style(&mut self) -> &mut StyleRefinement {
        self.element.style()
    }
}

impl<E> ParentElement for Scrollable<E>
where
    E: InteractiveElement + Styled + ParentElement + Element,
{
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.element.extend(elements)
    }
}

impl<E> InteractiveElement for Scrollable<E>
where
    E: InteractiveElement + Styled + ParentElement + Element,
{
    fn interactivity(&mut self) -> &mut Interactivity {
        self.element.interactivity()
    }

    fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.element = self.element.track_focus(focus);
        self
    }
}

fn root_style_from<E>(element: &mut E) -> StyleRefinement
where
    E: Styled,
{
    let style = element.style();
    StyleRefinement {
        size: style.size.clone(),
        min_size: style.min_size.clone(),
        max_size: style.max_size.clone(),
        flex_grow: style.flex_grow,
        flex_shrink: style.flex_shrink,
        flex_basis: style.flex_basis,
        align_self: style.align_self,
        overflow: PointRefinement {
            x: None,
            y: Some(Overflow::Hidden),
        },
        ..Default::default()
    }
}

impl<E> RenderOnce for Scrollable<E>
where
    E: InteractiveElement + Styled + ParentElement + Element + 'static,
{
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let scroll_handle = window
            .use_keyed_state(self.id.clone(), cx, |_, _| ScrollHandle::default())
            .read(cx)
            .clone();
        let root_style = root_style_from(&mut self.element);
        let root_id = self.id.clone();
        let area_id = (self.id.clone(), "area");
        let content_id = (self.id.clone(), "content");
        let scrollbar_id = (self.id.clone(), "scrollbar");

        let mut content = self
            .element
            .id(content_id)
            .flex_none()
            .h_auto()
            .min_h_full();
        content.style().max_size.height = None;

        let scroll_area = div()
            .id(area_id)
            .size_full()
            .flex()
            .flex_col()
            .track_scroll(&scroll_handle)
            .overflow_y_scroll()
            .lock_scroll_axis()
            .child(content);

        div()
            .id(root_id)
            .size_full()
            .refine_style(&root_style)
            .relative()
            .flex()
            .flex_col()
            .child(ScrollBounce::new(
                (self.id.clone(), "bounce"),
                &scroll_handle,
                scroll_area,
            ))
            .child(
                div().absolute().inset_0().child(
                    Scrollbar::new(&scroll_handle)
                        .id(scrollbar_id)
                        .axis(ScrollbarAxis::Vertical)
                        // Rounded thumb ends in all states (gpui-base falls back to thumb.radius).
                        .styles(|s| s.thumb(|t| t.radius(px(8.))))
                        .viewport_from_layout(),
                ),
            )
    }
}
