//! The shell: one window, one sidebar, a route inside it.
//!
//! Nothing here opens a second window. Downloads, the settings (three columns:
//! sidebar, sections, content — PLAN.md §2.2), queues and the scheduler all
//! swap the same content area.

use crate::theme::{self, Tokens, layout};
use gpui_kit::base::StyledExt as _;
use gpui_kit::component::{TitleBar, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::StatefulInteractiveElement as _;
use gpui_kit::*;

/// What the content area shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Route {
    Downloads,
    Settings(Section),
    Queues,
    Scheduler,
}

/// The settings sections: the twelve pages the egui program had, plus
/// Appearance (light/dark, accent, density).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    General,
    Appearance,
    FileTypes,
    SaveTo,
    Downloads,
    Connection,
    Proxy,
    Logins,
    Accounts,
    Sounds,
    Regional,
    Archives,
    Remote,
}

impl Section {
    pub const ALL: [Section; 13] = [
        Section::General,
        Section::Appearance,
        Section::FileTypes,
        Section::SaveTo,
        Section::Downloads,
        Section::Connection,
        Section::Proxy,
        Section::Logins,
        Section::Accounts,
        Section::Sounds,
        Section::Regional,
        Section::Archives,
        Section::Remote,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Section::General => "通用",
            Section::Appearance => "外观",
            Section::FileTypes => "文件类型",
            Section::SaveTo => "保存位置",
            Section::Downloads => "下载",
            Section::Connection => "连接",
            Section::Proxy => "代理 / Socks",
            Section::Logins => "站点登录",
            Section::Accounts => "账户",
            Section::Sounds => "声音",
            Section::Regional => "区域",
            Section::Archives => "压缩包",
            Section::Remote => "远程控制",
        }
    }
}

pub struct Shell {
    route: Route,
    dark: bool,
}

impl Shell {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self {
            route: start_route(),
            dark: std::env::var_os("MDM_DARK").is_some(),
        }
    }

    fn go(&mut self, route: Route, cx: &mut Context<Self>) {
        self.route = route;
        cx.notify();
    }

    fn tokens(&self) -> Tokens {
        theme::of(self.dark)
    }
}

/// Where the window starts. The screenshot harness (PLAN.md §7) and quick
/// hands-on checks pick a route with `MDM_START_ROUTE=settings:appearance`
/// and a mode with `MDM_DARK=1`; a normal launch starts on the downloads.
fn start_route() -> Route {
    let Ok(value) = std::env::var("MDM_START_ROUTE") else {
        return Route::Downloads;
    };
    let Some((page, name)) = value.split_once(':') else {
        return Route::Downloads;
    };
    if page != "settings" {
        return Route::Downloads;
    }
    Section::ALL
        .into_iter()
        .find(|s| format!("{s:?}").eq_ignore_ascii_case(name))
        .map(Route::Settings)
        .unwrap_or(Route::Downloads)
}

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.tokens();
        v_flex()
            .size_full()
            .bg(t.canvas)
            .text_color(t.text_primary)
            .text_size(px(13.))
            .child(self.title_bar(&t, cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(self.sidebar(&t, cx))
                    .child(self.content(&t, cx)),
            )
    }
}

impl Shell {
    /// The unified title bar: title, search, speed, New.
    fn title_bar(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        TitleBar::new()
            .h(layout::TITLE_H)
            .bg(t.canvas)
            .text_color(t.text_primary)
            .border_color(t.border)
            .child(
                h_flex()
                    .flex_1()
                    .gap_3()
                    .items_center()
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_semibold()
                            .child("Mister Download Manager"),
                    )
                    .child(
                        h_flex()
                            .w(px(280.))
                            .flex_shrink_0()
                            .h(px(28.))
                            .px_2()
                            .gap_2()
                            .items_center()
                            .rounded(layout::RADIUS_MD)
                            .border_1()
                            .border_color(t.border)
                            .bg(t.surface_sunken)
                            .child(div().text_color(t.text_tertiary).child("搜索、粘贴链接即添加"))
                            .child(div().ml_auto().text_xs().text_color(t.text_tertiary).child("⌘K")),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_color(t.accent)
                            .child("↓ 12.4 MB/s"),
                    )
                    .child(
                        div()
                            .px_3()
                            .h(px(28.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .rounded(layout::RADIUS_MD)
                            .bg(t.accent)
                            .text_color(t.accent_fg)
                            .child("＋ 新建"),
                    )
                    .child(
                        div()
                            .w(px(28.))
                            .h(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(layout::RADIUS_MD)
                            .text_color(t.text_secondary)
                            .hover(|s| s.bg(t.surface_sunken))
                            .id("theme-toggle")
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.dark = !this.dark;
                                cx.notify();
                            }))
                            .child(if self.dark { "☀" } else { "☾" }),
                    ),
            )
    }

    /// The navigation column. Its foot holds Settings, which swaps the content
    /// area for the settings rather than the sidebar itself.
    fn sidebar(&self, t: &Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let on_downloads = !matches!(self.route, Route::Settings(_));
        v_flex()
            .w(layout::SIDEBAR_W)
            .h_full()
            .flex_shrink_0()
            .bg(t.surface_sunken)
            .border_r_1()
            .border_color(t.border)
            .p_2()
            .gap_0p5()
            .child(self.nav_row(t, "全部", "128", on_downloads, cx, Route::Downloads))
            .child(self.nav_row(t, "未完成", "14", false, cx, Route::Downloads))
            .child(self.nav_row(t, "已完成", "106", false, cx, Route::Downloads))
            .child(self.nav_row(t, "出错", "8", false, cx, Route::Downloads))
            .child(divider(t))
            .child(nav_group(t, "分类"))
            .child(nav_sub(t, "视频", "34"))
            .child(nav_sub(t, "音乐", "12"))
            .child(nav_sub(t, "文档", "41"))
            .child(nav_group(t, "队列"))
            .child(self.nav_row(t, "计划任务", "23:00", false, cx, Route::Scheduler))
            .child(divider(t))
            .child(self.nav_row(
                t,
                "设置",
                "⌘,",
                matches!(self.route, Route::Settings(_)),
                cx,
                Route::Settings(Section::General),
            ))
    }

    fn nav_row(
        &self,
        t: &Tokens,
        label: &'static str,
        trailing: &'static str,
        active: bool,
        cx: &mut Context<Self>,
        route: Route,
    ) -> impl IntoElement {
        h_flex()
            .h(px(30.))
            .px_2()
            .rounded(layout::RADIUS_MD)
            .justify_between()
            .items_center()
            .when(active, |this| this.bg(t.accent_soft).text_color(t.accent))
            .when(!active, |this| this.text_color(t.text_secondary))
            .hover(|s| s.bg(t.accent_soft))
            .id(label)
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.go(route, cx);
            }))
            .child(div().child(label))
            .child(div().text_xs().text_color(t.text_tertiary).child(trailing))
    }

    fn content(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        match self.route {
            Route::Settings(section) => self.settings(t, section, cx).into_any_element(),
            _ => self.downloads(t).into_any_element(),
        }
    }
}

// ---- downloads -------------------------------------------------------------------------

const SAMPLE_ROWS: &[(&str, &str, &str, f32, Chip)] = &[
    (
        "ubuntu-24.04.1-desktop-amd64.iso",
        "3.2 MB/s · 剩 8 分 · 16 连接",
        "下载中",
        0.68,
        Chip::Active,
    ),
    (
        "Big.Buck.Bunny.4K.mkv",
        "1.8 GB · 今天 09:41",
        "已完成",
        1.0,
        Chip::Done,
    ),
    (
        "llama-3.1-8b-instruct.safetensors",
        "15.2 GB · 队列 2/5",
        "等待",
        0.0,
        Chip::Idle,
    ),
    (
        "Site.Rip.1080p.mkv",
        "已重试 3 次 · 点按续传",
        "连接中断",
        0.41,
        Chip::Failed,
    ),
];

#[derive(Clone, Copy)]
enum Chip {
    Active,
    Done,
    Idle,
    Failed,
}

impl Chip {
    fn look(self, t: &Tokens) -> (Rgba, Rgba) {
        match self {
            Chip::Active => (t.accent_soft, t.accent),
            Chip::Done => (t.success_soft, t.success),
            Chip::Idle => (t.neutral_soft, t.text_secondary),
            Chip::Failed => (t.danger_soft, t.danger),
        }
    }
}

impl Shell {
    fn downloads(&self, t: &Tokens) -> impl IntoElement {
        h_flex()
            .flex_1()
            .min_w_0()
            .items_stretch()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        h_flex()
                            .h(px(44.))
                            .px_4()
                            .items_center()
                            .justify_between()
                            .border_b_1()
                            .border_color(t.border)
                            .child(div().font_semibold().child("全部下载"))
                            .child(div().text_xs().text_color(t.text_tertiary).child("行视图")),
                    )
                    .child(
                        v_flex()
                            .p_3()
                            .gap_1()
                            .children(SAMPLE_ROWS.iter().map(|(name, meta, status, progress, chip)| {
                                self.task_row(t, name, meta, status, *progress, *chip)
                            })),
                    ),
            )
            .child(self.detail(t))
    }

    fn task_row(
        &self,
        t: &Tokens,
        name: &'static str,
        meta: &'static str,
        status: &'static str,
        progress: f32,
        chip: Chip,
    ) -> impl IntoElement {
        let (chip_bg, chip_fg) = chip.look(t);
        v_flex()
            .p_3()
            .gap_2()
            .rounded(layout::RADIUS_LG)
            .border_1()
            .border_color(t.border)
            .bg(t.surface)
            .hover(|s| s.border_color(t.border_strong))
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(24.))
                            .h(px(24.))
                            .rounded(layout::RADIUS_MD)
                            .bg(t.accent_soft)
                            .border_1()
                            .border_color(t.accent),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(
                        div()
                            .px_2()
                            .rounded(layout::RADIUS_SM)
                            .bg(chip_bg)
                            .text_color(chip_fg)
                            .text_xs()
                            .child(status),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .h(px(4.))
                            .rounded_full()
                            .bg(t.track)
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(progress))
                                    .rounded_full()
                                    .bg(if progress >= 1.0 { t.success } else { t.accent }),
                            ),
                    )
                    .child(div().text_xs().text_color(t.text_tertiary).child(meta)),
            )
    }

    fn detail(&self, t: &Tokens) -> impl IntoElement {
        v_flex()
            .w(layout::DETAIL_W)
            .h_full()
            .flex_shrink_0()
            .border_l_1()
            .border_color(t.border)
            .p_4()
            .gap_3()
            .child(div().font_semibold().child("ubuntu-24.04.1.iso"))
            .child(div().text_xs().text_color(t.text_tertiary).child("4.7 GB · HTTP"))
            .child(
                v_flex()
                    .gap_1()
                    .child(div().text_xs().text_color(t.text_tertiary).child("分段"))
                    .child(h_flex().gap_0p5().children((0..12).map(|i| {
                        div()
                            .flex_1()
                            .h(px(14.))
                            .rounded(layout::RADIUS_SM)
                            .bg(if i % 3 == 1 { t.accent_soft } else { t.accent })
                    }))),
            )
            .child(field(t, "连接", "16 / 32"))
            .child(field(t, "服务器", "mirrors.ed.ac.uk"))
            .child(field(t, "校验", "SHA-256"))
            .child(field(t, "保存到", "~/Downloads"))
    }
}

// ---- settings (three columns) ----------------------------------------------------------

impl Shell {
    /// The settings: the sidebar stays, then a section column, then the page.
    fn settings(&self, t: &Tokens, section: Section, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .flex_1()
            .min_w_0()
            .items_stretch()
            .child(
                v_flex()
                    .w(layout::SECTIONS_W)
                    .h_full()
                    .flex_shrink_0()
                    .border_r_1()
                    .border_color(t.border)
                    .bg(t.surface)
                    .p_2()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .h(px(28.))
                            .px_2()
                            .mb_2()
                            .items_center()
                            .rounded(layout::RADIUS_MD)
                            .border_1()
                            .border_color(t.border)
                            .text_color(t.text_tertiary)
                            .text_xs()
                            .child("⌘F 搜索设置"),
                    )
                    .children(Section::ALL.into_iter().map(|s| {
                        h_flex()
                            .h(px(30.))
                            .px_2()
                            .rounded(layout::RADIUS_MD)
                            .items_center()
                            .when(s == section, |this| {
                                this.bg(t.accent_soft).text_color(t.accent)
                            })
                            .when(s != section, |this| this.text_color(t.text_secondary))
                            .hover(|st| st.bg(t.surface_sunken))
                            .id(s.label())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.go(Route::Settings(s), cx);
                            }))
                            .child(s.label())
                    })),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .bg(t.canvas)
                    .p_6()
                    .gap_4()
                    .child(div().text_size(px(20.)).font_semibold().child(section.label()))
                    .child(section_body(t, section)),
            )
    }
}

fn section_body(t: &Tokens, section: Section) -> AnyElement {
    match section {
        Section::Appearance => v_flex()
            .gap_4()
            .child(setting_group(
                t,
                "主题",
                "跟随系统，或固定其一。",
                h_flex()
                    .gap_1()
                    .child(segment(t, "浅色", true))
                    .child(segment(t, "深色", false))
                    .child(segment(t, "跟随系统", false)),
            ))
            .child(setting_group(
                t,
                "密度",
                "列表每行的高度。",
                h_flex()
                    .gap_1()
                    .child(segment(t, "紧凑", false))
                    .child(segment(t, "标准", true))
                    .child(segment(t, "舒适", false)),
            ))
            .into_any_element(),
        _ => v_flex()
            .gap_4()
            .child(setting_group(
                t,
                section.label(),
                "这一页的选项在 M3 迁入。",
                div().child(""),
            ))
            .into_any_element(),
    }
}

fn setting_group(
    t: &Tokens,
    title: &'static str,
    hint: &'static str,
    control: impl IntoElement,
) -> impl IntoElement {
    v_flex()
        .gap_2()
        .p_4()
        .rounded(layout::RADIUS_XL)
        .border_1()
        .border_color(t.border)
        .bg(t.surface)
        .child(div().font_semibold().child(title))
        .child(div().text_xs().text_color(t.text_tertiary).child(hint))
        .child(control)
}

fn segment(t: &Tokens, label: &'static str, active: bool) -> impl IntoElement {
    div()
        .px_3()
        .h(px(26.))
        .flex()
        .items_center()
        .rounded(layout::RADIUS_MD)
        .border_1()
        .when(active, |this| {
            this.border_color(t.accent).bg(t.accent_soft).text_color(t.accent)
        })
        .when(!active, |this| this.border_color(t.border).text_color(t.text_secondary))
        .child(label)
}

// ---- small pieces ----------------------------------------------------------------------

fn nav_group(t: &Tokens, label: &'static str) -> impl IntoElement {
    h_flex()
        .h(px(28.))
        .px_2()
        .items_center()
        .text_color(t.text_secondary)
        .child(label)
}

fn nav_sub(t: &Tokens, label: &'static str, trailing: &'static str) -> impl IntoElement {
    h_flex()
        .h(px(28.))
        .pl(px(20.))
        .pr_2()
        .rounded(layout::RADIUS_MD)
        .justify_between()
        .items_center()
        .text_color(t.text_secondary)
        .child(div().child(label))
        .child(div().text_xs().text_color(t.text_tertiary).child(trailing))
}

fn divider(t: &Tokens) -> impl IntoElement {
    div().h(px(1.)).my_2().mx_1().bg(t.border)
}

fn field(t: &Tokens, name: &'static str, value: &'static str) -> impl IntoElement {
    h_flex()
        .justify_between()
        .items_center()
        .child(div().text_xs().text_color(t.text_tertiary).child(name))
        .child(div().text_xs().child(value))
}
