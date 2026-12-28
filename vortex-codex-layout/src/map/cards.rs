//! Forms by weight: each node drawn gets the richest form its weight earns in the room it has.
//!
//! - **Box**: a card of text, its name on its first line, then what it says of itself: a folder its
//!   folders and files, a file its size.
//! - **Block**: a blip that earned a label: the mark, then one line, never a path:
//!   `■ auth/ - 6 files`, `■ auth.jpg - 14 KB`.
//! - **Blip**: the mark alone (`■`), read with the cursor.
//!
//! Placement is greedy, by weight: the focus first, then the heaviest. Each takes the richest
//! form whose card overlaps no card placed before it (with a cell between them) and covers no
//! other node's point, except the points of its own descendants, which its card sums up (a
//! folder's box counts them), and, for the two heaviest, the points of lighter
//! nodes: where many nodes crowd, most become blocks and blips and the heaviest stay boxes. A
//! node too small at this scale to be told from its parent (its whole disk under a column and a
//! half) is not a candidate: zooming in reveals it.

use std::collections::HashMap;

use crate::graph::{Graph, Kind, NodeId};
use crate::map::layout::Layout;
use crate::map::zoom::{Camera, Weights};
use crate::rect::Rect;
use crate::text::{cut, plural, size, title};

/// The mark of a blip, and of a block before its line.
pub const BLIP: char = '■';
/// A box's widest.
pub const MAX_WIDTH: usize = 36;
/// A block's widest.
const MAX_BLOCK: usize = 40;
/// Content lines a box shows at most (under its name).
pub const MAX_LINES: usize = 6;
/// How many of the heaviest may cover lighter nodes.
const PRIVILEGED: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Form {
    Box,
    Block,
    Blip,
}

/// A node drawn: where (in canvas cells, possibly off the canvas) and what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub id: NodeId,
    pub form: Form,
    pub rect: Rect,
    /// A box's lines (its name first), a block's one line, nothing for a blip.
    pub lines: Vec<String>,
}

/// The lines a box of `id`, a folder or a file, shows under its name.
fn contents(graph: &Graph, id: NodeId) -> Vec<String> {
    let node = graph.node(id);
    let mut lines = match node.kind {
        Kind::File => vec![node.detail.clone().unwrap_or_else(|| size(node.bytes))],
        _ => {
            let (folders, files) = held(graph, id);
            let mut counts = Vec::new();
            if folders > 0 {
                counts.push(plural(folders, "folder", "folders"));
            }
            if files > 0 || folders == 0 {
                counts.push(plural(files, "file", "files"));
            }
            vec![counts.join(", ")]
        }
    };
    lines.retain(|line| !line.is_empty());
    lines
}

/// How many folders and files are in a folder.
fn held(graph: &Graph, id: NodeId) -> (u64, u64) {
    let children = graph.node(id).children.iter();
    children.fold((0, 0), |(f, l), &child| match graph.node(child).kind {
        Kind::Folder => (f + 1, l),
        Kind::File => (f, l + 1),
        _ => (f, l),
    })
}

/// A block's one line: the name and the one thing that says most of it.
fn block_line(graph: &Graph, id: NodeId) -> String {
    let node = graph.node(id);
    let what = match node.kind {
        Kind::File => node.detail.clone().unwrap_or_else(|| size(node.bytes)),
        _ => match held(graph, id) {
            (folders, 0) if folders > 0 => plural(folders, "folder", "folders"),
            (_, files) => plural(files, "file", "files"),
        },
    };
    cut(&format!("{} - {what}", title(graph, id)), MAX_BLOCK)
}

/// A box's lines (name and up to `content` lines) and its size in cells.
fn boxed(title: &str, contents: &[String], content: usize) -> (Vec<String>, i32, i32) {
    let mut lines = vec![title.to_string()];
    lines.extend(contents.iter().take(content).cloned());
    let widest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    let inner = widest.clamp(6, MAX_WIDTH - 4);
    let lines: Vec<String> = lines.iter().map(|line| cut(line, inner)).collect();
    let (w, h) = (inner as i32 + 4, lines.len() as i32 + 2);
    (lines, w, h)
}

/// The cards of a view: which nodes are drawn and in what form. `margin` is how far beyond the
/// canvas (in canvas sizes) nodes are placed too, for the cursor to reach and the edges to aim
/// at.
#[derive(Debug, Clone, Default)]
pub struct Placement {
    pub cards: Vec<Card>,
    pub by_node: HashMap<NodeId, usize>,
}

impl Placement {
    pub fn card(&self, id: NodeId) -> Option<&Card> {
        self.by_node.get(&id).map(|&index| &self.cards[index])
    }
}

/// What a placement looks at.
pub struct Scene<'a> {
    pub graph: &'a Graph,
    pub layout: &'a Layout,
    pub weights: &'a Weights,
    pub camera: Camera,
    pub width: usize,
    pub height: usize,
    pub focus: NodeId,
}

/// A node's form held through an animation ([`Held`]), richest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hold {
    /// A box with at most this many lines under its name.
    Box(usize),
    Block,
    Blip,
    /// Placed nowhere for lack of room.
    Hidden,
}

impl Hold {
    fn allows_box(hold: Option<Hold>) -> Option<usize> {
        match hold {
            None => Some(usize::MAX),
            Some(Hold::Box(lines)) => Some(lines),
            Some(_) => None,
        }
    }

    fn allows_block(hold: Option<Hold>) -> bool {
        matches!(hold, None | Some(Hold::Box(_) | Hold::Block))
    }

    fn allows_blip(hold: Option<Hold>) -> bool {
        hold != Some(Hold::Hidden)
    }
}

/// The forms held through an animation: while the camera moves, each node keeps the form it was
/// first drawn with, or loses room for it, never gains: a box may become a smaller box, a block or
/// a blip, never the other way, so no card flickers between forms as the scale crosses the room a
/// form needs. The frame after the animation is placed afresh, as snapping would.
#[derive(Debug, Clone, Default)]
pub struct Held {
    forms: HashMap<NodeId, Hold>,
}

impl Held {
    fn get(&self, id: NodeId) -> Option<Hold> {
        self.forms.get(&id).copied()
    }
}

/// Places the cards of `scene`; in a frame of an animation, with the forms `held` allows, and holds
/// the forms chosen.
pub fn place(scene: &Scene, mut held: Option<&mut Held>) -> Placement {
    let Scene {
        graph,
        layout,
        weights,
        camera,
        width,
        height,
        focus,
    } = *scene;
    let (w, h) = (width as i32, height as i32);
    // the region placed: the canvas and one canvas around it, for the cursor to reach; a
    // frame of an animation is only seen, never moved in (the keys use the view at rest): the
    // canvas and the reach of a card around it
    let region = match held {
        None => Rect::new(-w, -h, 3 * w, 3 * h),
        Some(_) => {
            let (reach_x, reach_y) = (MAX_WIDTH as i32, MAX_LINES as i32 + 2);
            Rect::new(-reach_x, -reach_y, w + 2 * reach_x, h + 2 * reach_y)
        }
    };
    let mut candidates: Vec<(NodeId, (i32, i32))> = Vec::new();
    for (id, node) in graph.nodes() {
        if node.absent {
            continue;
        }
        // a node that arrived after the layout was made waits for the next one
        let (Some(point), Some(radius)) = (layout.point(id), layout.radius(id)) else {
            continue;
        };
        let at = camera.cell(point, width, height);
        if !region.contains(at.0, at.1) {
            continue;
        }
        if id != focus && camera.columns(radius) < 1.5 {
            continue;
        }
        candidates.push((id, at));
    }
    candidates.sort_by(|&(a, _), &(b, _)| {
        (b == focus)
            .cmp(&(a == focus))
            .then_with(|| weights.score(b).total_cmp(&weights.score(a)))
            .then(a.cmp(&b))
    });
    let rank: HashMap<NodeId, usize> = candidates
        .iter()
        .enumerate()
        .map(|(index, &(id, _))| (id, index))
        .collect();
    let mut points: HashMap<(i32, i32), Vec<NodeId>> = HashMap::new();
    for &(id, at) in &candidates {
        points.entry(at).or_default().push(id);
    }
    let mut grid = Occupancy::new(region);
    let mut placement = Placement::default();
    let mut covered: std::collections::HashSet<NodeId> = Default::default();
    for (index, &(id, (cx, cy))) in candidates.iter().enumerate() {
        if covered.contains(&id) {
            continue;
        }
        let is_focus = id == focus;
        // may this card cover the point of `other`?
        let may_cover = |other: NodeId| {
            if other == focus || rank.get(&other).is_some_and(|&r| r < index) {
                return false;
            }
            let descendant = graph.contains(id, other) && other != id;
            (descendant && !is_focus)
                || (index < PRIVILEGED && !graph.contains(other, id) && !descendant)
        };
        let fits = |rect: &Rect, grid: &Occupancy| -> Option<Vec<NodeId>> {
            if !grid.free(&rect.grown(1)) {
                return None;
            }
            let mut under = Vec::new();
            for y in rect.y..rect.bottom() {
                for x in rect.x..rect.right() {
                    for &other in points.get(&(x, y)).into_iter().flatten() {
                        if other == id
                            || covered.contains(&other)
                            || placement.by_node.contains_key(&other)
                        {
                            continue;
                        }
                        if !may_cover(other) {
                            return None;
                        }
                        under.push(other);
                    }
                }
            }
            Some(under)
        };
        // the focus is never held: it stays the box it is at rest
        let hold = held
            .as_ref()
            .filter(|_| !is_focus)
            .and_then(|held| held.get(id));
        if hold == Some(Hold::Hidden) {
            continue;
        }
        let most_lines = Hold::allows_box(hold);
        let name = title(graph, id);
        let content = contents(graph, id);
        // the rect at the nearest offset from the point where it fits
        let try_at = |rect: Rect, grid: &Occupancy| -> Option<(Rect, Vec<NodeId>)> {
            fits(&rect, grid).map(|under| (rect, under))
        };
        let mut chosen = None;
        let box_lines = most_lines.map(|most| content.len().min(MAX_LINES).min(most));
        for lines in box_lines.into_iter().flat_map(|most| (0..=most).rev()) {
            let (text, bw, bh) = boxed(&name, &content, lines);
            let rect = Rect::new(cx - bw / 2, cy - bh / 2, bw, bh);
            if let Some((rect, under)) = try_at(rect, &grid) {
                chosen = Some((Form::Box, rect, text, under));
                break;
            }
        }
        if let (None, true, Some(most)) = (&chosen, is_focus, most_lines) {
            // the focus stays a box, a small one: over the points of its own children if it
            // must (they are the ones nearest it, summed up in it)
            for lines in (0..=content.len().min(1).min(most)).rev() {
                let (text, bw, bh) = boxed(&name, &content, lines);
                let rect = Rect::new(cx - bw / 2, cy - bh / 2, bw, bh);
                let under: Vec<NodeId> = (rect.y..rect.bottom())
                    .flat_map(|y| (rect.x..rect.right()).map(move |x| (x, y)))
                    .flat_map(|at| points.get(&at).into_iter().flatten().copied())
                    .filter(|&other| other != id)
                    .collect();
                if lines == 0 || under.iter().all(|&other| graph.contains(id, other)) {
                    chosen = Some((Form::Box, rect, text, under));
                    break;
                }
            }
        }
        if chosen.is_none() && Hold::allows_block(hold) {
            let line = format!("{BLIP} {}", block_line(graph, id));
            let bw = line.chars().count() as i32;
            // the mark on the point, the line after it
            let rect = Rect::new(cx, cy, bw, 1);
            if let Some((rect, under)) = try_at(rect, &grid) {
                chosen = Some((Form::Block, rect, vec![line], under));
            }
        }
        if chosen.is_none() && Hold::allows_blip(hold) {
            let rect = Rect::new(cx, cy, 1, 1);
            let found = (grid.free(&rect) && grid.no_card_near(&rect)).then_some(rect);
            if let Some(rect) = found {
                chosen = Some((Form::Blip, rect, Vec::new(), Vec::new()));
            }
        }
        let Some((form, rect, lines, under)) = chosen else {
            if let Some(held) = held.as_deref_mut() {
                held.forms.insert(id, Hold::Hidden);
            }
            continue;
        };
        if let Some(held) = held.as_deref_mut() {
            let hold = match form {
                Form::Box => Hold::Box(lines.len().saturating_sub(1)),
                Form::Block => Hold::Block,
                Form::Blip => Hold::Blip,
            };
            held.forms.insert(id, hold);
        }
        grid.mark(&rect, if form == Form::Blip { 2 } else { 1 });
        covered.extend(under);
        placement.by_node.insert(id, placement.cards.len());
        placement.cards.push(Card {
            id,
            form,
            rect,
            lines,
        });
    }
    placement
}

/// Which cells of a region are taken: 1 by a card or block, 2 by a blip.
struct Occupancy {
    region: Rect,
    cells: Vec<u8>,
}

impl Occupancy {
    fn new(region: Rect) -> Self {
        Self {
            region,
            cells: vec![0; (region.w.max(0) * region.h.max(0)) as usize],
        }
    }

    fn at(&self, x: i32, y: i32) -> Option<u8> {
        if !self.region.contains(x, y) {
            return None;
        }
        let index = (y - self.region.y) * self.region.w + (x - self.region.x);
        Some(self.cells[index as usize])
    }

    /// Whether every cell of `rect` in the region is free (cells out of it are).
    fn free(&self, rect: &Rect) -> bool {
        (rect.y..rect.bottom())
            .all(|y| (rect.x..rect.right()).all(|x| self.at(x, y).unwrap_or(0) == 0))
    }

    /// Whether no card or block is next to `rect` (blips may touch blips).
    fn no_card_near(&self, rect: &Rect) -> bool {
        let around = rect.grown(1);
        (around.y..around.bottom())
            .all(|y| (around.x..around.right()).all(|x| self.at(x, y).unwrap_or(0) != 1))
    }

    fn mark(&mut self, rect: &Rect, value: u8) {
        for y in rect.y..rect.bottom() {
            for x in rect.x..rect.right() {
                if self.region.contains(x, y) {
                    let index = (y - self.region.y) * self.region.w + (x - self.region.x);
                    self.cells[index as usize] = value;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::layout::layout;
    use crate::map::zoom::Weights;

    #[test]
    fn a_card_says_a_folder_s_files_and_a_file_s_size() {
        let mut graph = Graph::new("demo");
        for path in ["src/main.rs", "src/lib.rs", "src/ui/view.rs", "a/b/c.rs"] {
            graph.file(path, 0);
        }
        let readme = graph.file("README.md", 0);
        graph.set_bytes(readme, 14_000);
        let of = |path: &str| {
            let id = graph.find(path).unwrap();
            (block_line(&graph, id), contents(&graph, id).join("|"))
        };
        let said = |block: &str, content: &str| (block.to_string(), content.to_string());
        assert_eq!(of("src"), said("src/ - 2 files", "1 folder, 2 files"));
        assert_eq!(of("a"), said("a/ - 1 folder", "1 folder"));
        assert_eq!(of("README.md"), said("README.md - 14 KB", "14 KB"));
    }

    #[test]
    fn a_box_grows_with_its_content() {
        let content = ["900 loc", "a line longer than the rest"].map(String::from);
        let (small, narrow, _) = boxed("lib.rs", &content, 1);
        let (large, wide, _) = boxed("lib.rs", &content, 3);
        assert_eq!(small, ["lib.rs", "900 loc"]);
        assert_eq!(large.len(), 3);
        assert!(wide > narrow);
        assert_eq!(cut("abcdefgh", 5), "abcd~");
    }

    fn scene_cards(graph: &Graph, focus: NodeId, width: usize, height: usize) -> Placement {
        let world = layout(graph);
        let sizes: Vec<u64> = graph.nodes().map(|(_, node)| node.bytes).collect();
        let weights = Weights::by_size(graph, &sizes).refocused(focus);
        let camera = Camera::fit(&world, focus, width, height);
        let scene = Scene {
            graph,
            layout: &world,
            weights: &weights,
            camera,
            width,
            height,
            focus,
        };
        place(&scene, None)
    }

    #[test]
    fn cards_never_overlap_and_the_focus_is_always_drawn() {
        let mut graph = Graph::new("big");
        for index in 0..300 {
            let file = graph.file(&format!("d{}/e{}/f{index}.rs", index % 5, index % 11), 0);
            graph.set_bytes(file, 50 + index);
        }
        for (width, height) in [(160, 48), (60, 20), (20, 8)] {
            let placement = scene_cards(&graph, Graph::ROOT, width, height);
            assert_eq!(placement.cards[0].id, Graph::ROOT);
            for (i, a) in placement.cards.iter().enumerate() {
                for b in placement.cards.iter().skip(i + 1) {
                    assert!(!a.rect.intersects(&b.rect), "{a:?} and {b:?}");
                }
            }
        }
    }

    #[test]
    fn many_nodes_make_blips_and_few_make_boxes() {
        // one folder of many files: its files can't be summed up in subfolders, so most of
        // them are blocks and blips, and only the heaviest are boxes
        let mut graph = Graph::new("big");
        for index in 0..120 {
            let file = graph.file(&format!("d/f{index}.rs"), 0);
            graph.set_bytes(file, 20 + (index * 37) % 400);
        }
        let folder = graph.find("d").unwrap();
        let crowded = scene_cards(&graph, folder, 80, 24);
        let boxes = crowded.cards.iter().filter(|c| c.form == Form::Box).count();
        let blips = crowded
            .cards
            .iter()
            .filter(|c| c.form == Form::Blip)
            .count();
        assert!(
            boxes < 10 && blips > boxes * 4,
            "{boxes} boxes, {blips} blips"
        );
        let mut small = Graph::new("small");
        for index in 0..4 {
            small.file(&format!("f{index}.rs"), 0);
        }
        let roomy = scene_cards(&small, Graph::ROOT, 160, 48);
        assert!(roomy.cards.iter().all(|c| c.form == Form::Box), "{roomy:?}");
    }
}
