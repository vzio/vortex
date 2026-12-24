//! One level of a graph in layers: where its boxes, labels and lines go.
//!
//! It knows no direction and no characters. A box has a size **across** the flow and one **along**
//! it; the first layer is at 0 along, and every link goes from a layer to a later one (the caller
//! turned the others round). The steps are Sugiyama's:
//!
//! 1. ranks: the longest path, then sources drawn near what they point at;
//! 2. a label takes a place in a layer of its own between two ranks, and a link that passes a
//!    layer takes one there: so nothing is ever drawn over a box or a label;
//! 3. the order in the layers, with few crossings, starting from the order of the source;
//! 4. ports: links of one kind that leave one box fork from one port, and those that enter one
//!    box join in one; every other link has a port of its own;
//! 5. places across: each layer as near as it can be to its neighbours' ports, exactly
//!    (`fit`), so that lines are straight where they can be;
//! 6. the [`channel`](super::channel)s between the layers, where lines turn.

use std::collections::BTreeMap;

use super::channel::{self, Net};
use crate::Error;

/// Where a unit's layer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Place {
    #[default]
    Any,
    /// Before all others: a line comes in here.
    First,
    /// After all others.
    Last,
}

/// A box, or a point on the frame of the level where a line goes on.
#[derive(Debug, Clone, Default)]
pub struct Unit {
    pub across: i32,
    pub along: i32,
    /// Where its box begins and ends along the flow (it may have notes beside it).
    pub body: (i32, i32),
    /// Where across lines may leave: at the side the flow enters, and at the other.
    pub ports: [(i32, i32); 2],
    pub place: Place,
    /// Where a point should be among the others of its layer.
    pub hint: Option<i32>,
}

/// The room of a line's tip.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Room {
    pub along: i32,
    /// It takes a cell on each side of the line too.
    pub wide: bool,
}

/// A line from a unit to one in a later layer.
#[derive(Debug, Clone, Default)]
pub struct Link {
    pub from: usize,
    pub to: usize,
    /// Where it leaves or enters a unit that says so, across.
    pub from_port: Option<i32>,
    pub to_port: Option<i32>,
    /// The fewest ranks it spans.
    pub span: usize,
    /// The size of its label: across, along.
    pub label: Option<(i32, i32)>,
    /// The label is near `to`.
    pub label_low: bool,
    pub from_tip: Room,
    pub to_tip: Room,
    /// Links with the same key at a unit may share a port there.
    pub from_key: u32,
    pub to_key: u32,
    /// It goes back, against the flow: it bends rather than those that go on.
    pub back: bool,
}

/// The blanks between things.
#[derive(Debug, Clone, Copy)]
pub struct Gaps {
    /// Across, between two boxes; a box and a line; two labels or a label and something else;
    /// two lines.
    pub boxes: i32,
    pub beside: i32,
    pub labels: i32,
    pub lines: i32,
    /// Across, from a port to the next on a box.
    pub port: i32,
    /// Along, from one track of a channel to the next.
    pub track: i32,
    /// Along, of line before the first track and after the last.
    pub head: i32,
    pub tail: i32,
    /// Along, the shortest line between two boxes.
    pub straight: i32,
}

/// A straight piece of a line, from cell to cell (across, along).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Piece {
    pub net: u32,
    pub link: usize,
    pub from: (i32, i32),
    pub to: (i32, i32),
}

/// Where a link's ends and its label are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ends {
    /// The first cell outside the unit it leaves, and the last before the one it enters.
    pub from: (i32, i32),
    pub to: (i32, i32),
    pub label: Option<(i32, i32)>,
}

/// The level, laid out.
#[derive(Debug, Clone, Default)]
pub struct Placed {
    pub across: i32,
    pub along: i32,
    /// Where each unit is, and how much wider it became for its ports.
    pub units: Vec<((i32, i32), i32)>,
    pub links: Vec<Ends>,
    pub pieces: Vec<Piece>,
    /// The half lines at the ends of pieces: a cell, whether it goes on along the flow, the net
    /// and the link.
    pub stubs: Vec<((i32, i32), bool, u32, usize)>,
    pub nets: u32,
    /// How many lines cross, by the order in the layers.
    pub crossings: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    Unit(usize),
    Pass(usize),
    Label(usize),
}

#[derive(Debug, Clone)]
struct Vertex {
    what: What,
    layer: usize,
    across: i32,
    grown: i32,
    /// Its neighbours in the layers before and after, by the index of the segment.
    above: Vec<usize>,
    below: Vec<usize>,
}

/// A link's piece from a layer to the next.
#[derive(Debug, Clone, Copy)]
struct Segment {
    link: usize,
    top: usize,
    bottom: usize,
    /// The ports at its ends.
    ports: [usize; 2],
}

/// A port: on a vertex, how far across.
#[derive(Debug, Clone, Copy)]
struct Port {
    vertex: usize,
    offset: i32,
    /// The offsets it may be moved to.
    range: (i32, i32),
    shared: bool,
}

/// More places than this in layers, and the diagram is given up.
const LARGEST: usize = 5_000;

struct Level<'a> {
    units: &'a [Unit],
    links: &'a [Link],
    gaps: &'a Gaps,
    vertices: Vec<Vertex>,
    layers: Vec<Vec<usize>>,
    /// The index of a vertex in its layer.
    index: Vec<usize>,
    segments: Vec<Segment>,
    /// The segments between a layer and the next.
    channels: Vec<Vec<usize>>,
    ports: Vec<Port>,
    /// Where each vertex is across.
    x: Vec<i32>,
}

pub fn lay_out(units: &[Unit], links: &[Link], gaps: &Gaps) -> Result<Placed, Error> {
    let ranks = ranks(units, links);
    let mut level = Level::new(units, links, gaps, &ranks)?;
    level.order();
    level.assign_ports();
    level.place_across();
    level.straighten();
    Ok(level.finish())
}

/// The rank of each unit.
fn ranks(units: &[Unit], links: &[Link]) -> Vec<usize> {
    let n = units.len();
    let mut outs = vec![Vec::new(); n];
    let mut ins = vec![Vec::new(); n];
    for link in links {
        outs[link.from].push((link.to, link.span.max(1)));
        ins[link.to].push((link.from, link.span.max(1)));
    }
    let mut waiting: Vec<usize> = ins.iter().map(Vec::len).collect();
    let mut queue: Vec<usize> = (0..n).filter(|&u| waiting[u] == 0).collect();
    let base = usize::from(units.iter().any(|unit| unit.place == Place::First));
    let mut rank: Vec<usize> = units
        .iter()
        .map(|unit| if unit.place == Place::First { 0 } else { base })
        .collect();
    let mut at = 0;
    while at < queue.len() {
        let unit = queue[at];
        at += 1;
        for &(to, span) in &outs[unit] {
            rank[to] = rank[to].max(rank[unit] + span);
            waiting[to] -= 1;
            if waiting[to] == 0 {
                queue.push(to);
            }
        }
    }
    debug_assert_eq!(queue.len(), n, "the links have no cycle");
    let last = units
        .iter()
        .zip(&rank)
        .filter(|(unit, _)| unit.place != Place::Last)
        .map(|(_, &rank)| rank)
        .max()
        .unwrap_or(0);
    for (unit, rank) in units.iter().zip(&mut rank) {
        if unit.place == Place::Last {
            *rank = last + 1;
        }
    }
    // what mostly points at others moves near them
    for &unit in queue.iter().rev() {
        if units[unit].place == Place::Any && outs[unit].len() > ins[unit].len() {
            let near = outs[unit].iter().map(|&(to, span)| rank[to] - span).min();
            rank[unit] = near.unwrap_or(rank[unit]).max(rank[unit]);
        }
    }
    let first = rank.iter().copied().min().unwrap_or(0);
    rank.iter_mut().for_each(|rank| *rank -= first);
    rank
}

impl<'a> Level<'a> {
    fn new(
        units: &'a [Unit],
        links: &'a [Link],
        gaps: &'a Gaps,
        ranks: &[usize],
    ) -> Result<Self, Error> {
        let count = ranks.iter().max().map_or(0, |max| max + 1);
        let label_rank = |link: &Link| match link.label_low {
            true => ranks[link.to] - 1,
            false => ranks[link.from],
        };
        let mut labels = vec![false; count];
        for link in links.iter().filter(|link| link.label.is_some()) {
            labels[label_rank(link)] = true;
        }
        let mut layer_of = Vec::with_capacity(count);
        let mut layers = 0;
        for &label in &labels {
            layer_of.push(layers);
            layers += 1 + usize::from(label);
        }
        let mut level = Self {
            units,
            links,
            gaps,
            vertices: units
                .iter()
                .enumerate()
                .map(|(at, unit)| Vertex {
                    what: What::Unit(at),
                    layer: layer_of[ranks[at]],
                    across: unit.across,
                    grown: 0,
                    above: Vec::new(),
                    below: Vec::new(),
                })
                .collect(),
            layers: vec![Vec::new(); layers],
            index: Vec::new(),
            segments: Vec::new(),
            channels: vec![Vec::new(); layers],
            ports: Vec::new(),
            x: Vec::new(),
        };
        for (at, link) in links.iter().enumerate() {
            let label = link
                .label
                .map(|size| (layer_of[label_rank(link)] + 1, size));
            let mut top = link.from;
            for layer in level.vertices[link.from].layer + 1..=level.vertices[link.to].layer {
                let bottom = if layer == level.vertices[link.to].layer {
                    link.to
                } else {
                    let (what, across) = match label {
                        Some((at_layer, (across, _))) if at_layer == layer => {
                            (What::Label(at), across)
                        }
                        _ => (What::Pass(at), 1),
                    };
                    level.vertices.push(Vertex {
                        what,
                        layer,
                        across,
                        grown: 0,
                        above: Vec::new(),
                        below: Vec::new(),
                    });
                    level.vertices.len() - 1
                };
                let segment = level.segments.len();
                level.segments.push(Segment {
                    link: at,
                    top,
                    bottom,
                    ports: [usize::MAX; 2],
                });
                level.channels[layer - 1].push(segment);
                level.vertices[top].below.push(segment);
                level.vertices[bottom].above.push(segment);
                top = bottom;
            }
            if level.vertices.len() > LARGEST {
                return Err(Error::whole("the diagram has too many long lines to draw"));
            }
        }
        Ok(level)
    }

    // The order in the layers

    fn order(&mut self) {
        // depth first, in the order of the source
        let mut seen = vec![false; self.vertices.len()];
        let mut stack = Vec::new();
        let mut roots: Vec<usize> = (0..self.units.len()).collect();
        roots.sort_by_key(|&unit| {
            let first = self.units[unit].place == Place::First;
            (
                !first,
                !self.vertices[unit].above.is_empty(),
                if first { self.units[unit].hint } else { None },
            )
        });
        for root in roots {
            stack.push(root);
            while let Some(vertex) = stack.pop() {
                if std::mem::replace(&mut seen[vertex], true) {
                    continue;
                }
                self.layers[self.vertices[vertex].layer].push(vertex);
                for &segment in self.vertices[vertex].below.iter().rev() {
                    stack.push(self.segments[segment].bottom);
                }
            }
        }
        let units = self.units;
        let hinted = |layer: &[usize]| {
            layer
                .iter()
                .all(|&vertex| units.get(vertex).is_some_and(|unit| unit.hint.is_some()))
        };
        for layer in &mut self.layers {
            if hinted(layer) {
                layer.sort_by_key(|&vertex| units[vertex].hint);
            }
        }
        let fixed: Vec<bool> = self.layers.iter().map(|layer| hinted(layer)).collect();
        self.index = vec![0; self.vertices.len()];
        (0..self.layers.len()).for_each(|layer| self.reindex(layer));

        let mut best = self.layers.clone();
        let mut fewest = self.crossings();
        let size = self.segments.len();
        let sweeps = match size {
            0..=300 => 16,
            301..=1500 => 8,
            _ => 4,
        };
        let mut idle = 0;
        for sweep in 0..sweeps {
            if fewest == 0 || idle >= 4 {
                break;
            }
            let down = sweep % 2 == 0;
            let count = self.layers.len();
            for step in 1..count {
                let layer = if down { step } else { count - 1 - step };
                if !fixed[layer] {
                    self.sort_layer(layer, down);
                }
            }
            if size <= 600 {
                self.swap_neighbours(&fixed);
            }
            let crossings = self.crossings();
            if crossings < fewest {
                fewest = crossings;
                best = self.layers.clone();
                idle = 0;
            } else {
                idle += 1;
            }
        }
        self.layers = best;
        (0..self.layers.len()).for_each(|layer| self.reindex(layer));
    }

    fn reindex(&mut self, layer: usize) {
        for (at, &vertex) in self.layers[layer].iter().enumerate() {
            self.index[vertex] = at;
        }
    }

    /// Where a segment's end is in the order of its layer, by thousandths of a vertex.
    fn key(&self, segment: usize, top: bool) -> i64 {
        let segment = &self.segments[segment];
        let link = &self.links[segment.link];
        let (vertex, port) = if top {
            let port = link.from_port.filter(|_| segment.top == link.from);
            (segment.top, port)
        } else {
            let port = link.to_port.filter(|_| segment.bottom == link.to);
            (segment.bottom, port)
        };
        let part = match port {
            Some(port) => 1000 * i64::from(port) / i64::from(self.vertices[vertex].across.max(1)),
            None => 500,
        };
        self.index[vertex] as i64 * 1000 + part
    }

    fn sort_layer(&mut self, layer: usize, down: bool) {
        let mut keyed: Vec<(usize, i64, usize)> = Vec::new();
        let mut places = Vec::new();
        for (at, &vertex) in self.layers[layer].iter().enumerate() {
            let near = if down {
                &self.vertices[vertex].above
            } else {
                &self.vertices[vertex].below
            };
            if near.is_empty() {
                continue;
            }
            let sum: i64 = near.iter().map(|&segment| self.key(segment, down)).sum();
            keyed.push((vertex, sum * 16 / near.len() as i64, at));
            places.push(at);
        }
        keyed.sort_by_key(|&(_, key, at)| (key, at));
        for (place, (vertex, ..)) in places.into_iter().zip(keyed) {
            self.layers[layer][place] = vertex;
        }
        self.reindex(layer);
    }

    /// Swaps neighbours wherever that takes crossings away.
    fn swap_neighbours(&mut self, fixed: &[bool]) {
        for _ in 0..4 {
            let mut changed = false;
            for (layer, &fixed) in fixed.iter().enumerate() {
                if fixed {
                    continue;
                }
                for at in 1..self.layers[layer].len() {
                    let (left, right) = (self.layers[layer][at - 1], self.layers[layer][at]);
                    let mut gain = 0i64;
                    for above in [true, false] {
                        let keys = |vertex: usize| -> Vec<i64> {
                            let near = if above {
                                &self.vertices[vertex].above
                            } else {
                                &self.vertices[vertex].below
                            };
                            near.iter()
                                .map(|&segment| self.key(segment, above))
                                .collect()
                        };
                        let (left, right) = (keys(left), keys(right));
                        for l in &left {
                            for r in &right {
                                gain += i64::from(l > r) - i64::from(l < r);
                            }
                        }
                    }
                    if gain > 0 {
                        self.layers[layer].swap(at - 1, at);
                        self.index[left] = at;
                        self.index[right] = at - 1;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }

    fn crossings(&self) -> usize {
        let mut count = 0;
        for channel in &self.channels {
            let mut pairs: Vec<(i64, i64)> = channel
                .iter()
                .map(|&segment| (self.key(segment, true), self.key(segment, false)))
                .collect();
            pairs.sort_unstable();
            count += inversions(&mut pairs.iter().map(|&(_, bottom)| bottom).collect::<Vec<_>>());
        }
        count
    }

    // Ports

    fn assign_ports(&mut self) {
        // which segments share a port: a fork at the top or a join at the bottom, never both
        #[derive(PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
        enum Star {
            Alone(usize),
            At(usize, u32),
        }
        for layer in 0..self.channels.len() {
            let mut forks: BTreeMap<(usize, u32), usize> = BTreeMap::new();
            let mut joins = forks.clone();
            let fork = |segment: &Segment| {
                let link = &self.links[segment.link];
                (segment.top == link.from && link.from_port.is_none())
                    .then_some((segment.top, link.from_key))
            };
            let join = |segment: &Segment| {
                let link = &self.links[segment.link];
                (segment.bottom == link.to && link.to_port.is_none())
                    .then_some((segment.bottom, link.to_key))
            };
            for &at in &self.channels[layer] {
                let segment = &self.segments[at];
                if let Some(key) = fork(segment) {
                    *forks.entry(key).or_default() += 1;
                }
                if let Some(key) = join(segment) {
                    *joins.entry(key).or_default() += 1;
                }
            }
            // a segment's star at each of its ends
            let stars: Vec<[Star; 2]> = self.channels[layer]
                .iter()
                .map(|&at| {
                    let segment = &self.segments[at];
                    let size = |stars: &BTreeMap<(usize, u32), usize>,
                                key: Option<(usize, u32)>| {
                        key.map_or(0, |key| stars[&key])
                    };
                    let (forked, joined) = (fork(segment), join(segment));
                    let (many, into) = (size(&forks, forked), size(&joins, joined));
                    let alone = Star::Alone(at);
                    match (forked, joined) {
                        (_, Some((vertex, key))) if into >= 2 && into > many => {
                            [alone, Star::At(vertex, key)]
                        }
                        (Some((vertex, key)), _) if many >= 2 => [Star::At(vertex, key), alone],
                        _ => [alone, alone],
                    }
                })
                .collect();
            for (side, top) in [(0, true), (1, false)] {
                // the segments at each port, in the order of what they lead to
                let mut found: BTreeMap<(usize, Star), Vec<usize>> = BTreeMap::new();
                for (&at, star) in self.channels[layer].iter().zip(&stars) {
                    let segment = &self.segments[at];
                    let vertex = if top { segment.top } else { segment.bottom };
                    found.entry((vertex, star[side])).or_default().push(at);
                }
                let mut by_vertex: BTreeMap<usize, Vec<(i64, Vec<usize>)>> = BTreeMap::new();
                for ((vertex, _), segments) in found {
                    let sum: i64 = segments.iter().map(|&at| self.key(at, !top)).sum();
                    by_vertex
                        .entry(vertex)
                        .or_default()
                        .push((sum / segments.len() as i64, segments));
                }
                for (vertex, mut ports) in by_vertex {
                    ports.sort();
                    self.spread_ports(vertex, side, &ports);
                }
            }
        }
    }

    /// Puts the ports of one side of a vertex on it, and widens it when they need it.
    fn spread_ports(&mut self, vertex: usize, side: usize, found: &[(i64, Vec<usize>)]) {
        let unit = match self.vertices[vertex].what {
            What::Unit(unit) => &self.units[unit],
            _ => {
                // the middle of a line or a label
                let offset = (self.vertices[vertex].across - 1) / 2;
                self.add_port(vertex, side, offset, (offset, offset + 1), &found[0].1);
                return;
            }
        };
        let (links, all) = (self.links, self.segments.clone());
        let fixed = |segments: &[usize]| {
            let link = &links[all[segments[0]].link];
            if side == 0 {
                link.from_port
            } else {
                link.to_port
            }
        };
        let taken: Vec<i32> = found.iter().filter_map(|(_, port)| fixed(port)).collect();
        let wide = found.iter().any(|(_, port)| {
            let link = &self.links[self.segments[port[0]].link];
            if side == 0 {
                link.from_tip.wide
            } else {
                link.to_tip.wide
            }
        });
        let pitch = if wide { 4 } else { self.gaps.port };
        let (start, end) = unit.ports[1 - side];
        let free = (found.len() - taken.len()) as i32;
        let edge = i32::from(wide);
        let need = (free - 1).max(0) * pitch + 1 + 2 * edge;
        let grown = if free > 0 {
            (need - (end - start)).max(0)
        } else {
            0
        };
        self.vertices[vertex].grown = self.vertices[vertex].grown.max(grown);
        let end = end.max(start + need);
        let room = end - start - 2 * edge;
        let mut nth = 0;
        let mut used: Vec<i32> = taken.clone();
        let mut widest = 0;
        for (_, segments) in found {
            if let Some(offset) = fixed(segments) {
                self.add_port(vertex, side, offset, (offset, offset + 1), segments);
                continue;
            }
            // evenly, from the middle
            let mut offset = start + edge + (2 * nth + 1) * room / (2 * free);
            if free > 1 {
                offset = offset.max(start + edge + nth * pitch);
                offset = offset.min(end - 1 - edge - (free - 1 - nth) * pitch);
            } else {
                offset = start + (end - start - 1) / 2;
            }
            nth += 1;
            if !taken.is_empty() {
                let clear = |at: i32| used.iter().all(|&other| (other - at).abs() >= pitch.max(2));
                offset = (0..end.max(1))
                    .flat_map(|step| [offset - step, offset + step])
                    .find(|&at| at >= start && at < end && clear(at))
                    .unwrap_or_else(|| used.iter().max().copied().unwrap_or(0).max(end - 1) + 2);
                widest = widest.max(offset + 2 - unit.across);
            }
            used.push(offset);
            self.add_port(vertex, side, offset, (start, end), segments);
        }
        self.vertices[vertex].grown = self.vertices[vertex].grown.max(widest);
    }

    fn add_port(
        &mut self,
        vertex: usize,
        side: usize,
        offset: i32,
        range: (i32, i32),
        segments: &[usize],
    ) {
        for &segment in segments {
            self.segments[segment].ports[side] = self.ports.len();
        }
        self.ports.push(Port {
            vertex,
            offset,
            range,
            shared: segments.len() > 1,
        });
    }

    // Places across

    fn wide(&self, vertex: usize) -> i32 {
        self.vertices[vertex].across + self.vertices[vertex].grown
    }

    /// The blanks between two neighbours in a layer.
    fn between(&self, left: usize, right: usize) -> i32 {
        let gaps = self.gaps;
        let is_line = |what: What| match what {
            What::Pass(_) => true,
            What::Unit(unit) => self.units[unit].place != Place::Any,
            What::Label(_) => false,
        };
        let (left, right) = (self.vertices[left].what, self.vertices[right].what);
        if matches!(left, What::Label(_)) || matches!(right, What::Label(_)) {
            gaps.labels
        } else {
            match (is_line(left), is_line(right)) {
                (true, true) => gaps.lines,
                (false, false) => gaps.boxes,
                _ => gaps.beside,
            }
        }
    }

    fn place_across(&mut self) {
        self.x = vec![0; self.vertices.len()];
        let mut widths = Vec::new();
        for layer in &self.layers {
            let mut at = 0;
            let mut previous = None;
            for &vertex in layer {
                if let Some(previous) = previous {
                    at += self.between(previous, vertex);
                }
                self.x[vertex] = at;
                at += self.wide(vertex);
                previous = Some(vertex);
            }
            widths.push(at);
        }
        let widest = widths.iter().copied().max().unwrap_or(0);
        for (layer, width) in self.layers.iter().zip(widths) {
            for &vertex in layer {
                self.x[vertex] += (widest - width) / 2;
            }
        }
        let count = self.layers.len();
        let rounds: &[(bool, bool)] = &[
            (true, false),
            (false, true),
            (true, false),
            (false, true),
            (true, true),
            (true, true),
            (true, true),
        ];
        for (round, &(above, below)) in rounds.iter().enumerate() {
            for step in 0..count {
                let up = !above || (below && round % 2 == 1);
                let layer = if up { count - 1 - step } else { step };
                self.fit_layer(layer, above, below);
            }
        }
    }

    fn fit_layer(&mut self, layer: usize, above: bool, below: bool) {
        let vertices = &self.layers[layer];
        let mut offsets = Vec::with_capacity(vertices.len());
        let mut wishes = Vec::with_capacity(vertices.len());
        let mut at = 0;
        for (nth, &vertex) in vertices.iter().enumerate() {
            if nth > 0 {
                at += self.wide(vertices[nth - 1]) + self.between(vertices[nth - 1], vertex);
            }
            offsets.push(at);
            let mut wish: Vec<(i32, i32)> = Vec::new();
            let data = &self.vertices[vertex];
            // between one before and one after, a tie goes to the one before: halfway would be
            // a stair
            let chained = data.above.len() == 1 && data.below.len() == 1;
            let mut near = |segments: &[usize], own: usize| {
                for &segment in segments {
                    let segment = &self.segments[segment];
                    let other = self.ports[segment.ports[1 - own]];
                    let mine = self.ports[segment.ports[own]].offset;
                    let lines = [segment.top, segment.bottom]
                        .into_iter()
                        .filter(|&end| !matches!(self.vertices[end].what, What::Unit(_)))
                        .count();
                    let weight = if self.links[segment.link].back {
                        [1, 1, 16][lines]
                    } else {
                        [2, 4, 16][lines] + i32::from(chained && own == 1)
                    };
                    wish.push((self.x[other.vertex] + other.offset - mine - at, weight));
                }
            };
            if above {
                near(&data.above, 1);
            }
            if below {
                near(&data.below, 0);
            }
            if wish.is_empty() {
                wish.push((self.x[vertex] - at, 1));
            }
            wishes.push(wish);
        }
        let fitted = fit(wishes);
        for ((&vertex, offset), at) in self.layers[layer].iter().zip(offsets).zip(fitted) {
            self.x[vertex] = at + offset;
        }
    }

    /// Moves ports along their boxes where that makes a line straight.
    fn straighten(&mut self) {
        let mut beside: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
        for segment in &self.segments {
            for side in 0..2 {
                let ports = beside
                    .entry((self.ports[segment.ports[side]].vertex, side))
                    .or_default();
                if !ports.contains(&segment.ports[side]) {
                    ports.push(segment.ports[side]);
                }
            }
        }
        for at in 0..self.segments.len() {
            let ports = self.segments[at].ports;
            let place = |port: usize| self.x[self.ports[port].vertex] + self.ports[port].offset;
            if place(ports[0]) == place(ports[1]) {
                continue;
            }
            let link = &self.links[self.segments[at].link];
            let wide = [link.from_tip.wide, link.to_tip.wide];
            let range = |side: usize| {
                let port = &self.ports[ports[side]];
                let x = self.x[port.vertex];
                if port.shared {
                    return (x + port.offset, x + port.offset + 1);
                }
                let edge = i32::from(wide[side] && port.range.1 - port.range.0 > 1);
                let gap = if wide[side] { 4 } else { self.gaps.port.max(1) };
                let (mut start, mut end) = (port.range.0 + edge, port.range.1 - edge);
                for &other in &beside[&(port.vertex, side)] {
                    let other = self.ports[other].offset;
                    if other < port.offset {
                        start = start.max(other + gap);
                    } else if other > port.offset {
                        end = end.min(other - gap + 1);
                    }
                }
                if start >= end {
                    return (x + port.offset, x + port.offset + 1);
                }
                (x + start, x + end)
            };
            let ((a0, a1), (b0, b1)) = (range(0), range(1));
            let (start, end) = (a0.max(b0), a1.min(b1));
            if start < end {
                let to = ((place(ports[0]) + place(ports[1])) / 2).clamp(start, end - 1);
                for port in ports {
                    self.ports[port].offset = to - self.x[self.ports[port].vertex];
                }
            }
        }
    }

    // The channels

    fn finish(self) -> Placed {
        let mut placed = Placed {
            links: vec![Ends::default(); self.links.len()],
            units: vec![((0, 0), 0); self.units.len()],
            crossings: self.crossings(),
            ..Placed::default()
        };
        let depth = |vertex: usize| match self.vertices[vertex].what {
            What::Unit(unit) => self.units[unit].along,
            What::Pass(_) => 0,
            What::Label(link) => self.links[link].label.map_or(0, |(_, along)| along),
        };
        let body = |vertex: usize| match self.vertices[vertex].what {
            What::Unit(unit) => self.units[unit].body,
            _ => (0, i32::MAX),
        };
        let is_unit = |vertex: usize| matches!(self.vertices[vertex].what, What::Unit(unit) if self.units[unit].place == Place::Any);
        let mut y = 0;
        for (at, layer) in self.layers.iter().enumerate() {
            let height = layer.iter().map(|&vertex| depth(vertex)).max().unwrap_or(0);
            for &vertex in layer {
                match self.vertices[vertex].what {
                    What::Unit(unit) => {
                        placed.units[unit] = ((self.x[vertex], y), self.vertices[vertex].grown);
                    }
                    What::Pass(link) if height > 0 => {
                        let net = placed.nets + 1;
                        placed.nets = net;
                        let x = self.x[vertex];
                        placed.pieces.push(Piece {
                            net,
                            link,
                            from: (x, y),
                            to: (x, y + height - 1),
                        });
                        placed.stubs.push(((x, y), false, net, link));
                        placed.stubs.push(((x, y + height - 1), true, net, link));
                    }
                    What::Pass(_) => {}
                    What::Label(link) => {
                        // in the middle of its layer: a line leads to it and on
                        let own = depth(vertex);
                        placed.links[link].label = Some((self.x[vertex], y + (height - own) / 2));
                    }
                }
            }
            let below = y + height;
            let segments = &self.channels[at];
            if segments.is_empty() {
                y = below;
                continue;
            }
            // the nets of the channel
            let place = |port: usize| self.x[self.ports[port].vertex] + self.ports[port].offset;
            let mut nets: Vec<Net> = Vec::new();
            let mut by_port: BTreeMap<(bool, usize), usize> = BTreeMap::new();
            let mut net_of = Vec::with_capacity(segments.len());
            for &segment in segments {
                let ports = self.segments[segment].ports;
                let shared = (0..2).find(|&side| self.ports[ports[side]].shared);
                let net = match shared {
                    Some(side) => *by_port.entry((side == 0, ports[side])).or_insert_with(|| {
                        nets.push(Net::default());
                        nets.len() - 1
                    }),
                    None => {
                        nets.push(Net::default());
                        nets.len() - 1
                    }
                };
                let Net { tops, bottoms, .. } = &mut nets[net];
                for (pins, port) in [tops, bottoms].into_iter().zip(ports) {
                    if !pins.contains(&place(port)) {
                        pins.push(place(port));
                    }
                }
                net_of.push(net);
            }
            let tracks = channel::route(&mut nets);
            let gaps = self.gaps;
            let mut head = 0;
            let mut tail = 0;
            let mut straight = 1;
            for &at in segments {
                let segment = &self.segments[at];
                let link = &self.links[segment.link];
                if is_unit(segment.top) {
                    head = head.max(gaps.head);
                    if segment.top == link.from && link.from_tip.along > 0 {
                        head = head.max(link.from_tip.along + gaps.head);
                    }
                }
                if is_unit(segment.bottom) {
                    tail = tail.max(gaps.tail.max(link.to_tip.along + gaps.head));
                } else {
                    tail = tail.max(gaps.head);
                }
                if is_unit(segment.top) && is_unit(segment.bottom) {
                    straight = straight.max(gaps.straight);
                }
                straight = straight.max(link.from_tip.along + link.to_tip.along);
            }
            if tracks == 0 {
                straight = straight.max(head + tail);
            }
            let long = match tracks {
                0 => straight,
                n => (head + (n - 1) * gaps.track + 1 + tail).max(straight),
            };
            let end = below + long;
            for (nth, &segment) in segments.iter().enumerate() {
                let segment = &self.segments[segment];
                let link = segment.link;
                let number = placed.nets + net_of[nth] as u32 + 1;
                let net = &nets[net_of[nth]];
                let (x0, x1) = (place(segment.ports[0]), place(segment.ports[1]));
                // a box shorter than its layer: the line reaches it
                let layer_y = y;
                let y0 = match self.vertices[segment.top].what {
                    What::Unit(_) => layer_y + body(segment.top).1,
                    What::Label(label) => {
                        let (_, top) = placed.links[label].label.unwrap_or_default();
                        top + depth(segment.top)
                    }
                    What::Pass(_) => below,
                };
                let y1 = match self.vertices[segment.bottom].what {
                    What::Unit(_) => end + body(segment.bottom).0 - 1,
                    What::Label(label) => {
                        let next = &self.layers[at + 1];
                        let height = next.iter().map(|&vertex| depth(vertex)).max().unwrap_or(0);
                        let own = self.links[label].label.map_or(0, |(_, along)| along);
                        end + (height - own) / 2 - 1
                    }
                    What::Pass(_) => end - 1,
                };
                let track = |track: i32| below + head + track * gaps.track;
                let mut turns = vec![(x0, y0)];
                for &(at, to) in net.path(x0, x1).iter() {
                    let y = track(at);
                    let x = turns[turns.len() - 1].0;
                    turns.push((x, y));
                    turns.push((to, y));
                }
                turns.push((x1, y1));
                for pair in turns.windows(2) {
                    if pair[0] != pair[1] {
                        placed.pieces.push(Piece {
                            net: number,
                            link,
                            from: pair[0],
                            to: pair[1],
                        });
                    }
                }
                placed.stubs.push(((x0, y0), false, number, link));
                placed.stubs.push(((x1, y1), true, number, link));
                if segment.top == self.links[link].from {
                    placed.links[link].from = (x0, y0);
                }
                if segment.bottom == self.links[link].to {
                    placed.links[link].to = (x1, y1);
                }
            }
            placed.nets += nets.len() as u32;
            y = end;
        }
        placed.along = y;
        // a line may have gone round the outside
        let mut first = i32::MAX;
        let mut last = 0;
        for &vertex in self.layers.iter().flatten() {
            first = first.min(self.x[vertex]);
            last = last.max(self.x[vertex] + self.wide(vertex));
        }
        for piece in &placed.pieces {
            first = first.min(piece.from.0.min(piece.to.0));
            last = last.max(piece.from.0.max(piece.to.0) + 1);
        }
        let first = if first == i32::MAX { 0 } else { first };
        placed.across = last - first;
        placed.units.iter_mut().for_each(|((x, _), _)| *x -= first);
        placed.stubs.iter_mut().for_each(|((x, _), ..)| *x -= first);
        for piece in &mut placed.pieces {
            piece.from.0 -= first;
            piece.to.0 -= first;
        }
        for link in &mut placed.links {
            link.from.0 -= first;
            link.to.0 -= first;
            if let Some((x, _)) = &mut link.label {
                *x -= first;
            }
        }
        placed
    }
}

/// How many pairs of `values` are out of order.
fn inversions(values: &mut [i64]) -> usize {
    let n = values.len();
    if n < 2 {
        return 0;
    }
    let (left, right) = values.split_at_mut(n / 2);
    let mut count = inversions(left) + inversions(right);
    let mut at = 0;
    for &value in right.iter() {
        while at < left.len() && left[at] <= value {
            at += 1;
        }
        count += left.len() - at;
    }
    values.sort_unstable();
    count
}

/// The places, never falling, that are nearest to the wishes of each item (`(place, weight)`),
/// by the sum of the weighted distances: neighbours whose wishes are out of order are pooled, and
/// a pool is at the median of its wishes (Best and Chakravarti's pool adjacent violators).
fn fit(wishes: Vec<Vec<(i32, i32)>>) -> Vec<i32> {
    struct Pool {
        wishes: Vec<(i32, i32)>,
        items: usize,
        at: i32,
    }
    let mut pools: Vec<Pool> = Vec::with_capacity(wishes.len());
    for mut wish in wishes {
        wish.sort_unstable();
        let mut pool = Pool {
            at: median(&wish),
            wishes: wish,
            items: 1,
        };
        while pools.last().is_some_and(|last| last.at > pool.at) {
            let last = pools.pop().expect("just looked at");
            pool.wishes = merged(&last.wishes, &pool.wishes);
            pool.items += last.items;
            pool.at = median(&pool.wishes);
        }
        pools.push(pool);
    }
    pools
        .iter()
        .flat_map(|pool| std::iter::repeat_n(pool.at, pool.items))
        .collect()
}

fn merged(a: &[(i32, i32)], b: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut out = Vec::with_capacity(a.len() + b.len());
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        if j == b.len() || (i < a.len() && a[i] <= b[j]) {
            out.push(a[i]);
            i += 1;
        } else {
            out.push(b[j]);
            j += 1;
        }
    }
    out
}

/// The weighted median of sorted wishes: halfway where two are as good.
fn median(wishes: &[(i32, i32)]) -> i32 {
    let total: i32 = wishes.iter().map(|&(_, weight)| weight).sum();
    let mut sum = 0;
    for (at, &(place, weight)) in wishes.iter().enumerate() {
        sum += weight;
        if sum * 2 > total {
            return place;
        }
        if sum * 2 == total {
            let next = wishes.get(at + 1).map_or(place, |&(place, _)| place);
            return (place + next).div_euclid(2);
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_fit_their_wishes() {
        assert_eq!(
            fit(vec![vec![(5, 1)], vec![(3, 1)], vec![(9, 1)]]),
            [4, 4, 9]
        );
        assert_eq!(fit(vec![vec![(1, 1), (7, 1)], vec![(9, 1)]]), [4, 9]);
        assert_eq!(fit(vec![vec![(5, 8)], vec![(3, 1)]]), [5, 5]);
        assert_eq!(inversions(&mut [3, 1, 2, 2]), 3);
    }
}
