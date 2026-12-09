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

use std::collections::HashMap;

use crate::graph::{EdgeKind, Graph, Kind, NodeId};
use crate::layout::{Layout, Rect};
use crate::zoom::{Camera, Weights};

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

/// What the graph says of each node beyond its own fields: its links, counted once per edge,
/// for the cards and the info line. Made once per graph.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    imports_in: Vec<u32>,
    imports_out: Vec<u32>,
    calls_in: Vec<u32>,
    calls_out: Vec<u32>,
    /// The import and call edges by the node they leave (`from`) and the node they enter
    /// (`to`): each node's edges are `edges[starts[id]..starts[id + 1]]` (indices into the
    /// graph's edges), for the Index's sections and the minimap's relations.
    from: Links,
    to: Links,
    /// The weights of the constellation's cards that don't depend on its focus, counted once
    /// per graph ([`Weights::refocused`], [`Weights::around`]).
    pub weights: Weights,
}

/// Edge indices grouped by one end.
#[derive(Debug, Clone, Default)]
struct Links {
    starts: Vec<u32>,
    edges: Vec<u32>,
}

impl Links {
    fn new(graph: &Graph, end: impl Fn(&crate::graph::Edge) -> NodeId) -> Self {
        let len = graph.len();
        let mut starts = vec![0u32; len + 1];
        let linked =
            |edge: &crate::graph::Edge| matches!(edge.kind, EdgeKind::Imports | EdgeKind::Calls);
        for edge in graph.edges().iter().filter(|edge| linked(edge)) {
            starts[end(edge).index() + 1] += 1;
        }
        for i in 0..len {
            starts[i + 1] += starts[i];
        }
        let mut next = starts.clone();
        let mut edges = vec![0u32; starts[len] as usize];
        for (at, edge) in graph.edges().iter().enumerate() {
            if linked(edge) {
                let slot = &mut next[end(edge).index()];
                edges[*slot as usize] = at as u32;
                *slot += 1;
            }
        }
        Self { starts, edges }
    }

    fn of(&self, id: NodeId) -> &[u32] {
        match (self.starts.get(id.index()), self.starts.get(id.index() + 1)) {
            (Some(&start), Some(&end)) => &self.edges[start as usize..end as usize],
            _ => &[],
        }
    }
}

impl Facts {
    pub fn new(graph: &Graph) -> Self {
        let len = graph.len();
        let weights = Weights::shared(graph, &[EdgeKind::Imports, EdgeKind::Calls]);
        let mut facts = Self {
            imports_in: vec![0; len],
            imports_out: vec![0; len],
            calls_in: vec![0; len],
            calls_out: vec![0; len],
            from: Links::new(graph, |edge| edge.from),
            to: Links::new(graph, |edge| edge.to),
            weights: Weights::default(),
        };
        for edge in graph.edges() {
            let (ins, outs) = match edge.kind {
                EdgeKind::Imports => (&mut facts.imports_in, &mut facts.imports_out),
                EdgeKind::Calls => (&mut facts.calls_in, &mut facts.calls_out),
                _ => continue,
            };
            // every node an edge leaves or enters, up to the one holding both ends
            weights.up_to_common(edge.from, edge.to, |from_side, node| match from_side {
                true => outs[node.index()] += 1,
                false => ins[node.index()] += 1,
            });
        }
        facts.weights = weights;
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

    /// The edges of `kind` leaving `id` itself (not what is under it), as indices into the
    /// graph's edges.
    pub fn edges_out<'a>(
        &'a self,
        graph: &'a Graph,
        id: NodeId,
        kind: EdgeKind,
    ) -> impl Iterator<Item = &'a crate::graph::Edge> + 'a {
        self.from
            .of(id)
            .iter()
            .map(|&at| &graph.edges()[at as usize])
            .filter(move |edge| edge.kind == kind)
    }

    /// The edges of `kind` entering `id` itself.
    pub fn edges_in<'a>(
        &'a self,
        graph: &'a Graph,
        id: NodeId,
        kind: EdgeKind,
    ) -> impl Iterator<Item = &'a crate::graph::Edge> + 'a {
        self.to
            .of(id)
            .iter()
            .map(|&at| &graph.edges()[at as usize])
            .filter(move |edge| edge.kind == kind)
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
    } = *scene;
    let (w, h) = (width as i32, height as i32);
    // the region placed: the canvas and one canvas around it
    let region = Rect::new(-w, -h, 3 * w, 3 * h);
    let mut candidates: Vec<(NodeId, (i32, i32))> = Vec::new();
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
        let name = title(graph, id);
        let content = contents(graph, facts, id);
        // the rect at the nearest offset from the point where it fits
        let try_at = |rect: Rect, grid: &Occupancy| -> Option<(Rect, Vec<NodeId>)> {
            fits(&rect, grid).map(|under| (rect, under))
        };
        let mut chosen = None;
        for lines in (0..=content.len().min(MAX_LINES)).rev() {
            let (text, bw, bh) = boxed(&name, &content, lines);
            let rect = Rect::new(cx - bw / 2, cy - bh / 2, bw, bh);
            if let Some((rect, under)) = try_at(rect, &grid) {
                chosen = Some((Form::Box, rect, text, under));
                break;
            }
        }
        if chosen.is_none() && is_focus {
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
            if let Some((rect, under)) = try_at(rect, &grid) {
                chosen = Some((Form::Block, rect, vec![line], under));
            }
        }
        if chosen.is_none() {
            let rect = Rect::new(cx, cy, 1, 1);
            let found = (grid.free(&rect) && grid.no_card_near(&rect)).then_some(rect);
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
