//! The Thunder-style download list: 66px rows with a file-kind icon, the name
//! over its host, the size / progress lane and the status lane. Only the rows
//! on screen are painted (`uniform_list`), so a list of 100 000 still holds.
//!
//! Selection and every action stay the shell's: a click goes through
//! [`handle_click`] into [`Shell::select`], the row menu is built by
//! [`Shell::context_menu_for`] and dispatches through [`Shell::menu_do`].

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::{h_flex, v_flex};
use mdm_core::i18n::{t as tr, tc};
use mdm_core::{Category, Pick, Status, Task, bytes};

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
pub(crate) fn icon_for(task: &Task) -> &'static str {
    if task.torrent_id.is_some() || task.torrent_hash.is_some() {
        return paths::FIC_BTFOLDER;
    }
    let ext = task
        .name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase());
    if let Some(ext) = ext.as_deref() {
        let by_ext = match ext {
            "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "ts" | "m4v" | "mpg"
            | "mpeg" | "rmvb" | "3gp" => Some(paths::FIC_VIDEO),
            "m3u8" => Some(paths::FIC_VIDEOM3U8),
            "mp3" | "flac" | "wav" | "aac" | "ogg" | "m4a" | "wma" => Some(paths::FIC_MUSIC),
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "heic" | "svg" => {
                Some(if ext == "gif" {
                    paths::FIC_GIF
                } else {
                    paths::FIC_IMAGE
                })
            }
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
        };
        if by_ext.is_some() {
            return by_ext.unwrap();
        }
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
    searching: bool,
    query: String,
    view: View,
    dark: bool,
) -> AnyElement {
    let rows = visible.len();
    if rows == 0 {
        return empty_state(shell, &t, searching, &query, &view, dark).into_any_element();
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
            out.push(task_row(
                entity.clone(),
                task,
                index,
                state.selection.contains(task.id),
                t,
            ));
        }
        out
    })
    .flex_grow_1()
    .size_full()
    .into_any_element()
}

fn empty_state(
    shell: Entity<Shell>,
    t: &Tokens,
    searching: bool,
    query: &str,
    view: &View,
    dark: bool,
) -> AnyElement {
    let t = *t;
    let trash = matches!(view, View::Trash);
    let title = if trash {
        tr("The recycle bin is empty").to_owned()
    } else if searching {
        fmt(tr("No downloads match “{query}”"), &[("query", query)])
    } else {
        tr("No downloads yet").to_owned()
    };
    let hint = if searching {
        tr("Try another word, or clear the search.").to_owned()
    } else {
        tr("Paste a link, or press “＋ New” at the top right").to_owned()
    };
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
        .when(!searching && !trash, |this| {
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
    t: Tokens,
) -> AnyElement {
    let id = task.id;
    let active = task.status.is_active() || task.status == Status::Queued;
    let done = task.status == Status::Done;

    let size_text = match (task.size, done) {
        (Some(size), true) => bytes(size),
        (Some(size), false) => {
            let pct = task.progress().unwrap_or(0.0) as f64 * 100.0;
            format!("{}/{} ({:.2}%)", bytes(task.done), bytes(size), pct)
        }
        (None, _) => tr("size unknown").to_owned(),
    };
    let (status_label, status_color) = match task.status {
        Status::Running => (tr("Downloading").to_owned(), t.accent),
        Status::Connecting => (tr("Connecting...").to_owned(), t.accent),
        Status::Done => (tr("Finished").to_owned(), t.text_secondary),
        Status::Queued => (tr("Queued").to_owned(), t.text_secondary),
        Status::Paused => (tr("Paused").to_owned(), t.text_secondary),
        Status::Failed => (tr("Error").to_owned(), t.danger),
    };
    let status_label = task
        .retry_text(std::time::Instant::now())
        .unwrap_or(status_label);
    let subline = if task.host.is_empty() {
        task.category.label().to_owned()
    } else {
        task.host.clone()
    };

    let click_shell = shell.clone();
    let menu_shell = shell.clone();
    let drag_shell = shell.clone();
    let toggle_shell = shell.clone();
    let delete_shell = shell.clone();

    div()
        .id(("task-row", id))
        .group("task-row")
        .relative()
        .w_full()
        .h(layout::TASK_ROW_H)
        .flex()
        .items_center()
        .when(selected, |this| this.bg(t.accent_soft))
        .when(!selected, |this| this.hover(move |s| s.bg(t.neutral_soft)))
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
        .context_menu(move |menu, window, cx| {
            let menu_shell = menu_shell.clone();
            menu_shell.update(cx, |shell, cx| shell.context_menu_for(id, menu, window, cx))
        })
        .child(
            img(icon_for(task))
                .w(px(34.))
                .h(px(34.))
                .flex_shrink_0()
                .ml(layout::CONTENT_PAD_X)
                .mr(px(14.)),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .justify_center()
                .gap(px(3.))
                .child(
                    div()
                        .text_size(rems(0.9375))
                        .text_color(t.text_primary)
                        .truncate()
                        .child(task.name.clone()),
                )
                .child(
                    div()
                        .text_size(rems(0.75))
                        .text_color(t.text_tertiary)
                        .truncate()
                        .child(subline),
                ),
        )
        .child(
            div()
                .w(px(200.))
                .flex_shrink_0()
                .text_size(rems(0.875))
                .text_color(t.text_secondary)
                .truncate()
                .child(size_text),
        )
        .child(
            div()
                .w(px(150.))
                .flex_shrink_0()
                .text_size(rems(0.875))
                .text_color(status_color)
                .truncate()
                .child(status_label),
        )
        .child(
            h_flex()
                .w(px(70.))
                .flex_shrink_0()
                .justify_end()
                .gap(px(2.))
                .pr(px(10.))
                .invisible()
                .group_hover("task-row", |s| s.visible())
                .child(
                    row_action(
                        ("task-toggle", id),
                        if active {
                            paths::TOOLBAR_DOWNLOAD_PAUSE
                        } else {
                            paths::TOOLBAR_DOWNLOAD_START
                        },
                        if active { tr("Pause") } else { tr("Start") },
                        t,
                    )
                    .on_click(move |_, _window, cx| {
                        cx.stop_propagation();
                        toggle_shell.update(cx, |shell, cx| shell.toggle_at(index, cx));
                    }),
                )
                .when(!done, |this| {
                    this.child(
                        row_action(
                            ("task-remove", id),
                            paths::TOOLBAR_DOWNLOAD_TRASH,
                            tr("Remove"),
                            t,
                        )
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            delete_shell.update(cx, |shell, cx| {
                                shell.ask_delete(vec![id], false, window, cx)
                            });
                        }),
                    )
                }),
        )
        .into_any_element()
}

fn row_action(
    id: impl Into<ElementId>,
    icon: &'static str,
    label: &'static str,
    t: Tokens,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .w(px(28.))
        .h(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .cursor_pointer()
        .hover(move |s| s.bg(t.track))
        .child(img(icon).w(px(18.)).h(px(18.)))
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

/// One row menu entry: the action runs on every download the menu was opened
/// for, and is left out when it can't be taken.
fn menu_item(
    menu: PopupMenu,
    label: String,
    enabled: bool,
    action: MenuAction,
    targets: Vec<u64>,
    shell: Entity<Shell>,
) -> PopupMenu {
    if !enabled {
        return menu;
    }
    menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
        let ids = targets.clone();
        let _ = shell.update(cx, |shell, cx| shell.menu_do(action, ids, window, cx));
    }))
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
    /// The right-click menu of one download row: the same entries the table
    /// delegate offered, built against the current selection.
    pub(crate) fn context_menu_for(
        &mut self,
        row_id: u64,
        menu: PopupMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PopupMenu {
        let Some(row_index) = self.tasks.iter().position(|task| task.id == row_id) else {
            return menu;
        };
        let shell = cx.entity();
        let (
            targets,
            single,
            done,
            reveal,
            has_link,
            can_redownload,
            any_idle,
            is_torrent,
            any_done,
            can_share,
            can_connections,
            can_request,
            can_refresh,
            can_preview,
            chosen_exportable,
        ) = {
            let targets = menu_targets(self.selection.ids(), row_id);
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
            (
                targets,
                single,
                done,
                reveal,
                has_link,
                can_redownload,
                any_idle,
                is_torrent,
                any_done,
                can_share,
                can_connections,
                can_request,
                can_refresh,
                can_preview,
                chosen_exportable,
            )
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

        let top_any = done
            || reveal
            || has_link
            || single
            || can_connections
            || can_request
            || can_refresh
            || can_preview
            || is_torrent
            || can_share
            || any_done;
        let menu = menu_item(
            menu,
            tc("menu", "Open").to_owned(),
            done,
            MenuAction::Open,
            targets.clone(),
            shell.clone(),
        );
        let menu = menu_item(
            menu,
            tr("Open folder").to_owned(),
            reveal,
            MenuAction::Reveal,
            targets.clone(),
            shell.clone(),
        );
        let menu = menu_item(
            menu,
            shell_tc("menu", "Preview").to_owned(),
            can_preview,
            MenuAction::Preview,
            targets.clone(),
            shell.clone(),
        );
        let menu = menu_item(
            menu,
            shell_tc("extension", "Copy link").to_owned(),
            has_link,
            MenuAction::CopyLink,
            targets.clone(),
            shell.clone(),
        );
        let menu = menu_item(
            menu,
            tr("Redownload").to_owned(),
            can_redownload,
            MenuAction::Redownload,
            targets.clone(),
            shell.clone(),
        );
        let menu = menu_item(
            menu,
            tr("Verify checksum").to_owned(),
            single,
            MenuAction::VerifyChecksum,
            targets.clone(),
            shell.clone(),
        );
        let menu = menu_item(
            menu,
            tr("Number of connections:").to_owned(),
            can_connections,
            MenuAction::Connections,
            targets.clone(),
            shell.clone(),
        );
        let menu = menu_item(
            menu,
            tr("Connection...").to_owned(),
            can_request,
            MenuAction::RequestSettings,
            targets.clone(),
            shell.clone(),
        );
        let menu = menu_item(
            menu,
            tr("Refresh download address").to_owned(),
            can_refresh,
            MenuAction::RefreshAddress,
            targets.clone(),
            shell.clone(),
        );
        let menu = menu_item(
            menu,
            shell_tc("menu", "Save .torrent file as...").to_owned(),
            is_torrent,
            MenuAction::SaveTorrent,
            targets.clone(),
            shell.clone(),
        );
        let menu = menu_item(
            menu,
            shell_tc("menu", "Share limits...").to_owned(),
            can_share,
            MenuAction::ShareLimits,
            targets.clone(),
            shell.clone(),
        );
        let menu = menu_item(
            menu,
            shell_tc("menu", "Delete Missing").to_owned(),
            any_done,
            MenuAction::DeleteMissing,
            targets.clone(),
            shell.clone(),
        );
        let menu = if top_any { menu.separator() } else { menu };
        let menu = menu_item(
            menu,
            tr("Copy all addresses to clipboard").to_owned(),
            true,
            MenuAction::CopyAllAddresses,
            targets.clone(),
            shell.clone(),
        );
        let menu = menu_item(
            menu,
            tr("Add batch download from clipboard").to_owned(),
            true,
            MenuAction::ImportClipboard,
            targets.clone(),
            shell.clone(),
        );
        let menu = menu_item(
            menu,
            tr("Export download list").to_owned(),
            true,
            MenuAction::ExportListBackup,
            targets.clone(),
            shell.clone(),
        );
        let menu = menu_item(
            menu,
            tr("Import download list").to_owned(),
            true,
            MenuAction::ImportListBackup,
            targets.clone(),
            shell.clone(),
        );
        let menu = menu_item(
            menu,
            tr("Export unfinished download...").to_owned(),
            single && chosen_exportable,
            MenuAction::ExportUnfinished,
            targets.clone(),
            shell.clone(),
        );
        let menu = menu_item(
            menu,
            tr("Import unfinished download...").to_owned(),
            true,
            MenuAction::ImportUnfinished,
            targets.clone(),
            shell.clone(),
        );
        let menu = if any_idle { menu.separator() } else { menu };
        let menu = menu_item(
            menu,
            shell_tc("menu", "Remove with files").to_owned(),
            any_idle,
            MenuAction::Trash,
            targets.clone(),
            shell.clone(),
        );
        menu_item(
            menu,
            shell_tc("menu", "Remove").to_owned(),
            any_idle,
            MenuAction::Remove,
            targets,
            shell,
        )
    }
}
