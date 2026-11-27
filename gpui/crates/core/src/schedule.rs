//! When a scheduled queue starts and stops.
//!
//! The rule is tiny on purpose: the interface ticks about once a second and
//! asks what was crossed between the last tick and this one. Everything here is
//! a function of the clock handed in, so it is tested without waiting.

use crate::queue::{Schedule, crossed};

/// What the clock says should happen now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    /// The start time was crossed: the queue may run.
    Start,
    /// The stop time was crossed: everything running stops.
    Stop,
}

/// What `schedule` asks for between `previous` and `now` (seconds into the
/// day), on `weekday` (0 is Sunday, as [`Schedule::days`] counts).
///
/// A stop wins over a start when both are crossed in the same tick: the point
/// of the stop time is that nothing is left running.
pub fn due(schedule: &Schedule, weekday: usize, previous: u32, now: u32) -> Option<Action> {
    if let Some(stop) = schedule.stop_at
        && crossed(stop, previous, now, std::cmp::Ordering::Equal)
    {
        return Some(Action::Stop);
    }
    if let Some(start) = schedule.start_at
        && schedule.days[weekday % 7]
        && crossed(start, previous, now, std::cmp::Ordering::Equal)
    {
        return Some(Action::Start);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(h: u8, m: u8) -> u32 {
        u32::from(h) * 3600 + u32::from(m) * 60
    }

    #[test]
    fn nothing_happens_between_the_times() {
        let mut schedule = Schedule::default();
        schedule.start_at = Some((23, 0, 0));
        schedule.stop_at = Some((7, 30, 0));
        assert_eq!(due(&schedule, 1, at(22, 59), at(23, 1)), Some(Action::Start));
        assert_eq!(due(&schedule, 1, at(12, 0), at(12, 1)), None);
    }

    #[test]
    fn an_unchecked_day_does_not_start() {
        let mut schedule = Schedule::default();
        schedule.start_at = Some((23, 0, 0));
        schedule.days = [false, false, false, false, false, false, false];
        assert_eq!(due(&schedule, 1, at(22, 59), at(23, 1)), None);

        schedule.days[1] = true;
        assert_eq!(due(&schedule, 1, at(22, 59), at(23, 1)), Some(Action::Start));
    }

    #[test]
    fn a_stop_wins_when_both_are_crossed() {
        let mut schedule = Schedule::default();
        schedule.start_at = Some((7, 30, 0));
        schedule.stop_at = Some((7, 30, 0));
        assert_eq!(due(&schedule, 3, at(7, 29), at(7, 31)), Some(Action::Stop));
    }

    #[test]
    fn a_queue_with_no_times_never_fires() {
        let schedule = Schedule::default();
        assert_eq!(due(&schedule, 1, 0, 86_399), None);
    }
}
