//! The minimap: the Atlas beside the Index's columns, a picture of where the cursor is.
//! It follows the cursor and never takes it; its lines change meaning with what the cursor is
//! on.
//!
//! - **Structure, on a folder**: the Atlas as the expanded view draws it
//!   ([`crate::render()`]: cards, diagonal dashed tree lines, tints by top folder), centred on the
//!   hovered item, its zoom by depth: the scale fits the current level's whole disk around the
//!   hovered item (at the repository's root, the whole Atlas; deeper, the current
//!   folder's cluster). Calm: every cell is dimmed but the hovered card (heavy, as the
//!   expanded view's focus), the cards of its parent chain and the tree lines between them.
//! - **Relations, on a file, a function or a type**: the directory layout is left entirely; a
//!   small graph of the hovered node and its relations only, the hovered node in the middle in
//!   a box, what comes in on its left (importers, callers) and what goes out on its right
//!   (imports, callees), each side heaviest first. Lines are solid and orthogonal (`─` `│` and
//!   the corners and junctions of the light box set), ending in a `>` where they enter, in the
//!   relations' own color: nothing like structure's diagonal dashes. The nodes are exactly the
//!   right column's section entries. Names carry their place ([`sections::trimmed`]); what
//!   doesn't fit says how many more (`+12 callers`).
//! - **A caption** in the top left corner: `structure`, or `relations of <name>`. In relations the
//!   graph starts on the row right under it.

use crate::cards::{self, Facts, Held};
use crate::graph::{Graph, Kind, NodeId};
use crate::layout::{Layout, Rect};
use crate::render::{line_cells, render_held, Class, View};
use crate::sections::{self, Section, SectionKind};
use crate::zoom::{fit_scale, Camera};

/// What the minimap shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The Atlas and its tree lines: the repository's layout.
    Structure,
    /// The hovered node and its relations, ignoring where things live.
    Relations,
}

/// What a cell is, for its style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Blank,
    /// Structure: the rest of the Atlas (a card's border, its text, a tree line).
    Dim,
    /// Structure: a tree line of the rest.
    DimLine,
    /// Structure: a card of the hovered item's parent chain.
    Lit,
    /// Structure: a tree line between two cards of the chain.
    LitLine,
    /// The hovered item (its card, its box).
    Hovered,
    /// Relations: a line and its arrow tip.
    Relation,
    /// Relations: a node's name.
    Node,
    /// Relations: where a node lives.
    Place,
    /// `+12 callers`, `no callers`.
    More,
    /// The caption.
    Caption,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MiniCell {
    pub ch: char,
    pub tone: Tone,
    /// Structure: the top folder of what the cell draws, for the tints (0 for none).
    pub group: u16,
}

impl Default for MiniCell {
    fn default() -> Self {
        Self {
            ch: ' ',
            tone: Tone::Blank,
            group: 0,
        }
    }
}

/// What to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MinimapView {
    /// The item under the cursor.
    pub hovered: NodeId,
    /// The current level's parent (the Index's focus): its disk sets the zoom.
    pub level: NodeId,
    pub width: usize,
    pub height: usize,
    /// What a side without relations says, by section (`callers loading...`); `no callers`
    /// otherwise.
    pub notes: Vec<(SectionKind, String)>,
}

/// The minimap's cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Minimap {
    pub mode: Mode,
    pub width: usize,
    pub height: usize,
    pub cells: Vec<MiniCell>,
    /// Where the hovered item is drawn.
    pub hovered: Option<Rect>,
    /// Relations: the nodes drawn on each side (in, out), and how many more each side has.
    pub sides: [(Vec<NodeId>, usize); 2],
}

impl Minimap {
    fn new(mode: Mode, width: usize, height: usize) -> Self {
        Self {
            mode,
            width,
            height,
            cells: vec![MiniCell::default(); width * height],
            hovered: None,
            sides: [(Vec::new(), 0), (Vec::new(), 0)],
        }
    }

    pub fn get(&self, x: usize, y: usize) -> MiniCell {
        self.cells[y * self.width + x]
    }

    fn put(&mut self, x: usize, y: usize, ch: char, tone: Tone) {
        if x < self.width && y < self.height {
            self.cells[y * self.width + x] = MiniCell { ch, tone, group: 0 };
        }
    }

    /// Writes `text` from `x`, at most `width` cells.
    fn text(&mut self, x: usize, y: usize, text: &str, width: usize, tone: Tone) -> usize {
        let mut written = 0;
        for ch in text.chars().take(width) {
            self.put(x + written, y, ch, tone);
            written += 1;
        }
        written
    }

    /// The characters, one line per row, trailing blanks cut.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for y in 0..self.height {
            let line: String = (0..self.width).map(|x| self.get(x, y).ch).collect();
            out.push_str(line.trim_end());
            out.push('\n');
        }
        out
    }
}

/// The mode for a hovered node: structure on a folder (or the repository), relations on the
/// rest.
pub fn mode_of(graph: &Graph, id: NodeId) -> Mode {
    match graph.node(id).kind {
        Kind::Repo | Kind::Folder => Mode::Structure,
        _ => Mode::Relations,
    }
}

/// Draws the minimap of `view`.
pub fn minimap(graph: &Graph, layout: &Layout, facts: &Facts, view: &MinimapView) -> Minimap {
    minimap_at(graph, layout, facts, view, None)
}

/// A frame of an animation of the minimap: structure drawn at `frame`'s camera with its forms
/// held, instead of [`camera`]'s. Relations have no camera: drawn as [`minimap`] does.
pub fn minimap_at(
    graph: &Graph,
    layout: &Layout,
    facts: &Facts,
    view: &MinimapView,
    frame: Option<(Camera, &mut Held)>,
) -> Minimap {
    match mode_of(graph, view.hovered) {
        Mode::Structure => structure(graph, layout, facts, view, frame),
        Mode::Relations => relations(graph, facts, view),
    }
}

/// The camera structure is drawn at (at rest): centred on the hovered item, the whole of the
/// current level's disk in view. `None` in relations, which has no camera.
pub fn camera(graph: &Graph, layout: &Layout, view: &MinimapView) -> Option<Camera> {
    if mode_of(graph, view.hovered) != Mode::Structure {
        return None;
    }
    let (width, height) = (view.width.max(1), view.height.max(1));
    let hovered = placed(graph, layout, view.hovered);
    let level = placed(graph, layout, view.level);
    let center = layout.point(hovered).unwrap_or_default();
    // the whole of the level's disk stays in view with the hovered item in the middle
    let off = layout
        .point(level)
        .map_or(0.0, |point| point.distance(center));
    Some(Camera {
        center,
        scale: fit_scale(off + layout.fit_radius(level), width, height),
    })
}

/// The nearest of `id` and its ancestors the layout placed.
fn placed(graph: &Graph, layout: &Layout, id: NodeId) -> NodeId {
    graph
        .ancestors(id)
        .find(|&node| layout.contains(node))
        .unwrap_or(Graph::ROOT)
}

/// Structure: the Atlas centred on the hovered item, the current level's disk fitted
/// around it, dimmed but for the hovered item, its parent chain and the lines between them.
fn structure(
    graph: &Graph,
    layout: &Layout,
    facts: &Facts,
    view: &MinimapView,
    frame: Option<(Camera, &mut Held)>,
) -> Minimap {
    let (width, height) = (view.width.max(1), view.height.max(1));
    let hovered = placed(graph, layout, view.hovered);
    let (camera, held) = match frame {
        Some((camera, held)) => (camera, Some(held)),
        None => (camera(graph, layout, view).expect("structure"), None),
    };
    // the tree around the hovered item: links don't rank the cards here (counting them is a
    // pass over every link, each keystroke)
    let weights = facts.weights.around(hovered);
    let drawing = render_held(
        graph,
        layout,
        facts,
        &weights,
        &View {
            focus: hovered,
            camera,
            width,
            height,
            tree_lines: true,
        },
        held,
    );
    let placement = &drawing.placement;
    let chain: Vec<NodeId> = graph
        .ancestors(hovered)
        .filter(|&id| placement.card(id).is_some())
        .collect();
    let mut map = Minimap::new(Mode::Structure, width, height);
    // the chain's cards and the tree lines between each and the next drawn ancestor
    let mut lit = vec![false; width * height];
    let mut lit_lines = vec![false; width * height];
    let light = |mask: &mut Vec<bool>, x: i32, y: i32| {
        if x >= 0 && y >= 0 && (x as usize) < width && (y as usize) < height {
            mask[y as usize * width + x as usize] = true;
        }
    };
    for &id in &chain[1.min(chain.len())..] {
        let rect = placement.card(id).expect("drawn").rect;
        for y in rect.y..rect.bottom() {
            for x in rect.x..rect.right() {
                light(&mut lit, x, y);
            }
        }
    }
    for pair in chain.windows(2) {
        let (child, parent) = (placement.card(pair[0]), placement.card(pair[1]));
        if let (Some(child), Some(parent)) = (child, parent) {
            for (x, y, _) in line_cells(parent.rect.center(), child.rect.center()) {
                light(&mut lit_lines, x, y);
            }
        }
    }
    let hovered_rect = placement.card(hovered).map(|card| card.rect);
    // a card the edge cuts is left out (its few letters say nothing): all but the hovered one
    let screen = Rect::new(0, 0, width as i32, height as i32);
    let mut cut = vec![false; width * height];
    for card in &placement.cards {
        let rect = card.rect;
        let inside = rect.x >= 0
            && rect.y >= 0
            && rect.right() <= width as i32
            && rect.bottom() <= height as i32;
        if inside || card.id == hovered || !rect.intersects(&screen) {
            continue;
        }
        for y in rect.y.max(0)..rect.bottom().min(height as i32) {
            for x in rect.x.max(0)..rect.right().min(width as i32) {
                cut[y as usize * width + x as usize] = true;
            }
        }
    }
    for y in 0..height {
        for x in 0..width {
            let cell = drawing.canvas.get(x, y);
            let at = y * width + x;
            let inside = hovered_rect.is_some_and(|rect| rect.contains(x as i32, y as i32));
            if cut[at] {
                continue;
            }
            let tone = match cell.class {
                Class::Blank if !inside => Tone::Blank,
                _ if inside => Tone::Hovered,
                Class::Tree if lit_lines[at] => Tone::LitLine,
                Class::Tree => Tone::DimLine,
                _ if lit[at] => Tone::Lit,
                _ => Tone::Dim,
            };
            map.cells[at] = MiniCell {
                ch: cell.ch,
                tone,
                group: cell.group,
            };
        }
    }
    map.hovered = hovered_rect;
    caption(&mut map, "structure");
    map
}

/// Writes the caption in the top left corner, with a blank after it.
fn caption(map: &mut Minimap, text: &str) {
    let width = map.width;
    let written = map.text(0, 0, text, width, Tone::Caption);
    map.put(written, 0, ' ', Tone::Blank);
}

/// The light box character joining the directions given.
fn junction(up: bool, down: bool, left: bool, right: bool) -> char {
    match (up, down, left, right) {
        (true, true, true, true) => '┼',
        (true, true, true, false) => '┤',
        (true, true, false, true) => '├',
        (true, true, false, false) => '│',
        (false, true, true, true) => '┬',
        (true, false, true, true) => '┴',
        (false, true, true, false) => '┐',
        (false, true, false, true) => '┌',
        (true, false, true, false) => '┘',
        (true, false, false, true) => '└',
        (false, false, _, _) => '─',
        (_, _, false, false) => '│',
    }
}

/// A related node's label: a file by its trimmed path, a symbol by its name and the trimmed
/// path of its file. Returns the name part and the place part.
fn label(graph: &Graph, id: NodeId, path: &str) -> (String, String) {
    match graph.node(id).kind {
        Kind::File => (String::new(), path.to_string()),
        _ => (cards::title(graph, id), path.to_string()),
    }
}

/// Writes a label in `width` cells from `x`: `name - place`, the place cut from its start when
/// it doesn't fit (its end tells nodes apart), a lone place likewise.
fn write_label(
    map: &mut Minimap,
    x: usize,
    y: usize,
    (name, place): &(String, String),
    width: usize,
) {
    let tail = |text: &str, room: usize| -> String {
        match room {
            0 => String::new(),
            room => cards::trim_path(text, room),
        }
    };
    if name.is_empty() {
        map.text(x, y, &tail(place, width), width, Tone::Node);
        return;
    }
    let written = map.text(x, y, &cards::cut(name, width), width, Tone::Node);
    let room = width.saturating_sub(written + 3);
    if room >= 4 && !place.is_empty() {
        map.text(x + written, y, " - ", 3, Tone::Place);
        map.text(x + written + 3, y, &tail(place, room), room, Tone::Place);
    }
}

/// Relations: the hovered node in a box in the middle, what comes in on the left, what goes
/// out on the right, joined by orthogonal lines.
fn relations(graph: &Graph, facts: &Facts, view: &MinimapView) -> Minimap {
    let (width, height) = (view.width.max(1), view.height.max(1));
    let mut map = Minimap::new(Mode::Relations, width, height);
    let hovered = view.hovered;
    let (into, out) = sections::relations(graph, facts, hovered).unwrap_or((
        Section::new(SectionKind::Callers, Vec::new()),
        Section::new(SectionKind::Callees, Vec::new()),
    ));
    caption(
        &mut map,
        &format!("relations of {}", cards::title(graph, hovered)),
    );
    // rows for the nodes: right under the caption, which the graph is the figure of
    let top = 1.min(height);
    let rows = height.saturating_sub(top);
    // each side: the heaviest that fit, the last row saying how many more
    let fit = |section: &Section| -> (Vec<NodeId>, usize) {
        let count = section.items.len();
        if count <= rows {
            (section.items.clone(), 0)
        } else {
            let shown = rows.saturating_sub(1);
            (section.items[..shown].to_vec(), count - shown)
        }
    };
    let (left, left_more) = fit(&into);
    let (right, right_more) = fit(&out);
    let all: Vec<NodeId> = std::iter::once(hovered)
        .chain(left.iter().copied())
        .chain(right.iter().copied())
        .collect();
    let paths = sections::trimmed(graph, &all);
    let place_of = |at: usize| paths[at].clone();

    // the box: the hovered node's name, and where it lives
    let hovered_place = match graph.node(hovered).kind {
        Kind::File => paths[0]
            .rsplit_once('/')
            .map_or(String::new(), |(folder, _)| format!("{folder}/")),
        _ => paths[0].clone(),
    };
    let name = cards::title(graph, hovered);
    let length = |text: &str| text.chars().count();
    let inner = length(&name)
        .max(length(&hovered_place))
        .min(width / 4)
        .max(length(&name).min(width / 3))
        .max(4);
    let box_width = inner + 4;
    let box_lines = if hovered_place.is_empty() { 1 } else { 2 };
    let box_height = box_lines + 2;
    // the graph starts on the row after the caption: the box sits as far down as the taller
    // side needs to reach up to it
    let side_count = |ids: &[NodeId], more: usize| ids.len() + usize::from(more > 0);
    let above = (side_count(&left, left_more) / 2)
        .max(side_count(&right, right_more) / 2)
        .max(1);
    let box_top = top + above - 1;
    // the sides share what the box leaves (each with a connector of 4 cells: the trunk, the
    // line, the arrow), each its labels' need while both fit, else in proportion; the whole
    // centred
    let label_need = |ids: &[NodeId], from: usize, more: usize, kind: SectionKind| -> usize {
        let mut need = ids
            .iter()
            .enumerate()
            .map(|(at, &id)| {
                let (name, place) = label(graph, id, &paths[from + at]);
                if name.is_empty() {
                    length(&place)
                } else {
                    length(&name) + 3 + length(&place)
                }
            })
            .max()
            .unwrap_or(0);
        if more > 0 {
            need = need.max(length(&format!("+{more} {}", kind.noun())));
        }
        need.max(4)
    };
    let note = |kind: SectionKind| {
        view.notes
            .iter()
            .find(|(k, _)| *k == kind)
            .map_or_else(|| format!("no {}", kind.noun()), |(_, note)| note.clone())
    };
    // an empty side says so in its place
    let side_need = |ids: &[NodeId], from: usize, more: usize, kind: SectionKind| match ids {
        [] => length(&note(kind)),
        _ => label_need(ids, from, more, kind),
    };
    let left_need = side_need(&left, 1, left_more, into.kind);
    let right_need = side_need(&right, 1 + left.len(), right_more, out.kind);
    let avail = width.saturating_sub(box_width + 8);
    let (left_width, right_width) = if left_need + right_need <= avail {
        (left_need, right_need)
    } else {
        let half = avail / 2;
        match (left_need <= half, right_need <= half) {
            (true, false) => (left_need, avail - left_need),
            (false, true) => (avail - right_need, right_need),
            _ => (half, avail - half),
        }
    };
    let margin = avail.saturating_sub(left_width + right_width) / 2;
    let box_left = margin + left_width + 4;
    let box_right = box_left + box_width - 1;
    // the row the lines enter and leave the box at: its name's
    let center = box_top + 1;
    for y in box_top..box_top + box_height {
        for x in box_left..=box_right {
            let ch = match (
                y == box_top,
                y == box_top + box_height - 1,
                x == box_left,
                x == box_right,
            ) {
                (true, _, true, _) => '┌',
                (true, _, _, true) => '┐',
                (_, true, true, _) => '└',
                (_, true, _, true) => '┘',
                (true, _, _, _) | (_, true, _, _) => '─',
                (_, _, true, _) | (_, _, _, true) => '│',
                _ => ' ',
            };
            map.put(x, y, ch, Tone::Hovered);
        }
    }
    map.text(
        box_left + 2,
        center,
        &cards::cut(&name, inner),
        inner,
        Tone::Hovered,
    );
    if box_lines == 2 {
        let place = &hovered_place;
        let shown = cards::trim_path(place, inner);
        map.text(box_left + 2, center + 1, &shown, inner, Tone::Hovered);
    }
    map.hovered = Some(Rect::new(
        box_left as i32,
        box_top as i32,
        box_width as i32,
        box_height as i32,
    ));

    // each side's rows, centred on the box's row
    let side_rows = |count: usize| -> Vec<usize> {
        let start = center
            .saturating_sub(count / 2)
            .max(top)
            .min(height.saturating_sub(count).max(top));
        (start..start + count).collect()
    };
    // the left: labels, a trunk two cells before the box, an arrow into it
    let left_trunk = box_left.saturating_sub(3);
    let left_count = left.len() + usize::from(left_more > 0);
    if left.is_empty() {
        let text = note(into.kind);
        map.text(margin, center, &text, left_width, Tone::More);
    } else {
        let rows = side_rows(left_count);
        for (at, (&id, &y)) in left.iter().zip(&rows).enumerate() {
            let label = label(graph, id, &place_of(1 + at));
            write_label(&mut map, margin, y, &label, left_width);
        }
        if left_more > 0 {
            let y = rows[left.len()];
            let more = format!("+{left_more} {}", into.kind.noun());
            map.text(margin, y, &more, left_width, Tone::More);
        }
        let linked = &rows[..left.len()];
        let (first, last) = (linked[0].min(center), linked[linked.len() - 1].max(center));
        for &y in linked {
            // from the end of the label to the trunk
            let end = (margin..margin + left_width)
                .rev()
                .find(|&x| map.get(x, y).ch != ' ')
                .map_or(margin, |x| x + 2);
            for x in end..left_trunk {
                map.put(x, y, '─', Tone::Relation);
            }
        }
        for y in first..=last {
            let (up, down) = (y > first, y < last);
            let from_left = linked.contains(&y);
            let to_box = y == center;
            if !(up || down || from_left || to_box) {
                continue;
            }
            map.put(
                left_trunk,
                y,
                junction(up, down, from_left, to_box),
                Tone::Relation,
            );
        }
        for x in left_trunk + 1..box_left.saturating_sub(1) {
            map.put(x, center, '─', Tone::Relation);
        }
        map.put(box_left.saturating_sub(1), center, '>', Tone::Relation);
    }

    // the right: a trunk two cells after the box, arrows into the labels
    let right_trunk = box_right + 3;
    let right_x = right_trunk + 3;
    let right_width = right_width.min(width.saturating_sub(right_x));
    let right_count = right.len() + usize::from(right_more > 0);
    if right.is_empty() {
        let text = note(out.kind);
        map.text(right_x.min(width), center, &text, right_width, Tone::More);
    } else {
        let rows = side_rows(right_count);
        for (at, (&id, &y)) in right.iter().zip(&rows).enumerate() {
            let label = label(graph, id, &place_of(1 + left.len() + at));
            write_label(&mut map, right_x, y, &label, right_width);
            map.put(right_trunk + 1, y, '─', Tone::Relation);
            map.put(right_trunk + 2, y, '>', Tone::Relation);
        }
        if right_more > 0 {
            let y = rows[right.len()];
            let more = format!("+{right_more} {}", out.kind.noun());
            map.text(right_x, y, &more, right_width, Tone::More);
        }
        let linked = &rows[..right.len()];
        let (first, last) = (linked[0].min(center), linked[linked.len() - 1].max(center));
        for x in box_right + 1..right_trunk {
            map.put(x, center, '─', Tone::Relation);
        }
        for y in first..=last {
            let (up, down) = (y > first, y < last);
            let from_box = y == center;
            let to_right = linked.contains(&y);
            if !(up || down || from_box || to_right) {
                continue;
            }
            map.put(
                right_trunk,
                y,
                junction(up, down, from_box, to_right),
                Tone::Relation,
            );
        }
    }
    map.sides = [(left, left_more), (right, right_more)];
    map
}

/// The Index's cells with the minimap in its room, as text: what the screen shows, for
/// snapshots and examples.
pub fn picture(index: &crate::index::Index, map: Option<&Minimap>) -> String {
    let sheet = &index.sheet;
    let mut out = String::new();
    for y in 0..sheet.height {
        let mut line: Vec<char> = (0..sheet.width).map(|x| sheet.get(x, y).ch).collect();
        if let (Some(room), Some(map)) = (index.minimap, map) {
            for x in 0..map.width.min(room.w.max(0) as usize) {
                if y < map.height {
                    let at = room.x as usize + x;
                    if at < line.len() {
                        line[at] = map.get(x, y).ch;
                    }
                }
            }
        }
        out.push_str(line.into_iter().collect::<String>().trim_end());
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::EdgeKind;
    use crate::layout::layout;

    fn view(graph: &Graph, hovered: &str, level: &str, width: usize, height: usize) -> MinimapView {
        MinimapView {
            hovered: graph.find(hovered).unwrap_or(Graph::ROOT),
            level: graph.find(level).unwrap_or(Graph::ROOT),
            width,
            height,
            notes: Vec::new(),
        }
    }

    fn repo() -> Graph {
        let mut graph = Graph::new("demo");
        let login = graph.file("app/modules/auth/login.rs", 300);
        let user = graph.file("app/modules/account/user.rs", 200);
        let main = graph.file("app/main.rs", 100);
        graph.file("docs/guide.md", 0);
        graph.edge(main, login, EdgeKind::Imports, 1, false);
        graph.edge(login, user, EdgeKind::Imports, 2, false);
        let check = graph.symbol(login, Kind::Member, "check", 40);
        let run = graph.symbol(main, Kind::Member, "run", 20);
        let find = graph.symbol(user, Kind::Member, "find", 20);
        for id in [check, run, find] {
            graph.set_callable(id, true);
        }
        graph.edge(run, check, EdgeKind::Calls, 1, false);
        graph.edge(check, find, EdgeKind::Calls, 1, false);
        graph
    }

    #[test]
    fn a_folder_shows_the_structure_with_its_tree_lines_and_the_hovered_card_lit() {
        let graph = repo();
        let world = layout(&graph);
        let facts = Facts::new(&graph);
        let map = minimap(&graph, &world, &facts, &view(&graph, "app", "", 60, 30));
        assert_eq!(map.mode, Mode::Structure);
        let text = map.to_text();
        assert!(text.starts_with("structure"), "{text}");
        let tones: Vec<Tone> = map.cells.iter().map(|cell| cell.tone).collect();
        assert!(tones.contains(&Tone::Hovered), "{text}");
        assert!(
            tones
                .iter()
                .any(|tone| matches!(tone, Tone::DimLine | Tone::LitLine)),
            "{text}"
        );
        // centred on the hovered card
        let rect = map.hovered.expect("drawn");
        let (cx, cy) = rect.center();
        assert!(
            (cx - 30).abs() <= rect.w / 2 + 1 && (cy - 15).abs() <= rect.h / 2 + 1,
            "{rect:?}\n{text}"
        );
        // no relation line in structure
        assert!(!tones.contains(&Tone::Relation));
    }

    #[test]
    fn a_file_shows_its_importers_and_imports_around_it_with_trimmed_names() {
        let graph = repo();
        let world = layout(&graph);
        let facts = Facts::new(&graph);
        let map = minimap(
            &graph,
            &world,
            &facts,
            &view(
                &graph,
                "app/modules/auth/login.rs",
                "app/modules/auth",
                90,
                20,
            ),
        );
        assert_eq!(map.mode, Mode::Relations);
        let text = map.to_text();
        assert!(text.starts_with("relations of login.rs"), "{text}");
        let main = graph.find("app/main.rs").unwrap();
        let user = graph.find("app/modules/account/user.rs").unwrap();
        assert_eq!(map.sides[0].0, vec![main], "{text}");
        assert_eq!(map.sides[1].0, vec![user], "{text}");
        assert!(text.contains(".../app/main.rs"), "{text}");
        assert!(text.contains(".../app/modules/account/user.rs"), "{text}");
        // importers on the left of the box, imports on its right, joined by arrows
        let rect = map.hovered.unwrap();
        let row = |needle: &str| {
            text.lines()
                .find(|line| line.contains(needle))
                .unwrap()
                .to_string()
        };
        assert!(
            row("main.rs").find("main.rs").unwrap() < rect.x as usize,
            "{text}"
        );
        assert!(
            row("user.rs").find("user.rs").unwrap() > rect.right() as usize,
            "{text}"
        );
        assert_eq!(text.matches('>').count(), 2, "{text}");
        assert!(map.cells.iter().any(|cell| cell.tone == Tone::Relation));
        assert!(!text.contains('╌') && !text.contains('╱') && !text.contains('╲'));
    }

    #[test]
    fn a_function_shows_its_callers_and_callees() {
        let graph = repo();
        let world = layout(&graph);
        let facts = Facts::new(&graph);
        let map = minimap(
            &graph,
            &world,
            &facts,
            &view(
                &graph,
                "app/modules/auth/login.rs > check",
                "app/modules/auth/login.rs",
                120,
                20,
            ),
        );
        let text = map.to_text();
        assert!(text.starts_with("relations of check()"), "{text}");
        assert!(text.contains("run() - .../app/main.rs"), "{text}");
        assert!(
            text.contains("find() - .../app/modules/account/user.rs"),
            "{text}"
        );
    }

    #[test]
    fn relations_that_dont_fit_say_how_many_more() {
        let mut graph = Graph::new("demo");
        let target = graph.file("src/core.rs", 100);
        for i in 0..30 {
            let file = graph.file(&format!("src/user{i:02}.rs"), 10 + i);
            graph.edge(file, target, EdgeKind::Imports, 1, false);
        }
        let world = layout(&graph);
        let facts = Facts::new(&graph);
        let map = minimap(
            &graph,
            &world,
            &facts,
            &view(&graph, "src/core.rs", "src", 90, 12),
        );
        let text = map.to_text();
        // 11 rows for nodes, right under the caption: 10 importers and the count of the rest
        assert_eq!(map.sides[0].0.len(), 10, "{text}");
        assert_eq!(map.sides[0].1, 20);
        assert!(text.contains("+20 importers"), "{text}");
        // the heaviest first
        assert!(text.contains("user29.rs"), "{text}");
        assert!(text.contains("no imports"), "{text}");
    }

    #[test]
    fn the_relations_graph_starts_on_the_row_right_under_its_caption() {
        let graph = repo();
        let world = layout(&graph);
        let facts = Facts::new(&graph);
        for (hovered, level, height) in [
            ("app/modules/auth/login.rs", "app/modules/auth", 20),
            ("app/modules/auth/login.rs", "app/modules/auth", 40),
            ("app/main.rs", "app", 30),
            (
                "app/modules/auth/login.rs > check",
                "app/modules/auth/login.rs",
                24,
            ),
        ] {
            let map = minimap(
                &graph,
                &world,
                &facts,
                &view(&graph, hovered, level, 90, height),
            );
            assert_eq!(map.mode, Mode::Relations);
            let text = map.to_text();
            let first = (1..map.height)
                .find(|&y| (0..map.width).any(|x| map.get(x, y).ch != ' '))
                .expect("something is drawn");
            assert_eq!(first, 1, "{text}");
            // nothing sits between the caption and the graph, and nothing is drawn above it
            assert!(text.starts_with("relations of"), "{text}");
        }
        // a taller side reaches up to the same row, the box in its middle
        let mut graph = Graph::new("demo");
        let target = graph.file("src/core.rs", 100);
        for i in 0..5 {
            let file = graph.file(&format!("src/user{i}.rs"), 10 + i);
            graph.edge(file, target, EdgeKind::Imports, 1, false);
        }
        let world = layout(&graph);
        let facts = Facts::new(&graph);
        let map = minimap(
            &graph,
            &world,
            &facts,
            &view(&graph, "src/core.rs", "src", 90, 30),
        );
        let first = (1..map.height)
            .find(|&y| (0..map.width).any(|x| map.get(x, y).ch != ' '))
            .unwrap();
        assert_eq!(first, 1, "{}", map.to_text());
        let rect = map.hovered.unwrap();
        assert!(rect.y > 1 && rect.y <= 3, "{}", map.to_text());
    }

    #[test]
    fn junctions_join_what_they_say() {
        assert_eq!(junction(true, true, true, true), '┼');
        assert_eq!(junction(false, true, false, true), '┌');
        assert_eq!(junction(true, false, true, false), '┘');
        assert_eq!(junction(false, false, true, true), '─');
    }
}
