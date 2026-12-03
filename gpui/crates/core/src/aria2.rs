//! The aria2-compatible RPC server's side in the GPUI app.
//!
//! The protocol and the listener are upstream's `mdm-aria2` crate, reused as
//! is. This module only binds one server to this process, turns our saved
//! settings into its [`mdm_aria2::Config`], and gives the settings page a small
//! synchronous view of what it is doing. Its questions travel over the same
//! command channel as the CLI's: `mdm-ui` answers them on the shell's tick.

use std::sync::{Mutex, OnceLock};

use crate::i18n::{fmt, t as tr};
use crate::settings::Settings;

static SERVER: OnceLock<Mutex<Option<mdm_aria2::Server>>> = OnceLock::new();

fn slot() -> &'static Mutex<Option<mdm_aria2::Server>> {
    SERVER.get_or_init(|| Mutex::new(None))
}

/// A secret newly generated for an aria2 program to use: 128 random bits, in
/// the hex form aria2's `token:` option takes.
pub fn new_secret() -> String {
    mdm_remote::devices::random(16)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The shortest secret the settings accept (upstream generates 32 characters).
pub const MIN_SECRET: usize = 16;

/// Create the server, listening as the saved settings say. The runtime is the
/// process-wide one, so the RPC keeps answering while no window is open.
pub fn start(rt: &tokio::runtime::Handle, sink: mdm_ipc::Sink, settings: &Settings) {
    let server = mdm_aria2::Server::new(
        rt.clone(),
        std::sync::Arc::new(mdm_aria2::SinkBackend(sink)),
        env!("CARGO_PKG_VERSION"),
    );
    server.apply(config(settings));
    *slot().lock().unwrap_or_else(|e| e.into_inner()) = Some(server);
}

/// Apply changed settings (on/off, port, secret, addresses) to the server.
pub fn apply(settings: &Settings) {
    if let Some(server) = slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
    {
        server.apply(config(settings));
    }
}

/// Stop listening before the process exits.
pub fn stop() {
    if let Some(server) = slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
    {
        server.stop();
    }
}

/// Where and whether to listen. The local network is only used when the user
/// ticked both this and the remote control's addresses, as upstream does.
pub fn config(settings: &Settings) -> mdm_aria2::Config {
    let network = if settings.aria2_network {
        mdm_remote::addrs::chosen(&settings.remote_listen, &mdm_engine::net::adapters())
            .into_iter()
            .filter(|ip| !ip.is_loopback())
            .collect()
    } else {
        Vec::new()
    };
    let hosts = crate::remote::config(settings).hosts;
    mdm_aria2::Config {
        on: settings.aria2_on,
        port: settings.aria2_port,
        network,
        hosts,
        secret: settings.aria2_token.trim().to_owned(),
        pages: settings.aria2_pages,
        ..Default::default()
    }
}

/// What the server is doing now, in words fit for the settings page. The
/// boolean says whether it is healthy (used to colour the line).
pub fn status() -> (String, bool) {
    // The original interface's words, so the shared catalogs translate them.
    let off = || (tr("Off: no program can send downloads this way.").to_owned(), true);
    let guard = slot().lock().unwrap_or_else(|e| e.into_inner());
    let Some(server) = guard.as_ref() else {
        return off();
    };
    match server.status() {
        mdm_aria2::Status::Off => off(),
        mdm_aria2::Status::Listening(addrs) => (
            fmt(
                tr("On at {address}"),
                &[(
                    "address",
                    &crate::i18n::ltr(&format!(
                        "http://127.0.0.1:{}/jsonrpc",
                        addrs.first().map_or(0, |a| a.port())
                    )),
                )],
            ),
            true,
        ),
        mdm_aria2::Status::PortInUse(port) => (
            fmt(
                tr("Port {port} is used by another program: choose another."),
                &[("port", &port.to_string())],
            ),
            false,
        ),
        mdm_aria2::Status::NoSecret => (tr("Set a secret first").to_owned(), false),
        mdm_aria2::Status::Failed(why) => (why, false),
    }
}

/// The address to give aria2 programs while the server listens.
pub fn url() -> String {
    slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|server| server.url())
        .unwrap_or_else(|| tr("Off: no program can send downloads this way.").to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_secrets_have_the_right_length() {
        let one = new_secret();
        assert_eq!(one.len(), 32);
        assert!(one.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(one.len() >= MIN_SECRET);
    }

    #[test]
    fn a_fresh_settings_has_no_server() {
        let s = Settings::default();
        assert!(!s.aria2_on);
        assert_eq!(s.aria2_port, mdm_aria2::PORT);
    }
}
