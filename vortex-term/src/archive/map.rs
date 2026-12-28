//! The map at a commit: the Atlas's layout, cards and painter over the paths there ever were,
//! with the ones that aren't there at the commit absent.
//!
//! - **Files too small for a card are dots**: a repository that grows is seen to, however far
//!   out the map is.
//! - **Lights** ([`Light`]) mark what a commit changed, over the drawing: on the file's card, on
//!   the card that covers it, or at its place alone. They hold on the commit of the cursor, and
//!   go out by the clock after.
//! - **The view** fits the whole repository, or the folder the map is on; the places being fixed,
//!   the camera moves only when a key asks, or when a late path widens the world.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tui::buffer::Buffer as Surface;
use vortex_codex::archive::{add_paths, Age, Did, Moment, UNKNOWN_SIZE};
use vortex_codex_layout::{
    describe, map::glide, map::zoom::STEP, nearest, next_group, render, Camera, Cell, Class,
    Direction, Drawing, Facts, Form, Graph, Kind, Layout, NodeId, Public, View, Weights, World,
};
use vortex_view::graphics::{Modifier, Rect, Style};
use vortex_view::Theme;

use super::session::Past;
use crate::codex::animate::{Motion, ATLAS};
use crate::ui::diff_view::blend;

/// How long a light takes to go out, once its commit is passed.
const FADE: Duration = Duration::from_millis(600);
/// How long a changed file flickers, and each beat of it.
const FLICKER: Duration = Duration::from_millis(320);
const BEAT: Duration = Duration::from_millis(80);
/// How long a moved file travels.
const TRAVEL: Duration = Duration::from_millis(500);
/// The most lights whose files are named beside them, and the most files seen to travel at once.
const NAMED: usize = 12;
const TRAVELLERS: usize = 200;
/// How much farther out the view may have to be, before the camera follows a world that grows.
const GROWN: f64 = 1.05;

/// The mark of a file that a commit changed.
#[derive(Debug, Clone, Copy)]
struct Light {
    did: Did,
    since: Instant,
    /// Its commit was passed: it goes out.
    passed: Option<Instant>,
}

impl Light {
    /// How bright it is, from 0 to 1.
    fn strength(&self, now: Instant) -> f64 {
        let Some(passed) = self.passed else {
            return 1.0;
        };
        let gone = now.saturating_duration_since(passed).as_secs_f64() / FADE.as_secs_f64();
        (1.0 - gone).max(0.0)
    }

    fn flickers(&self, now: Instant) -> bool {
        self.did == Did::Changed
            && self.passed.is_none()
            && now.saturating_duration_since(self.since) < FLICKER
    }

    /// Whether it is off, in a beat of its flicker.
    fn is_dark(&self, now: Instant) -> bool {
        let beats = now.saturating_duration_since(self.since).as_nanos() / BEAT.as_nanos();
        self.flickers(now) && beats % 2 == 1
    }
}

/// The sign a light has beside its colour.
fn sign(did: Did) -> char {
    match did {
        Did::Added => '+',
        Did::Changed => '~',
        Did::Deleted => '-',
    }
}

/// What a drawing was made for.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Drawn {
    at: Option<Age>,
    version: u64,
    focus: NodeId,
    camera: Camera,
    size: (usize, usize),
    tree_lines: bool,
    gliding: bool,
}

/// A drawing, and what the lights need of it.
struct Picture {
    drawing: Drawing,
    /// Which card each cell is in: its number and one, 0 for none.
    cards: Vec<u16>,
    /// The cells with files that have no card, and whether there are several.
    dots: Vec<(usize, bool)>,
}

pub struct Map {
    /// Every path that was read, the ones that aren't at the commit absent.
    graph: Graph,
    moment: Moment,
    weights: Weights,
    layout: Option<Arc<Layout>>,
    /// The parts of the history it has taken in.
    version: u64,
    focus: NodeId,
    cursor: NodeId,
    /// Where the camera rests: `None` until it is fitted to the focus.
    camera: Option<Camera>,
    size: (usize, usize),
    motion: Motion,
    picture: Option<(Drawn, Picture)>,
    lights: HashMap<NodeId, Light>,
    travels: Vec<(NodeId, NodeId, Instant)>,
    pub tree_lines: bool,
    pub tint: bool,
}

impl Map {
    pub fn new(name: &str) -> Self {
        Self {
            graph: Graph::new(name),
            moment: Moment::default(),
            weights: Weights::default(),
            layout: None,
            version: 0,
            focus: Graph::ROOT,
            cursor: Graph::ROOT,
            camera: None,
            size: (0, 0),
            motion: Motion::default(),
            picture: None,
            lights: HashMap::new(),
            travels: Vec::new(),
            tree_lines: true,
            tint: false,
        }
    }

    /// Takes in what was read since the last time.
    pub fn follow(&mut self, past: &Past) {
        if self.version == past.version {
            return;
        }
        self.version = past.version;
        let known = self.graph.len() - 1;
        add_paths(&mut self.graph, &past.history.nodes[known..]);
        // none is there until a commit says so
        let new: Vec<_> = (known + 1..self.graph.len())
            .map(|at| NodeId(at as u32))
            .filter(|&id| self.graph.node(id).kind == Kind::File)
            .map(|id| (id, false))
            .collect();
        self.graph.show(&new);
        let weights = Weights::by_size(&self.graph, &past.history.weights());
        self.weights = weights.refocused(&self.graph, self.focus);
        self.layout.clone_from(&past.layout);
    }

    /// The commit it shows.
    pub fn at(&self) -> Option<Age> {
        self.moment.at()
    }

    pub fn has(&self, file: NodeId) -> bool {
        self.moment.size(file).is_there()
    }

    /// The files the graph it draws has (for tests).
    pub fn files(&self) -> Vec<NodeId> {
        let nodes = self.graph.nodes();
        nodes
            .filter(|(_, node)| node.kind == Kind::File && !node.absent)
            .map(|(id, _)| id)
            .collect()
    }

    /// Where every node known has its place (for tests).
    pub fn layout(&self) -> Option<&Arc<Layout>> {
        self.layout.as_ref()
    }

    /// Goes to the commit `to`, which was read.
    pub fn go(&mut self, past: &Past, to: Age) {
        if self.moment.at() == Some(to) {
            return;
        }
        let mut touched = Vec::new();
        self.moment
            .go(&past.commits, &past.history, to, |node| touched.push(node));
        touched.sort_unstable();
        touched.dedup();
        let shown: Vec<_> = touched
            .into_iter()
            .map(|node| {
                let size = self.moment.size(node);
                let detail = &self.graph.node(node).detail;
                let (plain, unknown) = (detail.is_none(), detail.as_deref() == Some(UNKNOWN_SIZE));
                match size.bytes() {
                    Some(bytes) => {
                        self.graph.set_bytes(node, bytes);
                        if unknown {
                            self.graph.set_detail(node, None);
                        }
                    }
                    None if size.is_there() && plain => {
                        self.graph.set_detail(node, Some(UNKNOWN_SIZE.to_string()));
                    }
                    None => {}
                }
                (node, size.is_there())
            })
            .collect();
        self.graph.show(&shown);
    }

    /// Lights what the commits `ages` changed. They hold until the next call, or go out at once
    /// for commits that are `passing` by.
    pub fn light(
        &mut self,
        past: &Past,
        ages: impl Iterator<Item = Age>,
        passing: bool,
        animated: bool,
        now: Instant,
    ) {
        for light in self.lights.values_mut() {
            light.passed.get_or_insert(now);
        }
        if !animated {
            self.lights.clear();
        }
        for age in ages {
            let light = |did| Light {
                did,
                since: now,
                passed: passing.then_some(now),
            };
            let changes = past.history.changes(age).iter();
            self.lights
                .extend(changes.map(|change| (change.file, light(change.did()))));
            if animated {
                let moves = past.history.moves(age).iter();
                self.travels
                    .extend(moves.map(|&(_, from, to)| (from, to, now)));
            }
        }
        let extra = self.travels.len().saturating_sub(TRAVELLERS);
        self.travels.drain(..extra);
    }

    /// What is lit, and how (for tests).
    pub fn lit(&self) -> Vec<(NodeId, Did)> {
        let mut lit: Vec<_> = (self.lights.iter())
            .map(|(&node, light)| (node, light.did))
            .collect();
        lit.sort();
        lit
    }

    /// Whether the next frame differs from this one.
    pub fn is_moving(&self, now: Instant) -> bool {
        let lights = &mut self.lights.values();
        self.motion.moving()
            || !self.travels.is_empty()
            || lights.any(|light| light.passed.is_some() || light.flickers(now))
    }

    /// Everything ends where it was going.
    pub fn stop(&mut self) {
        self.motion.reset();
        self.travels.clear();
        self.lights.retain(|_, light| light.passed.is_none());
    }

    /// The commit's own lights stay without a flicker.
    pub fn steady(&mut self) {
        self.stop();
        for light in self.lights.values_mut() {
            light.since = light.since.checked_sub(FLICKER).unwrap_or(light.since);
        }
    }

    /// Goes to the folder or the file `node`: the view fits its folder.
    pub fn go_to(&mut self, node: NodeId) {
        self.cursor = node;
        self.focus_on(match self.graph.node(node).kind {
            Kind::File => self.graph.node(node).parent.unwrap_or(Graph::ROOT),
            _ => node,
        });
    }

    fn focus_on(&mut self, focus: NodeId) {
        self.focus = focus;
        self.camera = None;
        self.weights = self.weights.refocused(&self.graph, focus);
    }

    /// Makes the picture for a map of `size` at `now`.
    pub fn draw(&mut self, size: (usize, usize), animated: bool, now: Instant) {
        self.travels
            .retain(|&(_, _, since)| now.saturating_duration_since(since) < TRAVEL);
        self.lights.retain(|_, light| light.strength(now) > 0.0);
        let Some(layout) = self.layout.clone() else {
            return;
        };
        let (width, height) = size;
        let whole = Camera::fit(&layout, Graph::ROOT, width, height);
        if self.size != size {
            self.size = size;
            self.camera = None;
        }
        let whole_seen = self.focus == Graph::ROOT;
        let rest = match self.camera {
            // the world has grown
            Some(camera)
                if whole_seen
                    && camera.center == whole.center
                    && camera.scale * GROWN < whole.scale
                    && self
                        .picture
                        .as_ref()
                        .is_some_and(|(drawn, _)| drawn.version != self.version) =>
            {
                whole
            }
            Some(camera) => camera,
            None => Camera::fit(&layout, self.focus, width, height),
        };
        self.camera = Some(rest);
        let frame = self
            .motion
            .frame(rest, animated, now, ATLAS, size, whole.scale);
        let (camera, held) = match frame {
            Some((camera, held)) => (camera, Some(held)),
            None => (rest, None),
        };
        let drawn = Drawn {
            at: self.moment.at(),
            version: self.version,
            focus: self.focus,
            camera,
            size,
            tree_lines: self.tree_lines,
            gliding: held.is_some(),
        };
        if self.picture.as_ref().is_some_and(|(old, _)| *old == drawn) {
            return;
        }
        let view = View {
            focus: self.focus,
            camera,
            width,
            height,
            tree_lines: self.tree_lines,
        };
        let world = World {
            graph: &self.graph,
            layout: &layout,
            facts: &Facts::default(),
            weights: &self.weights,
            public: &Public::default(),
        };
        let drawing = render(&world, &view, held);
        self.picture = Some((drawn, Picture::new(drawing, &self.moment, &layout, camera)));
    }

    fn drawing(&self) -> Option<&Drawing> {
        self.picture.as_ref().map(|(_, picture)| &picture.drawing)
    }

    /// The node of the cursor's card: its own, or its nearest folder's that has one.
    pub fn cursor(&self) -> NodeId {
        let Some(drawing) = self.drawing() else {
            return self.cursor;
        };
        let has_card = |&id: &NodeId| drawing.placement.card(id).is_some();
        let above = self.graph.ancestors(self.cursor).find(|id| has_card(id));
        Some(self.cursor)
            .filter(has_card)
            .or(above)
            .or_else(|| drawing.placement.cards.first().map(|card| card.id))
            .unwrap_or(Graph::ROOT)
    }

    pub fn node(&self, id: NodeId) -> &vortex_codex_layout::Node {
        self.graph.node(id)
    }

    /// What the card under the cursor is, and what the commit did to it.
    pub fn describe(&self) -> String {
        let cursor = self.cursor();
        let mut line = describe(&self.graph, &Facts::default(), cursor);
        let light = self.lights.get(&cursor).filter(|it| it.passed.is_none());
        line.push_str(match light.map(|light| light.did) {
            Some(Did::Added) => ", added",
            Some(Did::Changed) => ", changed",
            _ => "",
        });
        line
    }

    /// `h` `j` `k` `l`, and with `group`, `H` `J` `K` `L`: the cursor to the next card, or the
    /// next group's; the map follows it at its edge.
    pub fn move_cursor(&mut self, direction: Direction, group: bool) {
        let from = self.cursor();
        let (Some(drawing), Some(camera)) = (self.drawing(), self.camera) else {
            return;
        };
        let placement = &drawing.placement;
        let to = match group {
            true => next_group(&self.graph, placement, from, direction),
            false => nearest(placement, from, direction),
        };
        let Some(card) = to.and_then(|to| placement.card(to)) else {
            return;
        };
        // past an edge, back by what is past it, but never so far that its start is
        let past = |start: i32, end: i32, room: usize| match () {
            _ if start < 1 => start - 1,
            _ if end > room as i32 - 1 => (end - room as i32 + 1).min(start - 1),
            _ => 0,
        };
        let rect = card.rect;
        let dx = past(rect.x, rect.right(), self.size.0);
        let dy = past(rect.y, rect.bottom(), self.size.1);
        self.cursor = card.id;
        if (dx, dy) != (0, 0) {
            self.camera = Some(camera.panned(dx, dy));
        }
    }

    /// `+` `-`: closer, or farther, around the focus.
    pub fn zoom(&mut self, closer: bool) {
        let (Some(camera), Some(layout)) = (self.camera, &self.layout) else {
            return;
        };
        let farthest = Camera::fit(layout, Graph::ROOT, self.size.0, self.size.1).scale;
        let factor = if closer { 1.0 / STEP } else { STEP };
        let mut camera = camera.zoomed(factor, farthest);
        // around the cursor's card: with the whole repository in sight, the focus is all of it
        let center = if closer { self.cursor() } else { self.focus };
        if let Some(point) = layout.point(center) {
            camera.center = point;
        }
        self.camera = Some(camera);
    }

    /// `Enter`: the folder under the cursor fills the view, a file is given back.
    pub fn enter(&mut self) -> Option<NodeId> {
        let cursor = self.cursor();
        if self.graph.node(cursor).kind == Kind::File {
            return Some(cursor);
        }
        self.cursor = cursor;
        self.focus_on(cursor);
        None
    }

    /// `Esc`: the folder around the one that fills the view. Returns whether there is one.
    pub fn leave(&mut self) -> bool {
        let Some(parent) = self.graph.node(self.focus).parent else {
            return false;
        };
        self.cursor = self.focus;
        self.focus_on(parent);
        true
    }

    /// Draws the picture made last, and the lights at `now` over it.
    pub fn paint(
        &self,
        theme: &Theme,
        area: Rect,
        focused: bool,
        now: Instant,
        surface: &mut Surface,
    ) {
        let (Some((drawn, picture)), Some(layout)) = (&self.picture, &self.layout) else {
            return;
        };
        let palette = Palette::new(theme);
        let canvas = &picture.drawing.canvas;
        let (width, height) = (
            canvas.width.min(area.width as usize),
            canvas.height.min(area.height as usize),
        );
        // (without a character, the one there takes the style)
        let mut put = |x: i32, y: i32, ch: Option<char>, style: Style| {
            if (0..width as i32).contains(&x) && (0..height as i32).contains(&y) {
                let cell = &mut surface[(area.x + x as u16, area.y + y as u16)];
                if let Some(ch) = ch {
                    cell.set_char(ch);
                }
                cell.set_style(style);
            }
        };
        for y in 0..height {
            for x in 0..width {
                let cell = canvas.get(x, y);
                if cell.ch != ' ' {
                    let style = palette.of(theme, cell, self.tint);
                    put(x as i32, y as i32, Some(cell.ch), style);
                }
            }
        }
        for &(at, several) in &picture.dots {
            let (x, y) = (at % canvas.width, at / canvas.width);
            let dot = if several { ':' } else { '·' };
            put(x as i32, y as i32, Some(dot), palette.dim);
        }
        if focused {
            if let Some(card) = picture.drawing.placement.card(self.cursor()) {
                let cursor = theme.codex_cursor();
                let rect = card.rect;
                for y in rect.y..rect.bottom() {
                    for x in rect.x..rect.right() {
                        if let Some(at) = canvas_at(canvas, x, y) {
                            let cell = canvas.cells[at];
                            put(x, y, None, palette.of(theme, cell, self.tint).patch(cursor));
                        }
                    }
                }
            }
        }

        let cell_of = |node: NodeId| {
            let point = layout.point(node)?;
            Some(drawn.camera.cell(point, canvas.width, canvas.height))
        };
        // the additions last: where two lights share a cell, they are what is there now
        let mut lights: Vec<_> = (self.lights.iter())
            .filter(|(_, light)| !light.is_dark(now))
            .map(|(&node, light)| (std::cmp::Reverse(light.did), node, light))
            .collect();
        lights.sort_unstable_by_key(|&(did, node, _)| (did, node));
        let holding = lights.iter().filter(|(_, _, light)| light.passed.is_none());
        let named = holding.count() <= NAMED;
        let mut names = Vec::new();
        let mut taken = HashSet::new();
        for (_, node, light) in lights {
            let strength = light.strength(now);
            let style = palette.lit(light.did, strength);
            // (past half of its going out, a file that stays is a dot again, still in colour)
            let sign = (light.did == Did::Deleted || strength > 0.5).then_some(sign(light.did));
            if let Some(card) = picture.drawing.placement.card(node) {
                let rect = card.rect;
                for y in rect.y..rect.bottom() {
                    for x in rect.x..rect.right() {
                        let Some(at) = canvas_at(canvas, x, y) else {
                            continue;
                        };
                        let cell = canvas.cells[at];
                        if cell.ch != ' ' && cell.class != Class::Text {
                            put(x, y, None, style);
                        }
                    }
                }
                let inside = i32::from(card.form == Form::Box);
                put(rect.x + inside, rect.y, sign, style);
                continue;
            }
            let Some((x, y)) = cell_of(node) else {
                continue;
            };
            let Some(at) = canvas_at(canvas, x, y) else {
                continue;
            };
            if let Some(card) = picture.card(at) {
                // in a folder drawn as one card: on its lower edge, or as the mark of its line
                let rect = card.rect;
                match card.form {
                    Form::Box => {
                        let x = x.clamp(rect.x + 1, rect.right() - 2);
                        put(x, rect.bottom() - 1, sign, style);
                    }
                    _ => put(rect.x.max(0), rect.y, sign, style),
                }
                continue;
            }
            put(x, y, sign, style);
            taken.insert((x, y));
            if named && light.passed.is_none() {
                names.push((x, y, node, style));
            }
        }
        // the names after all the signs: none is over a sign, a card or another name
        for (x, y, node, style) in names {
            let name = &self.graph.node(node).name;
            let free = |x: i32| {
                canvas_at(canvas, x, y).is_some_and(|at| picture.cards[at] == 0)
                    && !taken.contains(&(x, y))
            };
            let len = name.chars().count() as i32;
            let from = match () {
                _ if (x + 1..=x + 2 + len).all(free) => x + 2,
                _ if (x - 2 - len..x).all(free) => x - 1 - len,
                _ => continue,
            };
            for (x, ch) in (from..).zip(name.chars()) {
                put(x, y, Some(ch), style);
                taken.insert((x, y));
            }
        }
        for &(from, to, since) in &self.travels {
            let (Some(from), Some(to)) = (cell_of(from), cell_of(to)) else {
                continue;
            };
            let gone = now.saturating_duration_since(since).as_secs_f64() / TRAVEL.as_secs_f64();
            let gone = glide::ease(gone.min(1.0));
            let between = |a: i32, b: i32| a + (f64::from(b - a) * gone).round() as i32;
            let (x, y) = (between(from.0, to.0), between(from.1, to.1));
            put(x, y, Some('■'), palette.lit(Did::Changed, 1.0));
        }
    }
}

fn canvas_at(canvas: &vortex_codex_layout::Canvas, x: i32, y: i32) -> Option<usize> {
    let inside = (0..canvas.width as i32).contains(&x) && (0..canvas.height as i32).contains(&y);
    inside.then(|| y as usize * canvas.width + x as usize)
}

impl Picture {
    fn new(drawing: Drawing, moment: &Moment, layout: &Layout, camera: Camera) -> Self {
        let canvas = &drawing.canvas;
        let mut cards = vec![0u16; canvas.cells.len()];
        for (number, card) in (1..u16::MAX).zip(&drawing.placement.cards) {
            for y in card.rect.y..card.rect.bottom() {
                for x in card.rect.x..card.rect.right() {
                    if let Some(at) = canvas_at(canvas, x, y) {
                        cards[at] = number;
                    }
                }
            }
        }
        let mut files = vec![0u8; canvas.cells.len()];
        for node in moment.files() {
            let Some(point) = layout.point(node) else {
                continue;
            };
            let (x, y) = camera.cell(point, canvas.width, canvas.height);
            if let Some(at) = canvas_at(canvas, x, y).filter(|&at| cards[at] == 0) {
                files[at] = files[at].saturating_add(1);
            }
        }
        let dots = (files.iter().enumerate())
            .filter(|(_, &files)| files > 0)
            .map(|(at, &files)| (at, files > 1))
            .collect();
        Self {
            drawing,
            cards,
            dots,
        }
    }

    fn card(&self, at: usize) -> Option<&vortex_codex_layout::Card> {
        let number = usize::from(self.cards[at]).checked_sub(1)?;
        self.drawing.placement.cards.get(number)
    }
}

/// The map's styles: everything quiet but the lights.
struct Palette {
    text: Style,
    dim: Style,
    tree: Style,
    focus: Style,
    background: Option<vortex_view::graphics::Color>,
    lights: [Style; 3],
}

impl Palette {
    fn new(theme: &Theme) -> Self {
        Self {
            text: theme.get("ui.text"),
            dim: theme.get("ui.text.inactive"),
            tree: theme.get("ui.virtual.indent-guide"),
            focus: theme.get("markup.heading"),
            background: theme.get("ui.background").bg,
            lights: ["added", "changed", "deleted"].map(|change| theme.codex_archive(change)),
        }
    }

    fn of(&self, theme: &Theme, cell: Cell, tint: bool) -> Style {
        let tint = (tint && cell.group > 0).then(|| theme.codex_tint(cell.group as usize - 1));
        match cell.class {
            Class::Title | Class::Block => tint.unwrap_or(self.text),
            Class::FocusBorder | Class::FocusTitle => self.focus,
            Class::Tree => self.tree,
            Class::Text => self.dim,
            _ => tint.unwrap_or(self.dim),
        }
    }

    /// A light of `strength`: it goes out towards the background when the file is gone, and
    /// towards the quiet colour of the others when it stays.
    fn lit(&self, did: Did, strength: f64) -> Style {
        let light = self.lights[did as usize].add_modifier(Modifier::BOLD);
        if strength >= 1.0 {
            return light;
        }
        let rest = match did {
            Did::Deleted => self.background,
            _ => self.dim.fg,
        };
        match blend(rest, light.fg, strength as f32) {
            Some(color) => Style::default().fg(color),
            // (colours that don't mix)
            None if strength > 0.5 => light,
            None => self.dim,
        }
    }
}
