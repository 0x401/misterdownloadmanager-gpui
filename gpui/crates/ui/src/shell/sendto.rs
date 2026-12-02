//! Send to device (#2141): pairing with another MDM, listing the MDMs found
//! on the network, and handing downloads over. The protocol and the transfers
//! live in upstream's `mdm-remote` crate; this module keeps the little state
//! the list needs and answers the automation API's `send_to` questions.

use std::sync::{Arc, Mutex};

use gpui_kit::*;
use mdm_ipc::SendTo;
use mdm_ipc::api::{DeviceInfo, DevicesAnswer, ErrorAnswer, line};

use super::Shell;

/// What the API reports for an MDM's edition.
fn edition(e: mdm_remote::Edition) -> &'static str {
    match e {
        mdm_remote::Edition::Full => "full",
        mdm_remote::Edition::Play => "play",
        mdm_remote::Edition::Unknown => "unknown",
    }
}

impl Shell {
    /// A `send_to` question from the CLI, MCP or a paired device.
    pub(crate) fn send_to_answer(&mut self, ask: SendTo) -> String {
        let unknown = || {
            line(&ErrorAnswer {
                error: "no such paired device".into(),
                code: Some("unknown-device".into()),
            })
        };
        let find = |device: &str| {
            mdm_core::remote::peers()
                .into_iter()
                .find(|p| p.id == device || p.name.eq_ignore_ascii_case(device))
        };
        match ask {
            SendTo::Devices => {}
            SendTo::Pair { address, code } => {
                self.cli_paired = Some("pairing".into());
                self.cli_pairing = mdm_core::remote::pair_with(&address, &code);
            }
            SendTo::Send { device, ids, url } => {
                let Some(peer) = find(&device) else {
                    return unknown();
                };
                for id in ids {
                    self.send_task(id, &peer.id);
                }
                if let Some(url) = url {
                    let send = mdm_remote::client::Send {
                        url,
                        ..Default::default()
                    };
                    if let Some(job) = mdm_core::remote::send(&peer.id, mdm_remote::What::Address(send)) {
                        self.send_jobs.push(job);
                    }
                }
            }
            SendTo::Forget { device } => {
                let Some(peer) = find(&device) else {
                    return unknown();
                };
                mdm_core::remote::forget_peer(&peer.id);
            }
        }
        self.poll_sends();
        let info = |id: String, name: String, url: String, edition: &'static str| DeviceInfo {
            id,
            name,
            url,
            edition: edition.to_owned(),
        };
        line(&DevicesAnswer {
            paired: mdm_core::remote::peers()
                .into_iter()
                .map(|p| {
                    info(p.id, p.name, p.url, edition(p.edition))
                })
                .collect(),
            found: mdm_core::remote::found()
                .into_iter()
                .map(|f| {
                    info(
                        f.id,
                        f.name,
                        f.urls.into_iter().next().unwrap_or_default(),
                        edition(f.edition),
                    )
                })
                .collect(),
            pairing: self.cli_paired.clone(),
            sending: self.send_jobs.len() + self.send_after.len(),
        })
    }

    /// Send a row now when its file is complete; a running one is sent once
    /// it finishes, as upstream's "Send to device" does.
    pub(crate) fn send_task(&mut self, id: u64, device: &str) {
        let Some(task) = self.tasks.iter().find(|t| t.id == id).cloned() else {
            return;
        };
        if task.status == mdm_core::Status::Done && task.path().exists() {
            let what = mdm_remote::What::File {
                path: task.path(),
                name: task.name.clone(),
                origin: (!task.source.is_empty()).then(|| task.source.clone()),
            };
            if let Some(job) = mdm_core::remote::send(device, what) {
                self.send_jobs.push(job);
            }
            return;
        }
        if !self.send_after.iter().any(|(i, d)| *i == id && d == device) {
            self.send_after.push((id, device.to_owned()));
        }
    }

    /// Send a typed link to a paired MDM, with the list's own request context.
    pub(crate) fn send_task_to_url(&mut self, url: &str, device: &str) {
        let send = mdm_remote::client::Send {
            url: url.to_owned(),
            ..Default::default()
        };
        if let Some(job) = mdm_core::remote::send(device, mdm_remote::What::Address(send)) {
            self.send_jobs.push(job);
        }
    }

    /// Collect pairing results and finished transfers; send files whose
    /// downloads completed since the last tick. Called from the shell tick.
    pub(crate) fn poll_sends(&mut self) {
        let got = self.cli_pairing.as_ref().and_then(|slot| {
            slot.lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
        });
        if let Some(got) = got {
            self.cli_pairing = None;
            self.cli_paired = Some(match got {
                Ok(_) => "paired".into(),
                Err(why) => format!("{why:?}"),
            });
        }
        self.send_jobs.retain(|job| job.result.lock().unwrap_or_else(|e| e.into_inner()).is_none());
        if self.send_after.is_empty() {
            return;
        }
        let mut left = Vec::new();
        for (id, device) in self.send_after.drain(..) {
            let Some(task) = self.tasks.iter().find(|t| t.id == id).cloned() else {
                continue;
            };
            if task.status == mdm_core::Status::Done && task.path().exists() {
                let what = mdm_remote::What::File {
                    path: task.path(),
                    name: task.name.clone(),
                    origin: (!task.source.is_empty()).then(|| task.source.clone()),
                };
                if let Some(job) = mdm_core::remote::send(&device, what) {
                    self.send_jobs.push(job);
                }
            } else if task.status != mdm_core::Status::Failed {
                left.push((id, device));
            }
        }
        self.send_after = left;
    }

    /// Send the selected rows, or a link typed into the settings page, to a
    /// paired MDM named by its id or its display name.
    pub(crate) fn send_selection(&mut self, device: &str, cx: &mut Context<Self>) {
        if device.trim().is_empty() {
            return;
        }
        for id in self.selection.ids().to_vec() {
            self.send_task(id, device);
        }
        self.poll_sends();
        cx.notify();
    }
}

/// The pairing slot's type, exported so the Shell can hold it without naming
/// upstream's `Pending` alias in its own field list.
pub(crate) type PairSlot = Arc<Mutex<Option<Result<mdm_remote::Peer, mdm_remote::client::Error>>>>;
