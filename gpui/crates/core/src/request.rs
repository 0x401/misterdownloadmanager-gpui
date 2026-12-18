//! What a download's request carries: the site rule, then what the browser
//! or aria2 handed over, then the row's own settings, then the site's saved
//! login (#1778, #2429). Shared by the main window and a download resumed
//! without one (mini mode, tray panel).

use crate::Task;
use crate::settings::{ProxyMode, ProxySettings, Settings};

/// What applies to `task`'s request: its site's rule, then the browser's
/// headers, then its own settings.
pub fn applied(settings: &Settings, task: &Task, url: &str) -> mdm_ipc::siterules::Applied {
    let mut applied = crate::address::parse_address(url)
        .map(|url| settings.site_settings(&url))
        .unwrap_or_default();
    if applied.user_agent.is_none() {
        applied.user_agent = task.user_agent.clone();
    }
    for (name, value) in &task.headers {
        if !applied
            .headers
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case(name))
        {
            applied.headers.push((name.clone(), value.clone()));
        }
    }
    // Its own settings come last: they replace a site rule's or the
    // browser's of the same name.
    let own = &task.own;
    if let Some(agent) = own.effective_agent() {
        applied.user_agent = Some(agent);
        applied
            .headers
            .retain(|(name, _)| !name.eq_ignore_ascii_case("user-agent"));
    }
    for (name, value) in own.extra_headers() {
        applied
            .headers
            .retain(|(n, _)| !n.eq_ignore_ascii_case(&name));
        applied.headers.push((name, value));
    }
    if let Some(n) = own.connections.or(task.own_connections) {
        applied.connections = Some(n.clamp(1, settings.connections()));
    }
    applied
}

/// The proxy `task` goes through: its own choice, else the one the browser
/// used, else Options'.
pub fn proxy(settings: &Settings, task: &Task) -> ProxySettings {
    if let Some(proxy) = task.own.proxy_settings() {
        return proxy;
    }
    match (&task.proxy, &task.proxy_pac) {
        (Some(url), _) if !url.is_empty() => ProxySettings {
            mode: ProxyMode::Manual,
            url: url.clone(),
            http: true,
            https: true,
            ..Default::default()
        },
        (_, Some(pac)) if !pac.is_empty() => ProxySettings {
            mode: ProxyMode::Pac,
            script: pac.clone(),
            ..Default::default()
        },
        _ => settings.proxy.clone(),
    }
}

/// The Authorization header for a download, from a saved Sites Logins entry.
/// Hugging Face-style hosts take the password as a Bearer token.
pub fn auth(settings: &Settings, url: &str) -> Option<(String, String)> {
    let parsed = crate::address::parse_address(url).ok()?;
    let login = settings.site_login(&parsed)?;
    let bearer = mdm_engine::hub::takes_token(&parsed);
    crate::credentials::authorization(Some(login), bearer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applied_lets_its_own_settings_win() {
        let mut settings = Settings::default();
        settings.max_connections = 8;
        let mut task = Task::new(1, "a.bin", "dl");
        task.source = "https://x.example/a.bin".into();
        task.user_agent = Some("Agent/1".into());
        task.headers = vec![("X-Token".into(), "one".into())];
        task.own.user_agent = Some("Own/2".into());
        task.own.headers = vec![("x-token".into(), "two".into())];
        task.own.connections = Some(64);
        let applied = applied(&settings, &task, &task.source);
        assert_eq!(applied.user_agent.as_deref(), Some("Own/2"));
        assert_eq!(
            applied.headers,
            vec![("x-token".into(), "two".into())]
        );
        assert_eq!(applied.connections, Some(8), "clamped to the options limit");
    }

    #[test]
    fn proxy_and_auth_come_from_the_row_then_the_options() {
        let mut settings = Settings::default();
        settings.proxy = ProxySettings {
            mode: ProxyMode::Manual,
            url: "http://127.0.0.1:8080".into(),
            ..Default::default()
        };
        let mut task = Task::new(1, "a.bin", "dl");
        assert_eq!(proxy(&settings, &task).url, "http://127.0.0.1:8080");
        task.own.proxy = Some("socks5://127.0.0.1:9050".into());
        assert_eq!(proxy(&settings, &task).url, "socks5://127.0.0.1:9050");

        assert!(auth(&settings, "https://x.example/a.bin").is_none());
        settings.site_logins.push(crate::credentials::SiteLogin {
            site: "x.example".into(),
            user: "alice".into(),
            password: "secret".into(),
        });
        let (name, value) = auth(&settings, "https://x.example/a.bin").unwrap();
        assert_eq!(name, "Authorization");
        assert!(value.starts_with("Basic "));
    }
}
