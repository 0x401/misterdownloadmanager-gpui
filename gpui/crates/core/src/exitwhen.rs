//! "Exit MDM when all downloads finish" (#2487): once nothing is left to do,
//! MDM waits ten seconds before it exits, so the user can see it happen and
//! cancel (upstream's `WhenDoneCountdown::EXIT_SECONDS`). The shell drives this
//! state machine on each tick and draws the countdown from its step.

use std::time::{Duration, Instant};

/// How long the exit waits once nothing is running any more.
pub const EXIT_SECONDS: u64 = 10;

/// What one tick of the exit check says to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitStep {
    /// Nothing to count down: the setting is off, nothing just finished, or
    /// something is still left to do.
    Idle,
    /// The countdown is running; exits when the time left reaches zero.
    Counting(Duration),
    /// The countdown is over: exit now.
    Act,
}

/// The countdown before MDM exits after the last download finished.
#[derive(Default)]
pub struct ExitWhen {
    /// When the countdown ends; `None` while it isn't running.
    deadline: Option<Instant>,
}

impl ExitWhen {
    pub fn new() -> Self {
        Self::default()
    }

    /// Once a tick. `armed`: Options → Downloads' "Exit MDM when all downloads
    /// finish" is on and a download has just finished; `clear`: nothing is left
    /// to download (`mdm_core::nothing_left`). Anything still running (or a
    /// scheduled start still to come) stops the countdown.
    pub fn tick(&mut self, now: Instant, armed: bool, clear: bool) -> ExitStep {
        if !armed || !clear {
            self.deadline = None;
            return ExitStep::Idle;
        }
        let end = *self
            .deadline
            .get_or_insert(now + Duration::from_secs(EXIT_SECONDS));
        let left = end.saturating_duration_since(now);
        if left.is_zero() {
            ExitStep::Act
        } else {
            ExitStep::Counting(left)
        }
    }

    /// Cancel keeps MDM open: the countdown stops, until a download finishes
    /// again (the caller drops `armed` too).
    pub fn cancel(&mut self) {
        self.deadline = None;
    }

    /// Whether a countdown is running.
    pub fn running(&self) -> bool {
        self.deadline.is_some()
    }
}

/// The whole seconds shown in "will exit in {n} seconds.": rounded up, so it
/// starts at 10 and never shows 0 while still counting.
pub fn seconds_left(left: Duration) -> u64 {
    left.as_secs() + u64::from(left.subsec_nanos() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_down_ten_seconds_once_nothing_is_left() {
        let mut when = ExitWhen::new();
        let start = Instant::now();
        let step = when.tick(start, true, true);
        let ExitStep::Counting(left) = step else {
            panic!("expected a countdown, got {step:?}");
        };
        assert_eq!(seconds_left(left), EXIT_SECONDS);
        assert!(when.running());
        let ExitStep::Counting(left) = when.tick(start + Duration::from_secs(4), true, true) else {
            panic!("still counting");
        };
        assert_eq!(seconds_left(left), 6);
        assert_eq!(
            when.tick(start + Duration::from_secs(EXIT_SECONDS), true, true),
            ExitStep::Act
        );
    }

    #[test]
    fn something_left_or_unarmed_stops_the_countdown() {
        let mut when = ExitWhen::new();
        let start = Instant::now();
        assert_eq!(when.tick(start, false, true), ExitStep::Idle);
        assert!(!when.running());
        // Started counting, then a download starts again: the countdown resets.
        assert!(matches!(when.tick(start, true, true), ExitStep::Counting(_)));
        assert_eq!(when.tick(start + Duration::from_secs(3), true, false), ExitStep::Idle);
        assert!(!when.running());
        // A later finish starts the whole ten seconds over.
        let later = start + Duration::from_secs(20);
        let ExitStep::Counting(left) = when.tick(later, true, true) else {
            panic!("a fresh countdown");
        };
        assert_eq!(seconds_left(left), EXIT_SECONDS);
    }

    #[test]
    fn cancel_stops_and_rounds_partial_seconds_up() {
        let mut when = ExitWhen::new();
        let start = Instant::now();
        when.tick(start, true, true);
        when.cancel();
        assert!(!when.running());
        assert_eq!(seconds_left(Duration::from_millis(1)), 1);
        assert_eq!(seconds_left(Duration::from_secs(2)), 2);
        assert_eq!(seconds_left(Duration::ZERO), 0);
    }
}
