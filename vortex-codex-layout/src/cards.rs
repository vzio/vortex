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

use crate::graph::{EdgeKind, Graph, Kind, NodeId, SymbolKind};
use crate::layout::{Layout, Rect};
use crate::standing::Standing;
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
    /// The edges by the node they leave (`from`) and the node they enter (`to`): each node's
    /// edges are `edges[starts[id]..starts[id + 1]]` (indices into the graph's edges), for the
    /// Index's sections and the minimap's relations.
    from: Links,
    to: Links,
    /// The import cycles between files (the Bibliography's `(cycle dependency)` marks).
    pub cycles: crate::cycles::Cycles,
    /// The weights of the Atlas's cards that don't depend on its focus, counted once
    /// per graph ([`Weights::refocused`], [`Weights::around`]).
    pub weights: Weights,
    /// How much each node weighs in the Index, and what stands aside.
    pub standing: Standing,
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
        for edge in graph.edges() {
            starts[end(edge).index() + 1] += 1;
        }
        for i in 0..len {
            starts[i + 1] += starts[i];
        }
        let mut next = starts.clone();
        let mut edges = vec![0u32; starts[len] as usize];
        for (at, edge) in graph.edges().iter().enumerate() {
            let slot = &mut next[end(edge).index()];
            edges[*slot as usize] = at as u32;
            *slot += 1;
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
            cycles: crate::cycles::Cycles::new(graph),
            weights: Weights::default(),
            standing: Standing::default(),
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
        facts.standing = Standing::new(graph, &facts.imports_in);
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

/// `1 caller`, `0 callers`, `12.3k callers`.
pub fn plural(n: u64, one: &str, many: &str) -> String {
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

/// The folders and files of `id` with their lines of code, heaviest first, those that stand aside
/// last.
fn heaviest(graph: &Graph, facts: &Facts, id: NodeId) -> Vec<(NodeId, u64)> {
    let mut children: Vec<(NodeId, u64)> = graph
        .node(id)
        .children
        .iter()
        .filter(|&&child| matches!(graph.node(child).kind, Kind::Folder | Kind::File))
        .map(|&child| (child, lines_of(graph, child)))
        .collect();
    let standing = &facts.standing;
    children.sort_by_key(|&(child, lines)| {
        let weight = std::cmp::Reverse((standing.weight(child), lines));
        (standing.is_aside(child), weight, &graph.node(child).name)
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
            for (child, loc) in heaviest(graph, facts, id).into_iter().take(MAX_LINES) {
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
            lines.extend(import_line(graph, facts, id));
        }
        Kind::File => lines.push(node.detail.clone().unwrap_or_else(|| size(node.bytes))),
        Kind::Type => {
            if let Some(detail) = &node.detail {
                lines.push(detail.clone());
            }
            match holds(graph, id) {
                Some(holds) => lines.push(holds),
                None if node.detail.is_none() => lines.push(kind_and_lines(graph, id)),
                None => {}
            }
            let (callers, callees) = facts.calls(id);
            if callers + callees > 0 {
                lines.extend(call_line(graph, facts, id));
            }
        }
        Kind::Member => {
            if let Some(detail) = &node.detail {
                lines.push(detail.clone());
            }
            if node.callable {
                lines.extend(call_line(graph, facts, id));
            }
            // a constant or a field says its type; without one, its lines
            if node.lines > 1 || (node.detail.is_none() && !node.callable) {
                lines.push(length(graph, id));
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

/// A code file's links by import, counted as the Bibliography's sections list them: the
/// distinct files that import it, and the distinct files it imports (`Ok`) once any import is
/// resolved; until then only tree-sitter's import sites are known (`Err`).
pub fn import_links(graph: &Graph, facts: &Facts, file: NodeId) -> (u64, Result<u64, u64>) {
    let importers = crate::sections::importers(graph, facts, file).len() as u64;
    let imports = if crate::sections::imports_resolved(graph, facts, file) {
        Ok(crate::sections::imports(graph, facts, file).len() as u64)
    } else {
        Err(graph.node(file).sites as u64)
    };
    (importers, imports)
}

/// What a code file's card says of its imports: `3 imports, 1 importer`, or, while only
/// the import sites are known, `6 import sites` (so they are never taken for the section's
/// count of files). `None` when there is nothing to say.
pub fn import_line(graph: &Graph, facts: &Facts, file: NodeId) -> Option<String> {
    let (importers, imports) = import_links(graph, facts, file);
    let imports = match imports {
        Ok(0) | Err(0) if importers == 0 => return None,
        Ok(files) => plural(files, "import", "imports"),
        Err(0) => plural(0, "import", "imports"),
        Err(sites) => plural(sites, "import site", "import sites"),
    };
    if importers == 0 && graph.node(file).unasked.importers {
        return Some(imports);
    }
    Some(format!(
        "{imports}, {}",
        plural(importers, "importer", "importers")
    ))
}

/// `2 callers, 0 callees` of a function or a type; without a side that shows none and that no
/// server has answered, `None` when that is both.
pub fn call_line(graph: &Graph, facts: &Facts, id: NodeId) -> Option<String> {
    let (callers, callees) = facts.calls(id);
    let (asked_in, asked_out) = calls_asked(graph, id);
    let sides = [
        (callers, asked_in, "caller", "callers"),
        (callees, asked_out, "callee", "callees"),
    ];
    let sides: Vec<String> = sides
        .into_iter()
        .filter(|(count, asked, ..)| *count > 0 || *asked)
        .map(|(count, _, one, many)| plural(count as u64, one, many))
        .collect();
    (!sides.is_empty()).then(|| sides.join(", "))
}

/// Whether the callers and the callees of `id`, a function or a type with its methods, were
/// all answered.
fn calls_asked(graph: &Graph, id: NodeId) -> (bool, bool) {
    let node = graph.node(id);
    let own = (!node.unasked.callers, !node.unasked.callees);
    node.children.iter().fold(own, |asked, &child| {
        let below = calls_asked(graph, child);
        (asked.0 && below.0, asked.1 && below.1)
    })
}

/// What a container holds, when it says so: a module its items (`module, 3 items`), a type its
/// methods (`4 methods`); `None` for a type without methods (never `0 methods`).
pub fn holds(graph: &Graph, id: NodeId) -> Option<String> {
    let node = graph.node(id);
    if node.what == SymbolKind::Module {
        let items = node.children.len() as u64;
        return Some(match items {
            0 => "module".to_string(),
            n => format!("module, {}", plural(n, "item", "items")),
        });
    }
    let methods = node
        .children
        .iter()
        .filter(|&&child| graph.node(child).callable)
        .count() as u64;
    (methods > 0).then(|| plural(methods, "method", "methods"))
}

/// What a symbol is and how long: `struct, 12 loc`, or `12 loc` when its kind is unknown.
pub fn kind_and_lines(graph: &Graph, id: NodeId) -> String {
    let node = graph.node(id);
    let lines = format!("{} loc", count(node.lines as u64));
    match node.what.label() {
        "" => lines,
        what => format!("{what}, {lines}"),
    }
}

/// A symbol's lines, and of a function how many ways there are through it, its branches and one
/// more: `120 loc, 34 branches`. The branches only where the language's query counts them.
pub fn length(graph: &Graph, id: NodeId) -> String {
    let node = graph.node(id);
    let mut length = format!("{} loc", count(node.lines as u64));
    if let Some(branches) = node.branches.filter(|_| node.callable) {
        let branches = plural(branches as u64 + 1, "branch", "branches");
        length += &format!(", {branches}");
    }
    length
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
        Kind::File => node.detail.clone().unwrap_or_else(|| size(node.bytes)),
        Kind::Type => holds(graph, id)
            .or_else(|| node.detail.clone())
            .unwrap_or_else(|| kind_and_lines(graph, id)),
        Kind::Member if node.callable => {
            let (callers, _) = facts.calls(id);
            match callers == 0 && node.unasked.callers {
                true if node.lines == 0 => return cut(&title(graph, id), MAX_BLOCK),
                true => format!("{} loc", count(node.lines as u64)),
                false => plural(callers as u64, "caller", "callers"),
            }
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

/// The mark that leading folders were dropped from a path.
pub const MORE: &str = ".../";

/// A path trimmed to `width` characters at whole segments: the leading folders give way to
/// `.../` (`.../auth/login.rs`), as many trailing ones kept as fit, and the last one (the file's
/// name, or the folder's) always whole. When not even `.../name` fits, the name alone; only
/// when the name alone is wider than `width` is it cut, at its end, with [`CUT`]. A trailing
/// `/` (a folder) and a leading `.../` (an already trimmed path) are kept as they are.
pub fn trim_path(path: &str, width: usize) -> String {
    let length = |text: &str| text.chars().count();
    if length(path) <= width {
        return path.to_string();
    }
    let bare = path.strip_prefix(MORE).unwrap_or(path);
    let tail = if bare.ends_with('/') { "/" } else { "" };
    let parts: Vec<&str> = bare.trim_end_matches('/').split('/').collect();
    // the most trailing segments that fit after `.../`, at least the last
    for from in 1..parts.len() {
        let rest = parts[from..].join("/") + tail;
        if length(MORE) + length(&rest) <= width {
            return format!("{MORE}{rest}");
        }
    }
    let name = parts.last().copied().unwrap_or("").to_string() + tail;
    cut(&name, width)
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

/// A node's form held through an animation ([`Held`]), richest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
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
    /// The form held for `id`, if it was a candidate since the animation began.
    pub fn get(&self, id: NodeId) -> Option<Hold> {
        self.forms.get(&id).copied()
    }

    pub fn is_empty(&self) -> bool {
        self.forms.is_empty()
    }
}

/// Places the cards of `scene`.
pub fn place(scene: &Scene) -> Placement {
    place_held(scene, None)
}

/// Places the cards of `scene` with the forms `held` allows, and holds the forms chosen.
pub fn place_holding(scene: &Scene, held: &mut Held) -> Placement {
    place_held(scene, Some(held))
}

fn place_held(scene: &Scene, mut held: Option<&mut Held>) -> Placement {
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
        // the focus is never held: it stays the box it is at rest
        let hold = held
            .as_ref()
            .filter(|_| !is_focus)
            .and_then(|held| held.get(id));
        if hold == Some(Hold::Hidden) {
            placement.hidden += 1;
            continue;
        }
        let most_lines = Hold::allows_box(hold);
        let name = title(graph, id);
        let content = contents(graph, facts, id);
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
            let line = format!("{BLIP} {}", block_line(graph, facts, id));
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
            placement.hidden += 1;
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
    use crate::layout::layout;
    use crate::zoom::Weights;

    #[test]
    fn none_is_said_only_once_it_was_answered() {
        let mut graph = Graph::new("demo");
        let file = graph.file("src/lib.rs", 100);
        let run = graph.symbol(file, Kind::Member, "run", 12);
        let other = graph.symbol(file, Kind::Member, "other", 5);
        graph.set_callable(run, true);
        graph.set_callable(other, true);
        graph.set_sites(file, 4);
        let unasked = |callers, callees, importers| crate::Unasked {
            callers,
            callees,
            importers,
        };
        graph.set_unasked(run, unasked(true, true, false));
        graph.set_unasked(file, unasked(false, false, true));
        let facts = Facts::new(&graph);
        assert_eq!(call_line(&graph, &facts, run), None);
        assert_eq!(block_line(&graph, &facts, run), "run() - 12 loc");
        assert_eq!(import_line(&graph, &facts, file).unwrap(), "4 import sites");
        let said = |id| crate::describe(&graph, &facts, id);
        assert!(!said(run).contains("caller"), "{}", said(run));
        assert!(!said(file).contains("importer"), "{}", said(file));
        // the callees answered: only they are said
        graph.set_unasked(run, unasked(true, false, false));
        let facts = Facts::new(&graph);
        assert_eq!(call_line(&graph, &facts, run).unwrap(), "0 callees");
        // a caller seen is one, whatever else there may be
        graph.edge(other, run, EdgeKind::Calls, 1, false);
        let facts = Facts::new(&graph);
        assert_eq!(
            call_line(&graph, &facts, run).unwrap(),
            "1 caller, 0 callees"
        );
        assert_eq!(block_line(&graph, &facts, run), "run() - 1 caller");
    }

    #[test]
    fn only_one_is_singular() {
        assert_eq!(plural(1, "caller", "callers"), "1 caller");
        assert_eq!(plural(0, "caller", "callers"), "0 callers");
        assert_eq!(plural(2, "caller", "callers"), "2 callers");
        assert_eq!(plural(12_345, "caller", "callers"), "12.3k callers");
    }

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

    #[test]
    fn a_card_counts_the_files_its_section_lists_and_the_sites_until_then() {
        use crate::sections::{section, SectionKind};
        let mut graph = Graph::new("demo");
        let main = graph.file("src/main.rs", 100);
        let a = graph.file("src/a.rs", 50);
        let b = graph.file("src/b.rs", 50);
        let c = graph.file("src/c.rs", 50);
        let a_one = graph.symbol(a, Kind::Member, "one", 3);
        let a_two = graph.symbol(a, Kind::Member, "two", 3);
        let b_one = graph.symbol(b, Kind::Member, "one", 3);
        graph.set_sites(main, 6);
        // only tree-sitter's sites so far
        let facts = Facts::new(&graph);
        assert_eq!(
            import_line(&graph, &facts, main).unwrap(),
            "6 import sites, 0 importers"
        );
        // six sites resolve to three files (two of them to symbols of the same file)
        for (to, count) in [(a_one, 2), (a_two, 1), (b_one, 1), (c, 2)] {
            graph.edge(main, to, EdgeKind::Imports, count, false);
        }
        let facts = Facts::new(&graph);
        assert_eq!(
            import_line(&graph, &facts, main).unwrap(),
            "3 imports, 0 importers"
        );
        assert_eq!(
            section(&graph, &facts, main, SectionKind::Imports).count(),
            3
        );
        assert_eq!(
            contents(&graph, &facts, main),
            ["100 loc", "3 imports, 0 importers"].map(String::from)
        );
        // importers likewise: distinct files, not edges
        assert_eq!(
            import_line(&graph, &facts, a).unwrap(),
            "0 imports, 1 importer"
        );
        assert_eq!(
            describe_importers(&graph, &facts, a),
            section(&graph, &facts, a, SectionKind::ImportedBy).count() as u64
        );
    }

    fn describe_importers(graph: &Graph, facts: &Facts, file: NodeId) -> u64 {
        import_links(graph, facts, file).0
    }

    #[test]
    fn trimmed_paths_drop_whole_segments_and_keep_the_name() {
        let path = "vortex-term/src/codex/screen.rs";
        assert_eq!(trim_path(path, 40), path);
        assert_eq!(trim_path(path, 31), path);
        assert_eq!(trim_path(path, 30), ".../src/codex/screen.rs");
        assert_eq!(trim_path(path, 23), ".../src/codex/screen.rs");
        assert_eq!(trim_path(path, 22), ".../codex/screen.rs");
        assert_eq!(trim_path(path, 19), ".../codex/screen.rs");
        assert_eq!(trim_path(path, 18), ".../screen.rs");
        assert_eq!(trim_path(path, 13), ".../screen.rs");
        // not even `.../name`: the name alone, whole
        assert_eq!(trim_path(path, 12), "screen.rs");
        assert_eq!(trim_path(path, 9), "screen.rs");
        // a name longer than the width is cut at its end, as a last resort
        assert_eq!(trim_path(path, 8), "screen.~");
        assert_eq!(
            trim_path("a/averyveryverylongname.rs", 14),
            "averyveryvery~"
        );
        assert_eq!(trim_path("a/b/c.rs", 1), "~");
        // a trimmed path trims again, a folder keeps its slash
        assert_eq!(
            trim_path(".../src/modules/auth/login.rs", 24),
            ".../auth/login.rs"
        );
        assert_eq!(trim_path("vortex-codex-layout/src/", 12), ".../src/");
        assert_eq!(trim_path("vortex-codex-layout/src/", 5), "src/");
        // never a name cut in the middle of a path
        for width in 1..40 {
            let text = trim_path(path, width);
            assert!(text.chars().count() <= width, "{text}");
            assert!(!text.contains(".../") || !text.contains(CUT), "{text}");
        }
    }

    #[test]
    fn a_module_says_what_it_holds_and_never_zero_methods() {
        let mut graph = Graph::new("demo");
        let file = graph.file("src/lib.rs", 200);
        let module = graph.symbol(file, Kind::Type, "cycles", 60);
        graph.set_what(module, SymbolKind::Module);
        for name in ["one", "two", "three"] {
            graph.symbol(module, Kind::Member, name, 5);
        }
        let facts = Facts::new(&graph);
        assert!(contents(&graph, &facts, module).contains(&"module, 3 items".to_string()));
        assert_eq!(
            block_line(&graph, &facts, module),
            "cycles - module, 3 items"
        );
        // a struct without methods: its detail, or its kind and lines
        let plain = graph.symbol(file, Kind::Type, "Plain", 12);
        graph.set_what(plain, SymbolKind::Struct);
        let typed = graph.symbol(file, Kind::Type, "Typed", 12);
        graph.set_detail(typed, Some("struct Typed".into()));
        let unknown = graph.symbol(file, Kind::Type, "Odd", 4);
        let facts = Facts::new(&graph);
        assert_eq!(contents(&graph, &facts, plain), ["struct, 12 loc"]);
        assert_eq!(block_line(&graph, &facts, plain), "Plain - struct, 12 loc");
        assert_eq!(contents(&graph, &facts, typed), ["struct Typed"]);
        assert_eq!(block_line(&graph, &facts, typed), "Typed - struct Typed");
        assert_eq!(contents(&graph, &facts, unknown), ["4 loc"]);
        assert_eq!(block_line(&graph, &facts, unknown), "Odd - 4 loc");
        // a type with methods: unchanged
        let app = graph.symbol(file, Kind::Type, "App", 40);
        graph.set_what(app, SymbolKind::Struct);
        for name in ["new", "run"] {
            let method = graph.symbol(app, Kind::Member, name, 5);
            graph.set_callable(method, true);
        }
        let facts = Facts::new(&graph);
        assert_eq!(contents(&graph, &facts, app), ["2 methods"]);
        assert_eq!(block_line(&graph, &facts, app), "App - 2 methods");
        for id in [module, plain, typed, unknown, app] {
            assert!(!contents(&graph, &facts, id).join(" ").contains("0 methods"));
            assert!(!block_line(&graph, &facts, id).contains("0 methods"));
            assert!(!crate::index::compact_line(&graph, id).contains("0 methods"));
            assert!(!crate::index::full_lines_of(&graph, &facts, id)
                .join(" ")
                .contains("0 methods"));
        }
        assert_eq!(
            crate::index::compact_line(&graph, module),
            "module, 3 items, 60 loc"
        );
        assert_eq!(crate::index::compact_line(&graph, plain), "struct, 12 loc");
    }

    #[test]
    fn a_constant_shows_its_type_or_else_its_lines() {
        let mut graph = Graph::new("demo");
        let file = graph.file("src/lib.rs", 200);
        let typed = graph.symbol(file, Kind::Member, "MAX", 1);
        graph.set_what(typed, SymbolKind::Constant);
        graph.set_detail(typed, Some("usize".into()));
        let bare = graph.symbol(file, Kind::Member, "NAMES", 4);
        graph.set_what(bare, SymbolKind::Constant);
        let one = graph.symbol(file, Kind::Member, "ONE", 1);
        graph.set_what(one, SymbolKind::Constant);
        let facts = Facts::new(&graph);
        assert_eq!(contents(&graph, &facts, typed), ["usize"]);
        assert_eq!(contents(&graph, &facts, bare), ["4 loc"]);
        assert_eq!(contents(&graph, &facts, one), ["1 loc"]);
        assert_eq!(block_line(&graph, &facts, bare), "NAMES - 4 loc");
    }
}
