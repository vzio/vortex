//! Smooth scrolling: after a page or half-page scroll the drawing catches up with the view, from
//! where it was to where it is, instead of jumping.
//!
//! What the key does is done at once: the position a view keeps is the one it scrolled to, and a
//! [`Glide`] only says which position to draw at the moment, a number of whole rows before it.
//! - **Time**: [`LENGTH`] by the clock ([`crate::animate`]), slowing at the end, so a slow frame
//!   skips rows instead of making it longer. It ends when no row is left to go.
//! - **Retargeting**: a scroll during a glide starts a new one from the rows still to go, plus
//!   its own. Nothing queues, and the drawing is never more than a page behind.
//! - **Anything else that moves the view** (a jump, an edit above it) ends the glide: the position
//!   isn't the one it was going to any more, and the view is drawn where it is.
//!
//! What a position is, and which one is some rows before it, is the view's: a text window's
//! ([`crate::ui::editor::glide`]), a Markdown page's, a diff's.

use std::time::{Duration, Instant};

use vortex_view::Editor;

use crate::animate::{ease, now, progress, Wake};

/// How long the drawing takes to catch up.
pub const LENGTH: Duration = Duration::from_millis(150);

/// Whether scrolls glide (`editor.animations.scroll`).
pub fn is_on(editor: &Editor) -> bool {
    editor.config().animations.scroll.is_on()
}

/// How a view whose positions are `P`s catches up with its scrolls.
#[derive(Debug)]
pub struct Glide<P> {
    going: Option<Going<P>>,
    wake: Wake,
}

#[derive(Debug)]
struct Going<P> {
    /// Where the view is.
    rest: P,
    /// Where the last frame drew it.
    shown: Option<P>,
    /// The rows from where it was drawn at `start` to `rest`: down is positive.
    rows: f64,
    start: Instant,
}

impl<P> Going<P> {
    /// The rows still to go.
    fn left(&self) -> f64 {
        self.rows * (1.0 - ease(progress(self.start, LENGTH, now())))
    }
}

impl<P> Default for Glide<P> {
    fn default() -> Self {
        Self {
            going: None,
            wake: Wake::default(),
        }
    }
}

impl<P: Copy + PartialEq> Glide<P> {
    /// The view scrolled by `rows` (down is positive), from `from` to `rest`; `page` is the rows
    /// it shows.
    pub fn scrolled(&mut self, from: P, rest: P, rows: isize, page: usize) {
        let going = self.going.as_ref().filter(|going| going.rest == from);
        let left = going.map_or(0.0, Going::left);
        let shown = going.and_then(|going| going.shown);
        let page = page as f64;
        self.going = Some(Going {
            rest,
            shown: shown.or(Some(from)),
            rows: (left + rows as f64).clamp(-page, page),
            start: now(),
        });
    }

    /// The position to draw a view at that is at `rest`, when it isn't `rest`; `back` is the
    /// position a number of rows before `rest` (after it, when negative). Asks for the next frame.
    pub fn frame(&mut self, rest: P, back: impl FnOnce(isize) -> P) -> Option<P> {
        let going = self.going.as_mut()?;
        let left = going.left().round() as isize;
        if going.rest != rest || left == 0 {
            self.stop();
            return None;
        }
        let shown = back(left);
        going.shown = Some(shown);
        self.wake.next_frame();
        Some(shown)
    }

    /// Where the last frame drew a view that is at `rest`, when it wasn't at `rest`.
    pub fn shown(&self, rest: P) -> Option<P> {
        let going = self.going.as_ref().filter(|going| going.rest == rest)?;
        going.shown.filter(|&shown| shown != rest)
    }

    /// Whether the drawing has rows to go.
    pub fn moving(&self) -> bool {
        self.going.is_some()
    }

    /// When the next frame is due.
    pub fn next_frame(&self) -> Option<Instant> {
        self.wake.at()
    }

    /// The next frame draws the view where it is.
    pub fn stop(&mut self) {
        self.going = None;
        self.wake.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animate::set_clock;

    const PAGE: usize = 40;

    /// The thread's clock, back to the system's when dropped.
    struct Clock(Instant);

    impl Clock {
        fn new() -> Self {
            let clock = Self(Instant::now());
            set_clock(Some(clock.0));
            clock
        }

        fn advance(&mut self, millis: u64) {
            self.0 += Duration::from_millis(millis);
            set_clock(Some(self.0));
        }
    }

    impl Drop for Clock {
        fn drop(&mut self) {
            set_clock(None);
        }
    }

    /// A view whose positions are rows.
    #[derive(Default)]
    struct Rows {
        at: isize,
        glide: Glide<isize>,
    }

    impl Rows {
        fn scroll(&mut self, rows: isize) {
            let from = self.at;
            self.at += rows;
            self.glide.scrolled(from, self.at, rows, PAGE);
        }

        fn draw(&mut self) -> isize {
            let at = self.at;
            self.glide.frame(at, |rows| at - rows).unwrap_or(at)
        }
    }

    #[test]
    fn it_goes_from_where_it_was_to_where_it_is_and_slows() {
        let mut clock = Clock::new();
        let mut view = Rows::default();
        view.scroll(20);
        let mut drawn = vec![view.draw()];
        while view.glide.moving() {
            assert_eq!(
                view.glide.next_frame(),
                Some(clock.0 + crate::animate::FRAME)
            );
            clock.advance(10);
            drawn.push(view.draw());
        }
        assert_eq!((drawn[0], *drawn.last().unwrap()), (0, 20));
        assert!(drawn.len() <= 16, "{drawn:?}");
        let steps: Vec<_> = drawn.windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert!(steps.iter().all(|&step| step >= 0), "{drawn:?}");
        assert!(steps[0] > steps[steps.len() - 1], "{drawn:?}");
        assert_eq!(view.glide.next_frame(), None);
    }

    #[test]
    fn a_slow_frame_does_not_make_it_longer() {
        let mut clock = Clock::new();
        let mut view = Rows::default();
        view.scroll(-20);
        view.draw();
        clock.advance(150);
        assert_eq!(view.draw(), -20);
        assert!(!view.glide.moving());
    }

    #[test]
    fn a_scroll_goes_on_from_where_the_drawing_is() {
        let mut clock = Clock::new();
        let mut view = Rows::default();
        view.scroll(20);
        view.draw();
        clock.advance(30);
        let shown = view.draw();
        assert!(0 < shown && shown < 20);
        view.scroll(20);
        assert_eq!(view.draw(), shown);
        // and back up, from there
        clock.advance(30);
        let shown = view.draw();
        view.scroll(-20);
        assert_eq!((view.at, view.draw()), (20, shown));
    }

    #[test]
    fn held_it_never_stops_nor_falls_a_page_behind() {
        for every in [8, 16, 33] {
            let mut clock = Clock::new();
            let mut view = Rows::default();
            let mut last = view.draw();
            for press in 0..60 {
                view.scroll(PAGE as isize / 2);
                for _ in 0..every / 8 {
                    clock.advance(8);
                    let shown = view.draw();
                    assert!(shown > last, "{every} ms, press {press}");
                    assert!(
                        view.at - shown <= PAGE as isize,
                        "{every} ms, press {press}"
                    );
                    last = shown;
                }
            }
        }
    }

    #[test]
    fn a_jump_ends_it() {
        let mut clock = Clock::new();
        let mut view = Rows::default();
        view.scroll(20);
        view.draw();
        clock.advance(30);
        view.at = 500;
        assert_eq!(view.draw(), 500);
        assert!(!view.glide.moving());
        // the next one starts from there
        view.scroll(20);
        assert_eq!(view.draw(), 500);
    }
}
