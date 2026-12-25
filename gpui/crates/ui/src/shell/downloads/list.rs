//! The Thunder-style download list: 66px rows with a file-kind icon, the name
//! over its host, the size / progress lane and the status lane. Only the rows
//! on screen are painted (`uniform_list`), so a list of 100 000 still holds.
//!
//! Selection and every action stay the shell's: a click goes through
//! [`handle_click`] into [`Shell::select`], the row menu is built by
//! [`Shell::context_menu_for`] and dispatches through [`Shell::menu_do`].

use gpui_kit::assets::IconName;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::Icon;
use super::controls::HoverTip;
use mdm_core::i18n::{fmt, integer, t as tr, tc};
use mdm_core::{Category, Pick, Status, Task, bytes, rate};

use crate::assets::icon as paths;
use crate::shell::{self, MenuAction, Shell, View};
use crate::theme::{Tokens, layout};

use super::*;

/// What a drag from a row carries while it is still inside the window.
struct DragRow {
    id: u64,
}

/// The 34px file-kind picture a row shows. A known extension picks Thunder's
/// own file icon; the category is the fallback.
pub(crate) fn icon_for_name(name: &str) -> Option<&'static str> {
    // Strip URL query / fragment so `book.epub?token=1` still matches `epub`.
    let clean = name.split(['?', '#']).next().unwrap_or(name);
    let ext = clean
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase());
    let ext = ext.as_deref()?;
    match ext {
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "ts" | "m4v" | "mpg" | "mpeg"
        | "rm" | "rmvb" | "m2ts" | "mts" | "vob" | "asf" | "ogv" | "3gp" => Some(paths::FIC_VIDEO),
        "m3u8" => Some(paths::FIC_VIDEOM3U8),
        "m3u" => Some(paths::FIC_VIDEOM3U),
        "mp3" | "flac" | "wav" | "aac" | "ogg" | "m4a" | "wma" | "opus" | "ape" | "aiff"
        | "aif" => Some(paths::FIC_MUSIC),
        "gif" => Some(paths::FIC_GIF),
        "jpg" | "jpeg" | "png" | "webp" | "bmp" | "heic" | "heif" | "tif" | "tiff" | "svg"
        | "ico" => Some(paths::FIC_IMAGE),
        "pdf" => Some(paths::FIC_PDF),
        "doc" | "docx" | "rtf" | "odt" => Some(paths::FIC_WORD),
        "pages" => Some(paths::FIC_PAGES),
        "xls" | "xlsx" | "csv" | "ods" => Some(paths::FIC_EXCEL),
        "numbers" => Some(paths::FIC_NUMBERS),
        "ppt" | "pptx" | "pps" | "odp" => Some(paths::FIC_PPT),
        "key" => Some(paths::FIC_KEY),
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "tgz" | "cab" | "zst" => {
            Some(paths::FIC_ZIP)
        }
        "dmg" => Some(paths::FIC_DMG),
        "iso" | "img" => Some(paths::FIC_ISO),
        "exe" | "msi" | "msix" | "appx" => Some(paths::FIC_EXE),
        "pkg" => Some(paths::FIC_PKG),
        "dll" => Some(paths::FIC_DLL),
        "apk" => Some(paths::FIC_APK),
        "ipa" => Some(paths::FIC_IPA),
        "ipsw" => Some(paths::FIC_IPSW),
        "html" | "htm" | "xhtml" | "css" => Some(paths::FIC_HTML),
        "txt" | "md" | "log" | "json" | "xml" | "yaml" | "yml" => Some(paths::FIC_TEXT),
        "srt" | "ass" | "ssa" | "sub" | "smi" | "stl" | "sup" | "psb" | "pjs" | "vtt" => {
            Some(paths::FIC_CAPTIONS)
        }
        "chm" => Some(paths::FIC_BOOKCHM),
        "epub" => Some(paths::FIC_BOOKEPUB),
        "mobi" | "azw" | "azw3" | "prc" => Some(paths::FIC_BOOKMOBI),
        "torrent" => Some(paths::FIC_BT),
        "url" | "webloc" => Some(paths::FIC_URL),
        _ => None,
    }
}

fn is_magnet_link(s: &str) -> bool {
    s.trim_start()
        .get(..7)
        .is_some_and(|head| head.eq_ignore_ascii_case("magnet:"))
}

pub(crate) fn icon_for(task: &Task) -> &'static str {
    if task.torrent_id.is_some() || task.torrent_hash.is_some() {
        return paths::FIC_BTFOLDER;
    }
    // A magnet row before the torrent session binds its hash still has a magnet
    // source (or the raw magnet URI as its name) and gets Thunder's magnet icon.
    if is_magnet_link(&task.source) || is_magnet_link(&task.name) {
        return paths::FIC_MAGNET;
    }
    if task.is_video_group() {
        return paths::FIC_FOLDER;
    }
    if let Some(icon) = icon_for_name(&task.name) {
        return icon;
    }
    if task.video_id.is_some() {
        return paths::FIC_VIDEO;
    }
    if task.gallery_id.is_some() {
        return paths::FIC_IMAGE;
    }
    match task.category {
        Category::Video => paths::FIC_VIDEO,
        Category::Music => paths::FIC_MUSIC,
        Category::Documents => paths::FIC_DOCUMENT,
        Category::Programs => paths::FIC_EXE,
        Category::Compressed => paths::FIC_ZIP,
        Category::Other => paths::FIC_UNKNOWN,
    }
}

/// The row list for `visible` (indices into `Shell::tasks`).
pub(crate) fn element(
    shell: Entity<Shell>,
    visible: Vec<usize>,
    t: Tokens,
    view: View,
    dark: bool,
    scroll: UniformListScrollHandle,
) -> AnyElement {
    let rows = visible.len();
    if rows == 0 {
        return empty_state(&view, dark).into_any_element();
    }
    let entity = shell;
    uniform_list("download-rows", rows, move |range, _window, cx| {
        let state = entity.read(cx);
        let mut out = Vec::with_capacity(range.len());
        for pos in range {
            let Some(&index) = visible.get(pos) else {
                continue;
            };
            let Some(task) = state.tasks.get(index) else {
                continue;
            };
            let torrent_info = if task.torrent_id.is_some() || task.torrent_hash.is_some() {
                // Ticked files only: unticking some of a torrent's files in
                // the Add dialog or the Files tab leaves the others out of the
                // download, and the row says how many it actually fetches.
                let count = task
                    .torrent_id
                    .and_then(|job| state.torrent.as_ref().and_then(|hub| hub.swarm(job)))
                    .map(|swarm| swarm.files.iter().filter(|file| file.chosen).count())
                    .or_else(|| task.torrent_files.as_ref().map(|files| files.len()))
                    .unwrap_or(0);
                Some((task.torrent_id.unwrap_or(0), count))
            } else if task.is_video_group() {
                Some((0, task.video_files.len()))
            } else {
                None
            };
            out.push(task_row(
                entity.clone(),
                task,
                index,
                state.selection.contains(task.id),
                state.hover_row == Some(task.id),
                torrent_info,
                &view,
                t,
            ));
        }
        out
    })
    .track_scroll(&scroll)
    .flex_grow_1()
    .size_full()
    .into_any_element()
}

/// The rubber-band selection layer over the list. It registers window-level
/// mouse listeners while it paints (the list itself stays a virtual
/// `uniform_list`), paints the blue selection rectangle above the rows, and
/// leaves the row's own clicks and right-clicks untouched until the pointer
/// actually moves. The file icon keeps its native external-file drag; every
/// other point on a row starts a selection box.
pub(crate) fn marquee_canvas(
    shell: Entity<Shell>,
    bounds_cell: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
) -> AnyElement {
    let down_shell = shell.clone();
    let down_bounds = bounds_cell.clone();
    let move_shell = shell.clone();
    let up_shell = shell.clone();
    let paint_shell = shell;
    canvas(
        |_bounds, _window, _cx| {},
        move |bounds, _, window, cx| {
            bounds_cell.set(Some(bounds));

            window.on_mouse_event(move |event: &MouseDownEvent, phase, _window, cx| {
                if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                    return;
                }
                let Some(bounds) = down_bounds.get() else {
                    return;
                };
                if !bounds.contains(&event.position) {
                    return;
                }
                // Leave the overlay scrollbar strip alone.
                if event.position.x > bounds.right() - px(14.) {
                    return;
                }
                down_shell.update(cx, |shell, _cx| {
                    if shell.marquee_blocked() {
                        return;
                    }
                    let rows = shell.row_ids();
                    let offset_y = shell.list_scroll.0.borrow().base_handle.offset().y;
                    if point_on_row_icon(bounds, offset_y, rows.len(), event.position) {
                        return;
                    }
                    shell.marquee = Some(MarqueeState {
                        origin: event.position,
                        current: event.position,
                        dragging: false,
                        add: event.modifiers.platform || event.modifiers.control,
                    });
                });
            });

            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let active = move_shell.update(cx, |shell, cx| {
                    let Some(marquee) = shell.marquee.as_mut() else {
                        return false;
                    };
                    if event.pressed_button != Some(MouseButton::Left) {
                        return false;
                    }
                    marquee.current = event.position;
                    if !marquee.dragging {
                        let dx = (event.position.x - marquee.origin.x).as_f32().abs();
                        let dy = (event.position.y - marquee.origin.y).as_f32().abs();
                        if dx < 4.0 && dy < 4.0 {
                            return false;
                        }
                        marquee.dragging = true;
                    }
                    shell.update_marquee_selection(cx);
                    true
                });
                if active {
                    cx.stop_propagation();
                }
            });

            window.on_mouse_event(move |event: &MouseUpEvent, phase, _window, cx| {
                if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                    return;
                }
                let was_dragging = up_shell.update(cx, |shell, cx| {
                    let Some(mut marquee) = shell.marquee.take() else {
                        return false;
                    };
                    if !marquee.dragging {
                        return false;
                    }
                    marquee.current = event.position;
                    shell.marquee = Some(marquee);
                    shell.update_marquee_selection(cx);
                    shell.marquee = None;
                    let rows = shell.row_ids();
                    shell.selection.apply(Pick::BoxDone, &rows);
                    cx.notify();
                    true
                });
                if was_dragging {
                    // Keep the mouse-up that ends a box from also firing the
                    // row's click (which would collapse the selection).
                    cx.stop_propagation();
                }
            });

            let marquee = paint_shell
                .read(cx)
                .marquee
                .filter(|marquee| marquee.dragging);

            if let Some(marquee) = marquee {
                let left = marquee.origin.x.min(marquee.current.x).max(bounds.left());
                let right = marquee.origin.x.max(marquee.current.x).min(bounds.right());
                let top = marquee.origin.y.min(marquee.current.y).max(bounds.top());
                let bottom = marquee.origin.y.max(marquee.current.y).min(bounds.bottom());
                if right > left && bottom > top {
                    let rect = Bounds::new(point(left, top), size(right - left, bottom - top));
                    window.paint_quad(fill(rect, rgba(0x3399ff40)));
                    window.paint_quad(outline(rect, rgb(0x3399ff), BorderStyle::Solid));
                }
            }
        },
    )
    .size_full()
    .into_any_element()
}

/// Whether the pointer went down on a row's file icon: that icon is the
/// external-file drag handle, so a drag there leaves the window instead of
/// painting a selection box.
fn point_on_row_icon(
    bounds: Bounds<Pixels>,
    offset_y: Pixels,
    rows: usize,
    position: Point<Pixels>,
) -> bool {
    if rows == 0 {
        return false;
    }
    let local_y = position.y - bounds.top();
    let content_y = (local_y - offset_y).as_f32();
    let row = (content_y / layout::TASK_ROW_H.as_f32()).floor();
    if row < 0.0 || row >= rows as f32 {
        return false;
    }
    let x = (position.x - bounds.left()).as_f32();
    let left = layout::LIST_ROW_PAD_L.as_f32();
    x >= left && x <= left + 34.0
}

/// Thunder's right-anchored lane widths: (size lane, status lane). 正在下载 keeps
/// the 200px size and 335px status lanes (progress bar + status text); 已完成 and
/// 回收站 use a 189px size lane and a 271px status/time lane, putting their labels
/// at window x 620 and 809 at the 1120px window width (measured on Thunder).
pub(crate) fn column_widths(view: &View) -> (Pixels, Pixels) {
    if matches!(view, View::Done | View::Trash) {
        (px(189.), px(271.))
    } else {
        (layout::SIZE_COL_W, layout::STATUS_COL_W)
    }
}

/// Empty tabs show only Thunder's illustration, centred in the blank area below
/// the column header and above the bottom tools bar — no caption or button.
fn empty_state(view: &View, dark: bool) -> AnyElement {
    let picture = if matches!(view, View::Trash) {
        if dark {
            paths::EMPTY_RECYCLE_DARK
        } else {
            paths::EMPTY_RECYCLE_LIGHT
        }
    } else {
        paths::EMPTY_TASK_DOWNLOAD
    };
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .child(img(picture).w(px(160.)).h(px(160.)).flex_shrink_0())
        .into_any_element()
}

fn task_row(
    shell: Entity<Shell>,
    task: &Task,
    index: usize,
    selected: bool,
    row_hovered: bool,
    torrent_info: Option<(u64, usize)>,
    view: &View,
    t: Tokens,
) -> AnyElement {
    let id = task.id;
    let in_trash = matches!(view, View::Trash);
    let done = task.status == Status::Done;
    // Thunder dims finished rows whose file is gone (已删除) and offers a
    // single broom button to drop the stale entry.
    let missing = matches!(view, View::Done) && !task.reveal_target().exists();

    let (size_main, size_pct): (String, Option<String>) = match (task.size, done) {
        (Some(size), true) => (bytes(size), None),
        (Some(size), false) => {
            let pct = task.progress().unwrap_or(0.0) as f64 * 100.0;
            (
                format!("{}/{}", bytes(task.done), bytes(size)),
                Some(format!("({pct:.2}%)")),
            )
        }
        (None, _) => (tr("size unknown").to_owned(), None),
    };
    let (mut status_label, mut status_color) = match task.status {
        Status::Running => (tr("Downloading").to_owned(), t.text_secondary),
        Status::Connecting => (tr("Connecting...").to_owned(), t.text_secondary),
        Status::Done => (tr("Finished").to_owned(), t.text_secondary),
        Status::Queued => (tr("Queued").to_owned(), t.text_secondary),
        Status::Paused => (tr("Paused").to_owned(), t.text_secondary),
        Status::Failed => (tr("Error").to_owned(), t.danger),
    };
    if missing {
        status_label = tr("Deleted").to_owned();
        status_color = t.text_tertiary;
    }
    if in_trash {
        let deleted = tr("Deleted");
        status_label = if task.trashed_at > 0 {
            use chrono::TimeZone as _;
            match chrono::Local.timestamp_opt(task.trashed_at as i64, 0).single() {
                Some(at) => format!("{} {deleted}", at.format("%Y/%m/%d %H:%M")),
                None => deleted.to_owned(),
            }
        } else {
            deleted.to_owned()
        };
        status_color = t.text_secondary;
    }
    let retry = if in_trash {
        None
    } else {
        task.retry_text(std::time::Instant::now())
    };
    let is_running =
        task.status == Status::Running && !missing && !in_trash && retry.is_none();
    let stage_label = if !is_running {
        None
    } else {
        match task.video_stage {
            Some(mdm_core::video::Stage::GettingVideo | mdm_core::video::Stage::Starting)
                if task.done == 0 =>
            {
                Some(tr("Starting..."))
            }
            Some(mdm_core::video::Stage::Merging) => Some(tr("Merging…")),
            Some(mdm_core::video::Stage::Finishing) => Some(tr("Finishing…")),
            _ => None,
        }
    };
    let status_inner: AnyElement = if let Some(retry) = retry {
        div().child(retry).into_any_element()
    } else if let Some(stage_label) = stage_label {
        div().child(stage_label).into_any_element()
    } else if is_running {
        let speed = rate(task.rate).replace(' ', "");
        let eta = task
            .size
            .and_then(|size| remaining_text(size.saturating_sub(task.done), task.rate));
        h_flex()
            .gap(px(8.))
            .items_center()
            .child(div().child(speed))
            .when_some(eta, |this, eta| this.child(div().child(eta)))
            .into_any_element()
    } else {
        div().child(status_label).into_any_element()
    };
    let show_progress = !matches!(view, View::Done | View::Trash);
    let actions = row_actions(view, task, missing);
    let name_color = if missing { t.text_tertiary } else { t.text_primary };
    let (size_col_w, status_col_w) = column_widths(view);
    let size_color = if missing { t.text_tertiary } else { t.text_secondary };
    let mut action_children: Vec<AnyElement> = Vec::with_capacity(actions.len() * 2);
    for (ix, def) in actions.into_iter().enumerate() {
        if ix > 0 {
            action_children.push(
                div()
                    .w(px(1.))
                    .h(px(12.))
                    .mx(px(5.))
                    .flex_shrink_0()
                    .bg(t.row_action_hover)
                    .into_any_element(),
            );
        }
        action_children.push(row_action_button(
            shell.clone(),
            id,
            index,
            task.dir.clone(),
            task.reveal_target(),
            def,
            t,
        ));
    }

    let click_shell = shell.clone();
    let menu_shell = shell.clone();
    let icon_shell = shell.clone();
    let hover_shell = shell.clone();

    let row = div()
        .id(("task-row", id))
        .group("task-row")
        .relative()
        .w_full()
        .h_full()
        .flex()
        .items_center()
        .pl(layout::LIST_ROW_PAD_L)
        .border_b_1()
        .border_color(t.border)
        .when(selected, |this| this.bg(t.row_selected))
        .when(!selected, |this| {
            this.hover(move |s| s.bg(t.neutral_soft))
        })
        .on_click(move |event: &ClickEvent, window, cx| {
            handle_click(click_shell.clone(), index, event, window, cx);
        })
        .on_hover(move |hovered, _window, cx| {
            hover_shell.update(cx, |shell, cx| {
                if *hovered {
                    if shell.hover_row != Some(id) {
                        shell.hover_row = Some(id);
                        cx.notify();
                    }
                } else if shell.hover_row == Some(id) {
                    shell.hover_row = None;
                    shell.hover_tip = None;
                    cx.notify();
                }
            });
        })
        .on_mouse_down(
            MouseButton::Right,
            move |event: &MouseDownEvent, window, cx| {
                let position = event.position;
                menu_shell.update(cx, |shell, cx| {
                    shell.open_row_menu(id, position, window, cx)
                });
                cx.stop_propagation();
            },
        )
        .child(
            // The file icon is the drag handle for taking finished files out
            // of the window. The rest of the row belongs to the selection box,
            // so a drag across names paints a marquee instead of dragging a row.
            div()
                .id(("task-row-icon", id))
                .flex_shrink_0()
                .mr(px(14.))
                .when(missing, |this| this.opacity(0.5))
                .on_drag(DragRow { id }, |_, _, _, cx| {
                    cx.new(|_| ExternalPaths::default())
                })
                .external_drag_payload(move |drag: &DragRow, _, cx| {
                    let state = icon_shell.read(cx);
                    let selected = state.selection.ids();
                    let paths = mdm_core::task::drag_files(&state.tasks, drag.id, selected);
                    let entries = mdm_core::task::drag_entries(&paths);
                    (!entries.is_empty())
                        .then(|| ExternalDragPayload::Files(FileDragPaths::new(entries)))
                })
                .child(img(icon_for(task)).w(px(34.)).h(px(34.))),
        )
        .child({
            let mut name = v_flex()
                .flex_1()
                .min_w_0()
                .pr(layout::LIST_NAME_PAD_R)
                .justify_center()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(rems(0.9375))
                        .text_color(name_color)
                        .truncate()
                        .child(task.name.clone()),
                );
            if let Some((job, count)) = torrent_info.filter(|(_, count)| *count > 0) {
                let link_shell = shell.clone();
                let n = integer(count as u64);
                let template = if count == 1 {
                    tr("({n} file)")
                } else {
                    tr("({n} files)")
                };
                let label = fmt(template, &[("n", &n)]);
                name = name.child(
                    div()
                        .id(("torrent-files", id))
                        .role(Role::Button)
                        .aria_label(label.clone())
                        .self_start()
                        .cursor_pointer()
                        .text_size(rems(0.8125))
                        .text_color(t.accent)
                        .hover(move |s| s.text_color(t.accent_hover))
                        .child(label)
                        .on_click(move |_, _window, cx| {
                            cx.stop_propagation();
                            link_shell.update(cx, |shell, cx| {
                                shell.open_torrent_panel(id, job, cx)
                            });
                        }),
                );
            }
            name
        })
        .child(
            h_flex()
                .w(size_col_w)
                .flex_shrink_0()
                .items_center()
                .when(row_hovered, |this| this.children(action_children))
                .when(!row_hovered, |this| {
                    this.child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap(px(4.))
                            .child(
                                div()
                                    .text_size(rems(0.8125))
                                    .text_color(size_color)
                                    .truncate()
                                    .child(size_main),
                            )
                            .when_some(size_pct, |this, pct| {
                                this.child(
                                    div()
                                        .text_size(rems(0.8125))
                                        .text_color(t.text_tertiary)
                                        .flex_shrink_0()
                                        .child(pct),
                                )
                            }),
                    )
                }),
        )
        .child(
            v_flex()
                .w(status_col_w)
                .flex_shrink_0()
                .justify_center()
                .gap(px(6.))
                .when(show_progress, |this| {
                    this.child(progress_bar(task, &t))
                })
                .child(
                    div()
                        .text_size(rems(0.8125))
                        .text_color(status_color)
                        .truncate()
                        .child(status_inner),
                ),
        );
    div()
        .w_full()
        .h(layout::TASK_ROW_H)
        .flex_shrink_0()
        .pl(layout::LIST_INSET_L)
        .pr(layout::LIST_INSET_R)
        .child(row)
        .into_any_element()
}

/// Thunder's compact remaining-time text under the progress bar:
/// 剩余11分25秒 / 11m 25s left.
fn remaining_text(remaining: u64, speed: u64) -> Option<String> {
    if speed == 0 || remaining == 0 {
        return None;
    }
    let seconds = remaining / speed;
    let h = seconds / 3600;
    let m = (seconds % 3600) / 60;
    let s = seconds % 60;
    if h > 0 {
        let h = integer(h);
        let m = integer(m);
        let s = integer(s);
        Some(fmt(
            tr("Remaining {h} h {m} min {s} sec"),
            &[("h", &h), ("m", &m), ("s", &s)],
        ))
    } else {
        let m = integer(m);
        let s = integer(s);
        Some(fmt(
            tr("Remaining {m} min {s} sec"),
            &[("m", &m), ("s", &s)],
        ))
    }
}

/// Which action a row's hover button runs. Thunder swaps the size lane for a
/// small icon strip whose buttons depend on the tab and the file kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowActionKind {
    Toggle,
    Play,
    Open,
    Folder,
    Trash,
    Restore,
    Remove,
    ClearInvalid,
}

struct RowActionDef {
    kind: RowActionKind,
    icon: IconName,
    tip: &'static str,
}

fn is_video_name(name: &str) -> bool {
    matches!(
        name.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase()).as_deref(),
        Some(
            "mp4"
                | "mkv"
                | "avi"
                | "mov"
                | "wmv"
                | "flv"
                | "webm"
                | "ts"
                | "m4v"
                | "mpg"
                | "mpeg"
                | "rmvb"
                | "3gp"
                | "m3u8"
        )
    )
}

/// Thunder's row buttons, by tab:
/// - 正在下载: 开始/暂停任务 (file kind decides whether 播放视频 is there),
///   播放视频 (only when MDM can preview it), 打开文件夹, 放入回收站.
/// - 已完成: 播放视频 (video files) or 打开文件, 打开文件夹, 放入回收站.
/// - 回收站: 还原任务, 删除任务.
fn row_actions(view: &View, task: &Task, missing: bool) -> Vec<RowActionDef> {
    match view {
        View::Done if missing => vec![RowActionDef {
            kind: RowActionKind::ClearInvalid,
            icon: IconName::BrushCleaning,
            tip: tr("Delete invalid task"),
        }],
        View::Done => {
            if task.is_video_group() {
                vec![
                    RowActionDef {
                        kind: RowActionKind::Folder,
                        icon: IconName::Folder,
                        tip: tr("Open folder"),
                    },
                    RowActionDef {
                        kind: RowActionKind::Trash,
                        icon: IconName::Trash,
                        tip: tr("Move to recycle bin"),
                    },
                ]
            } else {
                let video = task.video_id.is_some() || is_video_name(&task.name);
                vec![
                    RowActionDef {
                        kind: RowActionKind::Open,
                        icon: if video {
                            IconName::CirclePlay
                        } else {
                            IconName::File
                        },
                        tip: if video {
                            tr("Play video")
                        } else {
                            tr("Open file")
                        },
                    },
                    RowActionDef {
                        kind: RowActionKind::Folder,
                        icon: IconName::Folder,
                        tip: tr("Open folder"),
                    },
                    RowActionDef {
                        kind: RowActionKind::Trash,
                        icon: IconName::Trash,
                        tip: tr("Move to recycle bin"),
                    },
                ]
            }
        }
        View::Trash => vec![
            RowActionDef {
                kind: RowActionKind::Restore,
                icon: IconName::Undo2,
                tip: tr("Restore task"),
            },
            RowActionDef {
                kind: RowActionKind::Remove,
                icon: IconName::X,
                tip: tr("Delete task"),
            },
        ],
        _ => {
            let active = task.status.is_active()
                || (task.status == Status::Queued && !task.manual_queue);
            let mut out = vec![RowActionDef {
                kind: RowActionKind::Toggle,
                icon: if active {
                    IconName::Pause
                } else {
                    IconName::ArrowDown
                },
                tip: if active {
                    tr("Pause task")
                } else {
                    tr("Start task")
                },
            }];
            if task.video_id.is_some() && !matches!(task.status, Status::Done | Status::Failed) {
                out.push(RowActionDef {
                    kind: RowActionKind::Play,
                    icon: IconName::CirclePlay,
                    tip: tr("Play video"),
                });
            }
            out.push(RowActionDef {
                kind: RowActionKind::Folder,
                icon: IconName::Folder,
                tip: tr("Open folder"),
            });
            out.push(RowActionDef {
                kind: RowActionKind::Trash,
                icon: IconName::Trash,
                tip: tr("Move to recycle bin"),
            });
            out
        }
    }
}

fn row_action_button(
    shell: Entity<Shell>,
    id: u64,
    index: usize,
    dir: std::path::PathBuf,
    reveal: std::path::PathBuf,
    def: RowActionDef,
    t: Tokens,
) -> AnyElement {
    let tip = def.tip;
    let kind = def.kind;
    let icon = def.icon;
    let icon_color = match kind {
        RowActionKind::Restore => t.text_tertiary,
        _ => t.text_secondary,
    };
    let hover_shell = shell.clone();
    let click_shell = shell;
    let tip_bounds: std::rc::Rc<std::cell::Cell<Option<gpui_kit::Bounds<Pixels>>>> =
        std::rc::Rc::new(std::cell::Cell::new(None));
    let bounds_cell = tip_bounds.clone();
    let button = div()
        .id(gpui_kit::SharedString::from(format!(
            "row-action-{id}-{kind:?}"
        )))
        .role(Role::Button)
        .aria_label(tip)
        .w(px(30.))
        .h(px(30.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .cursor_pointer()
        .hover(move |s| s.bg(t.row_action_hover))
        .on_hover(move |hovered, window, cx| {
            let tip = tip.to_string();
            hover_shell.update(cx, |shell, cx| {
                if *hovered {
                    let tip = tip_bounds
                        .get()
                        .map(|bounds| HoverTip::new(tip.clone(), bounds))
                        .unwrap_or_else(|| {
                            HoverTip::at_pointer(tip.clone(), window.mouse_position(), 30.0)
                        });
                    shell.hover_tip = Some(tip);
                } else if shell
                    .hover_tip
                    .as_ref()
                    .is_some_and(|hover| hover.text.as_ref() == tip)
                {
                    shell.hover_tip = None;
                }
                cx.notify();
            });
        })
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            match kind {
                RowActionKind::Toggle => {
                    click_shell.update(cx, |shell, cx| shell.toggle_at(index, cx))
                }
                RowActionKind::Play => click_shell.update(cx, |shell, cx| {
                    shell.menu_do(MenuAction::Preview, vec![id], window, cx)
                }),
                RowActionKind::Open => click_shell.update(cx, |shell, cx| {
                    shell.menu_do(MenuAction::Open, vec![id], window, cx)
                }),
                RowActionKind::Folder => {
                    // Single-file rows locate the file itself; folder rows
                    // (torrents, galleries) locate their folder. Fall back to
                    // the folder while a file does not exist yet.
                    let target = if reveal.exists() { &reveal } else { &dir };
                    shell::open_with(target, true);
                }
                RowActionKind::Trash => click_shell.update(cx, |shell, cx| {
                    shell.move_to_trash(&[id], cx)
                }),
                RowActionKind::ClearInvalid => {
                    click_shell.update(cx, |shell, cx| {
                        shell.remove_rows(&[id], cx);
                        cx.notify();
                    })
                }
                RowActionKind::Restore => click_shell.update(cx, |shell, cx| {
                    shell.restore_rows(&[id], cx)
                }),
                RowActionKind::Remove => click_shell.update(cx, |shell, cx| {
                    shell.confirm_trash_delete(vec![id], window, cx)
                }),
            }
        })
        .child(
            Icon::new(icon)
                .with_size(px(18.))
                .text_color(icon_color),
        );
    div()
        .flex_shrink_0()
        .on_children_prepainted(move |bounds, _window, _cx| {
            if let Some(bounds) = bounds.first() {
                bounds_cell.set(Some(*bounds));
            }
        })
        .child(button)
        .into_any_element()
}

/// The thin line over the status text: Thunder's progress bar, built from the
/// engine's segments laid end to end with no gaps between them, so the bar
/// reads as one continuous stroke (blue on the left fading to cyan) over a
/// soft track. The gradient spans the filled part, as Thunder's does. A row
/// without segments falls back to whole-file progress.
const PROGRESS_BAR_W: f32 = 310.0;

/// How much of the 300px progress bar is filled: each segment's downloaded
/// length laid end to end, so the pieces meet with no gaps between them.
fn progress_fill(task: &Task) -> f32 {
    let mut fill_w = 0.0f32;
    if let Some(size) = task.size.filter(|size| *size > 0) {
        if !task.segments.is_empty() {
            for seg in &task.segments {
                if seg.end <= seg.start {
                    continue;
                }
                let done = seg.cursor.clamp(seg.start, seg.end) - seg.start;
                fill_w += (done as f64 / size as f64 * PROGRESS_BAR_W as f64) as f32;
            }
        } else if let Some(progress) = task.progress() {
            fill_w = progress.clamp(0.0, 1.0) * PROGRESS_BAR_W;
        }
    }
    fill_w.clamp(0.0, PROGRESS_BAR_W)
}

fn progress_bar(task: &Task, t: &Tokens) -> AnyElement {
    let fill_w = progress_fill(task);
    let mut bar = div()
        .relative()
        .w(px(PROGRESS_BAR_W))
        .h(px(3.))
        .rounded(px(1.5))
        .overflow_hidden()
        .bg(t.progress_track);
    if fill_w > 0.0 {
        let w = fill_w.clamp(2.0, PROGRESS_BAR_W);
        let fill = div()
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .h(px(3.))
            .w(px(w))
            .rounded(px(1.5));
        let fill = if task.status == Status::Running {
            let from: gpui_kit::Hsla = t.progress_from.into();
            let to: gpui_kit::Hsla = t.progress_to.into();
            fill.bg(gpui_kit::linear_gradient(
                90.,
                gpui_kit::linear_color_stop(from, 0.0),
                gpui_kit::linear_color_stop(to, 1.0),
            ))
        } else {
            fill.bg(t.progress_paused)
        };
        bar = bar.child(fill);
    }
    bar.into_any_element()
}

/// A click on a row: the shell's focus, its selection (⌘ toggles, Shift takes
/// the range), and a double click opens what the row is on.
fn handle_click(
    shell: Entity<Shell>,
    index: usize,
    event: &ClickEvent,
    window: &mut Window,
    cx: &mut App,
) {
    let modifiers = event.modifiers();
    let double = event.click_count() == 2;
    let _ = shell.update(cx, |shell, cx| {
        window.focus(&shell.focus.clone(), cx);
        if double {
            if let Some(task) = shell.tasks.get(index)
                && task.status == Status::Done
                && !task.trashed
            {
                shell::open_with(&task.path(), false);
            }
            return;
        }
        let pos = shell
            .visible()
            .iter()
            .position(|&ix| ix == index)
            .unwrap_or(0);
        let pick = if modifiers.shift {
            mdm_core::Pick::Range {
                to: pos,
                add: modifiers.platform || modifiers.control,
            }
        } else if modifiers.platform || modifiers.control {
            mdm_core::Pick::Toggle(pos)
        } else {
            mdm_core::Pick::Only(pos)
        };
        shell.select(pick, cx);
    });
}

fn shell_tc(context: &str, source: &'static str) -> &'static str {
    mdm_core::i18n::tc(context, source)
}

/// Add one actionable entry to the row menu, skipping it when unavailable.
fn push_menu_item(
    entries: &mut Vec<Option<RowMenuEntry>>,
    label: String,
    enabled: bool,
    action: MenuAction,
) {
    if enabled {
        entries.push(Some(RowMenuEntry {
            label,
            enabled: true,
            action,
        }));
    }
}

fn push_menu_sep(entries: &mut Vec<Option<RowMenuEntry>>) {
    if !entries.is_empty() && !matches!(entries.last(), Some(None)) {
        entries.push(None);
    }
}

/// What a download row stands for; the right-click menu is built from this so
/// a torrent never gets the plain-file checksum/refresh commands and a plain
/// file never gets torrent-only commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowKind {
    File,
    Torrent,
    Video,
    VideoGroup,
    Gallery,
    Aria2,
}

fn row_kind(task: &Task) -> RowKind {
    if task.torrent_id.is_some() || task.torrent_hash.is_some() {
        RowKind::Torrent
    } else if task.is_video_group() {
        RowKind::VideoGroup
    } else if task.video_id.is_some() {
        RowKind::Video
    } else if task.gallery_id.is_some() {
        RowKind::Gallery
    } else if task.aria2_gid.is_some() {
        RowKind::Aria2
    } else {
        RowKind::File
    }
}

/// The downloads a right-click acts on: the whole selection when the row is in
/// it, otherwise just that row.
fn menu_targets(ids: &[u64], hovered: u64) -> Vec<u64> {
    if ids.contains(&hovered) && ids.len() > 1 {
        ids.to_vec()
    } else {
        vec![hovered]
    }
}

impl Shell {
    /// True while a floating menu, panel or dialog would receive a click in
    /// the list area first; a press there must not arm the selection box.
    fn marquee_blocked(&self) -> bool {
        self.row_menu.is_some()
            || self.context_menu.is_some()
            || self.detail_panel.is_some()
            || self.sort_menu_open
            || self.plus_menu_open
            || self.done_filter_open
            || self.speed_menu_open
            || self.schedule_popover_open
            || self.surfaces.add.is_some()
            || self.surfaces.video_or_playlist.is_some()
            || self.surfaces.duplicate.is_some()
            || self.surfaces.checksum_dialog.is_some()
            || self.surfaces.connections_dialog.is_some()
            || self.surfaces.request_dialog.is_some()
            || self.surfaces.refresh_dialog.is_some()
            || self.surfaces.share_ask.is_some()
            || self.surfaces.list_import.is_some()
            || self.surfaces.unfinished_export.is_some()
            || self.surfaces.unfinished_import.is_some()
            || self.surfaces.clipboard_import.is_some()
            || self.surfaces.confirm_dialog.is_some()
            || self.surfaces.settings_dialog.is_some()
    }

    /// The visible row indices touched by the current selection rectangle.
    fn marquee_picked(&self, rows: &[u64], marquee: &MarqueeState) -> Vec<usize> {
        let Some(bounds) = self.list_bounds.get() else {
            return Vec::new();
        };
        if rows.is_empty() {
            return Vec::new();
        }
        let offset_y = self.list_scroll.0.borrow().base_handle.offset().y;
        let local_top = (marquee.origin.y.min(marquee.current.y) - bounds.top()).max(px(0.));
        let local_bottom =
            (marquee.origin.y.max(marquee.current.y) - bounds.top()).min(bounds.size.height);
        if local_bottom <= local_top {
            return Vec::new();
        }
        let top = local_top - offset_y;
        let bottom = local_bottom - offset_y;
        let row_h = layout::TASK_ROW_H.as_f32();
        let first = (top.as_f32() / row_h).floor().max(0.0) as usize;
        if first >= rows.len() {
            return Vec::new();
        }
        let last = (((bottom.as_f32() / row_h).ceil() as usize).saturating_sub(1))
            .min(rows.len().saturating_sub(1));
        if last < first {
            Vec::new()
        } else {
            (first..=last).collect()
        }
    }

    /// Recompute the selection from the live selection box.
    pub(crate) fn update_marquee_selection(&mut self, cx: &mut Context<Self>) {
        let Some(marquee) = self.marquee else {
            return;
        };
        if !marquee.dragging {
            return;
        }
        let rows = self.row_ids();
        let picked = self.marquee_picked(&rows, &marquee);
        self.selection.apply(
            Pick::Rows {
                rows: picked,
                add: marquee.add,
            },
            &rows,
        );
        cx.notify();
    }

    /// Right-click on empty list space: the list-wide commands that are not
    /// about the kind or state of any one task.
    pub(crate) fn open_list_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus.clone(), cx);
        let mut entries: Vec<Option<RowMenuEntry>> = Vec::new();
        push_menu_item(
            &mut entries,
            tr("Copy all addresses to clipboard").to_owned(),
            true,
            MenuAction::CopyAllAddresses,
        );
        push_menu_item(
            &mut entries,
            tr("Add batch download from clipboard").to_owned(),
            true,
            MenuAction::ImportClipboard,
        );
        push_menu_sep(&mut entries);
        push_menu_item(
            &mut entries,
            tr("Export download list").to_owned(),
            true,
            MenuAction::ExportListBackup,
        );
        push_menu_item(
            &mut entries,
            tr("Import download list").to_owned(),
            true,
            MenuAction::ImportListBackup,
        );
        push_menu_item(
            &mut entries,
            tr("Import unfinished download...").to_owned(),
            true,
            MenuAction::ImportUnfinished,
        );
        self.row_menu = Some(RowMenuState {
            targets: Vec::new(),
            position,
            entries,
        });
        cx.notify();
    }

    /// Right-click on a row: select it (keeping a multi-selection the row is
    /// already part of), build the Thunder-style menu for it, and show it at
    /// the pointer.
    pub(crate) fn open_row_menu(
        &mut self,
        row_id: u64,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row_index) = self.tasks.iter().position(|task| task.id == row_id) else {
            return;
        };
        let pos = self
            .visible()
            .iter()
            .position(|&ix| ix == row_index)
            .unwrap_or(0);
        window.focus(&self.focus.clone(), cx);
        let pick = if self.selection.contains(row_id) {
            Pick::Focus(pos)
        } else {
            Pick::Only(pos)
        };
        self.select(pick, cx);
        let targets = menu_targets(self.selection.ids(), row_id);
        let entries = self.row_menu_entries(&targets);
        self.row_menu = Some(RowMenuState {
            targets,
            position,
            entries,
        });
        cx.notify();
    }

    /// The entries of a row's menu, shaped by what the row is and whether the
    /// right-click acts on one row or the whole selection.
    fn row_menu_entries(&self, targets: &[u64]) -> Vec<Option<RowMenuEntry>> {
        let chosen: Vec<&Task> = targets
            .iter()
            .filter_map(|id| self.tasks.iter().find(|task| task.id == *id))
            .collect();
        if chosen.is_empty() {
            return Vec::new();
        }
        let single = chosen.len() == 1;
        let in_trash = chosen.iter().all(|task| task.trashed);

        let mut entries: Vec<Option<RowMenuEntry>> = Vec::new();
        if in_trash {
            entries.push(Some(RowMenuEntry {
                label: tr("Restore task").to_owned(),
                enabled: true,
                action: MenuAction::Restore,
            }));
            push_menu_sep(&mut entries);
            entries.push(Some(RowMenuEntry {
                label: tr("Delete task").to_owned(),
                enabled: true,
                action: MenuAction::DeleteForever,
            }));
            if single {
                push_menu_sep(&mut entries);
                entries.push(Some(RowMenuEntry {
                    label: tr("Task details").to_owned(),
                    enabled: true,
                    action: MenuAction::TaskDetails,
                }));
            }
            return entries;
        }

        // Start and pause are one toggle: if anything chosen is stopped, start;
        // when every chosen row is moving, pause.
        let any_idle = chosen.iter().any(|task| !task.status.is_active());
        entries.push(Some(RowMenuEntry {
            label: tr(if any_idle { "Start task" } else { "Pause task" }).to_owned(),
            enabled: true,
            action: if any_idle {
                MenuAction::Start
            } else {
                MenuAction::Pause
            },
        }));

        let mut after_top = Vec::new();
        if single {
            let task = chosen[0];
            let kind = row_kind(task);
            match kind {
                RowKind::File | RowKind::Video | RowKind::Aria2 => {
                    if task.status == Status::Done {
                        push_menu_item(
                            &mut after_top,
                            tc("menu", "Open").to_owned(),
                            true,
                            MenuAction::Open,
                        );
                        push_menu_item(
                            &mut after_top,
                            tr("Open folder").to_owned(),
                            true,
                            MenuAction::Reveal,
                        );
                    }
                    if kind == RowKind::Video
                        && task.video_id.is_some()
                        && !matches!(task.status, Status::Done | Status::Failed)
                    {
                        push_menu_item(
                            &mut after_top,
                            shell_tc("menu", "Preview").to_owned(),
                            true,
                            MenuAction::Preview,
                        );
                    }
                    push_menu_item(
                        &mut after_top,
                        shell_tc("extension", "Copy link").to_owned(),
                        !task.source.is_empty(),
                        MenuAction::CopyLink,
                    );
                    if kind == RowKind::File {
                        push_menu_item(
                            &mut after_top,
                            tr("Redownload").to_owned(),
                            task.can_redownload(),
                            MenuAction::Redownload,
                        );
                        push_menu_item(
                            &mut after_top,
                            tr("Verify checksum").to_owned(),
                            !task.status.is_active(),
                            MenuAction::VerifyChecksum,
                        );
                        let connections =
                            task.connections_now(self.settings.connections()).is_some();
                        push_menu_item(
                            &mut after_top,
                            tr("Number of connections:").to_owned(),
                            connections,
                            MenuAction::Connections,
                        );
                        push_menu_item(
                            &mut after_top,
                            tr("Connection...").to_owned(),
                            task.request_editable(),
                            MenuAction::RequestSettings,
                        );
                        push_menu_item(
                            &mut after_top,
                            tr("Refresh download address").to_owned(),
                            task.refreshable(),
                            MenuAction::RefreshAddress,
                        );
                        push_menu_item(
                            &mut after_top,
                            tr("Export unfinished download...").to_owned(),
                            mdm_core::partpack::exportable(task),
                            MenuAction::ExportUnfinished,
                        );
                        let missing = task.status == Status::Done && !task.path().exists();
                        push_menu_item(
                            &mut after_top,
                            tc("menu", "Delete Missing").to_owned(),
                            missing,
                            MenuAction::DeleteMissing,
                        );
                    }
                }
                RowKind::Torrent => {
                    push_menu_item(
                        &mut after_top,
                        tr("Open folder").to_owned(),
                        true,
                        MenuAction::Reveal,
                    );
                    push_menu_item(
                        &mut after_top,
                        shell_tc("extension", "Copy link").to_owned(),
                        !task.source.is_empty(),
                        MenuAction::CopyLink,
                    );
                    let kept = task
                        .torrent_hash
                        .as_deref()
                        .is_some_and(|hash| mdm_core::torrent::kept_torrent(hash).is_some());
                    push_menu_item(
                        &mut after_top,
                        shell_tc("menu", "Save .torrent file as...").to_owned(),
                        kept,
                        MenuAction::SaveTorrent,
                    );
                    push_menu_item(
                        &mut after_top,
                        shell_tc("menu", "Share limits...").to_owned(),
                        task.torrent_id.is_some(),
                        MenuAction::ShareLimits,
                    );
                }
                RowKind::VideoGroup | RowKind::Gallery => {
                    push_menu_item(
                        &mut after_top,
                        tr("Open folder").to_owned(),
                        true,
                        MenuAction::Reveal,
                    );
                    push_menu_item(
                        &mut after_top,
                        shell_tc("extension", "Copy link").to_owned(),
                        !task.source.is_empty(),
                        MenuAction::CopyLink,
                    );
                }
            }
        } else {
            // A multi-selection only offers commands that act on every chosen
            // row; single-dialog commands are left out.
            push_menu_item(
                &mut after_top,
                shell_tc("extension", "Copy link").to_owned(),
                chosen.iter().any(|task| !task.source.is_empty()),
                MenuAction::CopyLink,
            );
            let any_missing = chosen
                .iter()
                .any(|task| task.status == Status::Done && !task.path().exists());
            push_menu_item(
                &mut after_top,
                tc("menu", "Delete Missing").to_owned(),
                any_missing,
                MenuAction::DeleteMissing,
            );
        }

        if !after_top.is_empty() {
            push_menu_sep(&mut entries);
            entries.extend(after_top);
        }

        if any_idle {
            push_menu_sep(&mut entries);
            push_menu_item(
                &mut entries,
                shell_tc("menu", "Remove with files").to_owned(),
                true,
                MenuAction::Trash,
            );
            push_menu_item(
                &mut entries,
                shell_tc("menu", "Remove").to_owned(),
                true,
                MenuAction::Remove,
            );
        }
        if single {
            push_menu_sep(&mut entries);
            entries.push(Some(RowMenuEntry {
                label: tr("Task details").to_owned(),
                enabled: true,
                action: MenuAction::TaskDetails,
            }));
        }
        entries
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn column_widths_match_thunders_right_anchored_lanes() {
        use super::{View, column_widths};
        use gpui_kit::px;

        assert_eq!(column_widths(&View::Unfinished), (px(200.), px(335.)));
        assert_eq!(column_widths(&View::All), (px(200.), px(335.)));
        assert_eq!(column_widths(&View::Done), (px(189.), px(271.)));
        assert_eq!(column_widths(&View::Trash), (px(189.), px(271.)));

        // Measured on Thunder at the 1120px window width: right inset 40px.
        for (view, size_x, status_x) in [
            (View::Unfinished, 545., 745.),
            (View::Done, 620., 809.),
            (View::Trash, 620., 809.),
        ] {
            let (size_w, status_w) = column_widths(&view);
            let inner_right = 1120.0 - 40.0;
            assert_eq!(inner_right - f32::from(status_w), status_x);
            assert_eq!(inner_right - f32::from(status_w) - f32::from(size_w), size_x);
        }
    }

    use super::{
        PROGRESS_BAR_W, RowActionKind, RowKind, icon_for, icon_for_name, is_video_name,
        progress_fill, row_actions, row_kind,
    };
    use crate::shell::View;
    use gpui_kit::assets::IconName;
    use mdm_core::{Segment, Status, Task};

    fn task(name: &str) -> Task {
        Task::new(1, name, "/downloads")
    }

    #[test]
    fn row_actions_depend_on_the_tab_and_the_file_kind() {
        let paused = Task {
            status: Status::Paused,
            ..task("a.mkv")
        };
        let unfinished: Vec<RowActionKind> = row_actions(&View::Unfinished, &paused, false)
            .into_iter()
            .map(|action| action.kind)
            .collect();
        assert_eq!(
            unfinished,
            vec![
                RowActionKind::Toggle,
                RowActionKind::Folder,
                RowActionKind::Trash
            ]
        );
        let running = Task {
            status: Status::Running,
            ..task("a.mkv")
        };
        let actions = row_actions(&View::Unfinished, &running, false);
        assert_eq!(actions[0].icon, IconName::Pause);
        assert_eq!(actions[0].tip, "暂停任务");

        let video = task("film.mp4");
        let actions = row_actions(&View::Done, &video, false);
        assert_eq!(actions[0].icon, IconName::CirclePlay);
        assert_eq!(actions[0].tip, "播放视频");
        let document = task("appcast.xml");
        let actions = row_actions(&View::Done, &document, false);
        assert_eq!(actions[0].icon, IconName::File);
        assert_eq!(actions[0].tip, "打开文件");

        let removed = row_actions(&View::Done, &document, true);
        assert_eq!(removed.len(), 1);
        assert_eq!(removed[0].kind, RowActionKind::ClearInvalid);
        assert_eq!(removed[0].icon, IconName::BrushCleaning);
        assert_eq!(removed[0].tip, "删除失效任务");

        let trashed = row_actions(&View::Trash, &document, false);
        let kinds: Vec<RowActionKind> = trashed.into_iter().map(|action| action.kind).collect();
        assert_eq!(kinds, vec![RowActionKind::Restore, RowActionKind::Remove]);
        assert!(is_video_name("CLIP.MP4"));
        assert!(!is_video_name("appcast.xml"));
    }

    #[test]
    fn icon_for_name_covers_all_thunder_file_kind_icons() {
        let cases = [
            ("a.mp4", "thunder/fic_video.png"),
            ("a.m3u8", "thunder/fic_videom3u8.png"),
            ("a.m3u", "thunder/fic_videom3u.png"),
            ("a.mp3", "thunder/fic_music.png"),
            ("a.gif", "thunder/fic_gif.png"),
            ("a.png", "thunder/fic_image.png"),
            ("a.pdf", "thunder/fic_pdf.png"),
            ("a.docx", "thunder/fic_word.png"),
            ("a.pages", "thunder/fic_pages.png"),
            ("a.xlsx", "thunder/fic_excel.png"),
            ("a.numbers", "thunder/fic_numbers.png"),
            ("a.pptx", "thunder/fic_ppt.png"),
            ("a.KEY", "thunder/fic_key.png"),
            ("a.zip", "thunder/fic_zip.png"),
            ("a.dmg", "thunder/fic_dmg.png"),
            ("a.iso", "thunder/fic_iso.png"),
            ("a.exe", "thunder/fic_exe.png"),
            ("a.pkg", "thunder/fic_pkg.png"),
            ("a.dll", "thunder/fic_dll.png"),
            ("a.apk", "thunder/fic_apk.png"),
            ("a.ipa", "thunder/fic_ipa.png"),
            ("a.ipsw", "thunder/fic_ipsw.png"),
            ("a.html", "thunder/fic_html.png"),
            ("a.txt", "thunder/fic_text.png"),
            ("a.srt", "thunder/fic_captions.png"),
            ("a.ASS", "thunder/fic_captions.png"),
            ("a.sub", "thunder/fic_captions.png"),
            ("a.chm", "thunder/fic_bookchm.png"),
            ("a.epub", "thunder/fic_bookepub.png"),
            ("a.mobi", "thunder/fic_bookmobi.png"),
            ("a.torrent", "thunder/fic_bt.png"),
            ("a.url", "thunder/fic_url.png"),
            ("a.webloc", "thunder/fic_url.png"),
            (
                "https://example.com/book.EPUB?token=1#p",
                "thunder/fic_bookepub.png",
            ),
        ];
        for (name, want) in cases {
            assert_eq!(icon_for_name(name), Some(want), "icon for {name}");
        }
        assert_eq!(icon_for_name("noext"), None);
        assert_eq!(icon_for_name("unknown.zzz"), None);
    }

    #[test]
    fn icon_for_picks_task_kind_icons_and_every_path_is_embedded() {
        use gpui_kit::AssetSource;

        let torrent = Task {
            torrent_hash: Some("0123456789abcdef".into()),
            ..task("ubuntu.iso")
        };
        assert_eq!(icon_for(&torrent), "thunder/fic_btfolder.png");

        let magnet = Task {
            source: "magnet:?xt=urn:btih:0123456789abcdef".into(),
            ..task("0123456789abcdef")
        };
        assert_eq!(icon_for(&magnet), "thunder/fic_magnet.png");

        let book = task("三体.epub");
        assert_eq!(icon_for(&book), "thunder/fic_bookepub.png");

        for icon in [
            icon_for(&torrent),
            icon_for(&magnet),
            icon_for(&book),
            icon_for(&task("unknown.zzz")),
        ] {
            assert!(
                crate::assets::AppAssets.load(icon).ok().flatten().is_some(),
                "embedded asset missing: {icon}"
            );
        }
    }

    #[test]
    fn row_kind_tells_torrents_videos_and_plain_files_apart() {
        let plain = task("archive.zip");
        assert_eq!(row_kind(&plain), RowKind::File);

        let mut torrent = task("download");
        torrent.torrent_hash = Some("0123456789abcdef".into());
        assert_eq!(row_kind(&torrent), RowKind::Torrent);

        let mut video = task("film.mp4");
        video.video_id = Some(7);
        assert_eq!(row_kind(&video), RowKind::Video);
    }

    #[test]
    fn progress_fill_lays_segments_end_to_end_without_gaps() {
        let mut segmented = task("big.bin");
        segmented.size = Some(1000);
        segmented.segments = vec![
            Segment {
                start: 0,
                cursor: 50,
                end: 100,
            },
            Segment {
                start: 100,
                cursor: 150,
                end: 200,
            },
            Segment {
                start: 800,
                cursor: 900,
                end: 1000,
            },
        ];
        assert!((progress_fill(&segmented) - 0.2 * PROGRESS_BAR_W).abs() < 0.01);

        let mut whole = task("whole.bin");
        whole.size = Some(1000);
        whole.done = 250;
        assert!((progress_fill(&whole) - 0.25 * PROGRESS_BAR_W).abs() < 0.01);
    }
}
