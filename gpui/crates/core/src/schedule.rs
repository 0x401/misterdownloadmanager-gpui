//! When a scheduled queue starts and stops.
//!
//! The rule is tiny on purpose: the interface ticks about once a second and
//! asks what was crossed between the last tick and this one. Everything here is
//! a function of the clock handed in, so it is tested without waiting.

use crate::queue::{Schedule, crossed};
use crate::task::{Status, Task};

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

/// Nothing is left to download (#2487): no row is bringing bytes in (a
/// finished torrent that only shares is not), and the list's own schedule has
/// no start time still to come with something for it to start — exiting would
/// skip the start the person scheduled.
///
/// `now` is the date and the seconds past midnight, or `None` when the clock is
/// not known, which counts as a start still to come.
pub fn nothing_left(
    tasks: &[Task],
    schedule: &Schedule,
    now: Option<((i32, u32, u32), u32)>,
) -> bool {
    let scheduled = schedule.start_at.is_some()
        && tasks.iter().any(|task| task.status != Status::Done)
        && now.is_none_or(|(date, seconds)| schedule.start_to_come(date, seconds));
    // A failed download about to start again by itself (#2694) isn't done
    // either: exiting now would skip its next try.
    !tasks.iter().any(Task::is_pending) && !scheduled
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

    fn row(id: u64, status: Status) -> Task {
        let mut task = Task::new(id, format!("{id}.zip"), std::path::PathBuf::from("."));
        task.status = status;
        task
    }

    /// #2487: a download still downloading keeps MDM open; finished, stopped,
    /// failed and waiting ones don't, and neither does a finished torrent that
    /// only shares.
    #[test]
    fn mdm_exits_only_once_nothing_is_left() {
        let idle = Schedule::default();
        let noon = Some(((2026, 12, 10), 12 * 3600));
        let done = [
            row(1, Status::Done),
            row(2, Status::Paused),
            row(3, Status::Failed),
            row(4, Status::Queued),
        ];
        assert!(nothing_left(&done, &idle, noon));
        let busy = [row(1, Status::Done), row(5, Status::Running)];
        assert!(!nothing_left(&busy, &idle, noon));
        // Only sharing: the session keeps the row running, MDM doesn't stay.
        let mut seeding = row(6, Status::Running);
        seeding.seeding = true;
        seeding.torrent_id = Some(9);
        assert!(nothing_left(&[row(1, Status::Done), seeding], &idle, noon));
    }

    /// #2487: a start time still to come, with something for it to start, keeps
    /// MDM open; one already past, or nothing left to start, doesn't.
    #[test]
    fn a_scheduled_start_still_to_come_keeps_mdm_open() {
        let noon = ((2026, 12, 10), 12 * 3600);
        let tasks = [row(1, Status::Done), row(2, Status::Queued)];
        let mut schedule = Schedule::default();
        schedule.start_at = Some((23, 0, 0));
        // Daily, every day checked: a start always comes again.
        assert!(!nothing_left(&tasks, &schedule, Some(noon)));
        // Once at today 23:00: still to come at noon, past at 23:30.
        schedule.once = Some((2026, 12, 10));
        assert!(!nothing_left(&tasks, &schedule, Some(noon)));
        assert!(nothing_left(
            &tasks,
            &schedule,
            Some(((2026, 12, 10), 23 * 3600 + 1800))
        ));
        // Once at yesterday: past.
        schedule.once = Some((2026, 12, 9));
        assert!(nothing_left(&tasks, &schedule, Some(noon)));
        // The clock unknown: the start may still come.
        assert!(!nothing_left(&tasks, &schedule, None));
        // Nothing left to start: no reason to stay.
        schedule.once = None;
        assert!(nothing_left(&[row(1, Status::Done)], &schedule, Some(noon)));
        // No start time at all: as before.
        schedule.start_at = None;
        assert!(nothing_left(&tasks, &schedule, Some(noon)));
    }
}
