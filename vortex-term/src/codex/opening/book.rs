//! The book's clock: which part of the scene a moment is, and which pages turn. No drawing here,
//! and no waiting: [`Book::step`] is told what was read and whether the Index can be drawn, once
//! for each frame, and everything else is a function of the time.
//!
//! ```text
//!   0 ms   the dashboard's text dissolves      TEXT
//! 120 ms   the vortex draws itself together    GATHER
//! 640 ms   the repository's name comes up      NAME
//! 840 ms   the cover opens                     COVER
//! 960 ms   the first page turns                FIRST_PAGE, then one for what was read since
//! 1.1 s    the last page turns: the Index      LAST_PAGE at the earliest, LAST long
//! 1.5 s    over
//! ```
//!
//! - **A page turns because something was read** since the one before it, no sooner than [`GAP`]
//!   after it. Nothing read, no page.
//! - **The last page** starts as soon as the Index can be drawn, and never before [`LAST_PAGE`]:
//!   a repository that is ready sooner waits until then, one that is slower waits for nothing but
//!   that page.

use std::ops::Range;
use std::time::{Duration, Instant};

use crate::animate::progress;

const fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// How long the dashboard's text takes to go.
pub const TEXT: Duration = ms(300);
/// When the vortex starts to draw itself together, and how long it takes.
pub const GATHER_AT: Duration = ms(120);
pub const GATHER: Duration = ms(620);
/// When the name comes up on the cover, and how long it takes.
pub const NAME_AT: Duration = ms(600);
pub const NAME: Duration = ms(180);
/// When the cover opens, and how long it takes.
pub const COVER_AT: Duration = ms(840);
pub const COVER: Duration = ms(420);
/// When the first page may turn, and how long a page takes.
pub const FIRST_PAGE: Duration = ms(970);
pub const PAGE: Duration = ms(520);
/// The least time between two pages.
pub const GAP: Duration = ms(210);
/// The earliest the last page turns, and how long it takes.
pub const LAST_PAGE: Duration = ms(1100);
pub const LAST: Duration = ms(420);

/// What a page lists, by its place in the order it was read: the files, then the files whose
/// symbols were counted.
pub type Lines = Range<usize>;

/// A page that turned or turns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub at: Instant,
    /// What its back lists, and the front of the page under it.
    pub back: Lines,
    pub next: Lines,
}

#[derive(Debug, Clone)]
pub struct Book {
    pub born: Instant,
    /// The lines a page has room for, at the last frame.
    room: usize,
    /// What the first page lists, once the cover opens.
    first: Option<Lines>,
    turns: Vec<Turn>,
    /// What was read when the last page began to turn.
    seen: usize,
    /// The first frame the Index could be drawn at.
    ready: Option<Instant>,
    /// When the last page turns: the one with the Index on its back.
    last: Option<Instant>,
}

impl Book {
    pub fn new(born: Instant) -> Self {
        Self {
            born,
            room: 1,
            first: None,
            turns: Vec::new(),
            seen: 0,
            ready: None,
            last: None,
        }
    }

    /// Brings the book to `now`: `read` things were read, `ready` says whether the Index
    /// can be drawn, and `room` is how many lines a page has.
    pub fn step(&mut self, now: Instant, read: usize, ready: bool, room: usize) {
        self.room = room.max(1);
        if self.first.is_none() && now >= self.born + COVER_AT {
            self.first = Some(self.page(read, 0));
        }
        if self.last.is_some() {
            return;
        }
        if ready {
            // (the frame may be late: the page isn't)
            let since = *self.ready.get_or_insert(now);
            let at = since.max(self.born + LAST_PAGE);
            if now >= at {
                self.last = Some(at);
                return;
            }
        }
        let after = match self.turns.last() {
            Some(turn) => turn.at + GAP,
            None => self.born + FIRST_PAGE,
        };
        if now >= after && read > self.seen {
            self.seen = read;
            let back = self.page(read, 1);
            let next = self.page(read, 0);
            self.turns.push(Turn {
                at: now,
                back,
                next,
            });
        }
    }

    /// What the page `before` pages from the last one lists: the pages always end with what was
    /// read last, and are full, however few files were read since the page before.
    fn page(&self, read: usize, before: usize) -> Lines {
        let end = read.saturating_sub(self.room * before);
        end.saturating_sub(self.room)..end
    }

    /// How far along each part is at `now`, from 0 to 1.
    pub fn text(&self, now: Instant) -> f64 {
        progress(self.born, TEXT, now)
    }

    pub fn gather(&self, now: Instant) -> f64 {
        progress(self.born + GATHER_AT, GATHER, now)
    }

    pub fn name(&self, now: Instant) -> f64 {
        progress(self.born + NAME_AT, NAME, now)
    }

    pub fn cover(&self, now: Instant) -> f64 {
        progress(self.born + COVER_AT, COVER, now)
    }

    pub fn first(&self) -> Lines {
        self.first.clone().unwrap_or_default()
    }

    pub fn turns(&self) -> &[Turn] {
        &self.turns
    }

    /// How far the last page is; `None` before it turns.
    pub fn last(&self, now: Instant) -> Option<f64> {
        self.last.map(|at| progress(at, LAST, now))
    }

    /// Whether the last page lies: the Index is all there is.
    pub fn over(&self, now: Instant) -> bool {
        self.last(now).is_some_and(|last| last >= 1.0)
    }
}

/// How far `turn` is at `now`.
pub fn turned(turn: &Turn, now: Instant) -> f64 {
    progress(turn.at, PAGE, now)
}
