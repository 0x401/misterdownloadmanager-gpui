//! Metered connections (#2577): finished torrents don't share over mobile
//! data, a phone's hotspot or a Wi-Fi marked as metered. Sharing pauses (the
//! torrents stay in the session, paused) while the connection is metered and
//! goes on once it isn't ([`Gate`]).
//!
//! macOS tells whether a path is "expensive" (a phone's hotspot) or
//! "constrained" (Low Data Mode) only through Network.framework's
//! `NWPathMonitor`, a C API with blocks and no binding here: not told, so
//! nothing counts as metered there, as upstream's macOS build says. A test (or
//! another platform's probe) can still drive [`Watch`] with its own [`Probe`].

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How often the system is asked again.
const EVERY: Duration = Duration::from_secs(10);

/// The connection as the system describes it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetState {
    /// Metered (mobile data, a hotspot, a Wi-Fi marked metered).
    pub metered: bool,
    /// Its name (a Wi-Fi's, a connection profile's; "" when not told), only
    /// ever kept hashed ([`network_key`]).
    pub network: String,
}

/// What tells whether the connection is metered: the system ([`System`]), or
/// a test's own.
pub trait Probe: Send + Sync + 'static {
    /// None: the system can't tell (no connection, no service that knows).
    fn read(&self) -> Option<NetState>;
}

/// The system's answer ([`system`]).
pub struct System;

impl Probe for System {
    fn read(&self) -> Option<NetState> {
        system()
    }
}

/// The system's answer: None when it can't tell.
pub fn system() -> Option<NetState> {
    // macOS is not told (see the module comment).
    None
}

/// A network's name as kept with its measured upload speed
/// (`sharecap::Measured::network`): a hash, so the settings never hold a
/// Wi-Fi's name. "" stays "" (not told).
pub fn network_key(name: &str) -> String {
    if name.is_empty() {
        return String::new();
    }
    // FNV-1a, 64 bits: steady across runs and releases.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in name.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// The connection, read again every [`EVERY`] off the window's thread.
#[derive(Clone)]
pub struct Watch {
    probe: Arc<dyn Probe>,
    shared: Arc<Mutex<Shared>>,
}

#[derive(Default)]
struct Shared {
    now: Option<NetState>,
    /// Asked at least once (`now` None after that: the system can't tell).
    answered: bool,
    asked_at: Option<Instant>,
    busy: bool,
}

impl Default for Watch {
    fn default() -> Self {
        Watch::with(System)
    }
}

impl Watch {
    pub fn with(probe: impl Probe) -> Self {
        Watch {
            probe: Arc::new(probe),
            shared: Arc::default(),
        }
    }

    /// The connection as last read (None: not told), and whether it was read
    /// at all yet. Cheap: called every tick; asks the system again when the
    /// last answer is old.
    pub fn now(&self) -> (Option<NetState>, bool) {
        let mut s = self.shared.lock().unwrap();
        let due = s.asked_at.is_none_or(|at| at.elapsed() >= EVERY);
        if due && !s.busy {
            s.asked_at = Some(Instant::now());
            s.busy = true;
            let (probe, shared) = (self.probe.clone(), self.shared.clone());
            let spawned = std::thread::Builder::new()
                .name("metered".into())
                .spawn(move || {
                    let got = probe.read();
                    let mut s = shared.lock().unwrap();
                    s.now = got;
                    s.answered = true;
                    s.busy = false;
                });
            if spawned.is_err() {
                s.busy = false;
            }
        }
        (s.now.clone(), s.answered)
    }
}

/// What sharing does about a metered connection, from one tick to the next.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Acts {
    /// Pause these (sharing now, on a metered connection).
    pub pause: Vec<String>,
    /// Share these again (the connection isn't metered any more).
    pub resume: Vec<String>,
}

/// Sharing paused while the connection is metered: the finished torrents it
/// paused, by info hash, to share again once it isn't.
#[derive(Debug, Default)]
pub struct Gate {
    held: BTreeSet<String>,
    paused: bool,
}

impl Gate {
    /// One tick: `metered` (and the rule on), `sharing` the finished torrents
    /// being shared now.
    pub fn step(&mut self, metered: bool, sharing: &[String]) -> Acts {
        if metered {
            self.paused = true;
            let pause: Vec<String> = sharing
                .iter()
                .filter(|h| self.held.insert((*h).clone()))
                .cloned()
                .collect();
            return Acts {
                pause,
                resume: Vec::new(),
            };
        }
        if !self.paused {
            return Acts::default();
        }
        self.paused = false;
        Acts {
            pause: Vec::new(),
            resume: std::mem::take(&mut self.held).into_iter().collect(),
        }
    }

    /// Sharing is paused for a metered connection now.
    pub fn paused(&self) -> bool {
        self.paused
    }

    /// `hash` is one it paused.
    pub fn holds(&self, hash: &str) -> bool {
        self.held.contains(hash)
    }

    /// Share `hashes` (paused) again too once the connection isn't metered
    /// (the answer "Keep sharing" given while it is). Nothing while it isn't
    /// paused.
    pub fn keep(&mut self, hashes: Vec<String>) {
        if self.paused {
            self.held.extend(hashes);
        }
    }

    /// `hash` isn't shared again when the connection stops being metered
    /// (stopped by hand, deleted, a limit reached).
    pub fn forget(&mut self, hash: &str) {
        self.held.remove(hash);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(h: &[&str]) -> Vec<String> {
        h.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn metered_pauses_and_unmetered_resumes() {
        let mut g = Gate::default();
        assert_eq!(
            g.step(false, &v(&["a"])),
            Acts::default(),
            "unmetered: nothing"
        );
        let acts = g.step(true, &v(&["a", "b"]));
        assert_eq!(acts.pause, v(&["a", "b"]));
        assert!(g.paused() && g.holds("a"));
        let acts = g.step(true, &v(&["c"]));
        assert_eq!(acts.pause, v(&["c"]));
        assert_eq!(g.step(true, &[]), Acts::default());
        let acts = g.step(false, &[]);
        assert_eq!(acts.resume, v(&["a", "b", "c"]));
        assert!(!g.paused() && !g.holds("a"));
        assert_eq!(g.step(false, &[]), Acts::default());
    }

    #[test]
    fn a_yes_given_while_metered_shares_once_it_is_not() {
        let mut g = Gate::default();
        g.keep(v(&["x"]));
        assert!(!g.holds("x"), "not paused: nothing to keep");
        g.step(true, &[]);
        g.keep(v(&["x"]));
        assert_eq!(g.step(false, &[]).resume, v(&["x"]));
    }

    #[test]
    fn one_stopped_meanwhile_is_not_shared_again() {
        let mut g = Gate::default();
        g.step(true, &v(&["a", "b"]));
        g.forget("a");
        assert_eq!(g.step(false, &[]).resume, v(&["b"]));
    }

    #[test]
    fn a_network_key_is_a_steady_hash() {
        assert_eq!(network_key(""), "");
        assert_eq!(network_key("home"), network_key("home"));
        assert_ne!(network_key("home"), network_key("cafe"));
        assert_eq!(network_key("home").len(), 16);
    }
}
