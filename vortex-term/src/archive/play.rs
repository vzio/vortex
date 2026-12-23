//! The pace of the play: which commit it has got to, at a time.
//!
//! - **Its length** goes by the commits there are ([`length`]): half a second each up to ten
//!   seconds, and up to a minute for 50,000, many commits to a frame.
//! - **A commit that changes much of the repository stays a little longer**, as long as such
//!   stops are less than a third of the play.
//! - **By the clock**, not by the frames: a slow frame passes more commits.
//! - **It waits for the reading** when it catches up with it, and doesn't hurry after.

use std::ops::Range;
use std::time::{Duration, Instant};

use vortex_codex::archive::Age;

/// How long a play of a few commits may last, and one of [`MANY`] or more.
const SHORT: f64 = 10.0;
const LONG: f64 = 60.0;
const MANY: f64 = 50_000.0;
/// The commits up to which it lasts [`SHORT`].
const FEW: f64 = 500.0;
/// The time a commit has when there are few.
const EACH: f64 = 0.5;
/// The longest a commit that changes much stays, and the share of the play such stops may take.
const STOP: f64 = 0.4;
const STOPS: f64 = 0.3;
/// The most one frame may pass: the program was stopped, not slow.
const GAP: Duration = Duration::from_secs(1);

/// About how long the play of `commits` lasts, in seconds.
pub fn length(commits: usize) -> f64 {
    let commits = commits as f64;
    let grown = (commits.max(FEW) / FEW).ln() / (MANY / FEW).ln();
    (SHORT + (LONG - SHORT) * grown)
        .min(LONG)
        .min(commits * EACH)
}

pub struct Play {
    /// The last commit played, and how many there are.
    at: Age,
    len: u32,
    /// The time of the last frame, and what is left of it for the next commit.
    last: Instant,
    left: f64,
    /// What a commit takes, without its stop.
    each: f64,
    /// The stop of the commit it is at, the stops until now, and the time played until now.
    stop: f64,
    stops: f64,
    played: f64,
    /// It has caught up with the reading.
    waiting: bool,
}

impl Play {
    /// The play of `len` commits, at the first one at `now`. `share` is how much of the
    /// repository a commit changes, from 0 to 1.
    pub fn new(len: u32, now: Instant, share: impl Fn(Age) -> f64) -> Self {
        let mut play = Self {
            at: 0,
            len,
            last: now,
            left: 0.0,
            each: length(len as usize) * (1.0 - STOPS) / f64::from(len.max(1)),
            stop: 0.0,
            stops: 0.0,
            // (what the first commit may take)
            played: 1.0,
            waiting: false,
        };
        play.reach(0, &share);
        play
    }

    fn reach(&mut self, at: Age, share: &impl Fn(Age) -> f64) {
        self.at = at;
        let room = (self.played * STOPS - self.stops).max(0.0);
        self.stop = (STOP * (4.0 * share(at)).min(1.0)).min(room);
        self.stops += self.stop;
    }

    /// Goes on to `now`, with the first `read` commits there: the commits it reached.
    pub fn advance(&mut self, now: Instant, read: u32, share: impl Fn(Age) -> f64) -> Range<Age> {
        self.left += now
            .saturating_duration_since(self.last)
            .min(GAP)
            .as_secs_f64();
        self.last = now;
        let from = self.at + 1;
        self.waiting = false;
        while !self.is_over() {
            let takes = self.each + self.stop;
            if self.left < takes {
                break;
            }
            if self.at + 1 >= read {
                self.waiting = true;
                self.left = takes;
                break;
            }
            self.left -= takes;
            self.played += takes;
            self.reach(self.at + 1, &share);
        }
        from..self.at + 1
    }

    pub fn at(&self) -> Age {
        self.at
    }

    /// It has reached the last commit.
    pub fn is_over(&self) -> bool {
        self.at + 1 >= self.len
    }

    /// It has nothing to do until more is read.
    pub fn is_waiting(&self) -> bool {
        self.waiting
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays `len` commits with a frame every `frame` milliseconds, `read` of them there at a
    /// time in seconds: how long it took, in seconds, and the most commits of a frame.
    fn play(
        len: u32,
        frame: u64,
        read: impl Fn(f64) -> u32,
        share: impl Fn(Age) -> f64,
    ) -> (f64, u32) {
        let start = Instant::now();
        let mut play = Play::new(len, start, &share);
        let (mut now, mut next, mut most) = (start, 1, 0);
        while !play.is_over() {
            now += Duration::from_millis(frame);
            let seconds = (now - start).as_secs_f64();
            assert!(seconds < 1000.0, "it never ends");
            let reached = play.advance(now, read(seconds), &share);
            assert_eq!(reached.start, next, "every commit is passed once");
            next = reached.end;
            most = most.max(reached.len() as u32);
        }
        assert_eq!(play.at(), len - 1);
        ((now - start).as_secs_f64(), most)
    }

    #[test]
    fn it_lasts_by_the_commits() {
        let whole = |len| play(len, 16, |_| len, |_| 0.0).0;
        assert!((2.5..4.0).contains(&whole(10)), "{}", whole(10));
        assert!((6.5..10.1).contains(&whole(100)));
        assert!((6.5..10.1).contains(&whole(500)));
        assert!((40.0..60.1).contains(&whole(50_000)));
        assert!((40.0..60.1).contains(&whole(500_000)));
        assert_eq!(whole(1), 0.0);
    }

    #[test]
    fn stops_have_their_share() {
        for len in [20, 500, 50_000] {
            let (calm, _) = play(len, 16, |_| len, |_| 0.0);
            let (busy, _) = play(len, 16, |_| len, |_| 1.0);
            assert!(busy > calm * 1.2, "{len}: {busy} {calm}");
            assert!(busy <= length(len as usize) * 1.05 + 0.5, "{len}: {busy}");
        }
    }

    #[test]
    fn slow_frames_pass_more_commits() {
        let (fast, few) = play(5000, 16, |_| 5000, |_| 0.0);
        let (slow, many) = play(5000, 200, |_| 5000, |_| 0.0);
        assert!((fast - slow).abs() < 0.5, "{fast} {slow}");
        assert!(many > few * 5);
    }

    #[test]
    fn it_waits_for_the_reading_and_does_not_hurry_after() {
        let (steady, most) = play(500, 16, |_| 500, |_| 0.0);
        let late = |seconds: f64| if seconds < 20.0 { 100 } else { 500 };
        let (waited, after) = play(500, 16, late, |_| 0.0);
        assert!(waited > 20.0 + steady * 0.7, "{waited} {steady}");
        assert!(after <= most + 1);
    }
}
