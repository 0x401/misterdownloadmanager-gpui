//! Mister Download Manager's state and use cases: no UI, no windowing, no gpui.
//!
//! Everything here is testable without a window, and everything a view shows
//! comes from here. The interface crate (`mdm-ui`) holds views only.
//!
//! Ported from the egui program so far: [`selection`] (unchanged) and
//! [`queue`] (unchanged but for its i18n markers). [`task`] is the row the
//! list shows, and grows as the panels that read its other fields arrive.

pub mod address;
pub mod aria2;
pub mod automation;
pub mod browser_ipc;
pub mod browser_reply;
pub mod checksum;
pub mod credentials;
pub mod crash;
pub mod custom_categories;
pub mod dropread;
pub mod debrid;
pub mod extension_seen;
pub mod exitwhen;
pub mod extract;
pub mod filematch;
pub mod freshlink;
pub mod gallery;
pub mod helpers;
pub mod hotkey;
pub mod i18n;
pub mod launch;
pub mod listbackup;
pub mod metered;
pub mod ownrequest;
pub mod partpack;
pub mod queue;
pub mod refresh;
pub mod remote;
pub mod schedule;
pub mod selection;
pub mod sharecap;
pub mod settings;
pub mod settingsio;
pub mod smart_folder;
pub mod wildcard;
pub mod startcheck;
pub mod stats;
pub mod store;
pub mod task;
pub mod torrent;
pub mod torrentwatch;
pub mod transfer;
pub mod video;

pub use i18n::{mark, t, tc, tn};
pub use schedule::{Action, due, nothing_left};
pub use selection::{Pick, Selection};
pub use settings::Settings;
pub use task::{Category, Segment, Status, Task, ago, bytes, duration, eta, rate};
