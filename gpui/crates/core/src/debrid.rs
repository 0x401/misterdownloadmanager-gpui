//! Debrid accounts, wrapping upstream's `mdm-debrid` as-is: the services'
//! official APIs turn a file-host link into a direct one, which the engine then
//! downloads normally. Secrets live in the settings (plain text, like the proxy
//! password) and are never shown in the interface.
//!
//! A [`DebridHub`] owns a small Tokio runtime for the sign-in/query calls. The
//! interface drives it with [`Event`]s, the same way it drives the video hub.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mdm_debrid::{Account, AccountInfo, Fault, Http, Services};
use url::Url;

pub use mdm_debrid::{Credential, ServiceKind};

use crate::credentials::DebridAccount;
use crate::settings::{ProxySettings, engine_proxy};

/// A sign-in in progress, as the Accounts page shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SignInState {
    #[default]
    Idle,
    /// Asking the service for a device code / PIN.
    Starting,
    /// The code to type at `page`; the poll runs until `until`.
    Waiting {
        code: String,
        page: String,
        until: Instant,
    },
    /// Checking the credential just pasted or just approved.
    Checking,
    /// Signed in: the name, the state text and the credential to keep (JSON).
    Done {
        user: String,
        state: String,
        secret: String,
    },
    Failed(String),
}

/// One step of a sign-in, handed to the interface on its event channel.
#[derive(Clone, Debug)]
pub enum Event {
    Started(u64),
    State(u64, SignInState),
}

/// The result of checking a credential: what an account row keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    pub user: String,
    pub state: String,
    pub secret: String,
}

/// Faults, without ever naming the secret. Kept short and translated by the UI.
pub fn fault_text(service: ServiceKind, f: &Fault) -> String {
    let detail = match f {
        Fault::Unsupported => "this file host is not supported by the service".to_owned(),
        Fault::Service(s) => s.to_string(),
    };
    format!("{}: {}", service.name(), detail)
}

/// What the service says about an account, as one line for the row.
pub fn state_text(info: &AccountInfo) -> String {
    match (info.premium, info.premium_left) {
        (Some(true), Some(left)) => format!("premium, {} days left", left.as_secs() / 86_400),
        (Some(true), None) => "premium".to_owned(),
        (Some(false), _) => "free account: links need premium".to_owned(),
        (None, _) => "the service does not say whether it is premium".to_owned(),
    }
}

fn services() -> Services {
    #[cfg(debug_assertions)]
    if let Some(base) = std::env::var("MDM_DEBRID_LAB")
        .ok()
        .and_then(|b| Url::parse(&b).ok())
    {
        return Services::at(&base);
    }
    Services::default()
}

/// Build the services' HTTP client from the app's own network settings, so
/// Debrid calls go through the same proxy as downloads.
fn http(proxy: &ProxySettings) -> Result<Arc<Http>, String> {
    let mut options = mdm_engine::Options::default();
    options.proxy = engine_proxy(proxy);
    Http::new(&options, services()).map(Arc::new)
}

/// The app's handle on Debrid: keeps the accounts and the account→host routing
/// the engine asks through `Options::unlocker`.
pub struct DebridHub {
    runtime: tokio::runtime::Runtime,
    http: Option<Arc<Http>>,
    debrid: mdm_debrid::Debrid,
    events: Arc<Mutex<Vec<Event>>>,
}

impl Default for DebridHub {
    fn default() -> Self {
        Self::new()
    }
}

impl DebridHub {
    pub fn new() -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("a Debrid runtime");
        Self {
            runtime,
            http: None,
            debrid: mdm_debrid::Debrid::default(),
            events: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Apply the saved accounts: the engine's unlocker routing and the host
    /// lists are refreshed from the services. Called at startup and after any
    /// account change.
    pub fn set_accounts(&mut self, accounts: &[DebridAccount], proxy: &ProxySettings) {
        let Some(http) = http(proxy).ok() else {
            self.http = None;
            return;
        };
        let kept: Vec<Account> = accounts
            .iter()
            .filter(|a| a.enabled)
            .filter_map(DebridAccount::account)
            .collect();
        self.debrid.set_accounts(kept, http.clone());
        self.http = Some(http);
        if !accounts.is_empty() {
            let debrid = self.debrid.clone();
            self.runtime.spawn(async move {
                let _ = debrid.refresh_hosts().await;
            });
        }
    }

    /// The unlocker a download of `url` should use, when `enabled` and an
    /// account's service takes its host. Ported from upstream's `Route`.
    pub fn unlocker_for(&self, url: &Url, enabled: bool) -> Option<Arc<dyn mdm_engine::Unlocker>> {
        if !enabled || !self.debrid.hosts_known() {
            return None;
        }
        self.debrid.unlocker_for(url)
    }

    /// Which account/service would take this URL, for the row's detail text.
    pub fn account_for(&self, url: &Url, enabled: bool) -> Option<(u64, ServiceKind)> {
        if !enabled {
            return None;
        }
        self.debrid.account_for(url)
    }

    /// Check a pasted credential before it is saved (device flow's result, an
    /// API key, or a user/password). Runs on the hub's runtime; `done` is called
    /// on that thread with the result.
    pub fn check(&self, service: ServiceKind, credential: Credential, done: impl FnOnce(Result<Checked, String>) + Send + 'static) {
        let Some(http) = self.http.clone() else {
            done(Err("the network client is not ready".into()));
            return;
        };
        let secret = serde_json::to_string(&credential).unwrap_or_default();
        self.runtime.spawn(async move {
            let result = match mdm_debrid::check(&http, service, credential).await {
                Ok(info) => Ok(Checked {
                    user: info.user.clone(),
                    state: state_text(&info),
                    secret,
                }),
                Err(f) => Err(fault_text(service, &f)),
            };
            done(result);
        });
    }

    /// Start a device-code sign-in. Emits `State` events as it polls; `stop`
    /// ends the poll when the dialog closes.
    pub fn sign_in_by_code(
        &self,
        id: u64,
        service: ServiceKind,
        stop: Arc<std::sync::atomic::AtomicBool>,
    ) {
        let Some(http) = self.http.clone() else {
            self.emit(Event::State(id, SignInState::Failed("the network client is not ready".into())));
            return;
        };
        self.emit(Event::State(id, SignInState::Starting));
        let events = self.events.clone();
        let emit = move |state| {
            events.lock().unwrap().push(Event::State(id, state));
        };
        self.runtime.spawn(async move {
            let code = match mdm_debrid::signin::start(&http, service).await {
                Ok(c) => c,
                Err(f) => {
                    emit(SignInState::Failed(fault_text(service, &f)));
                    return;
                }
            };
            emit(SignInState::Waiting {
                code: code.shown.clone(),
                page: code.page.clone(),
                until: Instant::now() + Duration::from_secs(code.expires_in),
            });
            let mut wait = Duration::from_secs(code.interval);
            let deadline = Instant::now() + Duration::from_secs(code.expires_in);
            while Instant::now() < deadline && !stop.load(std::sync::atomic::Ordering::Relaxed) {
                tokio::time::sleep(wait).await;
                match mdm_debrid::signin::poll(&http, &code).await {
                    Ok(Some(credential)) => {
                        let secret = serde_json::to_string(&credential).unwrap_or_default();
                        let info = mdm_debrid::check(&http, service, credential).await;
                        let (user, state) = match info {
                            Ok(info) => (info.user.clone(), state_text(&info)),
                            Err(_) => (String::new(), "signed in".to_owned()),
                        };
                        emit(SignInState::Done { user, state, secret });
                        return;
                    }
                    Ok(None) => {
                        wait = (wait * 2).min(Duration::from_secs(30));
                    }
                    Err(f) => {
                        emit(SignInState::Failed(fault_text(service, &f)));
                        return;
                    }
                }
            }
            emit(SignInState::Failed("sign-in timed out".into()));
        });
    }

    /// Check a credential pasted in the dialog (API key or Mega-Debrid's login).
    pub fn check_pasted(&self, id: u64, service: ServiceKind, credential: Credential) {
        self.emit(Event::State(id, SignInState::Checking));
        let self_events = self.events.clone();
        self.check(service, credential, move |result| {
            let state = match result {
                Ok(checked) => SignInState::Done {
                    user: checked.user,
                    state: checked.state,
                    secret: checked.secret,
                },
                Err(why) => SignInState::Failed(why),
            };
            self_events.lock().unwrap().push(Event::State(id, state));
        });
    }

    fn emit(&self, event: Event) {
        self.events.lock().unwrap().push(event);
    }

    /// Take the events accumulated since the last call.
    pub fn take_events(&self) -> Vec<Event> {
        std::mem::take(&mut self.events.lock().unwrap())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_text_covers_the_service_answers() {
        let premium = AccountInfo { user: "u".into(), premium: Some(true), premium_left: Some(Duration::from_secs(10 * 86_400)) };
        assert_eq!(state_text(&premium), "premium, 10 days left");
        let free = AccountInfo { user: "u".into(), premium: Some(false), premium_left: None };
        assert!(state_text(&free).contains("premium"));
        let unknown = AccountInfo { user: "u".into(), premium: None, premium_left: None };
        assert!(state_text(&unknown).contains("does not say"));
    }
}
