//! Mini mode (#3056): the small window of the downloads now running that
//! stays up while the main window is hidden in the notification area.
//!
//! The pure part lives here: which rows it lists, where its window opens and
//! how a corner drag resizes it. The window and its drawing are the UI's.

use crate::{Status, Task};

/// The smallest it is made: a row, the line under it and its button.
pub const MIN_W: f32 = 300.0;
pub const MIN_H: f32 = 166.0;
/// Its size the first time: the tray icon's panel's width, three rows.
pub const FIRST_W: f32 = 380.0;
pub const FIRST_H: f32 = 256.0;
/// `[x, y, width, height]` as the saved settings keep them (whole points).
pub type Rect = [f32; 4];

/// Which downloads it lists: those running or waiting for a place, and one
/// paused from it until it is resumed, cancelled or finished (the tray
/// icon's panel's rule).
pub fn followed<'a>(tasks: &'a [Task], paused: &[u64]) -> Vec<&'a Task> {
    tasks
        .iter()
        .filter(|task| {
            task.status.is_active()
                || task.status == Status::Queued
                || (paused.contains(&task.id)
                    && !matches!(task.status, Status::Done | Status::Failed))
        })
        .collect()
}

/// Where it opens: `saved` (screen points), kept inside the work area of the
/// screen it is on when that is known (`area`), at least [`MIN_W`] ×
/// [`MIN_H`]; with nothing saved, `first`.
pub fn opening_rect(saved: Option<[i32; 4]>, first: Rect, area: Option<Rect>) -> Rect {
    let rect = match saved {
        Some([x, y, w, h]) => [
            x as f32,
            y as f32,
            (w as f32).max(MIN_W),
            (h as f32).max(MIN_H),
        ],
        None => first,
    };
    match area {
        Some([ax, ay, aw, ah]) => {
            let w = rect[2].min(aw).max(MIN_W);
            let h = rect[3].min(ah).max(MIN_H);
            let x = rect[0].min(ax + aw - w).max(ax);
            let y = rect[1].min(ay + ah - h).max(ay);
            [x, y, w, h]
        }
        None => rect,
    }
}

/// Its place and size as the settings keep them (whole points).
pub fn saved(rect: Rect) -> [i32; 4] {
    [
        rect[0].round() as i32,
        rect[1].round() as i32,
        rect[2].round() as i32,
        rect[3].round() as i32,
    ]
}

/// The size a corner drag gives: `start` grown by how far the pointer went,
/// at least the smallest it can be.
pub fn dragged_size(start: [f32; 2], delta: [f32; 2]) -> [f32; 2] {
    [
        (start[0] + delta[0]).round().max(MIN_W),
        (start[1] + delta[1]).round().max(MIN_H),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: u64, status: Status) -> Task {
        let mut task = Task::new(id, format!("file{id}.iso"), "dl");
        task.size = Some(4 * 1024 * 1024);
        task.done = 1024 * 1024;
        task.status = status;
        task
    }

    #[test]
    fn its_rows_follow_the_running_downloads() {
        let mut tasks = vec![
            task(1, Status::Running),
            task(2, Status::Paused),
            task(3, Status::Running),
            task(4, Status::Done),
        ];
        let mut paused = Vec::new();
        let ids = |tasks: &[Task], paused: &[u64]| -> Vec<u64> {
            followed(tasks, paused).iter().map(|t| t.id).collect()
        };
        assert_eq!(ids(&tasks, &paused), [1, 3]);
        // 3 paused from it: still listed, where it was.
        paused.push(3);
        tasks[2].status = Status::Paused;
        assert_eq!(ids(&tasks, &paused), [1, 3]);
        // 1 stopped elsewhere (the main window, a queue): gone from it.
        tasks[0].status = Status::Paused;
        assert_eq!(ids(&tasks, &paused), [3]);
        // 3 resumed from it, then finished: listed while it ran, not once complete.
        paused.retain(|p| *p != 3);
        assert!(ids(&tasks, &paused).is_empty());
        tasks[1].status = Status::Running;
        assert_eq!(ids(&tasks, &paused), [2]);
        paused.push(2);
        tasks[1].status = Status::Done;
        assert!(ids(&tasks, &paused).is_empty(), "a finished one isn't listed");
    }

    #[test]
    fn its_place_and_size_are_kept_and_given_back() {
        let first = [100.0, 100.0, FIRST_W, FIRST_H];
        assert_eq!(opening_rect(None, first, None), first, "nothing saved");
        let left = [1234.4, 56.6, 420.2, 300.0];
        let kept = saved(left);
        assert_eq!(kept, [1234, 57, 420, 300]);
        let back = opening_rect(Some(kept), first, None);
        assert_eq!(back, [1234.0, 57.0, 420.0, 300.0]);
        // A screen at the left of the first one (negative) is a place like any other.
        let far = opening_rect(Some([-1800, 200, 400, 300]), first, None);
        assert_eq!(&far[..2], &[-1800.0, 200.0]);
        // Its screen gone: inside the work area left.
        let area = [0.0, 0.0, 1920.0, 1040.0];
        let moved = opening_rect(Some([3000, 900, 400, 300]), first, Some(area));
        assert_eq!(moved, [1520.0, 740.0, 400.0, 300.0]);
        // Too small (a settings file edited by hand): the least.
        let tiny = opening_rect(Some([10, 10, 5, 5]), first, None);
        assert_eq!(&tiny[2..], &[MIN_W, MIN_H]);
        // A corner drag: grown by the pointer's way, never under the least.
        assert_eq!(
            dragged_size([FIRST_W, FIRST_H], [40.5, -20.0]),
            [FIRST_W + 41.0, FIRST_H - 20.0]
        );
        assert_eq!(dragged_size([FIRST_W, FIRST_H], [-999.0, -999.0]), [MIN_W, MIN_H]);
    }
}
