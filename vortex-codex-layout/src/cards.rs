//! Forms by weight: each node drawn gets the richest form its weight earns in the room it has.
//!
//! - **Box**: a card of text, its name on its first line, then what it says of itself, more of
//!   it the more room it gets (a folder: its folders and files, its lines of code, its heaviest
//!   children; a code file: its lines of code, its public functions, its types, its imports; a
//!   function: its signature, its callers and callees).
//! - **Block**: a blip that earned a label: the mark, then one line, never a path:
//!   `■ auth/ - 6 files`, `■ auth.rs - 124 loc`, `■ auth.jpg - 14 KB`.
//! - **Blip**: the mark alone (`■`), read with the cursor.
//!
//! Placement is greedy, by weight: the focus first, then the heaviest. Each takes the richest
//! form whose card overlaps no card placed before it (with a cell between them) and covers no
//! other node's point, except the points of its own descendants, which its card sums up (a
//! folder's box lists its heaviest files), and, for the two heaviest, the points of lighter
//! nodes: where many nodes crowd, most become blocks and blips and the heaviest stay boxes. A
//! node too small at this scale to be told from its parent (its whole disk under a column and a
//! half) is not a candidate: zooming in reveals it.
//!
//! The focused view places only its nodes (the focus, its children, its parent, its siblings),
//! all on the canvas, and none covers another: a card without room at its point takes the
//! nearest free cells around it (a few cells), or a smaller form. Its edges to nodes it doesn't
//! show end at [`Stub`]s on the canvas's border, one per far node, which are cards too (the
//! cursor reaches them).

use std::collections::{BTreeMap, HashMap};

use crate::graph::{EdgeKind, Graph, Kind, NodeId};
use crate::layout::{Layout, Rect};
use crate::zoom::{Camera, Lens, Weights};

/// The mark of a blip, and of a block before its line.
pub const BLIP: char = '■';
/// The mark of a line cut short.
pub const CUT: char = '~';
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
    /// The end of edges to a node the view doesn't show, on the canvas's border.
    Stub,
}

/// A node drawn: where (in canvas cells, possibly off the canvas) and what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub id: NodeId,
    pub form: Form,
    pub rect: Rect,
    /// A box's lines (its name first), a block's or a stub's one line, nothing for a blip.
    pub lines: Vec<String>,
}

/// The end of the edges to a node the view doesn't show: `→ vortex-view/ 278` on the canvas's
/// border, in the direction of the node, pointing outward, with the count of its edges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stub {
    /// The far node.
    pub far: NodeId,
    /// Its edges' counts, summed.
    pub count: u32,
    pub rect: Rect,
    pub text: String,
    /// Where the count starts in the text (in characters).
    pub count_at: usize,
}

/// What the graph says of each node beyond its own fields: its links, counted once per edge,
/// for the cards and the info line. Made once per graph.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    imports_in: Vec<u32>,
    imports_out: Vec<u32>,
    calls_in: Vec<u32>,
    calls_out: Vec<u32>,
}

impl Facts {
    pub fn new(graph: &Graph) -> Self {
        let len = graph.len();
        let mut facts = Self {
            imports_in: vec![0; len],
            imports_out: vec![0; len],
            calls_in: vec![0; len],
            calls_out: vec![0; len],
        };
        for edge in graph.edges() {
            let (ins, outs) = match edge.kind {
                EdgeKind::Imports => (&mut facts.imports_in, &mut facts.imports_out),
                EdgeKind::Calls => (&mut facts.calls_in, &mut facts.calls_out),
                _ => continue,
            };
            // every node an edge leaves or enters, up to the one holding both ends
            for node in graph.ancestors(edge.from) {
                if graph.contains(node, edge.to) {
                    break;
                }
                outs[node.index()] += 1;
            }
            for node in graph.ancestors(edge.to) {
                if graph.contains(node, edge.from) {
                    break;
                }
                ins[node.index()] += 1;
            }
        }
        facts
    }

    /// Import edges into and out of `id` (with everything under it).
    pub fn imports(&self, id: NodeId) -> (u32, u32) {
        (
            self.imports_in.get(id.index()).copied().unwrap_or(0),
            self.imports_out.get(id.index()).copied().unwrap_or(0),
        )
    }

    /// Callers and callees of `id` (with everything under it): call edges in and out.
    pub fn calls(&self, id: NodeId) -> (u32, u32) {
        (
            self.calls_in.get(id.index()).copied().unwrap_or(0),
            self.calls_out.get(id.index()).copied().unwrap_or(0),
        )
    }
}

/// `1234` as `1234`, `12345` as `12.3k`, `1234567` as `1.2M`.
pub fn count(n: u64) -> String {
    match n {
        0..=9_999 => n.to_string(),
        10_000..=999_999 => format!("{:.1}k", n as f64 / 1000.0),
        _ => format!("{:.1}M", n as f64 / 1_000_000.0),
    }
}

/// A size on disk: `512 B`, `14 KB`, `1.2 MB`.
pub fn size(bytes: u64) -> String {
    match bytes {
        0..=1023 => format!("{bytes} B"),
        1024..=1_048_575 => format!("{} KB", (bytes + 512) / 1024),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{} {}", count(n), if n == 1 { one } else { many })
}

/// The lines of code of a node and everything under it (a file's own; a symbol's own).
fn lines_of(graph: &Graph, id: NodeId) -> u64 {
    graph.total_lines(id)
}

/// What a folder holding another repository says before its contents are scanned.
pub const NOT_SCANNED: &str = "repository, not scanned";

/// A node's name as a card says it: a folder ends with `/`, something possibly incomplete
/// with ` ?`.
pub fn title(graph: &Graph, id: NodeId) -> String {
    let node = graph.node(id);
    let mut name = node.name.clone();
    if node.kind == Kind::Folder {
        name.push('/');
    }
    if node.kind == Kind::Member && node.callable && node.detail.is_none() {
        name.push_str("()");
    }
    if node.incomplete {
        name.push_str(" ?");
    }
    name
}

/// Children of `id` of a kind, with their lines of code, heaviest first.
fn heaviest(graph: &Graph, id: NodeId) -> Vec<(NodeId, u64)> {
    let mut children: Vec<(NodeId, u64)> = graph
        .node(id)
        .children
        .iter()
        .filter(|&&child| matches!(graph.node(child).kind, Kind::Folder | Kind::File))
        .map(|&child| (child, lines_of(graph, child)))
        .collect();
    children.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| graph.node(a.0).name.cmp(&graph.node(b.0).name))
    });
    children
}

/// The symbols of a file (or type) in its order, depth first.
fn symbols(graph: &Graph, id: NodeId, out: &mut Vec<NodeId>) {
    for &child in &graph.node(id).children {
        if graph.node(child).kind.is_inside_file() {
            out.push(child);
            symbols(graph, child, out);
        }
    }
}

/// The lines a box of `id` shows under its name, most telling first.
pub fn contents(graph: &Graph, facts: &Facts, id: NodeId) -> Vec<String> {
    let node = graph.node(id);
    let mut lines = Vec::new();
    match node.kind {
        Kind::Folder if node.unscanned => lines.push(NOT_SCANNED.to_string()),
        Kind::Repo | Kind::Folder => {
            let (folders, files) = node
                .children
                .iter()
                .fold((0, 0), |(f, l), &child| match graph.node(child).kind {
                    Kind::Folder => (f + 1, l),
                    Kind::File => (f, l + 1),
                    _ => (f, l),
                });
            let mut counts = Vec::new();
            if folders > 0 {
                counts.push(plural(folders, "folder", "folders"));
            }
            if files > 0 || folders == 0 {
                counts.push(plural(files, "file", "files"));
            }
            lines.push(counts.join(", "));
            let loc = lines_of(graph, id);
            if loc > 0 {
                lines.push(format!("{} loc", count(loc)));
            }
            for (child, loc) in heaviest(graph, id).into_iter().take(MAX_LINES) {
                if loc == 0 {
                    break;
                }
                lines.push(format!("{} {}", title(graph, child), count(loc)));
            }
        }
        Kind::File if node.lines > 0 => {
            lines.push(format!("{} loc", count(node.lines as u64)));
            let mut all = Vec::new();
            symbols(graph, id, &mut all);
            let functions: Vec<NodeId> = all
                .iter()
                .copied()
                .filter(|&s| graph.node(s).callable)
                .collect();
            let knows_public = all.iter().any(|&s| graph.node(s).public.is_some());
            let public: Vec<NodeId> = if knows_public {
                functions
                    .iter()
                    .copied()
                    .filter(|&s| graph.node(s).public == Some(true))
                    .collect()
            } else {
                // without visibility, the functions at the top of the file
                functions
                    .iter()
                    .copied()
                    .filter(|&s| graph.node(s).parent == Some(id))
                    .collect()
            };
            for &function in public.iter().take(4) {
                lines.push(format!("fn {}", graph.node(function).name));
            }
            if public.len() > 4 {
                lines.push(format!("+{} more", public.len() - 4));
            }
            let types: Vec<NodeId> = graph
                .node(id)
                .children
                .iter()
                .copied()
                .filter(|&s| graph.node(s).kind == Kind::Type)
                .collect();
            if !types.is_empty() {
                let names: Vec<&str> = types
                    .iter()
                    .take(3)
                    .map(|&t| graph.node(t).name.as_str())
                    .collect();
                let more = types.len().saturating_sub(3);
                lines.push(if more > 0 {
                    format!("{} +{more}", names.join(", "))
                } else {
                    names.join(", ")
                });
            }
            let (importers, imports) = facts.imports(id);
            if imports + importers > 0 {
                lines.push(format!(
                    "{}, {}",
                    plural(imports as u64, "import", "imports"),
                    plural(importers as u64, "importer", "importers")
                ));
            }
        }
        Kind::File => lines.push(size(node.bytes)),
        Kind::Type => {
            if let Some(detail) = &node.detail {
                lines.push(detail.clone());
            }
            let methods = node
                .children
                .iter()
                .filter(|&&child| graph.node(child).callable)
                .count() as u64;
            if methods > 0 {
                lines.push(plural(methods, "method", "methods"));
            }
            let (callers, callees) = facts.calls(id);
            if callers + callees > 0 {
                lines.push(format!(
                    "{}, {}",
                    plural(callers as u64, "caller", "callers"),
                    plural(callees as u64, "callee", "callees")
                ));
            }
        }
        Kind::Member => {
            if let Some(detail) = &node.detail {
                lines.push(detail.clone());
            }
            if node.callable {
                let (callers, callees) = facts.calls(id);
                lines.push(format!(
                    "{}, {}",
                    plural(callers as u64, "caller", "callers"),
                    plural(callees as u64, "callee", "callees")
                ));
            }
            if node.lines > 1 {
                lines.push(format!("{} loc", count(node.lines as u64)));
            }
        }
        Kind::Dependency => {
            lines.push("package".to_string());
            let (importers, _) = facts.imports(id);
            if importers > 0 {
                lines.push(plural(importers as u64, "importer", "importers"));
            }
        }
    }
    lines.retain(|line| !line.is_empty());
    lines
}

/// A block's one line: the name and the one thing that says most of it.
pub fn block_line(graph: &Graph, facts: &Facts, id: NodeId) -> String {
    let node = graph.node(id);
    let what = match node.kind {
        Kind::Folder if node.unscanned => NOT_SCANNED.to_string(),
        Kind::Repo | Kind::Folder => {
            let files = node
                .children
                .iter()
                .filter(|&&child| graph.node(child).kind == Kind::File)
                .count() as u64;
            let folders = node
                .children
                .iter()
                .filter(|&&child| graph.node(child).kind == Kind::Folder)
                .count() as u64;
            if files > 0 || folders == 0 {
                plural(files, "file", "files")
            } else {
                plural(folders, "folder", "folders")
            }
        }
        Kind::File if node.lines > 0 => format!("{} loc", count(node.lines as u64)),
        Kind::File => size(node.bytes),
        Kind::Type => {
            let methods = node
                .children
                .iter()
                .filter(|&&child| graph.node(child).callable)
                .count() as u64;
            plural(methods, "method", "methods")
        }
        Kind::Member if node.callable => {
            let (callers, _) = facts.calls(id);
            plural(callers as u64, "caller", "callers")
        }
        Kind::Member => format!("{} loc", count(node.lines as u64)),
        Kind::Dependency => "package".to_string(),
    };
    cut(&format!("{} - {what}", title(graph, id)), MAX_BLOCK)
}

/// `text` cut to `width` characters, the last one [`CUT`] when cut.
pub fn cut(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    let mut out: String = text.chars().take(width.saturating_sub(1)).collect();
    out.push(CUT);
    out
}

/// A box's lines (name and up to `content` lines) and its size in cells.
pub(crate) fn boxed(title: &str, contents: &[String], content: usize) -> (Vec<String>, i32, i32) {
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
    /// Candidates summed up by a card that covers them.
    pub covered: usize,
    /// Candidates without room for even a blip.
    pub hidden: usize,
    /// The stubs of the focused view (each also a card).
    pub stubs: Vec<Stub>,
    /// Stubs without room on the border.
    pub stubs_hidden: usize,
}

impl Placement {
    pub fn card(&self, id: NodeId) -> Option<&Card> {
        self.by_node.get(&id).map(|&index| &self.cards[index])
    }

    /// The node drawn nearest `id` up its ancestors (itself if drawn).
    pub fn drawn_ancestor(&self, graph: &Graph, id: NodeId) -> Option<NodeId> {
        graph
            .ancestors(id)
            .find(|node| self.by_node.contains_key(node))
    }
}

/// What a placement looks at.
pub struct Scene<'a> {
    pub graph: &'a Graph,
    pub layout: &'a Layout,
    pub facts: &'a Facts,
    pub weights: &'a Weights,
    pub camera: Camera,
    pub width: usize,
    pub height: usize,
    pub focus: NodeId,
    /// The focused view's lens and nodes; `None` for the expanded view.
    pub focused: Option<(&'a Lens, &'a [NodeId])>,
}

/// Offsets a card may take from its point in the focused view, the nearest first (a row counts
/// as two columns): a box a little, a block or a blip more.
fn nudges(form: Form, focused: bool) -> Vec<(i32, i32)> {
    if !focused {
        return vec![(0, 0)];
    }
    let (dx, dy) = match form {
        Form::Box => (4, 1),
        Form::Block => (8, 2),
        _ => (8, 3),
    };
    let mut out: Vec<(i32, i32)> = (-dy..=dy)
        .flat_map(|y| (-dx..=dx).map(move |x| (x, y)))
        .collect();
    out.sort_by_key(|&(x, y)| (x.abs() + 2 * y.abs(), y, x));
    out
}

/// `rect` moved inside the canvas, a cell from its border (left for the stubs).
fn inside(rect: Rect, width: i32, height: i32) -> Rect {
    let x = rect.x.min(width - 1 - rect.w).max(1);
    let y = rect.y.min(height - 1 - rect.h).max(1);
    Rect::new(x, y, rect.w, rect.h)
}

/// Places the cards of `scene`.
pub fn place(scene: &Scene) -> Placement {
    let Scene {
        graph,
        layout,
        facts,
        weights,
        camera,
        width,
        height,
        focus,
        focused,
    } = *scene;
    let (w, h) = (width as i32, height as i32);
    // the region placed: the canvas and one canvas around it; the focused view's, the canvas
    let region = if focused.is_some() {
        Rect::new(0, 0, w, h)
    } else {
        Rect::new(-w, -h, 3 * w, 3 * h)
    };
    let mut candidates: Vec<(NodeId, (i32, i32))> = Vec::new();
    if let Some((lens, shown)) = focused {
        for &id in shown {
            let Some(point) = layout.point(id) else {
                continue;
            };
            let (x, y) = lens.to_canvas(point);
            candidates.push((id, (x.floor() as i32, y.floor() as i32)));
        }
    } else {
        for (id, _) in graph.nodes() {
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
            placement.covered += 1;
            continue;
        }
        let is_focus = id == focus;
        // may this card cover the point of `other`? (never in the focused view: it shows all
        // of its nodes)
        let may_cover = |other: NodeId| {
            if focused.is_some() || other == focus || rank.get(&other).is_some_and(|&r| r < index) {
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
        let name = title(graph, id);
        let content = contents(graph, facts, id);
        // the rect at the nearest offset from the point where it fits
        let try_at = |form: Form, rect: Rect, grid: &Occupancy| -> Option<(Rect, Vec<NodeId>)> {
            nudges(form, focused.is_some())
                .into_iter()
                .find_map(|(dx, dy)| {
                    let mut rect = Rect::new(rect.x + dx, rect.y + dy, rect.w, rect.h);
                    if focused.is_some() {
                        rect = inside(rect, w, h);
                    }
                    fits(&rect, grid).map(|under| (rect, under))
                })
        };
        let mut chosen = None;
        for lines in (0..=content.len().min(MAX_LINES)).rev() {
            let (text, bw, bh) = boxed(&name, &content, lines);
            let rect = Rect::new(cx - bw / 2, cy - bh / 2, bw, bh);
            if let Some((rect, under)) = try_at(Form::Box, rect, &grid) {
                chosen = Some((Form::Box, rect, text, under));
                break;
            }
        }
        if chosen.is_none() && is_focus && focused.is_none() {
            // the focus stays a box, a small one: over the points of its own children if it
            // must (they are the ones nearest it, summed up in it)
            for lines in (0..=content.len().min(1)).rev() {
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
        if chosen.is_none() {
            let line = format!("{BLIP} {}", block_line(graph, facts, id));
            let bw = line.chars().count() as i32;
            // the mark on the point, the line after it
            let rect = Rect::new(cx, cy, bw, 1);
            if let Some((rect, under)) = try_at(Form::Block, rect, &grid) {
                chosen = Some((Form::Block, rect, vec![line], under));
            }
        }
        if chosen.is_none() {
            let found = nudges(Form::Blip, focused.is_some())
                .into_iter()
                .map(|(dx, dy)| {
                    let rect = Rect::new(cx + dx, cy + dy, 1, 1);
                    if focused.is_some() {
                        inside(rect, w, h)
                    } else {
                        rect
                    }
                })
                .find(|rect| grid.free(rect) && grid.no_card_near(rect));
            if let Some(rect) = found {
                chosen = Some((Form::Blip, rect, Vec::new(), Vec::new()));
            }
        }
        let Some((form, rect, lines, under)) = chosen else {
            placement.hidden += 1;
            continue;
        };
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
    if let Some((lens, _)) = focused {
        let wants = stub_wants(graph, &placement, focus);
        let origin = placement
            .card(focus)
            .map(|card| {
                let (x, y) = card.rect.center();
                (x as f64, y as f64)
            })
            .unwrap_or((w as f64 / 2.0, h as f64 / 2.0));
        let wants: Vec<(NodeId, u32, (f64, f64))> = wants
            .into_iter()
            .filter_map(|(far, count)| Some((far, count, lens.to_canvas(layout.point(far)?))))
            .collect();
        let (stubs, hidden) = place_stubs(graph, &placement.cards, &wants, origin, width, height);
        placement.stubs_hidden = hidden;
        for stub in &stubs {
            placement.by_node.insert(stub.far, placement.cards.len());
            placement.cards.push(Card {
                id: stub.far,
                form: Form::Stub,
                rect: stub.rect,
                lines: vec![stub.text.clone()],
            });
        }
        placement.stubs = stubs;
    }
    placement
}

/// The node standing for `id` seen from a view of the system of `parent`: the child of their
/// nearest common ancestor that holds `id` (`vortex-view/` for a file in it, seen from
/// `vortex-codex-layout/src/`).
pub fn far_node(graph: &Graph, parent: NodeId, id: NodeId) -> NodeId {
    graph
        .ancestors(id)
        .find(|&node| {
            node != parent
                && graph
                    .node(node)
                    .parent
                    .is_some_and(|up| graph.contains(up, parent))
        })
        .unwrap_or(id)
}

/// The far nodes of the focused view's edges to nodes it doesn't show, with their counts: an
/// edge from the focus or a child to a node outside the focus's parent (the repository, for the
/// repository), or in a package not shown; calls only from a function drawn.
fn stub_wants(graph: &Graph, placement: &Placement, focus: NodeId) -> Vec<(NodeId, u32)> {
    let top = graph.node(focus).parent.unwrap_or(Graph::ROOT);
    let mut counts: BTreeMap<NodeId, u32> = BTreeMap::new();
    for edge in graph.edges() {
        if !matches!(edge.kind, EdgeKind::Imports | EdgeKind::Calls) {
            continue;
        }
        for (near, far) in [(edge.from, edge.to), (edge.to, edge.from)] {
            let stand = far_node(graph, top, far);
            let package =
                graph.node(stand).kind == Kind::Dependency && placement.card(stand).is_none();
            if graph.contains(top, far) && !package {
                continue;
            }
            let Some(near) = placement.drawn_ancestor(graph, near) else {
                continue;
            };
            // the focus's own connections: from it or a child
            if graph.contains(near, far) || !graph.contains(focus, near) {
                continue;
            }
            if edge.kind == EdgeKind::Calls && !graph.node(near).kind.is_inside_file() {
                continue;
            }
            *counts.entry(stand).or_insert(0) += edge.count;
        }
    }
    let mut wants: Vec<(NodeId, u32)> = counts.into_iter().collect();
    wants.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    wants
}

/// Places stubs on the border of a canvas of `width` by `height` around `cards` (those on the
/// canvas count): each where the line from `origin` to its target (a canvas position, often
/// off the canvas) crosses the border, or the nearest free place along that side; the heaviest
/// first. Returns the stubs and how many had no room.
pub fn place_stubs(
    graph: &Graph,
    cards: &[Card],
    wants: &[(NodeId, u32, (f64, f64))],
    origin: (f64, f64),
    width: usize,
    height: usize,
) -> (Vec<Stub>, usize) {
    let (w, h) = (width as i32, height as i32);
    let mut grid = Occupancy::new(Rect::new(0, 0, w, h));
    for card in cards {
        grid.mark(&card.rect, 1);
    }
    let mut stubs = Vec::new();
    let mut hidden = 0;
    for &(far, count, (tx, ty)) in wants {
        let (mut dx, dy) = (tx - origin.0, ty - origin.1);
        if dx == 0.0 && dy == 0.0 {
            dx = 1.0;
        }
        let (right, bottom) = ((w - 1) as f64, (h - 1) as f64);
        let t_x = if dx > 0.0 {
            (right - origin.0) / dx
        } else if dx < 0.0 {
            -origin.0 / dx
        } else {
            f64::INFINITY
        };
        let t_y = if dy > 0.0 {
            (bottom - origin.1) / dy
        } else if dy < 0.0 {
            -origin.1 / dy
        } else {
            f64::INFINITY
        };
        let t = t_x.min(t_y);
        let (bx, by) = (
            (origin.0 + dx * t).round() as i32,
            (origin.1 + dy * t).round() as i32,
        );
        let horizontal = t_x <= t_y;
        let arrow = match (horizontal, dx > 0.0, dy > 0.0) {
            (true, true, _) => '→',
            (true, false, _) => '←',
            (false, _, true) => '↓',
            (false, _, false) => '↑',
        };
        let number = count.to_string();
        let name = cut(&title(graph, far), MAX_BLOCK - number.len() - 3);
        let text = format!("{arrow} {name} {number}");
        let len = text.chars().count() as i32;
        if len > w {
            hidden += 1;
            continue;
        }
        let rect_at = |along: i32| -> Rect {
            match arrow {
                '→' => Rect::new(w - len, along, len, 1),
                '←' => Rect::new(0, along, len, 1),
                '↑' => Rect::new(along.clamp(0, w - len), 0, len, 1),
                _ => Rect::new(along.clamp(0, w - len), h - 1, len, 1),
            }
        };
        let (start, end) = if horizontal {
            (by.clamp(0, h - 1), h)
        } else {
            ((bx - len / 2).clamp(0, w - len), w - len + 1)
        };
        let found = (0..2 * end.max(1)).find_map(|step| {
            let offset = if step % 2 == 0 {
                step / 2
            } else {
                -(step / 2 + 1)
            };
            let along = start + offset;
            if along < 0 || along >= end {
                return None;
            }
            let rect = rect_at(along);
            grid.free(&rect.grown(1)).then_some(rect)
        });
        let Some(rect) = found else {
            hidden += 1;
            continue;
        };
        grid.mark(&rect, 1);
        stubs.push(Stub {
            far,
            count,
            rect,
            count_at: text.chars().count() - number.len(),
            text,
        });
    }
    (stubs, hidden)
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
    use crate::layout::layout;
    use crate::zoom::Weights;

    fn demo() -> Graph {
        let mut graph = Graph::new("demo");
        let main = graph.file("src/main.rs", 120);
        let lib = graph.file("src/lib.rs", 900);
        graph.file("src/ui/view.rs", 400);
        let readme = graph.file("README.md", 0);
        graph.set_bytes(readme, 14_000);
        let run = graph.symbol(lib, Kind::Member, "run", 30);
        graph.set_callable(run, true);
        graph.set_public(run, Some(true));
        let helper = graph.symbol(lib, Kind::Member, "helper", 10);
        graph.set_callable(helper, true);
        graph.set_public(helper, Some(false));
        let app = graph.symbol(lib, Kind::Type, "App", 40);
        graph.edge(main, lib, EdgeKind::Imports, 3, false);
        graph.edge(run, helper, EdgeKind::Calls, 2, false);
        let _ = app;
        graph
    }

    #[test]
    fn blocks_say_one_thing_and_never_a_path() {
        let graph = demo();
        let facts = Facts::new(&graph);
        let line = |path: &str| block_line(&graph, &facts, graph.find(path).unwrap());
        assert_eq!(line("src"), "src/ - 2 files");
        assert_eq!(line("src/lib.rs"), "lib.rs - 900 loc");
        assert_eq!(line("README.md"), "README.md - 14 KB");
        assert_eq!(line("src/lib.rs > run"), "run() - 0 callers");
        assert_eq!(line("src/lib.rs > helper"), "helper() - 1 caller");
    }

    #[test]
    fn a_code_file_lists_its_public_functions_then_types_then_imports() {
        let graph = demo();
        let facts = Facts::new(&graph);
        let lib = graph.find("src/lib.rs").unwrap();
        assert_eq!(
            contents(&graph, &facts, lib),
            ["900 loc", "fn run", "App", "0 imports, 1 importer"]
        );
        let src = graph.find("src").unwrap();
        assert_eq!(
            contents(&graph, &facts, src),
            [
                "1 folder, 2 files",
                "1420 loc",
                "lib.rs 900",
                "ui/ 400",
                "main.rs 120"
            ]
        );
    }

    #[test]
    fn a_box_grows_with_its_room() {
        let graph = demo();
        let facts = Facts::new(&graph);
        let lib = graph.find("src/lib.rs").unwrap();
        let content = contents(&graph, &facts, lib);
        let (small, _, h1) = boxed("lib.rs", &content, 1);
        let (large, _, h3) = boxed("lib.rs", &content, 3);
        assert_eq!(small, ["lib.rs", "900 loc"]);
        assert_eq!(large.len(), 4);
        assert!(h3 > h1);
        assert_eq!(cut("abcdefgh", 5), "abcd~");
    }

    fn scene_cards(graph: &Graph, focus: NodeId, width: usize, height: usize) -> Placement {
        let world = layout(graph);
        let facts = Facts::new(graph);
        let weights = Weights::new(graph, focus, &[EdgeKind::Imports, EdgeKind::Calls]);
        let camera = Camera::fit(&world, focus, width, height);
        place(&Scene {
            graph,
            layout: &world,
            facts: &facts,
            weights: &weights,
            camera,
            width,
            height,
            focus,
            focused: None,
        })
    }

    #[test]
    fn cards_never_overlap_and_the_focus_is_always_drawn() {
        let mut graph = Graph::new("big");
        for index in 0..300 {
            graph.file(
                &format!("d{}/e{}/f{index}.rs", index % 5, index % 11),
                50 + index,
            );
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
        for index in 0..400 {
            graph.file(&format!("d/f{index}.rs"), 20 + (index * 37) % 400);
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
            boxes <= 4 && blips > boxes * 4,
            "{boxes} boxes, {blips} blips"
        );
        let mut small = Graph::new("small");
        for index in 0..4 {
            small.file(&format!("f{index}.rs"), 80 + index * 40);
        }
        let roomy = scene_cards(&small, Graph::ROOT, 160, 48);
        assert!(roomy.cards.iter().all(|c| c.form == Form::Box), "{roomy:?}");
    }
}
