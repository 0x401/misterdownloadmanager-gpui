//! Every surface the app can show, on one page — a developer's review canvas.
//!
//! `MDM_CANVAS=1` opens this in place of the list: `MDM_CANVAS=1 cargo run`
//! (or the debug program with the variable set) shows the downloads window in
//! its five states, the Add sheet's shapes, the five settings tabs and the
//! dialogs that normally float over them, each at the size of the window it
//! really lives in. A frame is built by the *same* function the real window
//! uses — `Shell::sidebar`, `content`, `add_window_content`,
//! `settings_window_content`, `confirm_dialog_view`, `toast_view` — with mock
//! rows only so that a state which needs data has something to draw. Rows are
//! put back as soon as the page is built: nothing here is saved, downloaded or
//! started.
//!
//! The point is structure: a frame that sits wrong here sits wrong in its own
//! window, and the function that built it names the file to open.

use gpui_kit::base::StyledExt as _;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::*;

use crate::shell::ScrollableElement as _;

use mdm_core::{Segment, Task};

use crate::shell::{ConfirmDialog, ConfirmKind, DoneFilter, SimpleTab, ToastKind, ToastState};
use crate::shell::View as ListView;
use crate::{Route, Shell, Tokens};

/// The list window's own size, so a frame is 1:1 with the real thing.
const LIST_W: f32 = 1120.;
const LIST_H: f32 = 700.;
/// The Add sheet's two heights (with and without its file table) and the
/// second dialog's size; both come from `Shell::add_window_size`.
const ADD_W: f32 = 596.;
const ADD_TABLE_H: f32 = 586.;
const ADD_PLAIN_H: f32 = 330.;
const PICK_W: f32 = 520.;
const PICK_H: f32 = 640.;
/// The settings window's size, as `settings_window.rs` opens it.
const SETTINGS_W: f32 = 620.;
const SETTINGS_H: f32 = 680.;

/// Whether the ordinary window draws the structure outlines too
/// (`MDM_OUTLINE=1`); the canvas page always does.
fn outline_on() -> bool {
    std::env::var("MDM_OUTLINE").is_ok_and(|v| !v.is_empty() && v != "0")
}

/// The outline's colour: strong enough to read over both themes' greys and
/// translucently enough that the content under it stays visible.
fn outline_ink() -> Hsla {
    rgba(0xff2bd699).into()
}

/// Whether this launch is the review canvas rather than the list window.
pub(crate) fn is_canvas() -> bool {
    std::env::var("MDM_CANVAS").is_ok_and(|v| !v.is_empty() && v != "0")
}

pub(crate) struct Canvas {
    shell: Entity<Shell>,
    /// The whole app on one page; off, this is the ordinary list window.
    all: bool,
    /// `MDM_CANVAS=list|add|settings|dialogs` opens just that group, for
    /// reviewing one part without scrolling; `1` or `all` is everything.
    only: Option<String>,
}

impl Canvas {
    pub(crate) fn new(shell: Entity<Shell>, cx: &mut Context<Self>) -> Self {
        let only = std::env::var("MDM_CANVAS").ok().filter(|v| {
            !v.is_empty() && v != "0" && v != "1" && v != "all"
        });
        // A `uniform_list` measures its viewport on the frame it is first
        // painted and asks for another one, so the rows fill in on a second
        // pass; the outlines read the frame *before* them, so they need one
        // too. Nothing else would notify the window, so it redraws a few times
        // after it opens.
        if is_canvas() || outline_on() {
            cx.spawn(async move |this, cx| {
                for _ in 0..4 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(150))
                    .await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        // The canvas's rows are set once: a virtual list reads them when it
        // *paints*, not when the page is built, so they have to outlive the
        // frame that showed them. The ordinary window keeps its own list.
        if is_canvas() {
            shell.update(cx, |shell, _| {
                shell.tasks = mock_rows();
                // The BT row selected: the selected style, the properties strip
                // and the detail side all have something to show.
                shell.selection.set(6);
            });
        }
        Self {
            all: is_canvas(),
            only,
            shell,
        }
    }
}

impl Render for Canvas {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.all {
            // The ordinary window: the shell draws itself, exactly as before.
            // With `MDM_OUTLINE=1` the same 1px outlines the canvas draws are
            // laid over it, read from the frame before.
            let content = self
                .shell
                .update(cx, |shell, cx| shell.render(window, cx).into_any_element());
            if !outline_on() {
                return content;
            }
            return div()
                .relative()
                .size_full()
                .child(content)
                .child(outlines(outline_ink()))
                .into_any_element();
        }
        self.page(window, cx)
    }
}

impl Canvas {
    /// Whether this page shows the group `name` (`MDM_CANVAS=<name>` shows one).
    fn wants(&self, name: &str) -> bool {
        match self.only.as_deref() {
            None => true,
            Some(only) => only == name,
        }
    }

    fn page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = self.shell.read(cx).tokens();
        let mut page = v_flex()
            .size_full()
            .bg(t.canvas)
            .p(px(24.))
            .gap(px(28.))
            .text_color(t.text_primary)
            .text_size(rems(0.8125));

        // ── The download window, in its five states ──────────────────────
        if self.wants("list") {
            page = page.child(heading(&t, "主列表（1120×700）"));
        }
        let mut list_row = h_flex().w_full().gap(px(24.)).items_start().flex_wrap();
        for (title, view) in [
            ("下载中", ListView::Unfinished),
            ("已完成", ListView::Done),
            ("回收站", ListView::Trash),
        ] {
            list_row = list_row.child(frame(
                &self.shell,
                &t,
                title,
                (LIST_W, LIST_H),
                window,
                cx,
                move |shell, window, cx| {
                    let keep = shell.route.clone();
                    shell.route = Route::Downloads(view.clone());
                    let frame = list_frame(&t, shell, window, cx);
                    shell.route = keep;
                    frame
                },
            ));
        }
        // Empty: the 已完成 tab with a type filter nothing matches, which is
        // how the list looks before its first download of that kind.
        list_row = list_row.child(frame(
            &self.shell,
            &t,
            "空列表（筛选无结果）",
            (LIST_W, LIST_H),
            window,
            cx,
            |shell, window, cx| {
                let keep = shell.route.clone();
                let keep_filter = shell.done_filter;
                shell.route = Route::Downloads(ListView::Done);
                shell.done_filter = DoneFilter::Music;
                let frame = list_frame(&t, shell, window, cx);
                shell.done_filter = keep_filter;
                shell.route = keep;
                frame
            },
        ));
        // Statistics: the second route the window has.
        list_row = list_row.child(frame(
            &self.shell,
            &t,
            "统计信息",
            (LIST_W, LIST_H),
            window,
            cx,
            |shell, window, cx| {
                let keep = shell.route.clone();
                shell.route = Route::Statistics;
                let frame = list_frame(&t, shell, window, cx);
                shell.route = keep;
                frame
            },
        ));
        if self.wants("list") {
            page = page.child(list_row);
        }

        // ── The Add sheet, in the shapes it takes ────────────────────────
        if self.wants("add") {
            page = page.child(heading(&t, "新建任务"));
        }
        let mut add_row = h_flex().w_full().gap(px(24.)).items_start().flex_wrap();
        add_row = add_row.child(self.add_frame(
            &t,
            "直链（带文件表）",
            (ADD_W, ADD_TABLE_H),
            "https://cdn.example.com/files/report.zip",
            window,
            cx,
        ));
        add_row = add_row.child(self.add_frame(
            &t,
            "无文件表（纯输入）",
            (ADD_W, ADD_PLAIN_H),
            "",
            window,
            cx,
        ));
        add_row = add_row.child(self.add_frame(
            &t,
            "多链接",
            (ADD_W, ADD_TABLE_H),
            "https://cdn.example.com/files/a.zip\nhttps://cdn.example.com/files/b.pdf\nhttps://cdn.example.com/files/c.mp4",
            window,
            cx,
        ));
        // The BT dialog: the same sheet once a magnet has been read, with its
        // file table and the Store to row.
        add_row = add_row.child(frame(
            &self.shell,
            &t,
            "BT 文件选择（520×640）",
            (PICK_W, PICK_H),
            window,
            cx,
            |shell, window, cx| {
                let keep = shell.surfaces.add.take();
                shell.create_add_sheet(
                    "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=ubuntu-24.04.iso"
                        .to_owned(),
                    None,
                    None,
                    window,
                    cx,
                );
                if let Some(sheet) = &mut shell.surfaces.add {
                    sheet.torrent = true;
                    sheet.parse_started = true;
                    sheet.torrent_meta = Some(mock_meta());
                    sheet.filename = mock_meta().name;
                    sheet.torrent_checked = vec![true, true, false];
                    sheet.torrent_priorities = vec![0, 0, 0];
                }
                let el = shell.add_window_content(window, cx);
                shell.surfaces.add = keep;
                el
            },
        ));
        // The image gallery: a page gallery-dl listed, its pictures ticked.
        add_row = add_row.child(frame(
            &self.shell,
            &t,
            "图集预览（520×640）",
            (PICK_W, PICK_H),
            window,
            cx,
            |shell, window, cx| {
                let keep = shell.surfaces.add.take();
                shell.create_add_sheet(
                    "https://www.example.com/gallery/spring".to_owned(),
                    None,
                    None,
                    window,
                    cx,
                );
                if let Some(sheet) = &mut shell.surfaces.add {
                    sheet.gallery = true;
                    sheet.parse_started = true;
                    sheet.gallery_preview = Some(mock_gallery());
                    sheet.gallery_checked = vec![true; mock_gallery().files.len()];
                }
                let el = shell.add_window_content(window, cx);
                shell.surfaces.add = keep;
                el
            },
        ));
        if self.wants("add") {
            page = page.child(add_row);
        }

        // ── The settings window, one frame per tab ───────────────────────
        if self.wants("settings") {
            page = page.child(heading(&t, "设置（620×680）"));
        }
        let mut settings_row = h_flex().w_full().gap(px(24.)).items_start().flex_wrap();
        for tab in [
            SimpleTab::General,
            SimpleTab::Downloads,
            SimpleTab::Network,
            SimpleTab::Torrents,
            SimpleTab::BrowserTools,
        ] {
            let label = tab.label();
            settings_row = settings_row.child(frame(
                &self.shell,
                &t,
                label,
                (SETTINGS_W, SETTINGS_H),
                window,
                cx,
                move |shell, window, cx| {
                    let keep = shell.simple_tab;
                    shell.simple_tab = tab;
                    let el = shell.settings_window_content(window, cx);
                    shell.simple_tab = keep;
                    el
                },
            ));
        }
        if self.wants("settings") {
            page = page.child(settings_row);
        }

        // ── The dialogs that float over the list ─────────────────────────
        if self.wants("dialogs") {
            page = page.child(heading(&t, "弹窗与提示"));
        }
        let mut dialog_row = h_flex().w_full().gap(px(24.)).items_start().flex_wrap();
        dialog_row = dialog_row.child(frame(
            &self.shell,
            &t,
            "删除确认",
            (LIST_W, LIST_H),
            window,
            cx,
            |shell, window, cx| {
                let keep = shell.route.clone();
                shell.route = Route::Downloads(ListView::Unfinished);
                shell.surfaces.confirm_dialog = Some(ConfirmDialog {
                    text: mdm_core::i18n::t("Delete 3 tasks?").to_string(),
                    ids: vec![1, 2, 3],
                    files: true,
                    for_good: false,
                    kind: ConfirmKind::Delete,
                    focus: cx.focus_handle(),
                });
                let main = list_frame(&t, shell, window, cx);
                let dialog = shell
                    .surfaces
                    .confirm_dialog
                    .as_ref()
                    .map(|dialog| shell.confirm_dialog_view(&t, dialog, cx));
                shell.surfaces.confirm_dialog = None;
                shell.route = keep;
                div()
                    .relative()
                    .size_full()
                    .child(main)
                    .children(dialog)
                    .into_any_element()
            },
        ));
        dialog_row = dialog_row.child(frame(
            &self.shell,
            &t,
            "Toast（下载完成提示）",
            (LIST_W, LIST_H),
            window,
            cx,
            |shell, window, cx| {
                let keep = shell.route.clone();
                let keep_toast = shell.toast.take();
                shell.route = Route::Downloads(ListView::Unfinished);
                shell.toast = Some(ToastState {
                    text: mdm_core::i18n::t("Download complete").to_string(),
                    kind: ToastKind::Success,
                    seq: 2,
                });
                let main = list_frame(&t, shell, window, cx);
                let toast = shell
                    .toast
                    .as_ref()
                    .map(|toast| shell.toast_view(&t, toast));
                shell.toast = keep_toast;
                shell.route = keep;
                div()
                    .relative()
                    .size_full()
                    .child(main)
                    .children(toast)
                    .into_any_element()
            },
        ));
        if self.wants("dialogs") {
            page = page.child(dialog_row);
        }

        div()
            .relative()
            .size_full()
            .bg(t.canvas)
            .child(page.size_full().overflow_y_scrollbar())
            .child(outlines(outline_ink()))
            .into_any_element()
    }

    /// One Add sheet, built by the sheet's own builder from `url`.
    fn add_frame(
        &self,
        t: &Tokens,
        title: &'static str,
        size: (f32, f32),
        url: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        frame(&self.shell, t, title, size, window, cx, move |shell, window, cx| {
            let keep = shell.surfaces.add.take();
            shell.create_add_sheet(url.to_owned(), None, None, window, cx);
            let el = shell.add_window_content(window, cx);
            shell.surfaces.add = keep;
            el
        })
    }
}

/// The list window as the person sees it: sidebar, then the content column.
fn list_frame(t: &Tokens, shell: &mut Shell, window: &mut Window, cx: &mut Context<Shell>) -> AnyElement {
    h_flex()
        .size_full()
        .items_stretch()
        .child(shell.sidebar(t, cx).into_any_element())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .bg(t.canvas)
                .child(shell.content(t, window, cx)),
        )
        .into_any_element()
}

/// A labelled, window-sized box around one built screen.
fn frame(
    shell: &Entity<Shell>,
    t: &Tokens,
    title: &'static str,
    (w, h): (f32, f32),
    window: &mut Window,
    cx: &mut Context<Canvas>,
    build: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) -> AnyElement,
) -> AnyElement {
    let body = shell.update(cx, |shell, shell_cx| build(shell, window, shell_cx));
    v_flex()
        .gap(px(8.))
        .child(
            div()
                .text_size(rems(0.8125))
                .text_color(t.text_secondary)
                .child(title),
        )
        .child(
            // Each frame is its own little window: an element id per frame keeps
            // the stateful pieces inside (the virtual row list, most of all)
            // from sharing one id across the page.
            div()
                .id(title)
                .w(px(w))
                .h(px(h))
                .relative()
                .overflow_hidden()
                .rounded(px(8.))
                .border_1()
                .border_color(t.dialog_border)
                .bg(t.canvas)
                .child(body),
        )
        .into_any_element()
}

fn heading(t: &Tokens, text: &'static str) -> AnyElement {
    div()
        .text_size(rems(1.125))
        .font_semibold()
        .text_color(t.text_primary)
        .child(text)
        .into_any_element()
}

/// The rows the frames draw: one of every state a row can be in, so a column
/// that only shows its label under some state has that state here.
fn mock_rows() -> Vec<Task> {
    use mdm_core::Status;
    // Every row waits in the manual queue: `pump` never starts one, so no mock
    // address is ever fetched.
    let dir = std::path::PathBuf::from("/Users/me/Downloads");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mut rows = Vec::new();

    let mut running = Task::new(1, "ubuntu-24.04-desktop-amd64.iso", dir.clone());
    running.source = "https://releases.ubuntu.com/24.04/ubuntu-24.04-desktop-amd64.iso".into();
    running.host = "releases.ubuntu.com".into();
    running.size = Some(6_000_000_000);
    running.done = 2_580_000_000;
    running.status = Status::Running;
    running.rate = 1_258_291;
    running.connections = 8;
    running.connections_max = 16;
    running.segments = vec![
        Segment { start: 0, cursor: 900_000_000, end: 1_000_000_000 },
        Segment { start: 2_000_000_000, cursor: 1_580_000_000, end: 3_000_000_000 },
        Segment { start: 4_000_000_000, cursor: 100_000_000, end: 5_000_000_000 },
    ];
    running.added = now - 60;
    rows.push(running);

    let mut connecting = Task::new(2, "Thunder 5.80.9.dmg", dir.clone());
    connecting.source = "https://dl.example.com/Thunder.dmg".into();
    connecting.host = "dl.example.com".into();
    connecting.size = Some(120_000_000);
    connecting.status = Status::Connecting;
    connecting.added = now - 30;
    rows.push(connecting);

    let mut queued = Task::new(3, "2026 年度报告.pdf", dir.clone());
    queued.source = "https://files.example.com/report-2026.pdf".into();
    queued.host = "files.example.com".into();
    queued.size = Some(8_400_000);
    queued.status = Status::Queued;
    queued.added = now - 20;
    rows.push(queued);

    let mut paused = Task::new(4, "Frieren.S01E12.1080p.mkv", dir.clone());
    paused.source = "https://video.example.com/frieren-12.mkv".into();
    paused.host = "video.example.com".into();
    paused.size = Some(1_400_000_000);
    paused.done = 320_000_000;
    paused.status = Status::Paused;
    paused.added = now - 3600;
    rows.push(paused);

    let mut failed = Task::new(5, "dataset-part-07.parquet", dir.clone());
    failed.source = "https://data.example.com/part-07.parquet".into();
    failed.host = "data.example.com".into();
    failed.size = Some(512_000_000);
    failed.status = Status::Failed;
    failed.error = Some("403 Forbidden: the signed link has expired".into());
    failed.added = now - 5400;
    rows.push(failed);

    // A magnet: the BT icon, the share column and the seeders line.
    let mut torrent = Task::new(6, "debian-13.0.0-amd64-netinst.iso", dir.clone());
    torrent.source = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567".into();
    torrent.host = "magnet".into();
    torrent.size = Some(650_000_000);
    torrent.done = 210_000_000;
    torrent.status = Status::Running;
    torrent.rate = 3_400_000;
    torrent.torrent_id = Some(6);
    torrent.torrent_hash = Some("0123456789abcdef0123456789abcdef01234567".into());
    torrent.torrent_files = Some(vec![0, 2]);
    torrent.connections = 24;
    torrent.connections_max = 200;
    torrent.added = now - 7200;
    rows.push(torrent);

    let mut done = Task::new(7, "design-system.fig", dir.clone());
    done.source = "https://cdn.example.com/design-system.fig".into();
    done.host = "cdn.example.com".into();
    done.size = Some(48_000_000);
    done.done = 48_000_000;
    done.status = Status::Done;
    done.added = now - 86400;
    rows.push(done);

    let mut trashed = Task::new(8, "old-installer.exe", dir);
    trashed.source = "https://old.example.com/installer.exe".into();
    trashed.host = "old.example.com".into();
    trashed.size = Some(30_000_000);
    trashed.done = 30_000_000;
    trashed.status = Status::Done;
    trashed.trashed = true;
    trashed.trashed_at = now - 600;
    trashed.added = now - 172800;
    rows.push(trashed);

    for row in &mut rows {
        row.manual_queue = true;
    }
    rows
}

/// A parsed torrent for the BT frame: three files, one of them a padding file
/// the table hides.
fn mock_meta() -> mdm_core::torrent::Meta {
    use mdm_core::torrent::FileEntry;
    mdm_core::torrent::Meta {
        name: "ubuntu-24.04-desktop-amd64".into(),
        info_hash: "0123456789abcdef0123456789abcdef01234567".into(),
        files: vec![
            FileEntry { path: "ubuntu-24.04-desktop-amd64.iso".into(), size: 5_900_000_000, padding: false },
            FileEntry { path: "README.txt".into(), size: 4_200, padding: false },
            FileEntry { path: "release-notes.pdf".into(), size: 2_300_000, padding: false },
        ],
        piece_length: 262_144,
        torrent: Vec::new(),
        peers: Vec::new(),
    }
}

/// A gallery-dl listing for the image frame.
fn mock_gallery() -> mdm_core::gallery::Preview {
    let folder = std::path::PathBuf::from("/Users/me/Pictures/spring");
    mdm_core::gallery::Preview {
        files: (1..=6)
            .map(|n| std::path::PathBuf::from(format!("spring-{n:03}.jpg")))
            .collect(),
        folder,
    }
}
/// A 1px outline over every box the last frame painted.
///
/// gpui hands a crate the scene of the frame just rendered
/// ([`Window::rendered_scene`]): every background and border an element drew,
/// as the rect it drew it in, under the clip it drew it under. Painting those
/// rects again as 1px strokes, on top of the content, shows the structure of
/// whatever is on the page with not one line of the interface's own code
/// changed — a bordered card, a filled row, a field, a button each get their
/// outline, and a control that draws nothing stays invisible, which is the
/// answer itself for a box that should be there and is not.
///
/// It reads the *previous* frame (gpui's scene is only handed out once the
/// frame is done), so the canvas redraws a few times after it opens.
#[cfg(feature = "outline")]
pub(crate) fn outlines(color: Hsla) -> AnyElement {
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            // The scene is in the window's scaled pixels; painting is in its
            // logical ones.
            let scale = window.scale_factor().max(0.5);
            let boxes: Vec<(Bounds<Pixels>, ContentMask<Pixels>)> = window
                .rendered_scene()
                .quads
                .iter()
                .map(|quad| {
                    let at = |origin: Point<ScaledPixels>, extent: Size<ScaledPixels>| Bounds {
                        origin: point(px(origin.x.0 / scale), px(origin.y.0 / scale)),
                        size: size(px(extent.width.0 / scale), px(extent.height.0 / scale)),
                    };
                    (
                        at(quad.bounds.origin, quad.bounds.size),
                        ContentMask {
                            bounds: at(quad.content_mask.bounds.origin, quad.content_mask.bounds.size),
                        },
                    )
                })
                .collect();
            for (bounds, mask) in boxes {
                window.with_content_mask(Some(mask), |window| {
                    window.paint_quad(outline(bounds, color, BorderStyle::default()));
                });
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

/// Without the `outline` feature gpui hands out no scene, so the page draws
/// without outlines rather than not at all.
#[cfg(not(feature = "outline"))]
pub(crate) fn outlines(_color: Hsla) -> AnyElement {
    div().into_any_element()
}
