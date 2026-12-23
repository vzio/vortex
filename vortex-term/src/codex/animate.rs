//! The animated minimap and Atlas (see docs/guide/codex/minimap.md and docs/guide/codex/atlas.md):
//! the camera glides to where a key put it instead of snapping, and the minimap cross-fades when it
//! changes between structure and relations. Only the camera moves: every frame is the same world
//! drawn by the same painter ([`vortex_codex_layout::glide`]).
//!
//! - **Durations** are the constants below, one place for all of them.
//! - **Frames** are timed against the clock: each frame draws the camera of the moment, so a
//!   slow frame doesn't stretch the animation, it drops a frame. After a frame that still
//!   moves, one wake-up is asked for, [`FRAME`] later (the phosphor glitch's way, a sleeping
//!   task that asks for a redraw). Nothing moving, nothing is asked for: an idle Codex costs
//!   what it did.
//! - **Retargeting**: a key that moves the camera again starts a new glide from the camera of
//!   the moment; nothing queues. What the key does other than the camera (the cursor, the
//!   columns, the info line) is done at once: the keys always work on the view at rest.
//! - **Toggles**: `codex.animations.minimap` and `codex.animations.atlas` (`"auto"`, `true`,
//!   `false`), read at every frame. Off, the views snap as they always did.
//! - **The clock** is the system's, or one a test sets ([`set_clock`]): then the test draws
//!   the frames, and the wake-up is only remembered.

use std::cell::Cell;
use std::time::{Duration, Instant};

use vortex_codex_layout::cards::Held;
use vortex_codex_layout::glide::Glide;
use vortex_codex_layout::Camera;

/// How long the minimap's camera takes to catch up.
pub const MINIMAP: Duration = Duration::from_millis(200);
/// How long the minimap's cross-fade between structure and relations takes.
pub const FADE: Duration = Duration::from_millis(200);
/// How long the Atlas's camera takes to catch up.
pub const ATLAS: Duration = Duration::from_millis(250);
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
fn progress(start: Instant, length: Duration, now: Instant) -> f64 {
    let elapsed = now.saturating_duration_since(start).as_secs_f64();
    (elapsed / length.as_secs_f64().max(f64::EPSILON)).min(1.0)
}

/// A camera that glides to where it is asked to be.
#[derive(Debug, Default)]
pub struct Motion {
    /// Where the camera rests, last asked for.
    target: Option<Camera>,
    /// The glide under way and when it started.
    glide: Option<(Glide, Instant)>,
    /// The forms held while it moves.
    held: Held,
}

impl Motion {
    /// The camera to draw at `now` and the forms to hold, when it is moving to `rest`; `None`
    /// when it rests there (draw the view at rest). A `rest` other than the last one starts a
    /// glide from the camera of the moment, unless `on` is false (it snaps) or there was none
    /// (the first frame snaps). `farthest` is the farthest out an arc may go.
    pub fn frame(
        &mut self,
        rest: Camera,
        on: bool,
        now: Instant,
        length: Duration,
        canvas: (usize, usize),
        farthest: f64,
    ) -> Option<(Camera, &mut Held)> {
        // a camera is a center and a scale, whatever the canvas: a new size (the minimap's
        // room as the columns change, a resized terminal) glides on
        if !on {
            self.stop();
            self.target = Some(rest);
            return None;
        }
        match self.target {
            Some(target) if target != rest => {
                let from = self.camera(now, length).unwrap_or(target);
                let glide = Glide::new(from, rest, canvas.0, canvas.1, farthest);
                self.glide = Some((glide, now));
            }
            _ => {}
        }
        self.target = Some(rest);
        let (glide, start) = self.glide.as_ref()?;
        let progress = progress(*start, length, now);
        let camera = glide.at(progress);
        if progress >= 1.0 {
            self.stop();
            return None;
        }
        Some((camera, &mut self.held))
    }

    /// The camera drawn at `now`: the glide's, else the one at rest.
    pub fn camera(&self, now: Instant, length: Duration) -> Option<Camera> {
        match &self.glide {
            Some((glide, start)) => Some(glide.at(progress(*start, length, now))),
            None => self.target,
        }
    }

    /// Whether a glide is under way.
    pub fn moving(&self) -> bool {
        self.glide.is_some()
    }

    /// Ends the glide: the next frame draws the view at rest.
    fn stop(&mut self) {
        self.glide = None;
        self.held = Held::default();
    }

    /// Forgets everything: the next frame snaps (a new canvas, the view left).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Starts from `camera` as if it were drawn last: the next rest elsewhere glides from it.
    pub fn start_from(&mut self, camera: Camera) {
        self.reset();
        self.target = Some(camera);
    }
}

/// A cross-fade from a picture to the next.
#[derive(Debug)]
pub struct Fade<T> {
    /// The picture fading out.
    pub from: T,
    start: Instant,
}

impl<T> Fade<T> {
    pub fn new(from: T, now: Instant) -> Self {
        Self { from, start: now }
    }

    /// How far along it is at `now`, from 0 to 1 (linear: the two pictures' brightness
    /// trade evenly).
    pub fn progress(&self, now: Instant) -> f64 {
        progress(self.start, FADE, now)
    }
}

/// The one frame asked for: a sleeping task that asks for a redraw when it is due.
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
        if let Some(clock) = CLOCK.with(Cell::get) {
            self.cancel();
            self.at = Some(clock + FRAME);
            return;
        }
        let at = Instant::now() + FRAME;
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
                    vortex_event::request_redraw();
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
    use vortex_codex_layout::Point;

    fn camera(x: f64, scale: f64) -> Camera {
        Camera {
            center: Point::new(x, 0.0),
            scale,
        }
    }

    const CANVAS: (usize, usize) = (120, 40);

    #[test]
    fn a_glide_lasts_its_length_whatever_the_frames() {
        let start = Instant::now();
        let (a, b) = (camera(0.0, 4.0), camera(30.0, 1.0));
        // few frames or many: the camera of a moment is the same, and it rests at the end
        for frames in [2u32, 5, 60, 240] {
            let mut motion = Motion::default();
            assert!(motion.frame(a, true, start, ATLAS, CANVAS, 100.0).is_none());
            let mut seen = Vec::new();
            for i in 0..=frames {
                let now = start + ATLAS * i / frames;
                let camera = motion
                    .frame(b, true, now, ATLAS, CANVAS, 100.0)
                    .map(|(camera, _)| camera);
                seen.push(camera);
            }
            assert_eq!(seen.last(), Some(&None), "rests at the end: {frames}");
            assert!(seen[..frames as usize].iter().all(Option::is_some));
            let quarter = motion_at(a, b, start, start + ATLAS / 4);
            if frames % 4 == 0 {
                assert_eq!(seen[frames as usize / 4], Some(quarter));
            }
        }
    }

    /// The camera a fresh glide from `a` to `b` started at `start` draws at `now`.
    fn motion_at(a: Camera, b: Camera, start: Instant, now: Instant) -> Camera {
        let mut motion = Motion::default();
        motion.frame(a, true, start, ATLAS, CANVAS, 100.0);
        motion.frame(b, true, start, ATLAS, CANVAS, 100.0);
        motion.frame(b, true, now, ATLAS, CANVAS, 100.0).unwrap().0
    }

    #[test]
    fn a_slow_frame_drops_frames_instead_of_stretching() {
        let start = Instant::now();
        let (a, b) = (camera(0.0, 4.0), camera(30.0, 1.0));
        let mut motion = Motion::default();
        motion.frame(a, true, start, ATLAS, CANVAS, 100.0);
        motion.frame(b, true, start, ATLAS, CANVAS, 100.0);
        // one frame took 200 ms: the next draws the camera of 200 ms, not of the next 16
        let late = start + Duration::from_millis(200);
        let camera = motion.frame(b, true, late, ATLAS, CANVAS, 100.0).unwrap().0;
        assert_eq!(camera, motion_at(a, b, start, late));
        assert!(motion
            .frame(b, true, start + ATLAS, ATLAS, CANVAS, 100.0)
            .is_none());
    }

    #[test]
    fn a_new_target_glides_on_from_the_camera_of_the_moment() {
        let start = Instant::now();
        let (a, b, c) = (camera(0.0, 4.0), camera(30.0, 1.0), camera(-20.0, 2.0));
        let mut motion = Motion::default();
        motion.frame(a, true, start, MINIMAP, CANVAS, 100.0);
        motion.frame(b, true, start, MINIMAP, CANVAS, 100.0);
        let mid = start + MINIMAP / 2;
        let here = motion.camera(mid, MINIMAP).unwrap();
        // retargeted at mid: the frame then is where it was, and it ends a full length later
        let now = motion
            .frame(c, true, mid, MINIMAP, CANVAS, 100.0)
            .unwrap()
            .0;
        assert_eq!(now, here);
        assert!(motion
            .frame(
                c,
                true,
                mid + MINIMAP - Duration::from_millis(1),
                MINIMAP,
                CANVAS,
                100.0
            )
            .is_some());
        assert!(motion
            .frame(c, true, mid + MINIMAP, MINIMAP, CANVAS, 100.0)
            .is_none());
        assert_eq!(motion.camera(mid + MINIMAP, MINIMAP), Some(c));
    }

    #[test]
    fn off_snaps_and_the_first_frame_snaps() {
        let start = Instant::now();
        let mut motion = Motion::default();
        assert!(motion
            .frame(camera(0.0, 1.0), true, start, ATLAS, CANVAS, 100.0)
            .is_none());
        assert!(motion
            .frame(camera(50.0, 1.0), false, start, ATLAS, CANVAS, 100.0)
            .is_none());
        assert!(!motion.moving());
        // on again: from where it rests
        assert!(motion
            .frame(camera(60.0, 1.0), true, start, ATLAS, CANVAS, 100.0)
            .is_some());
    }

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
