//! What the animations share: the clock, the easing and the wake-up for the next frame.
//!
//! - **Frames** are timed against the clock: each frame draws the state of the moment, so a slow
//!   frame doesn't stretch the animation, it drops a frame. After a frame that still moves, one
//!   wake-up is asked for, [`FRAME`] later: a sleeping task that asks for it. Nothing moving, nothing is
//!   asked for.
//! - **The clock** is the system's, or one a test sets ([`set_clock`]): then the test draws the
//!   frames, and the wake-up is only remembered.
//!
//! Whether animations fit where `vx` runs, and the setting each has, is
//! [`vortex_view::animations`].

use std::cell::Cell;
use std::time::{Duration, Instant};

pub use vortex_codex_layout::map::glide::ease;

/// The time between frames while something moves: 60 a second.
pub const FRAME: Duration = Duration::from_micros(16_667);

// Process-wide: a seam for the tests, unset otherwise.
thread_local! {
    /// The time a test set, in place of the system's.
    static CLOCK: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// The time frames are drawn for.
pub fn now() -> Instant {
    CLOCK.with(Cell::get).unwrap_or_else(Instant::now)
}

/// Sets the time the frames of this thread are drawn for (`None`: the system's), for tests.
pub fn set_clock(at: Option<Instant>) {
    CLOCK.with(|clock| clock.set(at));
}

/// How far along an animation that started at `start` and lasts `length` is at `now`.
pub fn progress(start: Instant, length: Duration, now: Instant) -> f64 {
    let elapsed = now.saturating_duration_since(start).as_secs_f64();
    (elapsed / length.as_secs_f64().max(f64::EPSILON)).min(1.0)
}

/// The one frame asked for: a sleeping task that asks for it when it is due.
#[derive(Debug, Default)]
pub struct Wake {
    at: Option<Instant>,
    task: Option<tokio::task::AbortHandle>,
}

impl Wake {
    /// Asks for a frame [`FRAME`] from now, unless one is already asked for before then.
    /// Outside a tokio runtime (unit tests), or on a clock a test set (the test draws the
    /// frames), the wake-up is only remembered.
    pub fn next_frame(&mut self) {
        self.frame_at(now() + FRAME);
    }

    /// [`Self::next_frame`], at `at`: for something that shows later, and doesn't move until then.
    pub fn frame_at(&mut self, at: Instant) {
        if CLOCK.with(Cell::get).is_some() {
            self.cancel();
            self.at = Some(at);
            return;
        }
        let pending = self.at.is_some_and(|pending| pending > Instant::now())
            && self.task.as_ref().is_none_or(|task| !task.is_finished());
        if pending {
            return;
        }
        self.cancel();
        self.task = tokio::runtime::Handle::try_current().ok().map(|runtime| {
            runtime
                .spawn(async move {
                    tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await;
                    vortex_event::request_frame();
                })
                .abort_handle()
        });
        self.at = Some(at);
    }

    /// No frame asked for any more.
    pub fn cancel(&mut self) {
        self.at = None;
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }

    /// The frame asked for, if any.
    pub fn at(&self) -> Option<Instant> {
        self.at
    }
}

impl Drop for Wake {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_asked_for_outside_a_runtime_but_remembered() {
        let mut wake = Wake::default();
        assert!(wake.at().is_none());
        wake.next_frame();
        assert!(wake.at().is_some());
        wake.cancel();
        assert!(wake.at().is_none());
    }
}
