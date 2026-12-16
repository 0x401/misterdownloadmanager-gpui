//! The downloads list, as a table (PLAN.md §2.3): a header whose columns sort,
//! widths a drag can change, and only the rows on screen drawn — the table
//! virtualizes its rows, so a list of 100 000 still paints a frame's worth.
//!
//! The table is gpui-kit's (`component::table`). It owns the layout and the
//! scrolling; this module owns what a cell says and what a click does. Selection
//! stays [`mdm_core::Selection`]'s — the table's own single-row selection is
//! turned off, because a download list is multi-selected with ⌘ and Shift, and
//! its rows keep their order while downloads run.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::table::{Column, ColumnSort, DataTable, TableDelegate, TableState};
use gpui_kit::component::{Icon, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use mdm_core::i18n::{self, t as tr, tc};
use mdm_core::{Category, Status, Task, ago, bytes, eta, rate};

use crate::shell::{self, MenuAction, Shell, SortKey};
use crate::theme::{Tokens, layout};

/// The columns, in the order they are drawn.
pub(crate) const COLS: usize = 12;
const COL_TYPE: usize = 0;
const COL_NAME: usize = 1;
const COL_SIZE: usize = 2;
const COL_STATUS: usize = 3;
const COL_PROGRESS: usize = 4;
const COL_SPEED: usize = 5;
/// What a torrent sends to peers (#357), right after Transfer rate; blank
/// for anything but a torrent.
const COL_UPLOAD: usize = 6;
const COL_LEFT: usize = 7;
/// The optional "Download duration" column, hidden by default (#2116).
const COL_DURATION: usize = 8;
/// The optional "Average speed" column, right after it and hidden by default
/// too (#2782).
const COL_AVG_SPEED: usize = 9;
const COL_ADDED: usize = 10;
const COL_ACTIONS: usize = 11;

/// Every lane except the file name has a fixed width. Their sum plus
/// [`MIN_NAME_W`] is the narrowest content area that still shows the whole
/// table; the window's minimum width is derived from it.
const FIXED_WIDTH: [f32; COLS] = [
    44., 0., 88., 148., 136., 88., 96., 88., 88., 88., 96., 72.,
];
pub(crate) const MIN_NAME_W: f32 = 180.;
const DEFAULT_NAME_W: f32 = 280.;

/// Whether `col` is drawn, given the optional lanes' switches.
fn shown(col: usize, show_duration: bool, show_avg_speed: bool) -> bool {
    match col {
        COL_DURATION => show_duration,
        COL_AVG_SPEED => show_avg_speed,
        _ => true,
    }
}

fn fixed_width_total(show_duration: bool, show_avg_speed: bool) -> f32 {
    FIXED_WIDTH
        .iter()
        .enumerate()
        .filter(|(ix, _)| shown(*ix, show_duration, show_avg_speed))
        .map(|(_, w)| *w)
        .sum()
}

/// The file name takes every pixel the fixed lanes leave behind, never less
/// than the width that still shows a useful name.
pub(crate) fn name_width(available: f32, show_duration: bool, show_avg_speed: bool) -> f32 {
    (available - fixed_width_total(show_duration, show_avg_speed)).max(MIN_NAME_W)
}

/// One row as the cells draw it: what a [`Task`] says, copied out when the
/// shell renders. The table reads these while it paints, which must not borrow
/// the shell (it is being rendered at that moment).
#[derive(Clone)]
pub(crate) struct Row {
    /// The task's own id: the row's identity, across sorting and filtering.
    pub(crate) id: u64,
    /// Where the task is in `Shell::tasks`.
    pub(crate) index: usize,
    pub(crate) name: String,
    pub(crate) status: Status,
    pub(crate) progress: Option<f32>,
    pub(crate) size: Option<u64>,
    pub(crate) rate: u64,
    /// Bytes/s a torrent sends to peers; 0 for other rows.
    pub(crate) upload_rate: u64,
    /// Whether the row is a torrent (the Upload speed lane is blank otherwise).
    pub(crate) is_torrent: bool,
    pub(crate) left: Option<String>,
    /// Active download time, when at least one tick has measured it.
    pub(crate) duration: Option<u64>,
    /// Average speed over that time, bytes/s (#2782), `None` while unmeasured.
    pub(crate) average: Option<u64>,
    pub(crate) category: Category,
    pub(crate) added: u64,
    pub(crate) selected: bool,
    /// "Retrying in 16 s (1 of 3)" for a failed download about to start again
    /// by itself (#2694), which takes the status chip's place.
    pub(crate) retry: Option<String>,
    /// What a finished torrent's sharing is doing now (#2577): its status
    /// text ("Sharing", "Paused (metered)").
    pub(crate) sharing: mdm_core::torrent::ShareNow,
}

impl Row {
    pub(crate) fn of(task: &Task, index: usize, selected: bool) -> Self {
        let left = task
            .size
            .map(|size| size.saturating_sub(task.done))
            .and_then(|left| eta(left, task.rate));
        Self {
            id: task.id,
            index,
            name: task.name.clone(),
            status: task.status,
            progress: task.progress(),
            size: task.size,
            rate: task.rate,
            upload_rate: task.upload_rate,
            is_torrent: task.torrent_id.is_some() || task.torrent_hash.is_some(),
            left,
            duration: (task.active_ms > 0).then_some(task.active_ms),
            average: task.average_rate().map(|r| r.round() as u64),
            category: task.category,
            added: task.added,
            selected,
            retry: task.retry_text(std::time::Instant::now()),
            sharing: task.sharing,
        }
    }
}

/// What the table draws, and the colours it draws with: written by the shell
/// before the table paints, read by the delegate while it does.
pub(crate) struct Snapshot {
    pub(crate) rows: Vec<Row>,
    pub(crate) tokens: Tokens,
    /// Whether the optional Download duration lane is shown.
    pub(crate) show_duration: bool,
    /// Whether the optional Average speed lane is shown (#2782).
    pub(crate) show_avg_speed: bool,
    /// The file-name lane's current width, recomputed when the window resizes.
    pub(crate) name_width: f32,
    pub(crate) empty_title: String,
    pub(crate) empty_hint: String,
    pub(crate) show_new: bool,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            tokens: crate::theme::of(false),
            show_duration: false,
            show_avg_speed: false,
            name_width: DEFAULT_NAME_W,
            empty_title: String::new(),
            empty_hint: String::new(),
            show_new: false,
        }
    }
}

pub(crate) type Shared = Rc<RefCell<Snapshot>>;

/// The table's data: the shell, for everything a click does, and the snapshot
/// it paints.
pub(crate) struct DownloadsTable {
    shell: Entity<Shell>,
    shared: Shared,
    /// Which column is drawn where: `order[position]` is the column's own
    /// number. The table moves columns by position and then asks for a cell by
    /// position, so the delegate has to keep the mapping itself.
    order: Vec<usize>,
}

impl DownloadsTable {
    pub(crate) fn new(shell: Entity<Shell>, shared: Shared) -> Self {
        Self {
            shell,
            shared,
            order: (0..COLS).collect(),
        }
    }

    /// The logical columns currently drawn: duration is left out until its
    /// setting turns it on (#2116).
    fn visible_order(&self) -> Vec<usize> {
        let snap = self.shared.borrow();
        let (dur, avg) = (snap.show_duration, snap.show_avg_speed);
        drop(snap);
        self.order
            .iter()
            .copied()
            .filter(|col| shown(*col, dur, avg))
            .collect()
    }

    /// The column that is drawn at `position`.
    fn logical(&self, position: usize) -> usize {
        self.visible_order()
            .get(position)
            .copied()
            .unwrap_or(position)
    }

    fn tokens(&self) -> Tokens {
        self.shared.borrow().tokens
    }

    fn row(&self, row_ix: usize) -> Option<Row> {
        self.shared.borrow().rows.get(row_ix).cloned()
    }
}

/// A column's name, in the interface's language.
fn column_name(col_ix: usize) -> &'static str {
    match col_ix {
        COL_TYPE => tr("Type"),
        COL_NAME => tr("File name"),
        COL_SIZE => tr("Size"),
        COL_STATUS => tr("Status"),
        COL_PROGRESS => tr("Progress"),
        COL_SPEED => tr("Transfer rate"),
        COL_UPLOAD => tr("Upload speed"),
        COL_LEFT => tr("Time left"),
        COL_DURATION => tr("Download duration"),
        COL_AVG_SPEED => tc("column", "Average speed"),
        COL_ADDED => tc("column", "Added"),
        _ => tr("Actions"),
    }
}

/// The sort a column stands for, when its header is clicked; `None` for the
/// columns that hold no order.
fn column_sort(col_ix: usize) -> Option<SortKey> {
    match col_ix {
        COL_NAME => Some(SortKey::Name),
        COL_STATUS => Some(SortKey::Status),
        COL_PROGRESS => Some(SortKey::Progress),
        COL_SIZE => Some(SortKey::Size),
        COL_UPLOAD => Some(SortKey::UploadSpeed),
        COL_DURATION => Some(SortKey::Duration),
        COL_AVG_SPEED => Some(SortKey::AverageSpeed),
        COL_ADDED => Some(SortKey::Added),
        _ => None,
    }
}

impl TableDelegate for DownloadsTable {
    fn columns_count(&self, _: &App) -> usize {
        self.visible_order().len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.shared.borrow().rows.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        // The table numbers columns by position; our keys and widths belong
        // to the logical column drawn there, which matters after a drag.
        let logical = self.logical(col_ix);
        // The file name alone absorbs the space the window gives the list.
        // Every other lane is fixed so comparisons stay on the same x when
        // the window changes size.
        let width = if logical == COL_NAME {
            self.shared.borrow().name_width
        } else {
            FIXED_WIDTH.get(logical).copied().unwrap_or(72.)
        };
        // Column widths and the header height are the table component's own
        // Pixels-only API — an audited exception to the rem rule (§Zoom).
        let column = Column::new(col_key(logical), column_name(logical))
            .width(px(width))
            .min_width(px(width))
            .max_width(px(width))
            .resizable(false)
            // No padding of the component's own: this table draws its cell
            // padding itself, so the column rule can sit exactly on the
            // column's edge.
            .p_0();
        match column_sort(logical) {
            Some(_) => column.sortable(),
            None => column,
        }
    }

    fn perform_sort(
        &mut self,
        col_ix: usize,
        sort: ColumnSort,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        let Some(key) = column_sort(self.logical(col_ix)) else {
            return;
        };
        self.shell.update(cx, |shell, cx| {
            shell.sort = key;
            shell.descending = sort == ColumnSort::Descending;
            cx.notify();
        });
    }

    fn move_column(
        &mut self,
        col_ix: usize,
        to_ix: usize,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) {
        let visible = self.visible_order();
        if col_ix >= visible.len() || to_ix >= visible.len() || col_ix == to_ix {
            return;
        }
        let from = self.order.iter().position(|c| *c == visible[col_ix]).unwrap_or(col_ix);
        let to = self.order.iter().position(|c| *c == visible[to_ix]).unwrap_or(to_ix);
        let logical = self.order.remove(from);
        self.order.insert(to, logical);
    }

    /// A header cell: the table draws the band, the resize handle, the drag
    /// affordance and the sort icon; this says which column's name goes there.
    fn render_th(
        &mut self,
        col_ix: usize,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let t = self.tokens();
        let name = column_name(self.logical(col_ix));
        div()
            .h_full()
            .flex()
            .items_center()
            .px(rems(0.625))
            // The rule on the column's left edge, like the body's: the sort
            // icon lives at the right, so it stays clear of the line.
            .when(col_ix > 0, |this| this.border_l_1().border_color(t.border))
            .text_xs()
            .text_color(t.text_tertiary)
            .child(name)
    }

    /// A row: the table draws its height, its separators and its stripes; the
    /// selection ring and the clicks are this interface's own.
    fn render_tr(
        &mut self,
        row_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> Stateful<Div> {
        let Some(row) = self.row(row_ix) else {
            return div().id(("row", row_ix));
        };
        let t = self.tokens();
        let shell = self.shell.clone();
        let index = row.index;
        let tr = div()
            .id(("row", row.id))
            .group("row")
            .relative()
            // The table sets the row's hover style itself; setting it here too
            // panics ("hover style already set").
            .when(row.selected, |this| this.bg(t.accent_soft))
            .on_click(cx.listener(move |_, event: &ClickEvent, window, cx| {
                handle_click(shell.clone(), index, event, window, cx);
            }));
        tr
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let Some(row) = self.row(row_ix) else {
            return div().into_any_element();
        };
        let t = self.tokens();
        let cell = match self.logical(col_ix) {
            COL_TYPE => type_cell(&t, &row),
            COL_NAME => name_cell(&row),
            COL_STATUS => status_cell(&t, &row),
            COL_PROGRESS => progress_cell(&t, &row),
            COL_SIZE => text_cell(
                &t,
                row.size
                    .map(bytes)
                    .unwrap_or_else(|| tr("size unknown").to_owned()),
            ),
            COL_SPEED => text_cell(
                &t,
                if row.rate > 0 {
                    rate(row.rate)
                } else {
                    "—".to_owned()
                },
            ),
            COL_UPLOAD => text_cell(
                &t,
                if row.is_torrent {
                    rate(row.upload_rate)
                } else {
                    String::new()
                },
            ),
            COL_LEFT => text_cell(&t, row.left.clone().unwrap_or_else(|| "—".to_owned())),
            COL_DURATION => text_cell(
                &t,
                row.duration
                    .map(mdm_core::duration)
                    .unwrap_or_else(|| "—".to_owned()),
            ),
            COL_AVG_SPEED => text_cell(
                &t,
                row.average.map(rate).unwrap_or_else(|| "—".to_owned()),
            ),
            COL_ADDED => text_cell(&t, ago(row.added)),
            _ => actions_cell(&row, self.shell.clone(), cx),
        };
        let pad_y = 12.0f32;
        // The actions lane holds two icon buttons, so it spends its width on
        // them instead of on the inset a text cell needs.
        let pad_x = if self.logical(col_ix) == COL_ACTIONS {
            4.
        } else {
            10.
        };
        // The column's edge, drawn by the cell: the table rules the rows and
        // the header, and with columns at a fixed width the vertical rules are
        // what make it read as a table.
        div()
            .h_full()
            .w_full()
            .flex()
            .items_center()
            .px(rems(pad_x / 16.0))
            .py(rems(((pad_y - 4.0) / 16.0).max(0.0)))
            .when(col_ix > 0, |this| this.border_l_1().border_color(t.border))
            .when(row.selected, |this| this.text_color(t.text_primary))
            .overflow_hidden()
            .child(cell)
            .into_any_element()
    }

    fn context_menu(
        &mut self,
        row_ix: usize,
        menu: PopupMenu,
        window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> PopupMenu {
        let Some(row) = self.row(row_ix) else {
            return menu;
        };
        let shell = self.shell.clone();
        // Upstream keeps the whole selection when the right click lands on one
        // of its rows; a click outside it selects the hovered row alone. Work
        // out the targets *before* changing the selection, then open the menu
        // for that set instead of for the row the pointer happens to be over.
        let (targets, single, done, reveal, has_link, can_redownload, any_idle, is_torrent, any_done, can_share, can_connections, can_request, can_refresh, can_preview, chosen_exportable) = {
            let state = shell.read(cx);
            let targets = menu_targets(state.selection.ids(), row.id);
            let chosen: Vec<&Task> = targets
                .iter()
                .filter_map(|id| state.tasks.iter().find(|task| task.id == *id))
                .collect();
            let single = chosen.len() == 1;
            let done = single && chosen[0].status == Status::Done;
            let reveal = single && (done || chosen[0].torrent_id.is_some());
            let has_link = chosen.iter().any(|task| !task.source.is_empty());
            // Redownload (#1698): only a looked-up file download that isn't
            // running. Not a torrent, video, gallery or aria2 transfer.
            let can_redownload = single && chosen[0].can_redownload();
            let any_idle = chosen.iter().any(|task| !task.status.is_active());
            // Save .torrent file as... needs one torrent whose .torrent MDM
            // keeps: its hash is known and the kept copy is on disk (#2813).
            let is_torrent = single
                && chosen[0]
                    .torrent_hash
                    .as_deref()
                    .is_some_and(|hash| mdm_core::torrent::kept_torrent(hash).is_some());
            // Share limits... is for one torrent the session is running (#2738).
            let can_share = single && chosen[0].torrent_id.is_some();
            // Number of connections... is for one file download that isn't
            // finished (#2687).
            let can_connections =
                single && chosen[0].connections_now(state.settings.connections()).is_some();
            // Connection... is for one file download that isn't finished (#2429).
            let can_request = single && chosen[0].request_editable();
            // Refresh download address... is for one stopped file download (#1744).
            let can_refresh = single && chosen[0].refreshable();
            // Preview (#2541, #3124): a running video from a page whose stream
            // in pieces can be played while it downloads.
            let can_preview = single
                && chosen[0].video_id.is_some()
                && !matches!(chosen[0].status, Status::Done | Status::Failed);
            // Export unfinished download... (#2698): one stopped file
            // download with data on disk.
            let chosen_exportable = single && mdm_core::partpack::exportable(chosen[0]);
            // Delete Missing looks at the whole list (#2586).
            let any_done = state.tasks.iter().any(|task| task.status == Status::Done);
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
        let pos = {
            let state = shell.read(cx);
            state
                .visible()
                .iter()
                .position(|&ix| ix == row.index)
                .unwrap_or(0)
        };
        shell.update(cx, |shell, cx| {
            window.focus(&shell.focus.clone(), cx);
            let pick = if shell.selection.contains(row.id) {
                mdm_core::Pick::Focus(pos)
            } else {
                mdm_core::Pick::Only(pos)
            };
            shell.select(pick, cx);
        });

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

    fn render_empty(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let snap = self.shared.borrow();
        let t = snap.tokens;
        let title = snap.empty_title.clone();
        let hint = snap.empty_hint.clone();
        let show_new = snap.show_new;
        drop(snap);
        let shell = self.shell.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .child(div().text_color(t.text_secondary).child(title))
            .child(div().text_xs().text_color(t.text_tertiary).child(hint))
            .when(show_new, |this| {
                this.child(
                    Button::new("empty-new")
                        .label(tr("Add new download"))
                        .primary()
                        .mt_2()
                        .on_click(cx.listener(move |_, _: &ClickEvent, window, cx| {
                            let _ = shell.update(cx, |shell, cx| shell.open_add(window, cx));
                        })),
                )
            })
    }
}

/// A column's stable key (its identity across a drag, and for the width it
/// remembers).
fn col_key(col_ix: usize) -> &'static str {
    match col_ix {
        COL_TYPE => "type",
        COL_NAME => "name",
        COL_SIZE => "size",
        COL_STATUS => "status",
        COL_PROGRESS => "progress",
        COL_SPEED => "speed",
        COL_UPLOAD => "upload",
        COL_LEFT => "left",
        COL_DURATION => "duration",
        COL_AVG_SPEED => "average",
        COL_ADDED => "added",
        _ => "actions",
    }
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
/// it, otherwise just that row. A right-click outside the selection selects the
/// hovered row, so this is also what the shell's selection holds afterwards.
fn menu_targets(ids: &[u64], hovered: u64) -> Vec<u64> {
    if ids.contains(&hovered) && ids.len() > 1 {
        ids.to_vec()
    } else {
        vec![hovered]
    }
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

/// The type lane is a glyph only; the icon carries the category that the
/// separate name lane no longer repeats.
fn type_cell(t: &Tokens, row: &Row) -> AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(t.text_tertiary)
        .child(Icon::new(kind_icon(row.category)))
        .into_any_element()
}

/// Just the file name. Status and error notes live in their own lanes or the
/// inspector, so this column can give every pixel it gains to the name.
fn name_cell(row: &Row) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(rems(0.8125))
        .child(row.name.clone())
        .into_any_element()
}

/// The icon a category's row leads with.
fn kind_icon(category: Category) -> IconName {
    match category {
        Category::Video => IconName::Film,
        Category::Music => IconName::Music,
        Category::Documents => IconName::FileText,
        Category::Programs => IconName::FileCog,
        Category::Compressed => IconName::FileArchive,
        Category::Other => IconName::File,
    }
}

fn status_cell(t: &Tokens, row: &Row) -> AnyElement {
    // A failed download that starts again by itself says when, in its status
    // rather than in a lane of its own (#2694).
    let retrying = row.retry.is_some();
    let (base, bg, fg) = crate::shell::status_look(t, row.status);
    // A finished torrent that shares says so in its status (#2577).
    let label = row.sharing.text().unwrap_or_else(|| base.to_owned());
    div()
        .px_2()
        .rounded(layout::RADIUS_SM)
        .bg(bg)
        .text_color(fg)
        .text_xs()
        .truncate()
        .child(row.retry.clone().unwrap_or(label))
        .when(retrying, |this| this.flex_shrink_0())
        .into_any_element()
}

fn progress_cell(t: &Tokens, row: &Row) -> AnyElement {
    let Some(progress) = row.progress else {
        return text_cell(t, "—".to_owned());
    };
    let bar = if row.status == Status::Done {
        t.success
    } else if row.status == Status::Failed {
        t.text_tertiary
    } else {
        t.accent
    };
    h_flex()
        .w_full()
        .gap_2()
        .items_center()
        .child(
            div()
                .w(px(64.))
                .flex_shrink_0()
                .h(rems(0.25))
                .rounded_full()
                .bg(t.track)
                .child(
                    div()
                        .h_full()
                        .w(relative(progress.clamp(0.0, 1.0)))
                        .rounded_full()
                        .bg(bar),
                ),
        )
        .child(
            div()
                .w(px(40.))
                .flex_shrink_0()
                .text_right()
                .text_xs()
                .text_color(t.text_tertiary)
                .child(i18n::percent(progress as f64, 0)),
        )
        .into_any_element()
}

fn text_cell(t: &Tokens, text: String) -> AnyElement {
    div()
        .text_xs()
        .text_color(t.text_secondary)
        .truncate()
        .child(text)
        .into_any_element()
}

fn actions_cell(
    row: &Row,
    shell: Entity<Shell>,
    cx: &mut Context<TableState<DownloadsTable>>,
) -> AnyElement {
    let ix = row.index;
    let id = row.id;
    let running = row.status.is_active();
    let (icon, label) = if running {
        (IconName::Pause, tr("Pause"))
    } else {
        (IconName::Play, tr("Resume"))
    };
    let stop = shell.clone();
    let remove = shell.clone();
    // Both commands stay reachable without the pointer (Space and Delete, and
    // the row menu), so the row may keep them quiet at rest; they are never
    // hidden, which would leave an unlabelled glyph as the only cue.
    h_flex()
        .gap_1()
        .items_center()
        .child(
            Button::new(("row-toggle", id))
                .icon(icon)
                .ghost()
                .xsmall()
                .tooltip(label)
                .accessibility_label(label)
                .on_click(cx.listener(move |_, _: &ClickEvent, _window, cx| {
                    cx.stop_propagation();
                    let view = stop.clone();
                    let _ = view.update(cx, |shell, cx| shell.toggle_at(ix, cx));
                })),
        )
        .child(
            Button::new(("row-remove", id))
                .icon(IconName::X)
                .ghost()
                .xsmall()
                .tooltip(tc("extension", "Remove from list"))
                .accessibility_label(tc("extension", "Remove from list"))
                .on_click(cx.listener(move |_, _: &ClickEvent, _window, cx| {
                    cx.stop_propagation();
                    let view = remove.clone();
                    let _ = view.update(cx, |shell, cx| shell.remove_at(ix, cx));
                })),
        )
        .into_any_element()
}

/// The table's element, for the shell's content area. It is given the whole
/// width the list has: a table left to size itself shrinks to the width of its
/// first frame and stays there.
pub(crate) fn element(state: &Entity<TableState<DownloadsTable>>) -> AnyElement {
    let table = DataTable::new(state)
        .bordered(false)
        .stripe(false)
        // The table's API takes Pixels here, not Rems: a documented exception
        // for geometry the component owns.
        .header_row_height(px(30.))
        .scrollbar_visible(true, true);
    div()
        .flex_1()
        .w_full()
        .min_w_0()
        .h_full()
        .child(table)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    // Importing `super::*` would also bring gpui's `test` attribute into
    // scope, which recurses when it expands. Name only what the tests use.
    use super::{
        COL_ACTIONS, COL_ADDED, COL_AVG_SPEED, COL_DURATION, COL_LEFT, COL_NAME, COL_PROGRESS,
        COL_SIZE, COL_SPEED, COL_STATUS, COL_TYPE, COL_UPLOAD, FIXED_WIDTH, MIN_NAME_W,
        fixed_width_total, menu_targets, name_width,
    };
    use crate::theme::layout;
    use mdm_core::Task;

    #[test]
    fn the_default_lanes_follow_type_name_size_status_and_progress() {
        assert_eq!(COL_TYPE, 0);
        assert_eq!(COL_NAME, 1);
        assert_eq!(COL_SIZE, 2);
        assert_eq!(COL_STATUS, 3);
        assert_eq!(COL_PROGRESS, 4);
        assert_eq!(COL_SPEED, 5);
        assert_eq!(COL_UPLOAD, 6);
        assert_eq!(COL_LEFT, 7);
        assert_eq!(COL_DURATION, 8);
        assert_eq!(COL_AVG_SPEED, 9);
        assert_eq!(COL_ADDED, 10);
        assert_eq!(COL_ACTIONS, 11);
    }

    #[test]
    fn only_the_file_name_lane_takes_extra_window_width() {
        // Both optional lanes are off by default, and neither takes width then.
        let min_content = fixed_width_total(false, false) + MIN_NAME_W;
        assert_eq!(name_width(min_content, false, false), MIN_NAME_W);
        assert_eq!(
            name_width(min_content + 120., false, false),
            MIN_NAME_W + 120.
        );
        assert_eq!(name_width(0., false, false), MIN_NAME_W);
        // Turning one on gives it its width back out of the file name.
        assert_eq!(
            fixed_width_total(true, true) - fixed_width_total(false, false),
            FIXED_WIDTH[COL_DURATION] + FIXED_WIDTH[COL_AVG_SPEED]
        );
        assert!(
            FIXED_WIDTH
                .iter()
                .enumerate()
                .all(|(ix, w)| (ix == COL_NAME) == (*w == 0.))
        );
        assert_eq!(
            crate::WINDOW_MIN_W,
            layout::SIDEBAR_W.as_f32() + min_content
        );
    }

    /// The Upload speed lane shows a torrent's own sending rate, separate
    /// from the Transfer rate (download) lane, and stays blank for other rows.
    #[test]
    fn upload_speed_is_a_torrent_lane_of_its_own() {
        let mut task = Task::new(1, "a.bin", "/downloads");
        task.rate = 120_000;
        task.upload_rate = 45_000;
        let row = super::Row::of(&task, 0, false);
        assert_eq!((row.rate, row.upload_rate), (120_000, 45_000));
        assert!(!row.is_torrent, "a web download has no upload speed");
        task.torrent_hash = Some("abc".into());
        assert!(super::Row::of(&task, 0, false).is_torrent);
    }

    #[test]
    fn right_click_inside_a_selection_targets_every_selected_row() {
        assert_eq!(menu_targets(&[3, 7, 11], 7), vec![3, 7, 11]);
    }

    #[test]
    fn right_click_outside_a_selection_targets_only_the_hovered_row() {
        assert_eq!(menu_targets(&[3, 7, 11], 9), vec![9]);
        assert_eq!(menu_targets(&[], 9), vec![9]);
        assert_eq!(menu_targets(&[9], 9), vec![9]);
    }
}
