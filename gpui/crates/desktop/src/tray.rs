//! The macOS menu-bar icon.
//!
//! This is the original's tray design ported to the GPUI shell: the same
//! `tray-icon` crate, icon artwork, menu order and tooltip wording. The only
//! change is the wake-up path — `TrayCmd`s travel over a channel to the desktop
//! event loop instead of asking an `egui::Context` to repaint.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use mdm_core::i18n::{fmt, t as tr, tn};
use tray_icon::menu::{
    CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu,
};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const MAIN_TITLE: &str = "Mister Download Manager";
const MENU_NAME_MAX: usize = 48;

/// What the menu-bar icon asks the app to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCmd {
    /// The menu's "Open Mister Download Manager" item: always the window.
    Show,
    /// Mini mode (#3056): the small window of the running downloads.
    MiniMode,
    /// Left click, with the icon's screen position when the shell gave one.
    Click(Option<(i32, i32)>),
    AddUrl,
    Batch,
    OpenTorrent,
    BatchClipboard,
    LimiterOn,
    LimiterOff,
    Scheduler,
    StartQueue,
    StopQueue,
    Options,
    Exit,
    ShowDownload(u64),
}

static SENDER: OnceLock<Sender<TrayCmd>> = OnceLock::new();

/// The icon, its menu, and the current translated labels.
pub struct Tray {
    native: TrayIcon,
    rx: Receiver<TrayCmd>,
    entries: Vec<(Entry, &'static str)>,
    limiter_on: CheckMenuItem,
    limiter_off: CheckMenuItem,
    start_queue: MenuItem,
    stop_queue: MenuItem,
    downloads: Submenu,
    download_ids: Arc<Mutex<Vec<(MenuId, u64)>>>,
    shown_downloads: Vec<(u64, String)>,
    last_tip: Option<(String, Instant)>,
    lang: Option<String>,
}

enum Entry {
    Item(MenuItem),
    Check(CheckMenuItem),
    Sub(Submenu),
}

impl Tray {
    /// Create the menu-bar item. `None` when the shell refuses the icon.
    pub fn new() -> Option<Self> {
        let (tx, rx) = channel();
        let _ = SENDER.set(tx.clone());
        let menu = Menu::new();
        let mut items: Vec<(MenuId, TrayCmd)> = Vec::new();
        let mut entries: Vec<(Entry, &'static str)> = Vec::new();
        let mut add = |menu: &Menu, label: &'static str, cmd: TrayCmd| {
            let item = MenuItem::new(tr(label), true, None);
            items.push((item.id().clone(), cmd));
            menu.append(&item).ok();
            entries.push((Entry::Item(item.clone()), label));
            item
        };
        add(&menu, "Open Mister Download Manager", TrayCmd::Show);
        add(&menu, "Mini mode", TrayCmd::MiniMode);
        menu.append(&PredefinedMenuItem::separator()).ok();
        add(&menu, "Add new download", TrayCmd::AddUrl);
        add(&menu, "Add batch download", TrayCmd::Batch);
        add(&menu, "Add batch download from clipboard", TrayCmd::BatchClipboard);
        add(&menu, "Open torrent file", TrayCmd::OpenTorrent);
        let downloads_label = "Downloads in progress";
        let downloads = Submenu::new(tr(downloads_label), false);
        menu.append(&downloads).ok();
        menu.append(&PredefinedMenuItem::separator()).ok();
        let limiter_label = "Speed Limiter";
        let limiter_menu = Submenu::new(tr(limiter_label), true);
        let limiter_on = CheckMenuItem::new(tr("Turn on"), true, false, None);
        let limiter_off = CheckMenuItem::new(tr("Turn off"), true, true, None);
        limiter_menu.append(&limiter_on).ok();
        limiter_menu.append(&limiter_off).ok();
        menu.append(&limiter_menu).ok();
        add(&menu, "Scheduler", TrayCmd::Scheduler);
        let start_queue = add(&menu, "Start main download queue", TrayCmd::StartQueue);
        let stop_queue = add(&menu, "Stop main download queue", TrayCmd::StopQueue);
        add(&menu, "Options", TrayCmd::Options);
        menu.append(&PredefinedMenuItem::separator()).ok();
        add(&menu, "Exit", TrayCmd::Exit);
        drop(add);
        items.push((limiter_on.id().clone(), TrayCmd::LimiterOn));
        items.push((limiter_off.id().clone(), TrayCmd::LimiterOff));
        entries.push((Entry::Check(limiter_on.clone()), "Turn on"));
        entries.push((Entry::Check(limiter_off.clone()), "Turn off"));
        entries.push((Entry::Sub(limiter_menu), limiter_label));
        entries.push((Entry::Sub(downloads.clone()), downloads_label));

        let native = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(MAIN_TITLE)
            .with_icon(icon()?)
            .build()
            .ok()?;

        let items = Arc::new(Mutex::new(items));
        let download_ids: Arc<Mutex<Vec<(MenuId, u64)>>> = Arc::default();
        let ids = download_ids.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let cmd = items
                .lock()
                .ok()
                .and_then(|items| {
                    items
                        .iter()
                        .find(|(id, _)| id == &event.id)
                        .map(|(_, cmd)| *cmd)
                })
                .or_else(|| {
                    ids.lock()
                        .ok()?
                        .iter()
                        .find(|(id, _)| id == &event.id)
                        .map(|(_, id)| TrayCmd::ShowDownload(*id))
                });
            if let Some(cmd) = cmd
                && let Some(tx) = SENDER.get()
            {
                let _ = tx.send(cmd);
            }
        }));

        let icon_tx = SENDER.clone();
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                position,
                ..
            } = event
            else {
                return;
            };
            if let Some(tx) = icon_tx.get() {
                let at = if position.x == 0.0 && position.y == 0.0 {
                    None
                } else {
                    Some((position.x.round() as i32, position.y.round() as i32))
                };
                let _ = tx.send(TrayCmd::Click(at));
            }
        }));

        Some(Self {
            native,
            rx,
            entries,
            limiter_on,
            limiter_off,
            start_queue,
            stop_queue,
            downloads,
            download_ids,
            shown_downloads: Vec::new(),
            last_tip: None,
            lang: None,
        })
    }

    /// Commands since the last poll.
    pub fn poll(&self) -> Vec<TrayCmd> {
        self.rx.try_iter().collect()
    }

    /// The icon's screen rectangle, for placing the downloads panel.
    pub fn rect(&self) -> Option<tray_icon::Rect> {
        self.native.rect()
    }

    /// Keep the tip, menu checks and downloads submenu in step with the list.
    pub fn sync(&mut self, snapshot: &mdm_ui::TraySnapshot, settings: &mdm_core::Settings) {
        if settings.lang != self.lang {
            self.lang = settings.lang.clone();
            for (entry, source) in &self.entries {
                let label = tr(source);
                match entry {
                    Entry::Item(item) => item.set_text(label),
                    Entry::Check(item) => item.set_text(label),
                    Entry::Sub(item) => item.set_text(label),
                }
            }
        }

        let mut tip = MAIN_TITLE.to_owned();
        let running: Vec<&mdm_core::Task> = snapshot
            .tasks
            .iter()
            .filter(|task| task.status.is_active())
            .collect();
        if !running.is_empty() {
            let count = tn(running.len() as u64, "{n} downloading", "{n} downloading");
            let speed = mdm_core::task::rate(snapshot.speed);
            tip.push('\n');
            tip.push_str(&fmt(tr("{count}, {speed}"), &[("count", &count), ("speed", &speed)]));
        }
        if snapshot.limiter && settings.speed_limit > 0 {
            let limit = mdm_core::task::rate(settings.speed_limit);
            tip.push('\n');
            tip.push_str(&fmt(
                tr("Speed Limiter: {limit} per download"),
                &[("limit", &limit)],
            ));
        }
        let due = self
            .last_tip
            .as_ref()
            .is_none_or(|(_, at)| at.elapsed() >= Duration::from_secs(1));
        if self.last_tip.as_ref().is_none_or(|(last, _)| last != &tip) && due {
            let _ = self.native.set_tooltip(Some(&tip));
            self.last_tip = Some((tip, Instant::now()));
        }

        self.limiter_on.set_checked(snapshot.limiter);
        self.limiter_off.set_checked(!snapshot.limiter);
        self.start_queue.set_enabled(!snapshot.queue_running);
        self.stop_queue.set_enabled(snapshot.queue_running);

        let now: Vec<(u64, String)> = running
            .iter()
            .take(24)
            .map(|task| (task.id, short(&task.name)))
            .collect();
        if self.shown_downloads != now {
            self.shown_downloads = now.clone();
            let mut ids = Vec::new();
            for _ in 0..self.downloads.items().len() {
                let _ = self.downloads.remove_at(0);
            }
            for (id, name) in now {
                let item = MenuItem::new(name, true, None);
                ids.push((item.id().clone(), id));
                self.downloads.append(&item).ok();
            }
            *self.download_ids.lock().unwrap_or_else(|e| e.into_inner()) = ids;
            self.downloads.set_enabled(!running.is_empty());
        }
    }
}

fn short(name: &str) -> String {
    let mut text: String = name.chars().take(MENU_NAME_MAX).collect();
    if name.chars().count() > MENU_NAME_MAX {
        text.push('…');
    }
    text.replace('&', "&&")
}

/// The original's hand-made app picture, at the menu bar's 22 points on a
/// Retina display. Never the empty picture: macOS refuses to make an item
/// from a 0×0 icon.
fn icon() -> Option<tray_icon::Icon> {
    const PNG: &[u8] = include_bytes!("../../../../crates/app/assets/icons/app/mdm-48.png");
    let source = image::load_from_memory_with_format(PNG, image::ImageFormat::Png)
        .ok()?
        .into_rgba8();
    if source.width() != 48 || source.height() != 48 {
        return None;
    }
    let resized = image::imageops::resize(&source, 44, 44, image::imageops::FilterType::Lanczos3);
    tray_icon::Icon::from_rgba(resized.into_raw(), 44, 44).ok()
}
