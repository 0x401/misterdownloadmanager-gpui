//! The remote control's side in the GPUI app.
//!
//! The HTTPS page, its pairing codes and its device tokens live in the upstream
//! `mdm-remote` crate; this module only binds one instance to the app's data
//! folder and settings, and gives the interface a small, synchronous view of
//! it. Commands from a paired device travel through `mdm-ipc::Sink`, the same
//! channel the CLI and MCP use, so they get the same automation answers.

use std::sync::{Mutex, OnceLock};

use crate::settings::Settings;

/// One remote server per app process, kept beside the settings it follows.
static REMOTE: OnceLock<Mutex<Option<mdm_remote::Remote>>> = OnceLock::new();

fn slot() -> &'static Mutex<Option<mdm_remote::Remote>> {
    REMOTE.get_or_init(|| Mutex::new(None))
}

/// Start the server from the saved settings. The caller must have pointed
/// `mdm_ipc` at this build's data folder first.
pub fn start(
    rt: &tokio::runtime::Handle,
    sink: mdm_ipc::Sink,
    settings: &Settings,
) -> Option<mdm_remote::Remote> {
    let dir = mdm_ipc::data_dir()?.join("remote");
    let texts: mdm_remote::Texts = std::sync::Arc::new(|langs| page_texts(langs));
    let remote = mdm_remote::Remote::new(rt.clone(), dir, sink, texts);
    remote.apply(config(settings));
    *slot().lock().unwrap_or_else(|e| e.into_inner()) = Some(remote.clone());
    Some(remote)
}

/// Apply changed settings (on/off, port, address) to the running server.
pub fn apply(settings: &Settings) {
    if let Some(remote) = slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
    {
        remote.apply(config(settings));
    }
}

/// Where and whether to listen, plus the host names the page answers to.
pub fn config(settings: &Settings) -> mdm_remote::Config {
    let hosts = std::env::var("MDM_REMOTE_HOSTS")
        .unwrap_or_default()
        .split(',')
        .map(|h| h.trim().to_ascii_lowercase())
        .filter(|h| !h.is_empty())
        .collect();
    mdm_remote::Config {
        on: settings.remote_on,
        port: settings.remote_port,
        listen: settings.remote_listen.clone(),
        hosts,
        name: device_name(),
        edition: mdm_remote::Edition::Full,
    }
}

/// The name a paired device sees: `MDM_DEVICE_NAME` when set, else this
/// computer's. The upstream remote protocol needs one to pair and announce
/// (#2141); it keeps the same cleaning rules as the original app.
fn device_name() -> String {
    std::env::var("MDM_DEVICE_NAME")
        .ok()
        .map(|name| mdm_remote::devices::clean_name(&name))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(mdm_remote::addrs::display_name)
}

/// What the server is doing now, in words fit for the settings page.
pub fn status() -> String {
    let guard = slot().lock().unwrap_or_else(|e| e.into_inner());
    let Some(remote) = guard.as_ref() else {
        return crate::i18n::t("Not started").to_owned();
    };
    match remote.status() {
        mdm_remote::Status::Off => crate::i18n::t("Off").to_owned(),
        mdm_remote::Status::Listening(addrs) => {
            let count = addrs.len();
            let template = crate::i18n::tn(
                count as u64,
                "Listening on {n} address",
                "Listening on {n} addresses",
            );
            crate::i18n::fmt(&template, &[("n", &count.to_string())])
        }
        mdm_remote::Status::NoAddress => {
            crate::i18n::t("Waiting for a local network address").to_owned()
        }
        mdm_remote::Status::PortInUse(port) => crate::i18n::fmt(
            crate::i18n::t("Port {port} is in use"),
            &[("port", &port.to_string())],
        ),
        mdm_remote::Status::Failed(why) => why,
    }
}

/// The addresses a phone can open, with an external one first when configured.
pub fn urls() -> Vec<String> {
    let mut urls = slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|r| r.urls())
        .unwrap_or_default();
    if let Ok(public) = std::env::var("MDM_REMOTE_URL") {
        let public = public.trim();
        if public.starts_with("https://") {
            urls.insert(0, public.to_owned());
        }
    }
    urls
}

/// The certificate's fingerprint, to compare with the one a browser shows.
pub fn fingerprint() -> Option<String> {
    slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|r| r.fingerprint())
}

/// A paired device, without the server's token hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub added: i64,
    pub seen: i64,
}

impl From<mdm_remote::Device> for Device {
    fn from(device: mdm_remote::Device) -> Self {
        Self {
            id: device.id,
            name: device.name,
            added: device.added,
            seen: device.seen,
        }
    }
}

pub fn devices() -> Vec<Device> {
    slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|r| r.devices().into_iter().map(Device::from).collect())
        .unwrap_or_default()
}

pub fn remove_device(id: &str) {
    if let Some(remote) = slot().lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        remote.remove(id);
    }
}

/// MDMs this one is paired *to*, for Send to device. Unlike [`devices`],
/// these are clients we send downloads to, not phones that send to us.
pub fn peers() -> Vec<mdm_remote::Peer> {
    slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|r| r.peers())
        .unwrap_or_default()
}

/// MDMs found on the local network, not paired yet.
pub fn found() -> Vec<mdm_remote::Found> {
    slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|r| r.found())
        .unwrap_or_default()
}

/// Pair with another MDM at its address using the code it shows. The result
/// is polled by the settings page; the remote crate does the work off-thread.
pub fn pair_with(
    address: &str,
    code: &str,
) -> Option<std::sync::Arc<std::sync::Mutex<Option<Result<mdm_remote::Peer, mdm_remote::client::Error>>>>> {
    slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|r| r.pair_with(address, code, None))
}

/// Unpair from an MDM this one sends to.
pub fn forget_peer(id: &str) {
    if let Some(remote) = slot().lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        remote.forget_peer(id);
    }
}

/// Start sending something to a paired MDM.
pub fn send(id: &str, what: mdm_remote::What) -> Option<mdm_remote::Job> {
    slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|r| r.send(id, what))
}

/// Show a new code. `None` when the server wasn't started.
pub fn start_pairing() -> Option<String> {
    slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|r| r.start_pairing())
}

pub fn stop_pairing() {
    if let Some(remote) = slot().lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        remote.stop_pairing();
    }
}

/// The code shown now with the minutes it has left, and the device that used it.
pub fn pairing() -> (Option<(String, u32)>, Option<String>) {
    let remote_guard = slot();
    let guard = remote_guard.lock().unwrap_or_else(|e| e.into_inner());
    let Some(remote) = guard.as_ref() else {
        return (None, None);
    };
    let (shown, paired) = remote.pairing();
    (
        shown.map(|(code, left)| (code, left.as_secs().div_ceil(60) as u32)),
        paired,
    )
}

/// Stop listening when the app quits.
pub fn stop() {
    if let Some(remote) = slot().lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        remote.stop();
    }
}

/// Texts the phone page shows, in the best language it asked for.
pub fn page_texts(langs: &str) -> mdm_remote::PageTexts {
    let i = crate::i18n::i18n();
    let lang = langs
        .split(',')
        .map(|t| t.split(';').next().unwrap_or("").trim())
        .filter(|t| !t.is_empty())
        .find_map(|t| i.match_tag(t))
        .unwrap_or_else(crate::i18n::lang);
    let mut texts = std::collections::BTreeMap::new();
    for source in PAGE {
        texts.insert((*source).to_owned(), i.t(lang, source).to_owned());
    }
    for unit in UNITS {
        texts.insert(
            format!("unit:{unit}"),
            i.tc(lang, "unit", unit).to_owned(),
        );
    }
    mdm_remote::PageTexts {
        lang: i.code(lang).to_owned(),
        rtl: i.rtl(lang),
        texts,
    }
}

/// Every text the page uses, so its look-ups are translations, not English
/// leftovers in a Chinese interface.
const PAGE: &[&str] = &[
    "More",
    "Forget this device",
    "Pair with Mister Download Manager",
    "On the computer, open Options, then Remote, and click Pair a device. Enter the code it shows.",
    "Code",
    "This device's name",
    "Pair",
    "Address or magnet link",
    ".torrent file",
    "Choose a .torrent file",
    "Category",
    "When",
    "Add",
    "All",
    "Unfinished",
    "Finished",
    "No downloads here.",
    "Delete the file too",
    "Cancel",
    "Remove",
    "Wrong code. Tries left: {n}",
    "Wrong code. Show a new code in MDM and try again.",
    "MDM shows no code now. Click Pair a device there first.",
    "Wait a moment, then try again.",
    "MDM does not answer. Check that it is running and on the same network.",
    "MDM does not answer. Trying again...",
    "{size} free",
    "Automatic (by file type)",
    "Start now",
    "Wait in {queue}",
    "Stop",
    "Start",
    "Pause",
    "{done} of {size}",
    "MDM could not do it.",
    "Remove {name} from the list?",
    "This file is too large to be a torrent.",
    "Added. MDM is reading the torrent: it joins the list in a moment.",
    "Added.",
    "MDM cannot download this address.",
    "This is not a torrent file.",
    "MDM could not add it.",
    "Forget this device? It needs a new code to connect again.",
    "Queued",
    "Downloading",
    "Stopped",
    "Complete",
    "Error",
    "General",
    "Compressed",
    "Documents",
    "Music",
    "Programs",
    "Video",
    "Torrents",
    "Main download queue",
    "Synchronization queue",
];

const UNITS: &[&str] = &["{n} KB", "{n} MB", "{n} GB", "{n} KB/sec", "{n} MB/sec"];

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_page_text_keeps_the_code_and_marks_right_to_left() {
        let i = crate::i18n::i18n();
        let lang = i
            .match_tag("zh-hans")
            .unwrap_or_else(crate::i18n::lang);
        let texts = page_texts("zh-hans");
        assert_eq!(texts.lang, i.code(lang));
        assert!(!texts.rtl);
        assert_eq!(texts.texts["More"], i.t(lang, "More"));
        assert!(texts.texts.contains_key("unit:{n} MB"));
    }

    #[test]
    fn settings_become_a_remote_config() {
        let mut settings = Settings::default();
        let cfg = config(&settings);
        assert!(!cfg.on);
        assert!(cfg.port > 0);
        settings.remote_on = true;
        settings.remote_port = 9000;
        settings.remote_listen = "127.0.0.1".into();
        let cfg = config(&settings);
        assert!(cfg.on);
        assert_eq!(cfg.port, 9000);
        assert_eq!(cfg.listen, "127.0.0.1");
    }

    #[test]
    fn a_pairing_minute_is_rounded_up() {
        let left = Duration::from_secs(61);
        assert_eq!(left.as_secs().div_ceil(60), 2);
    }
}
