//! Groups in groups: each level laid out by itself, from the innermost out, and drawn.
//!
//! A group is a box of the level around it. A line between two boxes in different groups belongs
//! to the innermost level that holds both, where it joins the units they are in, and goes on
//! inside each: from the frame, where the level around it brought it, to the box. Which side of
//! the frame that is, the level around says first (`turn`); where on it, the group says when it
//! is laid out.
//!
//! The levels are laid out a few times: after the first, the lines on a frame are in the order of
//! what they led to outside, and the time with the fewest crossings stays.

use std::collections::{BTreeMap, HashMap};

use super::layered::{self, Gaps, Link, Place, Placed, Unit};
use super::shape::{Loop, Measured};
use super::{Direction, Edge, End, Fit, Graph, Tip};
use crate::canvas::{Canvas, Corners, Point, Rect, Stroke, DOWN, LEFT, RIGHT, UP};
use crate::text;
use crate::{Drawing, Error, Ink, Options};

/// A line at one level.
#[derive(Debug, Clone, Copy)]
struct Part {
    edge: usize,
    /// What it joins here: a unit, or the frame's side where the flow begins or ends.
    ends: [Joint; 2],
    /// The flow goes from the edge's `to` to its `from`.
    turned: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Joint {
    Unit(End),
    First,
    Last,
}

/// A level: a group's inside, or the whole graph.
#[derive(Debug, Default, Clone)]
struct Level {
    units: Vec<End>,
    parts: Vec<Part>,
    direction: Direction,
}

/// The levels of a graph: the whole first, then each group's.
struct Levels(Vec<Level>);

/// A level, laid out: itself in its frame.
pub struct Laid {
    w: i32,
    h: i32,
    /// Its parts that don't touch, each where it is in the level.
    islands: Vec<Island>,
    /// Where each edge that comes in from outside meets the frame, across the flow around it.
    ports: HashMap<usize, i32>,
    /// Where the title starts on the frame's upper line.
    title: i32,
    direction: Direction,
}

struct Island {
    origin: Point,
    placed: Placed,
    units: Vec<End>,
    links: Vec<Part>,
    labels: Vec<Vec<String>>,
}

/// Everything laid out.
pub struct Whole {
    levels: Vec<Laid>,
    nodes: Vec<Measured>,
    frames: Vec<Measured>,
}

impl Whole {
    pub fn width(&self) -> i32 {
        self.levels[0].w
    }
}

/// The groups around `end`, from the whole graph (0) in: level numbers.
fn around(graph: &Graph, end: End) -> Vec<usize> {
    let mut group = match end {
        End::Node(node) => graph.nodes[node].group,
        End::Group(group) => graph.groups[group].group,
    };
    let mut out = Vec::new();
    while let Some(at) = group {
        out.push(at + 1);
        group = graph.groups[at].group;
    }
    out.push(0);
    out.reverse();
    out
}

fn levels(graph: &Graph) -> Result<Levels, Error> {
    let mut levels = vec![Level::default(); graph.groups.len() + 1];
    // in the order of the source: a group is where its first box is
    let level_of = |group: Option<usize>| group.map_or(0, |group| group + 1);
    let mut first = vec![usize::MAX; graph.groups.len()];
    for (at, node) in graph.nodes.iter().enumerate() {
        let mut group = node.group;
        while let Some(one) = group {
            first[one] = first[one].min(at);
            group = graph.groups[one].group;
        }
    }
    let mut units: Vec<(usize, usize, End)> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(at, node)| (at, level_of(node.group), End::Node(at)))
        .chain(
            graph
                .groups
                .iter()
                .enumerate()
                .map(|(at, group)| (first[at], level_of(group.group), End::Group(at))),
        )
        .collect();
    units.sort_by_key(|&(first, ..)| first);
    for (_, level, end) in units {
        levels[level].units.push(end);
    }
    for (at, edge) in graph.edges.iter().enumerate() {
        if edge.from == edge.to {
            if matches!(edge.from, End::Group(_)) {
                return Err(Error::at(edge.line, "a line from a group to itself"));
            }
            continue;
        }
        let from = around(graph, edge.from);
        let to = around(graph, edge.to);
        // a line between a group and what is in it goes from the frame inwards, or to it
        let inside = [(edge.from, &to, 0), (edge.to, &from, 1)]
            .into_iter()
            .find_map(|(end, path, side)| match end {
                End::Group(group) => {
                    let at = path.iter().position(|&level| level == group + 1)?;
                    Some((group + 1, path.get(at + 1).copied(), side))
                }
                End::Node(_) => None,
            });
        if let Some((level, next, side)) = inside {
            let end = [edge.to, edge.from][side];
            let within = next.map_or(end, |level| End::Group(level - 1));
            let mut ends = [Joint::Unit(within); 2];
            ends[side] = [Joint::First, Joint::Last][side];
            levels[level].parts.push(Part {
                edge: at,
                ends,
                turned: false,
            });
            continue;
        }
        let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
        let unit = |around: &[usize], end: End| match around.get(common) {
            Some(&level) => End::Group(level - 1),
            None => end,
        };
        let (a, b) = (unit(&from, edge.from), unit(&to, edge.to));
        levels[from[common - 1]].parts.push(Part {
            edge: at,
            ends: [Joint::Unit(a), Joint::Unit(b)],
            turned: false,
        });
    }
    // from the outside in: which way each line goes, and so by which side it enters a group
    let mut order: Vec<usize> = (0..graph.groups.len()).collect();
    let depth = |group: usize| around(graph, End::Group(group)).len();
    order.sort_by_key(|&group| (depth(group), group));
    levels[0].direction = graph.direction;
    for level in std::iter::once(0).chain(order.into_iter().map(|group| group + 1)) {
        turn(&mut levels[level]);
        let direction = levels[level].direction;
        let mut inner: Vec<(usize, Part)> = Vec::new();
        for part in &levels[level].parts {
            let edge = &graph.edges[part.edge];
            for (side, end) in [(0, edge.from), (1, edge.to)] {
                let Joint::Unit(unit @ End::Group(group)) = part.ends[side] else {
                    continue;
                };
                if unit == end {
                    continue;
                }
                // the unit inside the group
                let path = around(graph, end);
                let at = path.iter().position(|&level| level == group + 1);
                let next = at.and_then(|at| path.get(at + 1));
                let within = next.map_or(end, |&level| End::Group(level - 1));
                let leaves = (side == 0) != part.turned;
                let mut ends = [Joint::Unit(within); 2];
                ends[1 - side] = if leaves { Joint::Last } else { Joint::First };
                inner.push((
                    group + 1,
                    Part {
                        edge: part.edge,
                        ends,
                        turned: part.turned,
                    },
                ));
            }
        }
        for (group, part) in inner {
            levels[group].parts.push(part);
        }
        for at in 0..levels[level].units.len() {
            if let End::Group(group) = levels[level].units[at] {
                // lines that come in from outside follow the flow around the group
                let enters = levels[group + 1].parts.iter().any(|part| {
                    (0..2).any(|side| {
                        let is_own = is_own(&graph.edges[part.edge], side, group + 1);
                        !matches!(part.ends[side], Joint::Unit(_)) && !is_own
                    })
                });
                levels[group + 1].direction = match graph.groups[group].direction {
                    Some(own) if !enters => own,
                    _ => direction,
                };
            }
        }
    }
    Ok(Levels(levels))
}

/// Whether an end of a line is the group of `level` itself.
fn is_own(edge: &Edge, side: usize, level: usize) -> bool {
    level > 0 && [edge.from, edge.to][side] == End::Group(level - 1)
}

/// Turns the lines that would close a circle, by a search in the order of the source.
fn turn(level: &mut Level) {
    let index: HashMap<End, usize> = level
        .units
        .iter()
        .enumerate()
        .map(|(at, &unit)| (unit, at))
        .collect();
    let mut outs = vec![Vec::new(); level.units.len()];
    let mut ins = vec![0; level.units.len()];
    for (at, part) in level.parts.iter().enumerate() {
        if let [Joint::Unit(from), Joint::Unit(to)] = part.ends {
            outs[index[&from]].push((at, index[&to]));
            ins[index[&to]] += 1;
        }
    }
    let mut roots: Vec<usize> = (0..level.units.len()).collect();
    roots.sort_by_key(|&unit| ins[unit] > 0);
    // 0 not seen, 1 on the way, 2 done
    let mut state = vec![0u8; level.units.len()];
    for root in roots {
        if state[root] != 0 {
            continue;
        }
        state[root] = 1;
        let mut stack = vec![(root, 0)];
        while let Some((unit, next)) = stack.last_mut() {
            let unit = *unit;
            let Some(&(part, to)) = outs[unit].get(*next) else {
                state[unit] = 2;
                stack.pop();
                continue;
            };
            *next += 1;
            match state[to] {
                0 => {
                    state[to] = 1;
                    stack.push((to, 0));
                }
                1 => level.parts[part].turned = true,
                _ => {}
            }
        }
    }
}

fn gaps(direction: Direction, tight: bool) -> Gaps {
    if direction.is_sideways() {
        Gaps {
            boxes: 1,
            beside: 1,
            labels: 0,
            lines: 0,
            port: 1,
            track: if tight { 1 } else { 2 },
            head: 1,
            tail: 2,
            straight: if tight { 3 } else { 5 },
        }
    } else {
        Gaps {
            boxes: if tight { 1 } else { 3 },
            beside: if tight { 1 } else { 2 },
            labels: 2,
            lines: if tight { 1 } else { 2 },
            port: 2,
            track: 1,
            head: 0,
            tail: 1,
            straight: 2,
        }
    }
}

/// The rows of a line's label, with what is said at its ends beside or around it. `first` is the
/// end that is above, or to the left.
fn label(edge: &Edge, first: usize, sideways: bool, fit: Fit) -> Vec<String> {
    let mut rows = text::wrap_all(&edge.label, fit.label);
    let [before, after] = [&edge.ends[first], &edge.ends[1 - first]];
    if before.is_empty() && after.is_empty() {
        return rows;
    }
    if !sideways {
        if !before.is_empty() {
            rows.insert(0, before.clone());
        }
        if !after.is_empty() {
            rows.push(after.clone());
        }
        return rows;
    }
    if rows.is_empty() {
        rows.push(String::new());
    }
    let middle = (rows.len() - 1) / 2;
    let parts = [before.as_str(), rows[middle].as_str(), after.as_str()];
    let parts: Vec<&str> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    rows[middle] = parts.join("  ");
    rows
}

struct Layouter<'a> {
    graph: &'a Graph,
    levels: &'a [Level],
    nodes: &'a [Measured],
    fit: Fit,
    room: i32,
}

pub fn lay_out(graph: &Graph, options: &Options, fit: Fit) -> Result<Whole, Error> {
    let Levels(levels) = levels(graph)?;
    let mut loops: HashMap<usize, Vec<Loop>> = HashMap::new();
    for edge in &graph.edges {
        if let (End::Node(node), true) = (edge.from, edge.from == edge.to) {
            let mut said = edge.label.clone();
            let count = |tip: Tip| match tip {
                Tip::One => "1",
                Tip::ZeroOne => "0..1",
                Tip::Many => "1..*",
                Tip::ZeroMany => "0..*",
                _ => "",
            };
            let ends: Vec<&str> = (0..2)
                .map(|end| match edge.ends[end].as_str() {
                    "" => count(edge.tips[end]),
                    said => said,
                })
                .collect();
            if ends.iter().any(|end| !end.is_empty()) {
                said.push(ends.join(" - ").trim_matches([' ', '-']).to_string());
            }
            loops.entry(node).or_default().push(Loop {
                stroke: edge.stroke,
                tips: edge.tips,
                label: said,
            });
        }
    }
    let level_of = |group: Option<usize>| group.map_or(0, |group| group + 1);
    let nodes: Vec<Measured> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(at, node)| {
            let sideways = levels[level_of(node.group)].direction.is_sideways();
            Measured::node(node, loops.remove(&at).unwrap_or_default(), fit, sideways)
        })
        .collect();
    let layouter = Layouter {
        graph,
        levels: &levels,
        nodes: &nodes,
        fit,
        room: options.width as i32,
    };
    // the inner levels first
    let mut order: Vec<usize> = (0..levels.len()).collect();
    let depth = |level: usize| match level {
        0 => 0,
        level => around(graph, End::Group(level - 1)).len(),
    };
    order.sort_by_key(|&level| std::cmp::Reverse((depth(level), level)));
    let mut hints: HashMap<(usize, usize), i32> = HashMap::new();
    let rounds = match (graph.groups.is_empty(), graph.edges.len()) {
        (true, _) => 1,
        (_, 0..=80) => 4,
        (_, 0..=200) => 2,
        _ => 1,
    };
    let mut best: Option<(usize, Vec<Laid>, Vec<Measured>)> = None;
    for round in 0..rounds {
        let mut laid: Vec<Option<Laid>> = (0..levels.len()).map(|_| None).collect();
        let mut frames = vec![Measured::default(); graph.groups.len()];
        for &level in &order {
            let one = layouter.level(level, &laid, &frames, &hints)?;
            if level > 0 {
                let group = &graph.groups[level - 1];
                // its notes stand as the level around it flows
                let sideways = levels[level_of(group.group)].direction.is_sideways();
                frames[level - 1] = Measured::frame(one.w, one.h, &group.notes, fit, sideways);
            }
            laid[level] = Some(one);
        }
        let done: Vec<Laid> = laid
            .into_iter()
            .map(|one| one.expect("every level"))
            .collect();
        let crossings = done
            .iter()
            .flat_map(|one| &one.islands)
            .map(|one| one.placed.crossings)
            .sum();
        if round + 1 < rounds {
            hints = outside(&done, &order);
        }
        // (the first round knows no order outside: any later one that is as good is better)
        if best
            .as_ref()
            .is_none_or(|(fewest, ..)| crossings < *fewest || (round == 1 && crossings == *fewest))
        {
            best = Some((crossings, done, frames));
        }
    }
    let (_, done, frames) = best.expect("a round");
    Ok(Whole {
        levels: done,
        nodes,
        frames,
    })
}

/// For each line that enters a level's frame, where what it leads to outside is across the flow.
fn outside(laid: &[Laid], order: &[usize]) -> HashMap<(usize, usize), i32> {
    let mut hints: HashMap<(usize, usize), i32> = HashMap::new();
    // the outer levels first: a line may come from further out
    for &level in order.iter().rev() {
        let one = &laid[level];
        for island in &one.islands {
            let shift = if one.direction.is_sideways() {
                island.origin.1
            } else {
                island.origin.0
            };
            for (part, ends) in island.links.iter().zip(&island.placed.links) {
                for side in 0..2 {
                    let Joint::Unit(End::Group(group)) = part.ends[side] else {
                        continue;
                    };
                    // the other end of the line, as the flow goes
                    let upper = (side == 0) != part.turned;
                    let there = if upper { ends.to.0 } else { ends.from.0 };
                    let far = hints.get(&(level, part.edge)).copied();
                    let far = far.filter(|_| !matches!(part.ends[1 - side], Joint::Unit(_)));
                    hints.insert((group + 1, part.edge), far.unwrap_or(there + shift));
                }
            }
        }
    }
    hints
}

impl Layouter<'_> {
    fn level(
        &self,
        number: usize,
        laid: &[Option<Laid>],
        frames: &[Measured],
        hints: &HashMap<(usize, usize), i32>,
    ) -> Result<Laid, Error> {
        let level = &self.levels[number];
        let direction = level.direction;
        let sideways = direction.is_sideways();
        let enters = level
            .parts
            .iter()
            .any(|part| part.ends.iter().any(|end| !matches!(end, Joint::Unit(_))));
        let mut islands = Vec::new();
        for (units, parts) in self.split(level, enters) {
            islands.push(self.island(number, &units, &parts, direction, laid, frames, hints)?);
        }
        let framed = number > 0;
        let size = |island: &Island| {
            let (across, along) = (island.placed.across, island.placed.along);
            if sideways {
                (along, across)
            } else {
                (across, along)
            }
        };
        // side by side across the flow; one that flows down starts a new row at the page's edge
        let room = if framed { self.room - 4 } else { self.room };
        let gap = if self.fit.tight { 2 } else { 3 };
        let (mut x, mut y, mut row, mut w, mut h) = (0, 0, 0, 0, 0);
        for island in &mut islands {
            let (iw, ih) = size(island);
            if sideways {
                island.origin = (0, y);
                y += ih + 1;
            } else {
                if x > 0 && x + iw > room {
                    x = 0;
                    y += row + 1;
                    row = 0;
                }
                island.origin = (x, y);
                x += iw + gap;
                row = row.max(ih);
            }
            w = w.max(island.origin.0 + iw);
            h = h.max(island.origin.1 + ih);
        }
        let mut one = Laid {
            w,
            h,
            islands,
            ports: HashMap::new(),
            title: 0,
            direction,
        };
        if sideways && matches!(direction, Direction::Left) {
            // islands flow from the same side
            for island in &mut one.islands {
                island.origin.0 = w - island.placed.along;
            }
        }
        if framed {
            self.frame(number, &mut one);
        }
        Ok(one)
    }

    /// Puts a frame around a level.
    fn frame(&self, number: usize, one: &mut Laid) {
        let level = &self.levels[number];
        let sideways = one.direction.is_sideways();
        let joined = |joint: Joint| level.parts.iter().any(|part| part.ends.contains(&joint));
        let (first, last) = (joined(Joint::First), joined(Joint::Last));
        // a line that enters meets the frame: no blank between
        let (mut left, top, mut right) = (2, 1, 2);
        if sideways {
            let blank = |entered: bool| if entered { 1 } else { 2 };
            (left, right) = match one.direction {
                Direction::Left => (blank(last), blank(first)),
                _ => (blank(first), blank(last)),
            };
        }
        let title = text::width(&self.graph.groups[number - 1].title) as i32;
        let title = if title > 0 { title + 2 } else { 0 };
        let inner = one.w;
        let mut width = inner + left + right;
        // the ports on the frame, as the island says
        let mut upper = Vec::new();
        let is_upper = |joint: Joint| match one.direction {
            Direction::Down => joint == Joint::First,
            Direction::Up => joint == Joint::Last,
            _ => false,
        };
        let least = title + 4;
        if width < least {
            // (without lines on the frame, the inside stays in the middle)
            left += (least - width) / 2 * i32::from(!sideways || !(first || last));
            width = least;
        }
        if one.islands.is_empty() {
            (one.w, one.h) = (width.max(6), 3);
            one.title = 2;
            return;
        }
        for island in &mut one.islands {
            island.origin.0 += left;
            island.origin.1 += top;
            for (part, ends) in island.links.iter().zip(&island.placed.links) {
                for (side, &joint) in part.ends.iter().enumerate() {
                    if matches!(joint, Joint::Unit(_)) {
                        continue;
                    }
                    let is_from = (side == 0) != part.turned;
                    let across = if is_from { ends.from.0 } else { ends.to.0 };
                    let at = across
                        + if sideways {
                            island.origin.1
                        } else {
                            island.origin.0
                        };
                    one.ports.insert(part.edge, at);
                    if is_upper(joint) {
                        upper.push(at);
                    }
                }
            }
        }
        // the title goes between the lines that cross the frame
        upper.sort_unstable();
        let mut start = 2;
        for &port in &upper {
            if port < start + title && title > 0 {
                start = start.max(port + 2);
            }
        }
        one.title = start;
        if title > 0 {
            width = width.max(start + title + 1);
        }
        let more = width - inner - left - right;
        if sideways && more > 0 {
            for island in &mut one.islands {
                if last {
                    // the lines that go out reach the frame
                    let end = island.placed.along;
                    island.placed.along += more;
                    for (part, ends) in island.links.iter().zip(&mut island.placed.links) {
                        if part.ends.contains(&Joint::Last) {
                            ends.to.1 += more;
                        }
                    }
                    for piece in &mut island.placed.pieces {
                        let out = island.links[piece.link].ends.contains(&Joint::Last);
                        if out && piece.to.1 == end - 1 && piece.from.0 == piece.to.0 {
                            piece.to.1 += more;
                        }
                    }
                    for (at, on, _, link) in &mut island.placed.stubs {
                        let out = island.links[*link].ends.contains(&Joint::Last);
                        if out && *on && at.1 == end - 1 {
                            at.1 += more;
                        }
                    }
                } else if one.direction == Direction::Left {
                    island.origin.0 += more;
                }
            }
        }
        one.w = width;
        one.h += 2;
    }

    /// The parts of a level that no line joins; one, when lines come in from outside.
    fn split(&self, level: &Level, enters: bool) -> Vec<(Vec<End>, Vec<Part>)> {
        if level.units.is_empty() {
            return Vec::new();
        }
        if enters {
            return vec![(level.units.clone(), level.parts.clone())];
        }
        let index: HashMap<End, usize> = level
            .units
            .iter()
            .enumerate()
            .map(|(at, &unit)| (unit, at))
            .collect();
        let mut root: Vec<usize> = (0..level.units.len()).collect();
        fn find(root: &mut [usize], mut at: usize) -> usize {
            while root[at] != at {
                root[at] = root[root[at]];
                at = root[at];
            }
            at
        }
        for part in &level.parts {
            if let [Joint::Unit(a), Joint::Unit(b)] = part.ends {
                let (a, b) = (find(&mut root, index[&a]), find(&mut root, index[&b]));
                root[a.max(b)] = a.min(b);
            }
        }
        let mut out: BTreeMap<usize, (Vec<End>, Vec<Part>)> = BTreeMap::new();
        for (at, &unit) in level.units.iter().enumerate() {
            out.entry(find(&mut root, at)).or_default().0.push(unit);
        }
        for &part in &level.parts {
            if let Joint::Unit(unit) = part.ends[0] {
                out.entry(find(&mut root, index[&unit]))
                    .or_default()
                    .1
                    .push(part);
            }
        }
        out.into_values().collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn island(
        &self,
        number: usize,
        ends: &[End],
        parts: &[Part],
        direction: Direction,
        laid: &[Option<Laid>],
        frames: &[Measured],
        hints: &HashMap<(usize, usize), i32>,
    ) -> Result<Island, Error> {
        let sideways = direction.is_sideways();
        let mut units: Vec<Unit> = Vec::new();
        let mut index: HashMap<End, usize> = HashMap::new();
        for &end in ends {
            index.insert(end, units.len());
            let measured = match end {
                End::Node(node) => &self.nodes[node],
                End::Group(group) => &frames[group],
            };
            let body = measured.body;
            let (across, along) = if sideways {
                (measured.h, measured.w)
            } else {
                (measured.w, measured.h)
            };
            let extent = if sideways {
                (body.x, body.right())
            } else {
                (body.y, body.bottom())
            };
            let turned = matches!(direction, Direction::Up | Direction::Left);
            let mut ports = [measured.ports(sideways); 2];
            if let (End::Group(group), false) = (end, sideways) {
                // a line that ends at the frame keeps off its title
                let title = text::width(&self.graph.groups[group].title) as i32;
                let one = laid[group + 1].as_ref().expect("the inner levels first");
                if title > 0 {
                    let side = usize::from(turned);
                    let (start, end) = (ports[side].0, ports[side].1);
                    let after = one.title + title + 2;
                    let centre = (start + end) / 2;
                    // (the middle is kept where the title leaves it)
                    let start = if after <= centre {
                        start.max(after).min(centre)
                    } else {
                        after
                    };
                    ports[side] = (start.min(end), end);
                }
            }
            units.push(Unit {
                across,
                along,
                body: if turned {
                    (along - extent.1, along - extent.0)
                } else {
                    extent
                },
                ports,
                place: Place::Any,
                hint: None,
            });
        }
        let mut links = Vec::new();
        let mut labels = Vec::new();
        let level_of_label = |part: &Part| {
            // a label is where the line is among the units of its innermost level
            (0..2).all(|side| {
                matches!(part.ends[side], Joint::Unit(_))
                    || is_own(&self.graph.edges[part.edge], side, number)
            })
        };
        for part in parts {
            let edge = &self.graph.edges[part.edge];
            let mut at = [0; 2];
            for (side, &joint) in part.ends.iter().enumerate() {
                at[side] = match joint {
                    Joint::Unit(end) => index[&end],
                    joint => {
                        units.push(Unit {
                            across: 1,
                            place: if joint == Joint::First {
                                Place::First
                            } else {
                                Place::Last
                            },
                            hint: hints.get(&(number, part.edge)).copied(),
                            ports: [(0, 1); 2],
                            ..Unit::default()
                        });
                        units.len() - 1
                    }
                };
            }
            let port = |side: usize| match part.ends[side] {
                Joint::Unit(End::Group(group)) => {
                    let one = laid[group + 1].as_ref().expect("the inner levels first");
                    one.ports.get(&part.edge).copied()
                }
                _ => None,
            };
            // a tip is where the line ends: at the box, or at the group it is about
            let tip = |side: usize| {
                let end = [edge.from, edge.to][side];
                match part.ends[side] {
                    Joint::Unit(unit) if unit == end => edge.tips[side].room(sideways),
                    Joint::First | Joint::Last if is_own(edge, side, number) => {
                        edge.tips[side].room(sideways)
                    }
                    _ => Default::default(),
                }
            };
            let (from, to) = if part.turned { (1, 0) } else { (0, 1) };
            let up_is_first = !matches!(direction, Direction::Up | Direction::Left);
            let first = if up_is_first { from } else { to };
            let rows = if level_of_label(part) {
                label(edge, first, sideways, self.fit)
            } else {
                Vec::new()
            };
            let size = (!rows.is_empty()).then(|| {
                let (w, h) = (text::widest(&rows) as i32, rows.len() as i32);
                if sideways {
                    (h, w + 2)
                } else {
                    (w, h)
                }
            });
            // one line to the reader where the stroke and the tip at the box are the same
            let key = |side: usize| {
                let ends_here = !matches!(part.ends[side], Joint::Unit(unit) if unit == [edge.from, edge.to][side]);
                1 + edge.stroke as u32 * 64 + edge.tips[side] as u32 * 2 + u32::from(ends_here)
            };
            links.push(Link {
                from: at[from],
                to: at[to],
                from_port: port(from),
                to_port: port(to),
                span: if level_of_label(part) { edge.span } else { 1 },
                label: size,
                label_low: part.turned,
                from_tip: tip(from),
                to_tip: tip(to),
                from_key: key(from),
                to_key: key(to),
                back: part.turned,
            });
            labels.push(rows);
        }
        let placed = layered::lay_out(&units, &links, &gaps(direction, self.fit.tight))?;
        Ok(Island {
            origin: (0, 0),
            placed,
            units: ends.to_vec(),
            links: parts.to_vec(),
            labels,
        })
    }
}

/// Draws the graph as it was laid out.
pub fn paint(graph: &Graph, whole: &Whole, options: &Options) -> Result<Drawing, Error> {
    let title = text::wrap_all(&graph.title, options.width.max(20));
    let top = if title.is_empty() {
        0
    } else {
        title.len() as i32 + 1
    };
    let size = &whole.levels[0];
    let title_width = text::widest(&title) as i32;
    let mut canvas = Canvas::new(size.w.max(title_width), size.h + top)?;
    for (row, line) in title.iter().enumerate() {
        canvas.text((0, row as i32), line, Ink::Text);
    }
    let mut painter = Painter {
        graph,
        whole,
        canvas,
        nets: 0,
        options,
    };
    painter.level(0, (0, top));
    Ok(painter.canvas.finish(options.charset))
}

struct Painter<'a> {
    graph: &'a Graph,
    whole: &'a Whole,
    canvas: Canvas,
    nets: u32,
    options: &'a Options,
}

impl Painter<'_> {
    fn level(&mut self, number: usize, origin: Point) {
        let laid = &self.whole.levels[number];
        for island in &laid.islands {
            let (x, y) = (origin.0 + island.origin.0, origin.1 + island.origin.1);
            self.island(number, island, laid.direction, (x, y));
        }
    }

    fn island(&mut self, number: usize, island: &Island, direction: Direction, (ox, oy): Point) {
        let placed = &island.placed;
        let along = placed.along;
        // from across and along to the cells
        let cell = |(across, at): (i32, i32)| match direction {
            Direction::Down => (ox + across, oy + at),
            Direction::Up => (ox + across, oy + along - 1 - at),
            Direction::Right => (ox + at, oy + across),
            Direction::Left => (ox + along - 1 - at, oy + across),
        };
        let (onward, back) = match direction {
            Direction::Down => (DOWN, UP),
            Direction::Up => (UP, DOWN),
            Direction::Right => (RIGHT, LEFT),
            Direction::Left => (LEFT, RIGHT),
        };
        let edge_of = |link: usize| &self.graph.edges[island.links[link].edge];
        let base = self.nets;
        self.nets += placed.nets;
        for piece in &placed.pieces {
            let stroke = edge_of(piece.link).stroke;
            self.canvas
                .line(cell(piece.from), cell(piece.to), base + piece.net, stroke);
        }
        for &(at, on, net, link) in &placed.stubs {
            let bits = if on { onward } else { back };
            self.canvas
                .join(cell(at), bits, base + net, edge_of(link).stroke);
        }
        for (&end, &((across, at), grown)) in island.units.iter().zip(&placed.units) {
            let measured = match end {
                End::Node(node) => &self.whole.nodes[node],
                End::Group(group) => &self.whole.frames[group],
            };
            let (x, y) = match direction {
                Direction::Down | Direction::Right => cell((across, at)),
                Direction::Up => (ox + across, oy + along - at - measured.h),
                Direction::Left => (ox + along - at - measured.w, oy + across),
            };
            let charset = self.options.charset;
            match end {
                End::Node(_) => {
                    measured.draw(&mut self.canvas, (x, y), grown, &mut self.nets, charset);
                }
                End::Group(group) => {
                    let mut body = measured.body.shifted(x, y);
                    if direction.is_sideways() {
                        body.h += grown;
                    } else {
                        body.w += grown;
                    }
                    self.frame(group, body);
                    measured.draw_beside(&mut self.canvas, body, (x, y), &mut self.nets, charset);
                    self.level(group + 1, (body.x, body.y));
                }
            }
        }
        for (nth, part) in island.links.iter().enumerate() {
            let ends = &placed.links[nth];
            let edge = &self.graph.edges[part.edge];
            for (side, end) in [(0, edge.from), (1, edge.to)] {
                let is_from = (side == 0) != part.turned;
                let (at, to) = if is_from {
                    (ends.from, back)
                } else {
                    (ends.to, onward)
                };
                let is_own = is_own(edge, side, number);
                let is_frame = !matches!(part.ends[side], Joint::Unit(_));
                if is_frame && !is_own {
                    // over the frame, to where the line goes on outside
                    let step = if is_from { -1 } else { 1 };
                    self.nets += 1;
                    let (net, stroke) = (self.nets, edge.stroke);
                    let frame = cell((at.0, at.1 + step));
                    self.canvas.join(frame, onward | back, net, stroke);
                    continue;
                }
                if !is_frame && part.ends[side] != Joint::Unit(end) {
                    continue;
                }
                let at = cell(at);
                match edge.tips[side] {
                    Tip::None if edge.stroke != Stroke::Hidden => self.tee(end, at, to),
                    _ if edge.stroke == Stroke::Hidden => {}
                    tip => tip.draw(&mut self.canvas, at, to, self.options.charset),
                }
            }
            if let Some(at) = ends.label {
                let rows = &island.labels[nth];
                let (w, h) = (text::widest(rows) as i32, rows.len() as i32);
                let (x, y) = match direction {
                    Direction::Down => cell(at),
                    Direction::Up => (ox + at.0, oy + along - at.1 - h),
                    Direction::Right => (ox + at.1 + 1, oy + at.0),
                    Direction::Left => (ox + along - at.1 - w - 1, oy + at.0),
                };
                for (row, line) in rows.iter().enumerate() {
                    let x = x + (w - text::width(line) as i32) / 2;
                    // a line that reaches a short row stops at a blank
                    self.canvas.text((x, y + row as i32), line, Ink::Text);
                }
            }
        }
    }

    /// Joins a line that ends without a tip to the outline of the box beside its last cell.
    fn tee(&mut self, end: End, (x, y): Point, to: u8) {
        if let End::Node(node) = end {
            if !self.whole.nodes[node].joins() {
                return;
            }
        }
        let (at, bits) = match to {
            UP => ((x, y - 1), DOWN),
            DOWN => ((x, y + 1), UP),
            LEFT => ((x - 1, y), RIGHT),
            _ => ((x + 1, y), LEFT),
        };
        self.canvas.tee(at, bits);
    }

    fn frame(&mut self, group: usize, rect: Rect) {
        let data = &self.graph.groups[group];
        self.nets += 1;
        let corners = if data.round {
            Corners::Round
        } else {
            Corners::Square
        };
        self.canvas.rect(rect, corners, self.nets, data.stroke);
        if !data.title.is_empty() {
            let start = self.whole.levels[group + 1].title;
            self.canvas.text(
                (rect.x + start, rect.y),
                &format!(" {} ", data.title),
                Ink::Text,
            );
        }
    }
}
