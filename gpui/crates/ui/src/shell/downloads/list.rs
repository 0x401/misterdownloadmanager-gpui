//! The Thunder-style download list: 66px rows with a file-kind icon, the name
//! over its host, the size / progress lane and the status lane. Only the rows
//! on screen are painted (`uniform_list`), so a list of 100 000 still holds.
//!
//! Selection and every action stay the shell's: a click goes through
//! [`handle_click`] into [`Shell::select`], the row menu is built by
//! [`Shell::context_menu_for`] and dispatches through [`Shell::menu_do`].

use gpui_kit::base::{h_flex, v_flex};
use gpui_kit_modern::components::tooltip::HoverTip;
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
    let ext = name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase());
    let ext = ext.as_deref()?;
    match ext {
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "ts" | "m4v" | "mpg"
        | "mpeg" | "rmvb" | "3gp" => Some(paths::FIC_VIDEO),
        "m3u8" => Some(paths::FIC_VIDEOM3U8),
        "mp3" | "flac" | "wav" | "aac" | "ogg" | "m4a" | "wma" => Some(paths::FIC_MUSIC),
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "heic" | "svg" => Some(if ext == "gif" {
            paths::FIC_GIF
        } else {
            paths::FIC_IMAGE
        }),
        "pdf" => Some(paths::FIC_PDF),
        "doc" | "docx" | "rtf" | "odt" => Some(paths::FIC_WORD),
        "xls" | "xlsx" | "csv" => Some(paths::FIC_EXCEL),
        "ppt" | "pptx" | "key" => Some(paths::FIC_PPT),
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" => Some(paths::FIC_ZIP),
        "dmg" => Some(paths::FIC_DMG),
        "iso" | "img" => Some(paths::FIC_ISO),
        "exe" | "msi" => Some(paths::FIC_EXE),
        "apk" => Some(paths::FIC_APK),
        "ipa" => Some(paths::FIC_IPA),
        "html" | "htm" | "xhtml" => Some(paths::FIC_HTML),
        "txt" | "md" | "log" | "json" | "xml" | "yaml" | "yml" => Some(paths::FIC_TEXT),
        "torrent" => Some(paths::FIC_BT),
        _ => None,
    }
}

pub(crate) fn icon_for(task: &Task) -> &'static str {
    if task.torrent_id.is_some() || task.torrent_hash.is_some() {
        return paths::FIC_BTFOLDER;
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
        return empty_state(shell, &t, &view, dark).into_any_element();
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
                let count = task
                    .torrent_id
                    .and_then(|job| state.torrent.as_ref().and_then(|hub| hub.swarm(job)))
                    .map(|swarm| swarm.files.len())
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
                dark,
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

fn empty_state(shell: Entity<Shell>, t: &Tokens, view: &View, dark: bool) -> AnyElement {
    let t = *t;
    let trash = matches!(view, View::Trash);
    let title = if trash {
        tr("The recycle bin is empty").to_owned()
    } else {
        tr("No downloads yet").to_owned()
    };
    let hint = tr("Paste a link, or press “＋ New” at the top right").to_owned();
    let picture = if trash {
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
        .gap_2()
        .child(img(picture).w(px(160.)).h(px(160.)).flex_shrink_0())
        .child(div().text_color(t.text_secondary).child(title))
        .when(!trash, |this| this.child(div().text_xs().text_color(t.text_tertiary).child(hint)))
        .when(!trash, |this| {
            this.child(
                div()
                    .id("empty-new")
                    .mt_2()
                    .px(px(18.))
                    .h(px(34.))
                    .flex()
                    .items_center()
                    .rounded(px(8.))
                    .bg(t.accent)
                    .text_color(t.accent_fg)
                    .text_size(rems(0.8125))
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.accent_hover))
                    .on_click(move |_, window, cx| {
                        let shell = shell.clone();
                        let _ = shell.update(cx, |shell, cx| shell.open_add(window, cx));
                    })
                    .child(tr("Add new download")),
            )
        })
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
    dark: bool,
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
    let actions = row_actions(view, task, dark, missing);
    let name_color = if missing { t.text_tertiary } else { t.text_primary };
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
    let drag_shell = shell.clone();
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
        .on_drag(DragRow { id }, |_, _, _, cx| {
            cx.new(|_| ExternalPaths::default())
        })
        .external_drag_payload(move |drag: &DragRow, _, cx| {
            let state = drag_shell.read(cx);
            let selected = state.selection.ids();
            let paths = mdm_core::task::drag_files(&state.tasks, drag.id, selected);
            let entries = mdm_core::task::drag_entries(&paths);
            (!entries.is_empty()).then(|| ExternalDragPayload::Files(FileDragPaths::new(entries)))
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
            },
        )
        .child(
            img(icon_for(task))
                .w(px(34.))
                .h(px(34.))
                .flex_shrink_0()
                .mr(px(14.))
                .when(missing, |this| this.opacity(0.5)),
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
                .w(layout::SIZE_COL_W)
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
                .w(layout::STATUS_COL_W)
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
    icon: &'static str,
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
fn row_actions(view: &View, task: &Task, dark: bool, missing: bool) -> Vec<RowActionDef> {
    let play_icon = if dark {
        paths::ROW_PLAY_LIGHT
    } else {
        paths::ROW_PLAY
    };
    let trash_icon = if dark {
        paths::ROW_TRASH_LIGHT
    } else {
        paths::ROW_TRASH
    };
    let restore_icon = if dark {
        paths::ROW_RESTORE_LIGHT
    } else {
        paths::ROW_RESTORE
    };
    match view {
        View::Done if missing => vec![RowActionDef {
            kind: RowActionKind::ClearInvalid,
            icon: paths::ROW_CLEAR,
            tip: tr("Delete invalid task"),
        }],
        View::Done => {
            if task.is_video_group() {
                vec![
                    RowActionDef {
                        kind: RowActionKind::Folder,
                        icon: paths::ROW_FOLDER,
                        tip: tr("Open folder"),
                    },
                    RowActionDef {
                        kind: RowActionKind::Trash,
                        icon: trash_icon,
                        tip: tr("Move to recycle bin"),
                    },
                ]
            } else {
                let video = task.video_id.is_some() || is_video_name(&task.name);
                vec![
                    RowActionDef {
                        kind: RowActionKind::Open,
                        icon: if video { play_icon } else { paths::ROW_OPEN },
                        tip: if video {
                            tr("Play video")
                        } else {
                            tr("Open file")
                        },
                    },
                    RowActionDef {
                        kind: RowActionKind::Folder,
                        icon: paths::ROW_FOLDER,
                        tip: tr("Open folder"),
                    },
                    RowActionDef {
                        kind: RowActionKind::Trash,
                        icon: trash_icon,
                        tip: tr("Move to recycle bin"),
                    },
                ]
            }
        }
        View::Trash => vec![
            RowActionDef {
                kind: RowActionKind::Restore,
                icon: restore_icon,
                tip: tr("Restore task"),
            },
            RowActionDef {
                kind: RowActionKind::Remove,
                icon: paths::ROW_REMOVE,
                tip: tr("Delete task"),
            },
        ],
        _ => {
            let active = task.status.is_active() || task.status == Status::Queued;
            let mut out = vec![RowActionDef {
                kind: RowActionKind::Toggle,
                icon: if active {
                    paths::ROW_STOP
                } else {
                    paths::ROW_START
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
                    icon: play_icon,
                    tip: tr("Play video"),
                });
            }
            out.push(RowActionDef {
                kind: RowActionKind::Folder,
                icon: paths::ROW_FOLDER,
                tip: tr("Open folder"),
            });
            out.push(RowActionDef {
                kind: RowActionKind::Trash,
                icon: trash_icon,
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
        .child(img(def.icon).w(px(26.)).h(px(26.)));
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

    /// The entries of one row's menu, in Thunder's order: 开始/暂停任务 at the
    /// top (the unavailable one greyed), then the file commands, the list
    /// commands, the recycle/remove pair and 任务详情 last.
    fn row_menu_entries(&self, targets: &[u64]) -> Vec<Option<RowMenuEntry>> {
        let chosen: Vec<&Task> = targets
            .iter()
            .filter_map(|id| self.tasks.iter().find(|task| task.id == *id))
            .collect();
        let single = chosen.len() == 1;
        let done = single && chosen[0].status == Status::Done;
        let reveal = single && (done || chosen[0].torrent_id.is_some());
        let has_link = chosen.iter().any(|task| !task.source.is_empty());
        let can_redownload = single && chosen[0].can_redownload();
        let any_idle = chosen.iter().any(|task| !task.status.is_active());
        let any_active = chosen.iter().any(|task| task.status.is_active());
        let is_torrent = single
            && chosen[0]
                .torrent_hash
                .as_deref()
                .is_some_and(|hash| mdm_core::torrent::kept_torrent(hash).is_some());
        let can_share = single && chosen[0].torrent_id.is_some();
        let can_connections = single
            && chosen[0]
                .connections_now(self.settings.connections())
                .is_some();
        let can_request = single && chosen[0].request_editable();
        let can_refresh = single && chosen[0].refreshable();
        let can_preview = single
            && chosen[0].video_id.is_some()
            && !matches!(chosen[0].status, Status::Done | Status::Failed);
        let chosen_exportable = single && mdm_core::partpack::exportable(chosen[0]);
        let any_done = self.tasks.iter().any(|task| task.status == Status::Done);

        let mut entries: Vec<Option<RowMenuEntry>> = Vec::new();
        entries.push(Some(RowMenuEntry {
            label: tr("Start task").to_owned(),
            enabled: any_idle,
            action: MenuAction::Start,
        }));
        entries.push(Some(RowMenuEntry {
            label: tr("Pause task").to_owned(),
            enabled: any_active,
            action: MenuAction::Pause,
        }));
        push_menu_sep(&mut entries);

        let before = entries.len();
        push_menu_item(
            &mut entries,
            tc("menu", "Open").to_owned(),
            done,
            MenuAction::Open,
        );
        push_menu_item(
            &mut entries,
            tr("Open folder").to_owned(),
            reveal,
            MenuAction::Reveal,
        );
        push_menu_item(
            &mut entries,
            shell_tc("menu", "Preview").to_owned(),
            can_preview,
            MenuAction::Preview,
        );
        push_menu_item(
            &mut entries,
            shell_tc("extension", "Copy link").to_owned(),
            has_link,
            MenuAction::CopyLink,
        );
        push_menu_item(
            &mut entries,
            tr("Redownload").to_owned(),
            can_redownload,
            MenuAction::Redownload,
        );
        push_menu_item(
            &mut entries,
            tr("Verify checksum").to_owned(),
            single,
            MenuAction::VerifyChecksum,
        );
        push_menu_item(
            &mut entries,
            tr("Number of connections:").to_owned(),
            can_connections,
            MenuAction::Connections,
        );
        push_menu_item(
            &mut entries,
            tr("Connection...").to_owned(),
            can_request,
            MenuAction::RequestSettings,
        );
        push_menu_item(
            &mut entries,
            tr("Refresh download address").to_owned(),
            can_refresh,
            MenuAction::RefreshAddress,
        );
        push_menu_item(
            &mut entries,
            shell_tc("menu", "Save .torrent file as...").to_owned(),
            is_torrent,
            MenuAction::SaveTorrent,
        );
        push_menu_item(
            &mut entries,
            shell_tc("menu", "Share limits...").to_owned(),
            can_share,
            MenuAction::ShareLimits,
        );
        push_menu_item(
            &mut entries,
            shell_tc("menu", "Delete Missing").to_owned(),
            any_done,
            MenuAction::DeleteMissing,
        );
        if entries.len() > before {
            push_menu_sep(&mut entries);
        }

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
            tr("Export unfinished download...").to_owned(),
            single && chosen_exportable,
            MenuAction::ExportUnfinished,
        );
        push_menu_item(
            &mut entries,
            tr("Import unfinished download...").to_owned(),
            true,
            MenuAction::ImportUnfinished,
        );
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
        push_menu_sep(&mut entries);
        entries.push(Some(RowMenuEntry {
            label: tr("Task details").to_owned(),
            enabled: true,
            action: MenuAction::TaskDetails,
        }));
        entries
    }
}

#[cfg(test)]
mod tests {
    use super::{PROGRESS_BAR_W, RowActionKind, is_video_name, progress_fill, row_actions};
    use crate::assets::icon as paths;
    use crate::shell::View;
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
        let unfinished: Vec<RowActionKind> = row_actions(&View::Unfinished, &paused, false, false)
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
        let actions = row_actions(&View::Unfinished, &running, false, false);
        assert_eq!(actions[0].icon, paths::ROW_STOP);
        assert_eq!(actions[0].tip, "暂停任务");

        let video = task("film.mp4");
        let actions = row_actions(&View::Done, &video, false, false);
        assert_eq!(actions[0].icon, paths::ROW_PLAY);
        assert_eq!(actions[0].tip, "播放视频");
        let document = task("appcast.xml");
        let actions = row_actions(&View::Done, &document, false, false);
        assert_eq!(actions[0].icon, paths::ROW_OPEN);
        assert_eq!(actions[0].tip, "打开文件");

        let removed = row_actions(&View::Done, &document, false, true);
        assert_eq!(removed.len(), 1);
        assert_eq!(removed[0].kind, RowActionKind::ClearInvalid);
        assert_eq!(removed[0].icon, paths::ROW_CLEAR);
        assert_eq!(removed[0].tip, "删除失效任务");

        let trashed = row_actions(&View::Trash, &document, false, false);
        let kinds: Vec<RowActionKind> = trashed.into_iter().map(|action| action.kind).collect();
        assert_eq!(kinds, vec![RowActionKind::Restore, RowActionKind::Remove]);
        assert!(is_video_name("CLIP.MP4"));
        assert!(!is_video_name("appcast.xml"));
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
