//! Mister Download Manager's GPUI interface.
//!
//! M0 scope: the shell only — one window, the unified title bar, and the three
//! columns of the download view (sidebar / list / detail), with text in both
//! Latin and CJK to prove fonts shape correctly. Nothing here reaches the
//! engine yet; the crates and the layout come first.

use gpui_kit::base::StyledExt as _;
use gpui_kit::component::{TitleBar, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// The window's default size, in logical pixels.
const WINDOW_W: f32 = 1180.0;
const WINDOW_H: f32 = 760.0;
/// Below this the settings section column folds into a dropdown (PLAN.md §2.2).
const WINDOW_MIN_W: f32 = 880.0;
const WINDOW_MIN_H: f32 = 520.0;
/// The unified title bar: room for the traffic lights, then search, speed, New.
const TITLE_H: f32 = 56.0;

const SIDEBAR_W: f32 = 248.0;
const DETAIL_W: f32 = 340.0;

/// Opens the main window. Call after [`gpui_kit::init`].
pub fn open_main_window(cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(WINDOW_W), px(WINDOW_H)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(WINDOW_MIN_W), px(WINDOW_MIN_H))),
        ..TitleBar::window_options()
    };
    gpui_kit::open_window(options, cx, |_window, cx| cx.new(Shell::new))
        .expect("could not open the main window");
}

/// The main window's content: title bar over the three columns.
struct Shell;

impl Shell {
    fn new(_cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .bg(rgb(0xffffff))
            .text_color(rgb(0x16181d))
            .text_sm()
            .child(
                TitleBar::new()
                    .h(px(TITLE_H))
                    .child(div().pl_4().font_semibold().child("Mister Download Manager")),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(sidebar())
                    .child(download_list())
                    .child(detail()),
            )
    }
}

/// The navigation column: the views, then categories, queues, the scheduler,
/// and Settings at the foot.
fn sidebar() -> impl IntoElement {
    v_flex()
        .w(px(SIDEBAR_W))
        .h_full()
        .flex_shrink_0()
        .bg(rgb(0xf5f6f8))
        .border_r_1()
        .border_color(rgb(0xe3e5e9))
        .p_2()
        .gap_0p5()
        .child(nav_row("全部", "128", true))
        .child(nav_row("未完成", "14", false))
        .child(nav_row("已完成", "106", false))
        .child(nav_row("出错", "8", false))
        .child(divider())
        .child(nav_group("分类"))
        .child(nav_row_indent("视频", "34"))
        .child(nav_row_indent("音乐", "12"))
        .child(nav_row_indent("文档", "41"))
        .child(nav_group("队列"))
        .child(nav_row("计划任务", "23:00", false))
        .child(divider())
        .child(nav_row("设置", "⌘,", false))
}

fn nav_row(label: &'static str, trailing: &'static str, active: bool) -> impl IntoElement {
    h_flex()
        .h(px(30.))
        .px_2()
        .rounded_md()
        .justify_between()
        .items_center()
        .when(active, |this| this.bg(rgb(0xe6f1fb)).text_color(rgb(0x185fa5)))
        .when(!active, |this| this.text_color(rgb(0x3c424e)))
        .child(div().child(label))
        .child(div().text_xs().text_color(rgb(0x8a909c)).child(trailing))
}

fn nav_row_indent(label: &'static str, trailing: &'static str) -> impl IntoElement {
    h_flex()
        .h(px(28.))
        .pl(px(20.))
        .pr_2()
        .rounded_md()
        .justify_between()
        .items_center()
        .text_color(rgb(0x5b6270))
        .child(div().child(label))
        .child(div().text_xs().text_color(rgb(0x9aa0ac)).child(trailing))
}

fn nav_group(label: &'static str) -> impl IntoElement {
    h_flex()
        .h(px(28.))
        .px_2()
        .items_center()
        .text_color(rgb(0x5b6270))
        .child(div().child(label))
}

fn divider() -> impl IntoElement {
    div()
        .h(px(1.))
        .my_2()
        .mx_1()
        .bg(rgb(0xe3e5e9))
}

/// The download list: row view for now, the table view comes with M2.
fn download_list() -> impl IntoElement {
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
                .border_color(rgb(0xeef0f3))
                .child(div().font_semibold().child("全部下载"))
                .child(div().text_xs().text_color(rgb(0x8a909c)).child("行视图")),
        )
        .child(
            v_flex()
                .p_3()
                .gap_1()
                .child(task_row(
                    "ubuntu-24.04.1-desktop-amd64.iso",
                    "3.2 MB/s · 剩 8 分 · 16 连接",
                    "下载中",
                    0.68,
                    Chip::Active,
                ))
                .child(task_row(
                    "Big.Buck.Bunny.4K.mkv",
                    "1.8 GB · 今天 09:41",
                    "已完成",
                    1.0,
                    Chip::Done,
                ))
                .child(task_row(
                    "llama-3.1-8b-instruct.safetensors",
                    "15.2 GB · 队列 2/5",
                    "等待",
                    0.0,
                    Chip::Idle,
                ))
                .child(task_row(
                    "Site.Rip.1080p.mkv",
                    "已重试 3 次 · 点按续传",
                    "连接中断",
                    0.41,
                    Chip::Failed,
                )),
        )
}

#[derive(Clone, Copy)]
enum Chip {
    Active,
    Done,
    Idle,
    Failed,
}

impl Chip {
    fn look(self) -> (&'static str, u32, u32) {
        match self {
            Chip::Active => ("下载中", 0xe6f1fb, 0x185fa5),
            Chip::Done => ("已完成", 0xeaf3de, 0x3b6d11),
            Chip::Idle => ("等待", 0xf0f2f5, 0x5b6270),
            Chip::Failed => ("连接中断", 0xfcebeb, 0xa32d2d),
        }
    }
}

fn task_row(
    name: &'static str,
    meta: &'static str,
    status: &'static str,
    progress: f32,
    chip: Chip,
) -> impl IntoElement {
    let (_, chip_bg, chip_fg) = chip.look();
    v_flex()
        .p_3()
        .gap_2()
        .rounded_lg()
        .border_1()
        .border_color(rgb(0xeef0f3))
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .w(px(24.))
                        .h(px(24.))
                        .rounded_md()
                        .bg(rgb(0xe6f1fb))
                        .border_1()
                        .border_color(rgb(0xb5d4f4)),
                )
                .child(div().flex_1().min_w_0().truncate().child(name))
                .child(
                    div()
                        .px_2()
                        .rounded_sm()
                        .bg(rgb(chip_bg))
                        .text_color(rgb(chip_fg))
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
                        .bg(rgb(0xe8eaee))
                        .child(
                            div()
                                .h_full()
                                .w(relative(progress))
                                .rounded_full()
                                .bg(rgb(0x185fa5)),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(0x6b7280))
                        .child(meta),
                ),
        )
}

/// The detail panel: one download's segments, connections, checksum, log.
fn detail() -> impl IntoElement {
    v_flex()
        .w(px(DETAIL_W))
        .h_full()
        .flex_shrink_0()
        .border_l_1()
        .border_color(rgb(0xe3e5e9))
        .p_4()
        .gap_3()
        .child(div().font_semibold().child("ubuntu-24.04.1.iso"))
        .child(div().text_xs().text_color(rgb(0x8a909c)).child("4.7 GB · HTTP"))
        .child(
            v_flex()
                .gap_1()
                .child(div().text_xs().text_color(rgb(0x8a909c)).child("分段"))
                .child(
                    h_flex()
                        .gap_0p5()
                        .children((0..12).map(|i| {
                            div()
                                .flex_1()
                                .h(px(14.))
                                .rounded_sm()
                                .bg(match i % 3 {
                                    1 => rgb(0xb5d4f4),
                                    _ => rgb(0x185fa5),
                                })
                        })),
                ),
        )
        .child(field("连接", "16 / 32"))
        .child(field("服务器", "mirrors.ed.ac.uk"))
        .child(field("校验", "SHA-256"))
        .child(field("保存到", "~/Downloads"))
}

fn field(name: &'static str, value: &'static str) -> impl IntoElement {
    h_flex()
        .justify_between()
        .items_center()
        .child(div().text_xs().text_color(rgb(0x8a909c)).child(name))
        .child(div().text_xs().child(value))
}
