//! Glides: how the camera catches up with a move instead of snapping to it. The world never
//! moves (positions don't depend on the camera), so a glide is only a path of cameras from the
//! one drawn to the one a key asked for, each drawn with the same painter.
//!
//! - **Progress** is a number from 0 to 1 the caller gets from its clock (this crate has none),
//!   eased to slow at the end ([`ease`], ease-out cubic).
//! - **Zoom** goes in log scale, so zooming in and out by the same factor take the same time.
//! - **Pan** goes at an even speed on screen, not in the world: the center moves in proportion to
//!   the scale of the moment (fast while far out, slow while close), so the target's place on
//!   the canvas goes straight to the middle, never away from it, while the zoom changes.
//! - **The arc**: a target beyond the farther end's view (a jump across the repository) is
//!   reached by zooming out on the way, just enough for the jump to span about a canvas at the
//!   top of the arc, then in again; never farther out than the whole repository. The same time
//!   whatever the distance, and nothing is drawn but the cameras on the way.
//! - **Exact ends**: progress 0 gives exactly the camera it starts from, 1 exactly the target,
//!   so a finished glide draws what snapping would have.
//! - **Retargeting** is a new glide from the camera of the moment ([`Glide::at`]): nothing
//!   queues behind the one under way.

use crate::map::layout::{Point, COLUMNS_PER_UNIT};
use crate::map::zoom::Camera;

/// Samples of the pan's integral along a glide.
const SAMPLES: usize = 64;

/// Ease-out cubic: fast at first, slowing to a stop at 1. Monotonic, 0 at 0 and 1 at 1.
pub fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// A path of cameras from one to another.
#[derive(Debug, Clone, PartialEq)]
pub struct Glide {
    from: Camera,
    to: Camera,
    /// How far the arc zooms out at its top, in log scale (0: no arc).
    arc: f64,
    /// The pan's progress along the path, by eased progress (`SAMPLES + 1` values, 0 to 1).
    pan: Vec<f64>,
}

impl Glide {
    /// A glide from `from` to `to` on a canvas of `width` by `height`, never farther out than
    /// `farthest` on its arc.
    pub fn new(from: Camera, to: Camera, width: usize, height: usize, farthest: f64) -> Self {
        let arc = arc(&from, &to, width, height, farthest);
        let mut glide = Self {
            from,
            to,
            arc,
            pan: Vec::new(),
        };
        glide.pan = glide.pan_table();
        glide
    }

    pub fn from(&self) -> Camera {
        self.from
    }

    pub fn to(&self) -> Camera {
        self.to
    }

    /// Whether the path zooms out on the way (a long jump).
    pub fn arcs(&self) -> bool {
        self.arc > 0.0
    }

    /// The camera at `progress` (0 to 1, not eased: the glide eases it).
    pub fn at(&self, progress: f64) -> Camera {
        if progress <= 0.0 {
            return self.from;
        }
        if progress >= 1.0 {
            return self.to;
        }
        let e = ease(progress);
        let pan = self.pan_at(e);
        let (a, b) = (self.from.center, self.to.center);
        Camera {
            center: Point::new(a.x + (b.x - a.x) * pan, a.y + (b.y - a.y) * pan),
            scale: self.scale_at(e),
        }
    }

    /// The scale at eased progress `e`: geometric between the ends, raised by the arc.
    fn scale_at(&self, e: f64) -> f64 {
        let (a, b) = (self.from.scale.ln(), self.to.scale.ln());
        (a + (b - a) * e + self.arc * 4.0 * e * (1.0 - e)).exp()
    }

    /// The pan's progress at each sample: the integral of the scale, so the center moves at an
    /// even speed on screen.
    fn pan_table(&self) -> Vec<f64> {
        let mut table = Vec::with_capacity(SAMPLES + 1);
        let mut sum = 0.0;
        table.push(0.0);
        for i in 0..SAMPLES {
            // the midpoint rule over each sample's span
            let e = (i as f64 + 0.5) / SAMPLES as f64;
            sum += self.scale_at(e);
            table.push(sum);
        }
        if sum > 0.0 {
            for value in &mut table {
                *value /= sum;
            }
        }
        table
    }

    fn pan_at(&self, e: f64) -> f64 {
        let at = e.clamp(0.0, 1.0) * SAMPLES as f64;
        let i = (at.floor() as usize).min(SAMPLES - 1);
        let f = at - i as f64;
        self.pan[i] + (self.pan[i + 1] - self.pan[i]) * f
    }
}

/// How far a glide zooms out on its way: none when the target is within the view of the
/// farther end; else enough for the jump to span half the canvas's smaller half-size at the
/// top, never past `farthest`.
fn arc(from: &Camera, to: &Camera, width: usize, height: usize, farthest: f64) -> f64 {
    let far = from.scale.max(to.scale);
    let (half_w, half_h) = (
        (width as f64 / 2.0).max(1.0),
        (height as f64 / 2.0).max(1.0),
    );
    // how many half-canvases away the target is, in the farther end's view
    let away = ((to.center.x - from.center.x).abs() * COLUMNS_PER_UNIT / far / half_w)
        .max((to.center.y - from.center.y).abs() / far / half_h);
    if away <= 1.0 {
        return 0.0;
    }
    // the bump adds `arc` at the middle, where the ends' geometric mean is
    let middle = (from.scale.ln() + to.scale.ln()) / 2.0;
    let top = (far * away).min(farthest.max(far)).ln();
    (top - middle).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(x: f64, y: f64, scale: f64) -> Camera {
        Camera {
            center: Point::new(x, y),
            scale,
        }
    }

    /// Where a world point is on the canvas.
    fn canvas(camera: &Camera, point: Point) -> (f64, f64) {
        camera.to_canvas(point, 120, 40)
    }

    #[test]
    fn the_ends_are_exactly_the_cameras() {
        let (a, b) = (camera(1.3, -7.1, 3.7), camera(40.2, 9.9, 1.0 / 3.0 + 1.0));
        for farthest in [1.0, 100.0] {
            let glide = Glide::new(a, b, 120, 40, farthest);
            assert_eq!(glide.at(0.0), a);
            assert_eq!(glide.at(-1.0), a);
            assert_eq!(glide.at(1.0), b);
            assert_eq!(glide.at(1.5), b);
        }
    }

    #[test]
    fn the_easing_is_monotonic_and_slows_at_the_end() {
        let mut last = 0.0;
        let mut step = f64::INFINITY;
        for i in 1..=1000 {
            let e = ease(i as f64 / 1000.0);
            assert!(e >= last, "{i}");
            // each step no longer than the last: slowing down all the way
            assert!(e - last <= step + 1e-12, "{i}");
            step = e - last;
            last = e;
        }
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(1.0), 1.0);
    }

    #[test]
    fn zoom_is_geometric_in_and_out_alike() {
        let (near, far) = (camera(0.0, 0.0, 1.0), camera(0.0, 0.0, 16.0));
        let out = Glide::new(near, far, 120, 40, 100.0);
        let back = Glide::new(far, near, 120, 40, 100.0);
        for i in 1..10 {
            let t = i as f64 / 10.0;
            let e = ease(t);
            // log scale moves with the eased progress
            let expected = 16f64.powf(e);
            assert!((out.at(t).scale - expected).abs() < 1e-9, "{t}");
            // in and out by the same factor: mirror images in log scale
            assert!((out.at(t).scale.ln() + back.at(t).scale.ln() - 16f64.ln()).abs() < 1e-9);
        }
        // halfway in eased progress is the geometric mean, not the arithmetic one
        let half = (0..1000)
            .map(|i| i as f64 / 1000.0)
            .find(|&t| ease(t) >= 0.5)
            .unwrap();
        assert!(
            (out.at(half).scale - 4.0).abs() < 0.05,
            "{}",
            out.at(half).scale
        );
    }

    #[test]
    fn the_target_goes_straight_to_the_middle_while_zooming() {
        // in and out, a target off the center but in view: it moves toward the middle of the
        // canvas at every frame, never away
        for (from, to) in [
            (camera(0.0, 0.0, 16.0), camera(30.0, 8.0, 1.0)),
            (camera(0.0, 0.0, 1.0), camera(12.0, 5.0, 16.0)),
            (camera(0.0, 0.0, 2.0), camera(20.0, 6.0, 2.0)),
        ] {
            let glide = Glide::new(from, to, 120, 40, 100.0);
            assert!(!glide.arcs());
            let target = to.center;
            let mut last = f64::INFINITY;
            for i in 0..=100 {
                let (x, y) = canvas(&glide.at(i as f64 / 100.0), target);
                let off = (x - 60.0).hypot(y - 20.0);
                assert!(
                    off <= last + 1e-9,
                    "{from:?} {to:?} {i}: {off} after {last}"
                );
                assert!((0.0..=120.0).contains(&x) && (0.0..=40.0).contains(&y));
                last = off;
            }
        }
    }

    #[test]
    fn a_jump_out_of_view_arcs_out_and_in_and_keeps_the_time() {
        let (from, to) = (camera(0.0, 0.0, 1.0), camera(5000.0, 0.0, 1.0));
        let glide = Glide::new(from, to, 120, 40, 1e9);
        assert!(glide.arcs());
        // at the top the jump spans about a half canvas: both ends near the view
        let top = glide.at((0..1000)
            .map(|i| i as f64 / 1000.0)
            .find(|&t| ease(t) >= 0.5)
            .unwrap());
        assert!(top.scale > 100.0, "{top:?}");
        let (x, _) = canvas(&top, to.center);
        assert!(x < 120.0 * 2.0, "{x}");
        // never farther than allowed
        let capped = Glide::new(from, to, 120, 40, 20.0);
        for i in 0..=100 {
            assert!(capped.at(i as f64 / 100.0).scale <= 20.0 + 1e-9);
        }
        // a short pan doesn't arc
        let near = Glide::new(from, camera(10.0, 3.0, 1.0), 120, 40, 1e9);
        assert!(!near.arcs());
        for i in 0..=10 {
            assert_eq!(near.at(i as f64 / 10.0).scale, 1.0);
        }
    }

    #[test]
    fn retargeting_starts_from_the_camera_of_the_moment() {
        let (a, b, c) = (
            camera(0.0, 0.0, 4.0),
            camera(30.0, 0.0, 1.0),
            camera(-10.0, 5.0, 2.0),
        );
        let first = Glide::new(a, b, 120, 40, 100.0);
        let now = first.at(0.4);
        let second = Glide::new(now, c, 120, 40, 100.0);
        assert_eq!(second.at(0.0), now);
        assert_eq!(second.at(1.0), c);
        // and it moves from there continuously: the first frames are near it
        let next = second.at(0.01);
        assert!(
            (next.center.x - now.center.x).abs() < 1.0,
            "{next:?} {now:?}"
        );
    }

    /// A repository of a few hundred files in nested folders, of varied sizes.
    fn repository() -> crate::graph::Graph {
        let mut graph = crate::graph::Graph::new("demo");
        for index in 0..400 {
            graph.file(
                &format!("d{}/e{}/f{index}.rs", index % 6, index % 13),
                20 + (index * 37) % 900,
            );
        }
        graph
    }

    /// The form of each node drawn in each frame of `glide`, `None` where it isn't drawn.
    fn forms(
        graph: &crate::graph::Graph,
        glide: &Glide,
        frames: usize,
        hold: bool,
    ) -> Vec<std::collections::HashMap<crate::graph::NodeId, crate::map::cards::Form>> {
        use crate::map::cards::{Public, World};
        use crate::map::render::{render, View};
        let world = crate::map::layout::layout(graph);
        let facts = crate::facts::Facts::new(graph);
        let focus = crate::graph::Graph::ROOT;
        let weights = crate::Weights::by_links(graph).refocused(graph, focus);
        let mut held = crate::map::cards::Held::default();
        (1..frames)
            .map(|i| {
                let view = View {
                    focus,
                    camera: glide.at(i as f64 / frames as f64),
                    width: 120,
                    height: 40,
                    tree_lines: true,
                };
                let world = World {
                    graph,
                    layout: &world,
                    facts: &facts,
                    weights: &weights,
                    public: &Public::default(),
                };
                let drawing = render(&world, &view, hold.then_some(&mut held));
                drawing
                    .placement
                    .cards
                    .iter()
                    .map(|card| (card.id, card.form))
                    .collect()
            })
            .collect()
    }

    /// How rich a form is: a box over a block over a blip.
    fn rank(form: crate::map::cards::Form) -> u8 {
        match form {
            crate::map::cards::Form::Box => 2,
            crate::map::cards::Form::Block => 1,
            crate::map::cards::Form::Blip => 0,
        }
    }

    #[test]
    fn cards_never_flicker_between_forms_while_the_camera_moves() {
        let graph = repository();
        let world = crate::map::layout::layout(&graph);
        let fit = Camera::fit(&world, crate::graph::Graph::ROOT, 120, 40);
        let close = Camera {
            center: world.point(graph.find("d1").unwrap()).unwrap(),
            scale: 1.0,
        };
        for (from, to) in [(fit, close), (close, fit)] {
            let glide = Glide::new(from, to, 120, 40, fit.scale);
            let frames = forms(&graph, &glide, 60, true);
            let mut flickers = 0;
            for (id, _) in graph.nodes() {
                let seen: Vec<u8> = frames
                    .iter()
                    .filter_map(|frame| frame.get(&id).map(|&form| rank(form)))
                    .collect();
                // held: never richer than in an earlier frame
                if seen.windows(2).any(|pair| pair[1] > pair[0]) {
                    flickers += 1;
                }
            }
            assert_eq!(flickers, 0, "{from:?} -> {to:?}");
        }
    }
}
