//! The routes of the lines between the cards: the cost search over the cells and the glyphs.

use std::collections::BTreeMap;

use crate::layout::Rect;

use super::*;

/// Directions on the grid, as bits of a cell's line: up, right, down, left.
const UP: u8 = 1;
const RIGHT: u8 = 2;
const DOWN: u8 = 4;
const LEFT: u8 = 8;
const DIRECTIONS: [(u8, i32, i32); 4] = [(UP, 0, -1), (RIGHT, 1, 0), (DOWN, 0, 1), (LEFT, -1, 0)];

fn opposite(bit: u8) -> u8 {
    match bit {
        UP => DOWN,
        DOWN => UP,
        LEFT => RIGHT,
        _ => LEFT,
    }
}

fn horizontal(bit: u8) -> bool {
    bit == LEFT || bit == RIGHT
}

/// The glyph of a line through a cell with `bits`, in `style`'s set: light (calls; and any cell
/// where kinds meet), heavy (type of), double (implements); imports, uses and changes with are
/// dashed (`╌`, `┄`) and dotted on their straight runs, light at corners.
fn glyph(bits: u8, style: Option<RelationKind>, rounded: bool) -> char {
    const LIGHT: [char; 16] = [
        ' ', '│', '─', '└', '│', '│', '┌', '├', '─', '┘', '─', '┴', '┐', '┤', '┬', '┼',
    ];
    const HEAVY: [char; 16] = [
        ' ', '┃', '━', '┗', '┃', '┃', '┏', '┣', '━', '┛', '━', '┻', '┓', '┫', '┳', '╋',
    ];
    const DOUBLE: [char; 16] = [
        ' ', '║', '═', '╚', '║', '║', '╔', '╠', '═', '╝', '═', '╩', '╗', '╣', '╦', '╬',
    ];
    let bits = bits as usize & 15;
    // yours bend with round corners, whatever their kind
    if rounded {
        match bits {
            3 => return '╰',
            6 => return '╭',
            9 => return '╯',
            12 => return '╮',
            _ => {}
        }
    }
    match style {
        Some(RelationKind::TypeOf) => HEAVY[bits],
        Some(RelationKind::Implements) => DOUBLE[bits],
        Some(RelationKind::Imports) if bits == 5 || bits == 1 || bits == 4 => '╎',
        Some(RelationKind::Imports) if bits == 10 || bits == 2 || bits == 8 => '╌',
        Some(RelationKind::Uses) if bits == 5 || bits == 1 || bits == 4 => '┆',
        Some(RelationKind::Uses) if bits == 10 || bits == 2 || bits == 8 => '┄',
        Some(RelationKind::ChangesWith) if bits == 5 || bits == 1 || bits == 4 => '┊',
        Some(RelationKind::ChangesWith) if bits == 10 || bits == 2 || bits == 8 => '┈',
        _ => LIGHT[bits],
    }
}

/// What lines a cell has.
#[derive(Debug, Clone, Default)]
struct Usage {
    /// The links running across it, by direction.
    across: Vec<(usize, usize)>,
    down: Vec<(usize, usize)>,
    bits: u8,
    kinds: u8,
    origins: u8,
    /// An arrow into this card (its item), and its glyph, kind and origin.
    arrow: Option<(usize, char, RelationKind, Origin)>,
}

/// The routes of a page's lines.
pub(super) struct Router {
    width: usize,
    height: usize,
    /// The card at each cell.
    card: Vec<Option<usize>>,
    /// Next to a card: lines keep off borders when they can.
    near: Vec<bool>,
    usage: Vec<Usage>,
    /// The tees where lines leave cards: a frame cell and its glyph.
    tees: BTreeMap<(i32, i32), char>,
    /// The labels on lines: where they start, their text and their relation's origin.
    labels: Vec<(i32, i32, String, Origin)>,
    /// The search's costs and steps back, by cell and direction, kept between searches (only
    /// the states a search touched are reset).
    best: Vec<u32>,
    parent: Vec<usize>,
    touched: Vec<usize>,
}

/// What a step costs, and what turning, crossing or running along another line add.
const STEP: u32 = 1;
const BEND: u32 = 4;
const CROSS: u32 = 2;
const ALONG: u32 = 12;
const NEAR: u32 = 1;
const OTHER_ARROW: u32 = 30;
/// How much the search trusts its estimate: above 1 it goes straight for the card, and a
/// route may cost a little more than the cheapest (a page of a hundred cards still draws fast).
const GREED: u32 = 2;

impl Router {
    pub(super) fn new(width: usize, height: usize, cards: &[Option<Rect>]) -> Self {
        let mut card = vec![None; width * height];
        let mut near = vec![false; width * height];
        for (at, rect) in cards.iter().enumerate() {
            let Some(rect) = rect else { continue };
            for y in rect.y - 1..=rect.bottom() {
                for x in rect.x - 1..=rect.right() {
                    if x < 0 || y < 0 || x as usize >= width || y as usize >= height {
                        continue;
                    }
                    let cell = y as usize * width + x as usize;
                    if rect.contains(x, y) {
                        card[cell] = Some(at);
                    } else {
                        near[cell] = true;
                    }
                }
            }
        }
        Self {
            width,
            height,
            card,
            near,
            usage: vec![Usage::default(); width * height],
            tees: BTreeMap::new(),
            labels: Vec::new(),
            best: vec![u32::MAX; width * height * 4],
            parent: vec![usize::MAX; width * height * 4],
            touched: Vec::new(),
        }
    }

    fn cell(&self, x: i32, y: i32) -> Option<usize> {
        (x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height)
            .then(|| y as usize * self.width + x as usize)
    }

    /// What entering `cell` going `bit` costs the link `link`, beyond the step.
    fn cost(&self, cell: usize, bit: u8, link: (usize, usize)) -> u32 {
        let usage = &self.usage[cell];
        let shares = |&(from, to): &(usize, usize)| from == link.0 || to == link.1;
        let (along, across) = if horizontal(bit) {
            (&usage.across, &usage.down)
        } else {
            (&usage.down, &usage.across)
        };
        let mut cost = 0;
        if along.iter().any(|other| !shares(other)) {
            cost += ALONG;
        }
        if across.iter().any(|other| !shares(other)) {
            cost += CROSS;
        }
        if usage.arrow.is_some_and(|(to, ..)| to != link.1) {
            cost += OTHER_ARROW;
        }
        if self.near[cell] {
            cost += NEAR;
        }
        cost
    }

    /// Routes the line of `link` from the card `from` to the card `to`, within a box around
    /// the two first, else anywhere; records it. Returns whether a route was found.
    pub(super) fn route(
        &mut self,
        from: Rect,
        to: Rect,
        link: (usize, usize),
        kind: RelationKind,
        origin: Origin,
        label: Option<String>,
    ) -> bool {
        let both = Rect::new(
            from.x.min(to.x),
            from.y.min(to.y),
            from.right().max(to.right()) - from.x.min(to.x),
            from.bottom().max(to.bottom()) - from.y.min(to.y),
        );
        let near = both.grown(4);
        let all = Rect::new(0, 0, self.width as i32, self.height as i32);
        for area in [near, all] {
            let found = self.search(from, to, link, area);
            for s in std::mem::take(&mut self.touched) {
                self.best[s] = u32::MAX;
                self.parent[s] = usize::MAX;
            }
            if let Some(path) = found {
                self.record(&path, link, kind, origin, from);
                if let Some(label) = &label {
                    self.place_label(&path, label, origin);
                }
                return true;
            }
        }
        false
    }

    /// The cheapest path from beside `from` to beside `to` within `area`: the cells from the
    /// first to the arrow's, and the direction each is entered (the first's: leaving the card).
    fn search(
        &mut self,
        from: Rect,
        to: Rect,
        link: (usize, usize),
        area: Rect,
    ) -> Option<Vec<(i32, i32, u8)>> {
        let x0 = area.x.max(0);
        let y0 = area.y.max(0);
        let x1 = area.right().min(self.width as i32);
        let y1 = area.bottom().min(self.height as i32);
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let width = self.width;
        let state =
            |x: i32, y: i32, d: usize| -> usize { (y as usize * width + x as usize) * 4 + d };
        let inside = |x: i32, y: i32| x >= x0 && x < x1 && y >= y0 && y < y1;
        let mut best = std::mem::take(&mut self.best);
        let mut parent = std::mem::take(&mut self.parent);
        let mut touched = std::mem::take(&mut self.touched);
        // ties go to the state furthest along: on an open grid, many paths cost the same
        let mut queue: BinaryHeap<Reverse<(u32, u32, usize)>> = BinaryHeap::new();
        // off the middle of a side costs a little: lines leave and arrive at the middles
        let off_center = |rect: Rect, x: i32, y: i32, bit: u8| -> u32 {
            let (cx, cy) = rect.center();
            if horizontal(bit) {
                (y - cy).unsigned_abs()
            } else {
                (x - cx).unsigned_abs() / 2
            }
        };
        let to_card = link.1;
        // A*: every step costs at least STEP, and the card is at least this far
        let estimate = |x: i32, y: i32| -> u32 {
            let dx = (to.x - x).max(x - (to.right() - 1)).max(0);
            let dy = (to.y - y).max(y - (to.bottom() - 1)).max(0);
            (dx + dy).saturating_sub(1) as u32 * STEP * GREED
        };
        for (d, &(bit, _, _)) in DIRECTIONS.iter().enumerate() {
            // the cells just outside the side facing `bit`, corners aside
            let cells: Vec<(i32, i32)> = match bit {
                UP | DOWN => {
                    let y = if bit == UP { from.y - 1 } else { from.bottom() };
                    (from.x + 1..from.right() - 1).map(|x| (x, y)).collect()
                }
                _ => {
                    let x = if bit == LEFT {
                        from.x - 1
                    } else {
                        from.right()
                    };
                    (from.y + 1..from.bottom() - 1).map(|y| (x, y)).collect()
                }
            };
            for (x, y) in cells {
                let Some(cell) = self.cell(x, y) else {
                    continue;
                };
                if !inside(x, y) || self.card[cell].is_some() {
                    continue;
                }
                let cost = STEP + self.cost(cell, bit, link) + off_center(from, x, y, bit);
                let s = state(x, y, d);
                if cost < best[s] {
                    best[s] = cost;
                    touched.push(s);
                    queue.push(Reverse((cost + estimate(x, y), u32::MAX - cost, s)));
                }
            }
        }
        let mut goal: Option<(u32, usize)> = None;
        while let Some(Reverse((priority, _, s))) = queue.pop() {
            let d = s % 4;
            let cell = s / 4;
            let (x, y) = ((cell % width) as i32, (cell / width) as i32);
            let cost = best[s];
            if priority > cost + estimate(x, y) {
                continue;
            }
            if goal.is_some_and(|(done, _)| priority >= done) {
                break;
            }
            let bit = DIRECTIONS[d].0;
            for (nd, &(next_bit, dx, dy)) in DIRECTIONS.iter().enumerate() {
                if next_bit == opposite(bit) {
                    continue;
                }
                let (nx, ny) = (x + dx, y + dy);
                let Some(next) = self.cell(nx, ny) else {
                    continue;
                };
                match self.card[next] {
                    Some(card) if card == to_card => {
                        // into the card, straight on, not at a corner
                        let corner = (nx == to.x || nx == to.right() - 1)
                            && (ny == to.y || ny == to.bottom() - 1);
                        if nd != d || corner {
                            continue;
                        }
                        let total = cost + off_center(to, x, y, bit);
                        if goal.is_none_or(|(done, _)| total < done) {
                            goal = Some((total, s));
                        }
                        continue;
                    }
                    Some(_) => continue,
                    None => {}
                }
                if !inside(nx, ny) {
                    continue;
                }
                let mut step = STEP + self.cost(next, next_bit, link);
                if nd != d {
                    step += BEND;
                }
                let ns = state(nx, ny, nd);
                let total = cost + step;
                if total < best[ns] {
                    best[ns] = total;
                    parent[ns] = s;
                    touched.push(ns);
                    queue.push(Reverse((total + estimate(nx, ny), u32::MAX - total, ns)));
                }
            }
        }
        let path = goal.map(|(_, mut s)| {
            let mut path = Vec::new();
            loop {
                let cell = s / 4;
                let (x, y) = ((cell % width) as i32, (cell / width) as i32);
                path.push((x, y, DIRECTIONS[s % 4].0));
                match parent[s] {
                    usize::MAX => break,
                    previous => s = previous,
                }
            }
            path.reverse();
            path
        });
        self.best = best;
        self.parent = parent;
        self.touched = touched;
        path
    }

    /// Records a route: each cell's line bits and links, the tee where it leaves its card, the
    /// arrow where it enters the other.
    fn record(
        &mut self,
        path: &[(i32, i32, u8)],
        link: (usize, usize),
        kind: RelationKind,
        origin: Origin,
        from: Rect,
    ) {
        let last = path.len() - 1;
        for (at, &(x, y, entered)) in path.iter().enumerate() {
            let cell = self.cell(x, y).expect("a routed cell");
            // the bit back to where it came from, and on to where it goes
            let back = opposite(entered);
            let on = path
                .get(at + 1)
                .map(|&(_, _, next)| next)
                .unwrap_or(entered);
            let usage = &mut self.usage[cell];
            if at == last {
                let arrow = match on {
                    UP => '^',
                    DOWN => 'v',
                    LEFT => '<',
                    _ => '>',
                };
                usage.arrow = Some((link.1, arrow, kind, origin));
            }
            usage.bits |= back | on;
            usage.kinds |= kind.bit();
            usage.origins |= origin.bit();
            for bit in [back, on] {
                let list = if horizontal(bit) {
                    &mut usage.across
                } else {
                    &mut usage.down
                };
                if !list.contains(&link) {
                    list.push(link);
                }
            }
            if at == 0 {
                // the frame cell the line leaves from gets a tee
                let (fx, fy) = match entered {
                    UP => (x, y + 1),
                    DOWN => (x, y - 1),
                    LEFT => (x + 1, y),
                    _ => (x - 1, y),
                };
                let tee = match entered {
                    UP => '┴',
                    DOWN => '┬',
                    LEFT => '┤',
                    _ => '├',
                };
                if from.contains(fx, fy) {
                    self.tees.insert((fx, fy), tee);
                }
            }
        }
    }

    /// Puts `label` on the longest straight horizontal run of a route, centered, when it fits
    /// with a cell of line on each side; else it isn't drawn (the info line has it).
    fn place_label(&mut self, path: &[(i32, i32, u8)], label: &str, origin: Origin) {
        let mut best: Option<(i32, i32, i32)> = None;
        let mut start = 0;
        for at in 1..=path.len() {
            let runs_on = at < path.len() && path[at].1 == path[start].1;
            if !runs_on {
                let (x0, x1) = (path[start].0, path[at - 1].0);
                let (left, right) = (x0.min(x1), x0.max(x1));
                if best.is_none_or(|(l, r, _)| right - left > r - l) {
                    best = Some((left, right, path[start].1));
                }
                start = at;
            }
        }
        let Some((left, right, y)) = best else {
            return;
        };
        let text = format!(" {label} ");
        let width = text.chars().count() as i32;
        // a cell of line stays at each end, and the arrow
        let room = right - left - 1;
        if width > room {
            return;
        }
        let x = left + 1 + (room - width) / 2;
        self.labels.push((x, y, text, origin));
    }

    /// Draws the lines, the arrows, the tees and the labels.
    pub(super) fn paint(&self, sheet: &mut Sheet) {
        for y in 0..self.height {
            for x in 0..self.width {
                let usage = &self.usage[y * self.width + x];
                if let Some((_, arrow, kind, origin)) = usage.arrow {
                    sheet.put(x as i32, y as i32, arrow, Ink::Arrow(kind, origin));
                    continue;
                }
                if usage.bits == 0 {
                    continue;
                }
                let kinds: Vec<RelationKind> = RelationKind::ALL
                    .into_iter()
                    .filter(|kind| usage.kinds & kind.bit() != 0)
                    .collect();
                let style = (kinds.len() == 1).then(|| kinds[0]);
                let origin = Origin::ALL
                    .into_iter()
                    .find(|origin| usage.origins == origin.bit())
                    .unwrap_or(Origin::Found);
                let ink = Ink::Line(kinds[0], origin);
                let rounded = origin == Origin::Mine;
                sheet.put(x as i32, y as i32, glyph(usage.bits, style, rounded), ink);
            }
        }
        for (&(x, y), &tee) in &self.tees {
            let kept = sheet
                .cells
                .get(y as usize * sheet.width + x as usize)
                .is_some_and(|mark| matches!(mark.ch, '│' | '─'));
            if kept {
                let ink = sheet.get(x as usize, y as usize).ink;
                sheet.put(x, y, tee, ink);
            }
        }
        for (x, y, text, origin) in &self.labels {
            sheet.text(*x, *y, text, text.chars().count(), Ink::Label(*origin));
        }
    }
}
