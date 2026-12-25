//! Thunder's global search panel, backed by the local download list.
//!
//! The search button opens a 620×486 floating card (Thunder's 全局搜索
//! geometry): a borderless input with 清空 / close controls, a row of content
//! categories (全部, 视频, 音乐, 文档, 程序, 压缩包, 其他) replacing Thunder's
//! 综合 / 网址收藏 / 网页历史 / 下载 / 云盘 tabs, and results grouped under
//! 正在下载 / 已完成 / 回收站 instead of Thunder's 猜你想搜 / 下载 / 网页历史.
//! Each result keeps Thunder's locate icon on the right; pressing it closes
//! the panel and jumps to that task in the download list.

use std::ops::Range;

use gpui_kit::assets::IconName;
use gpui_kit::base::{ElementExt as _, h_flex, v_flex};
use gpui_kit::component::input::Input as BareInput;
use super::controls::HoverTip;
use gpui_kit::component::Icon;
use gpui_kit::component::Sizable as _;
use mdm_core::i18n::t as tr;
use mdm_core::{Category, Status, Task};

use crate::theme::Tokens;

use super::downloads::list;
use super::*;

const POPUP_WIDTH: f32 = 620.;
const POPUP_HEIGHT: f32 = 486.;
const HEADER_HEIGHT: f32 = 64.;
const TABS_HEIGHT: f32 = 40.;
const SECTION_HEIGHT: f32 = 24.;
const RESULT_HEIGHT: f32 = 34.;
const EDGE_PAD: f32 = 32.;

/// The search panel's content category tabs: 全部 plus the six built-in file
/// categories. (Thunder's search has web/bookmark/cloud tabs instead; MDM
/// only has local downloads, so the categories take their place.)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SearchTab {
    #[default]
    All,
    Category(Category),
}

impl SearchTab {
    pub(crate) const ALL: [SearchTab; 7] = [
        SearchTab::All,
        SearchTab::Category(Category::Video),
        SearchTab::Category(Category::Music),
        SearchTab::Category(Category::Documents),
        SearchTab::Category(Category::Programs),
        SearchTab::Category(Category::Compressed),
        SearchTab::Category(Category::Other),
    ];

    pub(crate) fn label(self) -> String {
        match self {
            SearchTab::All => tr("All").to_owned(),
            SearchTab::Category(category) => category.label().to_owned(),
        }
    }

    fn key(self) -> &'static str {
        match self {
            SearchTab::All => "search-tab-all",
            SearchTab::Category(Category::Video) => "search-tab-video",
            SearchTab::Category(Category::Music) => "search-tab-music",
            SearchTab::Category(Category::Documents) => "search-tab-documents",
            SearchTab::Category(Category::Programs) => "search-tab-programs",
            SearchTab::Category(Category::Compressed) => "search-tab-compressed",
            SearchTab::Category(Category::Other) => "search-tab-other",
        }
    }

    fn matches(self, task: &Task) -> bool {
        match self {
            SearchTab::All => true,
            SearchTab::Category(category) => search_category(task) == category,
        }
    }
}

/// A grouped video task counts as a video even though its row is named after
/// the folder; a single video task already has Video as its category.
fn search_category(task: &Task) -> Category {
    if task.is_video_group() || task.video_id.is_some() {
        Category::Video
    } else {
        task.category
    }
}

fn matches_query(task: &Task, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    // Only the visible task name counts as a hit: matching the stored source
    // URL or host made every URL with an "s" (or "http") show up for queries
    // whose keyword never appeared in the list at all.
    task.name.to_lowercase().contains(&query)
}

/// Byte ranges of every case-insensitive occurrence of `query` in `text`,
/// only when lowercasing preserves byte offsets (true for ASCII and CJK).
fn highlight_ranges(text: &str, query: &str) -> Vec<Range<usize>> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let lower = text.to_lowercase();
    if lower.len() != text.len() {
        return Vec::new();
    }
    let mut ranges = Vec::new();
    let mut from = 0;
    while from < lower.len() {
        let Some(found) = lower[from..].find(&query) else {
            break;
        };
        let start = from + found;
        let end = start + query.len();
        if text.is_char_boundary(start) && text.is_char_boundary(end) {
            ranges.push(start..end);
        }
        from = end;
    }
    ranges
}

fn highlighted_text(text: &str, query: &str, t: &Tokens) -> AnyElement {
    let ranges = highlight_ranges(text, query);
    if ranges.is_empty() {
        return div().child(text.to_owned()).into_any_element();
    }
    let highlights: Vec<_> = ranges
        .into_iter()
        .map(|range| {
            (
                range,
                HighlightStyle {
                    color: Some(t.accent.into()),
                    ..Default::default()
                },
            )
        })
        .collect();
    StyledText::new(text.to_owned())
        .with_highlights(highlights)
        .into_any_element()
}

impl Shell {
    /// Open Thunder's search panel with a clean input, focused for typing.
    pub(crate) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.plus_menu_open = false;
        self.sort_menu_open = false;
        self.done_filter_open = false;
        self.row_menu = None;
        self.context_menu = None;
        self.hover_tip = None;
        self.hover_row = None;
        self.search_open = true;
        self.search_tab = SearchTab::All;
        self.query.clear();
        self.search
            .update(cx, |state, cx| state.set_value("", window, cx));
        let focus = self.search.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Close the search panel, clearing its term and returning focus to the
    /// download list.
    pub(crate) fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_open = false;
        self.search_tab = SearchTab::All;
        self.query.clear();
        self.hover_tip = None;
        self.search
            .update(cx, |state, cx| state.set_value("", window, cx));
        window.focus(&self.focus.clone(), cx);
        cx.notify();
    }

    /// 清空: empty the search box and keep typing focus there.
    pub(crate) fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.query.clear();
        self.search
            .update(cx, |state, cx| state.set_value("", window, cx));
        let focus = self.search.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// 定位文件: close search, switch to the task's download tab, select its
    /// row and scroll it into view.
    pub(crate) fn locate_task(
        &mut self,
        task_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(task) = self.tasks.iter().find(|task| task.id == task_id) else {
            return;
        };
        let view = if task.trashed {
            View::Trash
        } else if task.status == Status::Done {
            View::Done
        } else {
            View::Unfinished
        };
        if matches!(view, View::Done) {
            // The task must be visible in 已完成 even if its filter hid it.
            self.done_filter = DoneFilter::All;
        }
        self.route = Route::Downloads(view);
        self.detail_panel = None;
        self.close_search(window, cx);
        self.selection.set(task_id);
        let visible = self.visible();
        if let Some(pos) = visible.iter().position(|ix| self.tasks[*ix].id == task_id) {
            self.list_scroll.scroll_to_item(pos, ScrollStrategy::Center);
        }
        cx.notify();
    }

    /// The 620×486 Thunder-style search card floating over the window.
    pub(crate) fn search_popup_view(
        &self,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let close_shell = cx.entity();
        let scrim = div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                close_shell.update(cx, |shell, cx| shell.close_search(window, cx));
            });
        let has_query = !self.query.trim().is_empty();
        let mut card = v_flex()
            .relative()
            .w(px(POPUP_WIDTH))
            // Thunder's search window is just the input row until something
            // is typed; clearing the text collapses it back to that row.
            .h(px(if has_query {
                POPUP_HEIGHT
            } else {
                HEADER_HEIGHT
            }))
            .rounded(px(18.))
            .bg(t.surface)
            .overflow_hidden()
            .occlude()
            .shadow(vec![
                gpui_kit::BoxShadow::new(
                    px(0.),
                    px(18.),
                    gpui_kit::hsla(0., 0., 0., if self.dark { 0.55 } else { 0.22 }),
                )
                .blur_radius(px(48.))
                .spread_radius(px(0.)),
            ])
            .child(self.search_header(t, cx));
        if has_query {
            card = card
                .child(
                    div()
                        .w_full()
                        .flex_shrink_0()
                        .pl(px(EDGE_PAD))
                        .pr(px(EDGE_PAD))
                        .child(div().w_full().h(px(1.)).bg(t.border)),
                )
                .child(self.search_tabs(t, cx))
                .child(self.search_body(t, cx));
        }
        // Keep the card's top edge fixed at the full panel's top: the
        // input-only state must not jump to the middle of the window, and
        // typing/collapsing results grows and shrinks downward from it.
        let anchor = div()
            .w(px(POPUP_WIDTH))
            .h(px(POPUP_HEIGHT))
            .flex()
            .flex_col()
            .items_start()
            .child(card);
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(scrim)
            .child(anchor)
            .into_any_element()
    }

    /// The top row: borderless search field, 清空, hairline divider and close X.
    fn search_header(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let clear_shell = cx.entity();
        let close_shell = cx.entity();
        let has_query = !self.query.is_empty();
        h_flex()
            .w_full()
            .h(px(HEADER_HEIGHT))
            .flex_shrink_0()
            .items_center()
            .pl(px(EDGE_PAD))
            .pr(px(EDGE_PAD))
            .gap(px(16.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pl(px(7.))
                    .child(
                        BareInput::new(&self.search)
                            .w_full()
                            .text_size(rems(1.0))
                            .text_color(t.text_primary),
                    ),
            )
            .when(has_query, |this| {
                this.child(
                    div()
                        .id("search-clear")
                        .role(Role::Button)
                        .aria_label(tr("Clear"))
                        .flex_shrink_0()
                        .cursor_pointer()
                        .px(px(4.))
                        .py(px(6.))
                        .text_size(rems(0.875))
                        .text_color(t.text_secondary)
                        .hover(move |s| s.text_color(t.text_primary))
                        .on_click(move |_, window, cx| {
                            clear_shell.update(cx, |shell, cx| shell.clear_search(window, cx));
                        })
                        .child(tr("Clear")),
                )
                .child(div().w(px(1.)).h(px(16.)).flex_shrink_0().bg(t.border_strong))
            })
            .child(
                div()
                    .id("search-close")
                    .role(Role::Button)
                    .aria_label(tr("Close"))
                    .w(px(30.))
                    .h(px(30.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.neutral_soft))
                    .on_click(move |_, window, cx| {
                        close_shell.update(cx, |shell, cx| shell.close_search(window, cx));
                    })
                    .child(
                        Icon::new(IconName::Close)
                            .with_size(px(20.))
                            .text_color(t.text_primary),
                    ),
            )
            .into_any_element()
    }

    /// Thunder's search category tabs, in place of its web/cloud tabs.
    fn search_tabs(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let shell = cx.entity();
        h_flex()
            .w_full()
            .h(px(TABS_HEIGHT))
            .flex_shrink_0()
            .items_center()
            .pl(px(EDGE_PAD))
            .pr(px(EDGE_PAD))
            .gap(px(32.))
            .children(SearchTab::ALL.into_iter().map(move |tab| {
                let active = self.search_tab == tab;
                let shell = shell.clone();
                let label = tab.label();
                div()
                    .id(tab.key())
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .h_full()
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .text_size(rems(0.875))
                    .when(active, |this| {
                        this.font_semibold().text_color(t.text_primary)
                    })
                    .when(!active, |this| {
                        this.text_color(t.text_secondary)
                            .hover(move |s| s.text_color(t.text_primary))
                    })
                    .on_click(move |_, _, cx| {
                        shell.update(cx, |shell, cx| {
                            shell.search_tab = tab;
                            cx.notify();
                        });
                    })
                    .child(label)
            }))
            .into_any_element()
    }

    /// The results area: empty prompt or sections of 正在下载 / 已完成 / 回收站.
    fn search_body(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let query = self.query.trim().to_owned();
        let sections = self.search_sections(&query);
        if sections.is_empty() {
            return self.search_empty(t, tr("No matching downloads"));
        }
        let mut results = v_flex().w_full();
        for (label, rows) in sections {
            results = results.child(
                h_flex()
                    .w_full()
                    .h(px(SECTION_HEIGHT))
                    .flex_shrink_0()
                    .items_center()
                    .pl(px(EDGE_PAD))
                    .pr(px(EDGE_PAD))
                    .bg(t.badge_bg)
                    .child(
                        div()
                            .text_size(rems(0.8125))
                            .text_color(t.text_label)
                            .child(label),
                    ),
            );
            for index in rows {
                results = results.child(self.search_result_row(t, index, &query, cx));
            }
        }
        div()
            .id("search-results-scroll")
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .child(results)
            .into_any_element()
    }

    fn search_empty(&self, t: &Tokens, text: &str) -> AnyElement {
        v_flex()
            .w_full()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .child(
                Icon::new(IconName::Search)
                    .with_size(px(40.))
                    .text_color(t.text_tertiary),
            )
            .child(
                div()
                    .text_size(rems(0.875))
                    .text_color(t.text_tertiary)
                    .child(text.to_owned()),
            )
            .into_any_element()
    }

    /// The matching rows per status section, in Thunder's section order.
    fn search_sections(&self, query: &str) -> Vec<(String, Vec<usize>)> {
        let mut downloading = Vec::new();
        let mut finished = Vec::new();
        let mut trash = Vec::new();
        for (index, task) in self.tasks.iter().enumerate() {
            if !self.search_tab.matches(task) || !matches_query(task, query) {
                continue;
            }
            if task.trashed {
                trash.push(index);
            } else if task.status == Status::Done {
                finished.push(index);
            } else {
                downloading.push(index);
            }
        }
        let mut sections = Vec::new();
        if !downloading.is_empty() {
            sections.push((tr("Downloading").to_owned(), downloading));
        }
        if !finished.is_empty() {
            sections.push((tr("Finished").to_owned(), finished));
        }
        if !trash.is_empty() {
            sections.push((tr("Recycle bin").to_owned(), trash));
        }
        sections
    }

    /// One Thunder-style result row: file-kind icon, highlighted name and the
    /// right-hand 定位文件 icon that jumps to the row in the task list.
    fn search_result_row(
        &self,
        t: &Tokens,
        index: usize,
        query: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(task) = self.tasks.get(index) else {
            return div().into_any_element();
        };
        let task_id = task.id;
        let name = task.name.clone();
        let icon = list::icon_for(task);
        let locate_color = if self.dark {
            t.text_tertiary
        } else {
            t.border_strong
        };
        let locate_shell = cx.entity();
        let hover_shell = locate_shell.clone();
        let tip_text = tr("Locate file").to_owned();
        let tip_clear = tip_text.clone();
        let locate_bounds: std::rc::Rc<std::cell::Cell<Option<gpui_kit::Bounds<Pixels>>>> =
            std::rc::Rc::new(std::cell::Cell::new(None));
        let locate_bounds_cell = locate_bounds.clone();
        h_flex()
            .id(ElementId::Name(format!("search-row-{task_id}").into()))
            .w_full()
            .h(px(RESULT_HEIGHT))
            .flex_shrink_0()
            .items_center()
            .pl(px(EDGE_PAD))
            .pr(px(24.))
            .gap(px(9.))
            .hover(move |s| s.bg(t.menu_hover))
            .child(
                img(icon)
                    .w(px(18.))
                    .h(px(18.))
                    .flex_shrink_0(),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(rems(0.875))
                    .text_color(t.text_primary)
                    .child(highlighted_text(&name, query, t)),
            )
            .child(
                div()
                    .id(ElementId::Name(format!("search-locate-{task_id}").into()))
                    .role(Role::Button)
                    .aria_label(tr("Locate file"))
                    .w(px(30.))
                    .h(px(30.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.neutral_soft))
                    .on_prepaint(move |bounds, _window, _cx| {
                        locate_bounds_cell.set(Some(bounds));
                    })
                    .on_hover(move |hovered, window, cx| {
                        let tip_text = tip_text.clone();
                        let tip_clear = tip_clear.clone();
                        let locate_bounds = locate_bounds.clone();
                        hover_shell.update(cx, |shell, cx| {
                            if *hovered {
                                let tip = locate_bounds
                                    .get()
                                    .map(|bounds| HoverTip::new(tip_text.clone(), bounds))
                                    .unwrap_or_else(|| {
                                        HoverTip::at_pointer(
                                            tip_text,
                                            window.mouse_position(),
                                            30.0,
                                        )
                                    });
                                shell.hover_tip = Some(tip);
                                cx.notify();
                            } else if shell
                                .hover_tip
                                .as_ref()
                                .is_some_and(|hover| hover.text.as_ref() == tip_clear)
                            {
                                shell.hover_tip = None;
                                cx.notify();
                            }
                        });
                    })
                    .on_click(move |_, window, cx| {
                        locate_shell.update(cx, |shell, cx| {
                            shell.locate_task(task_id, window, cx);
                        });
                    })
                    .child(
                        Icon::new(IconName::LocateFixed)
                            .with_size(px(20.))
                            .text_color(locate_color),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{highlight_ranges, matches_query, SearchTab};
    use mdm_core::{Category, Task};

    #[test]
    fn search_matches_only_the_visible_task_name() {
        let mut task = Task::new(1, "report.pdf", "/tmp");
        task.host = "example.com".into();
        task.source = "https://example.com/path?sid=s".into();
        assert!(matches_query(&task, "PDF"));
        assert!(!matches_query(&task, "example"));
        assert!(!matches_query(&task, "s"));
    }

    #[test]
    fn highlight_ranges_find_every_occurrence() {
        assert_eq!(highlight_ranges("Alpha beta ALPHA", "alpha"), vec![0..5, 11..16]);
        assert_eq!(highlight_ranges("中文视频中文", "中文"), vec![0..6, 12..18]);
        assert!(highlight_ranges("Alpha", " ").is_empty());
    }

    #[test]
    fn category_tabs_cover_all_and_every_builtin_category() {
        assert_eq!(SearchTab::ALL.len(), Category::ALL.len() + 1);
        assert_eq!(SearchTab::ALL[0], SearchTab::All);
        for category in Category::ALL {
            assert!(SearchTab::ALL.contains(&SearchTab::Category(category)));
        }
    }
}
