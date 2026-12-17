//! Folios (this fork): pages where you investigate. The Index can show everything; a Folio shows
//! only what you chose, and only the relations among what you chose: five cards and the lines
//! between them, where the Index would list a thousand connections.
//!
//! - **The model** ([`Folio`]): a plain list of [`Item`]s (each named by its path in the graph,
//!   `src/auth/login.rs > Session > open`, which stays the same as the graph is made again and
//!   will name it in a saved Folio) and the [`Link`]s found among them. Each item keeps the last
//!   facts its card showed and its place on the page ([`Slot`]): automatic for now, kept so that
//!   a later editor can store places moved by hand. Nothing in it is tied to a screen.
//! - **Relations** ([`relations`]): every edge of the graph between two items both on the
//!   Folio, and nothing else. An edge counts for the innermost item that holds each of its ends
//!   (a reference made inside a function on the Folio is the function's, else its file's), as
//!   `imports` (a file imports a file or a package), `calls` (a function calls a function),
//!   `implements`, `uses` (any other reference, a file importing a symbol, a call made from a
//!   type) and `type of` (a field's or a constant's type), plus `changes with` (files changed in
//!   the same commits) when the history has been walked. One line per direction of a pair: the
//!   most telling relation of the two ends wins (a call is a reference too).
//! - **Layout** ([`Folio::arrange`]): columns by the direction of the relations, users to the
//!   left of what they use (callers left of the called, importers left of the imported,
//!   implementations left of, and next to, what they implement); an item keeps its slot unless a
//!   relation says it must be further right (cycles aside), so adding a card moves the fewest. A
//!   new item goes right of what it uses... left of what uses it, near the rows of its
//!   neighbours; one with no relation, in the column with the fewest cards. Weight comes second:
//!   new items take their rows heaviest first (relations on the Folio; without any, lines).
//! - **Drawing** ([`page`], [`view`]): cards of one size (full when there are very few and they
//!   fit, compact otherwise), lines sharp and orthogonal routed around the cards (a search over
//!   the cells that pays for bends, crossings and running along another line, but not for
//!   sharing a trunk with a line from the same card or to the same card), an arrow toward what is
//!   imported, called, implemented or used, a style per kind (light calls, `╌` imports, `┄` uses,
//!   `═` implements, `━` type of, `┈` changes with) named by the legend. A page larger than the
//!   view scrolls, with markers (`^ 3 more`) as the Index's columns.
//!
//! Pure and deterministic, as the rest of the crate.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};

use crate::cards;
use crate::graph::{EdgeKind, Graph, Kind, NodeId};
use crate::index::compact_line;
use crate::layout::Rect;
use crate::navigate::Direction;
use crate::sections;

/// What a card stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ItemKind {
    File,
    Type,
    /// A trait or an interface.
    Interface,
    Function,
    /// A function in a type.
    Method,
    /// A field, a constant.
    Member,
    /// A package outside the repository.
    Package,
    /// A part of a package the repository uses.
    Part,
}

impl ItemKind {
    /// What a node of the graph is on a Folio; `None` for the repository and folders, which
    /// aren't items (connections are at files and symbols).
    pub fn of(graph: &Graph, id: NodeId) -> Option<Self> {
        let node = graph.node(id);
        Some(match node.kind {
            Kind::Repo | Kind::Folder => return None,
            Kind::File => ItemKind::File,
            Kind::Dependency => ItemKind::Package,
            _ if sections::is_part(graph, id) => ItemKind::Part,
            Kind::Type if node.interface => ItemKind::Interface,
            Kind::Type => ItemKind::Type,
            Kind::Member if node.callable => {
                let in_type = node
                    .parent
                    .is_some_and(|parent| graph.node(parent).kind == Kind::Type);
                if in_type {
                    ItemKind::Method
                } else {
                    ItemKind::Function
                }
            }
            Kind::Member => ItemKind::Member,
        })
    }

    /// Its word on a full card and the info line.
    pub fn word(self) -> &'static str {
        match self {
            ItemKind::File => "file",
            ItemKind::Type => "type",
            ItemKind::Interface => "interface",
            ItemKind::Function => "function",
            ItemKind::Method => "method",
            ItemKind::Member => "member",
            ItemKind::Package => "package",
            ItemKind::Part => "part",
        }
    }

    /// Its word on a compact card (a file needs none: its path says it).
    fn tag(self) -> &'static str {
        match self {
            ItemKind::File => "",
            ItemKind::Function => "fn",
            kind => kind.word(),
        }
    }

    fn is_function(self) -> bool {
        matches!(self, ItemKind::Function | ItemKind::Method)
    }

    fn is_symbol(self) -> bool {
        !matches!(self, ItemKind::File | ItemKind::Package | ItemKind::Part)
    }
}

/// Where a card is on the page: its column and row, before empty ones are left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Slot {
    pub column: i32,
    pub row: i32,
}

/// A card on the Folio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Its path in the graph (`src/a.rs`, `src/a.rs > Type > run`, ` > serde > Serialize`):
    /// what it is, across rebuilds of the graph.
    pub path: String,
    pub kind: ItemKind,
    pub name: String,
    /// A symbol's signature, a code file's summary (`120 loc, 4 functions`).
    pub detail: Option<String>,
    /// Where it lives: a symbol's file, a file's folder, a part's package.
    pub place: String,
    pub lines: u32,
    /// A file's size on disk (what a file without lines of code shows).
    pub bytes: u64,
    /// Its place on the page; `None` until laid out.
    pub slot: Option<Slot>,
    /// Whether the graph has it now (a file being read again drops its symbols for a while):
    /// its card keeps the last facts meanwhile.
    pub present: bool,
}

impl Item {
    fn new(graph: &Graph, id: NodeId) -> Option<Self> {
        let kind = ItemKind::of(graph, id)?;
        let mut item = Self {
            path: graph.path(id),
            kind,
            name: String::new(),
            detail: None,
            place: String::new(),
            lines: 0,
            bytes: 0,
            slot: None,
            present: true,
        };
        item.update(graph, id);
        Some(item)
    }

    /// Takes the node's facts again; returns whether they changed.
    fn update(&mut self, graph: &Graph, id: NodeId) -> bool {
        let node = graph.node(id);
        let detail = match self.kind {
            ItemKind::File if node.lines > 0 => Some(compact_line(graph, id)),
            ItemKind::File | ItemKind::Package => None,
            _ => node.detail.clone(),
        };
        let place = match self.kind {
            ItemKind::File => node
                .parent
                .map(|parent| graph.path(parent))
                .unwrap_or_default(),
            ItemKind::Package => String::new(),
            ItemKind::Part => node
                .parent
                .map(|parent| graph.node(parent).name.clone())
                .unwrap_or_default(),
            _ => graph
                .file_of(id)
                .map(|file| graph.path(file))
                .unwrap_or_default(),
        };
        let kind = ItemKind::of(graph, id).unwrap_or(self.kind);
        let before = (
            &self.kind,
            &self.name,
            &self.detail,
            &self.place,
            self.lines,
            self.bytes,
            self.present,
        );
        let changed = before
            != (
                &kind, &node.name, &detail, &place, node.lines, node.bytes, true,
            );
        if changed {
            self.kind = kind;
            self.name = node.name.clone();
            self.detail = detail;
            self.place = place;
            self.lines = node.lines;
            self.bytes = node.bytes;
            self.present = true;
        }
        changed
    }
}

/// The kinds of relations a Folio draws, the most telling first: when two ends have several
/// in one direction, the first wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RelationKind {
    Implements,
    Calls,
    TypeOf,
    Imports,
    Uses,
    ChangesWith,
}

impl RelationKind {
    pub const ALL: [RelationKind; 6] = [
        RelationKind::Implements,
        RelationKind::Calls,
        RelationKind::TypeOf,
        RelationKind::Imports,
        RelationKind::Uses,
        RelationKind::ChangesWith,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RelationKind::Implements => "implements",
            RelationKind::Calls => "calls",
            RelationKind::TypeOf => "type of",
            RelationKind::Imports => "imports",
            RelationKind::Uses => "uses",
            RelationKind::ChangesWith => "changes with",
        }
    }

    /// What the end a line leaves from does (`calls`): its label, but a constant is *of type*
    /// the type its line points to.
    pub fn forward(self) -> &'static str {
        match self {
            RelationKind::TypeOf => "of type",
            kind => kind.label(),
        }
    }

    /// What the other end does, seen from the end a line points to (`called by`).
    pub fn inverse(self) -> &'static str {
        match self {
            RelationKind::Implements => "implemented by",
            RelationKind::Calls => "called by",
            RelationKind::TypeOf => "type of",
            RelationKind::Imports => "imported by",
            RelationKind::Uses => "used by",
            RelationKind::ChangesWith => "changes with",
        }
    }

    /// Whether its line has a direction (and pulls its target to the right).
    pub fn directed(self) -> bool {
        self != RelationKind::ChangesWith
    }

    /// A stretch of its line, for the legend.
    pub fn sample(self) -> &'static str {
        match self {
            RelationKind::Uses => "┄┄",
            RelationKind::Implements => "══",
            RelationKind::TypeOf => "━━",
            RelationKind::ChangesWith => "┈┈",
            RelationKind::Imports => "╌╌",
            RelationKind::Calls => "──",
        }
    }

    fn bit(self) -> u8 {
        1 << (self as u8)
    }
}

/// Where a relation on a page comes from (a Folio document's diagram, see `block`): what a
/// server found, what you wrote, and, against today's facts, a relation found today and not
/// stored, or stored and not found today. Each is drawn in its own style.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Origin {
    /// Found by a language server, tree-sitter or git.
    #[default]
    Found,
    /// Written by you: never compared with today's facts.
    Mine,
    /// Found today between two items of a stored diagram, which didn't store it.
    New,
    /// Stored, and not found today.
    Gone,
}

impl Origin {
    pub const ALL: [Origin; 4] = [Origin::Found, Origin::Mine, Origin::New, Origin::Gone];

    fn bit(self) -> u8 {
        1 << (self as u8)
    }

    /// Its word on its line and in the legend (`None` for what a server found).
    pub fn word(self) -> Option<&'static str> {
        match self {
            Origin::Found => None,
            Origin::Mine => Some("mine"),
            Origin::New => Some("new"),
            Origin::Gone => Some("gone"),
        }
    }
}

/// A relation between two items of the Folio, by their paths.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Link {
    pub from: String,
    pub to: String,
    pub kind: RelationKind,
    /// How many edges of the graph it stands for (call sites, references...).
    pub count: u32,
    pub origin: Origin,
    /// A short text drawn on its line.
    pub label: Option<String>,
    /// A note, in the info line when the cursor is on either end.
    pub note: Option<String>,
}

impl Link {
    /// A relation found in the graph.
    pub fn found(from: String, to: String, kind: RelationKind, count: u32) -> Self {
        Self {
            from,
            to,
            kind,
            count,
            origin: Origin::Found,
            label: None,
            note: None,
        }
    }
}

/// A Folio: the items chosen and the relations found among them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Folio {
    pub items: Vec<Item>,
    pub links: Vec<Link>,
    /// Relations kept and not drawn (a diagram's hidden ones): the legend counts them.
    pub hidden: usize,
}

impl Folio {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// The index of the item at `path`.
    pub fn position(&self, path: &str) -> Option<usize> {
        self.items.iter().position(|item| item.path == path)
    }

    pub fn contains(&self, path: &str) -> bool {
        self.position(path).is_some()
    }

    /// Adds `id` (a file, a symbol, a package or a part of one) as a card, laid out with the
    /// relations the graph knows already. Returns whether it is new.
    pub fn add(&mut self, graph: &Graph, id: NodeId) -> bool {
        let Some(item) = Item::new(graph, id) else {
            return false;
        };
        if self.contains(&item.path) {
            return false;
        }
        self.items.push(item);
        self.refresh(graph);
        true
    }

    /// Adds several at once (a symbol's story), laid out together. Returns how many were new.
    pub fn add_all(&mut self, graph: &Graph, ids: &[NodeId]) -> usize {
        let mut added = 0;
        for &id in ids {
            let Some(item) = Item::new(graph, id) else {
                continue;
            };
            if !self.contains(&item.path) {
                self.items.push(item);
                added += 1;
            }
        }
        if added > 0 {
            self.refresh(graph);
        }
        added
    }

    /// Takes the card at `path` off, with its lines; the others stay where they are.
    pub fn remove(&mut self, path: &str) -> bool {
        let Some(at) = self.position(path) else {
            return false;
        };
        self.items.remove(at);
        self.links
            .retain(|link| link.from != path && link.to != path);
        true
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.links.clear();
        self.hidden = 0;
    }

    /// An item for the card of `path`, from the graph's node when it has one, else from the
    /// path alone (a diagram's item that the graph doesn't know: dimmed, named by its path).
    pub fn item_for(graph: Option<&Graph>, path: &str, kind: Option<ItemKind>) -> Item {
        if let Some((graph, id)) = graph.and_then(|graph| Some((graph, graph.find(path)?))) {
            if let Some(item) = Item::new(graph, id) {
                return item;
            }
        }
        let trimmed = path.trim_start_matches(" > ");
        let (place, name) = match trimmed.rsplit_once(" > ") {
            Some((place, name)) => (place.to_string(), name.to_string()),
            None => match trimmed.rsplit_once('/') {
                Some((place, name)) => (place.to_string(), name.to_string()),
                None => (String::new(), trimmed.to_string()),
            },
        };
        let kind = kind.unwrap_or(if trimmed.contains(" > ") {
            ItemKind::Function
        } else {
            ItemKind::File
        });
        let place = match kind {
            // a symbol's place is its file
            ItemKind::File | ItemKind::Package | ItemKind::Part => place,
            _ => trimmed.split(" > ").next().unwrap_or_default().to_string(),
        };
        Item {
            path: path.to_string(),
            kind,
            name,
            detail: None,
            place,
            lines: 0,
            bytes: 0,
            slot: None,
            present: graph.is_none(),
        }
    }

    /// Takes each card's facts from the graph again (an item it doesn't have is marked so);
    /// returns whether any changed. The relations are left as they are.
    pub fn refresh_items(&mut self, graph: &Graph) -> bool {
        let ids = self.ids(graph);
        let mut changed = false;
        for (item, id) in self.items.iter_mut().zip(&ids) {
            match id {
                Some(id) => changed |= item.update(graph, *id),
                None if item.present => {
                    item.present = false;
                    changed = true;
                }
                None => {}
            }
        }
        changed
    }

    /// The items' nodes in `graph` (`None` for one it doesn't have now).
    pub fn ids(&self, graph: &Graph) -> Vec<Option<NodeId>> {
        self.items
            .iter()
            .map(|item| graph.find(&item.path))
            .collect()
    }

    /// After the graph was made again: each card's facts, the relations among the items, and
    /// the slots of new items and of those a relation pushes right. Returns whether anything
    /// changed.
    pub fn refresh(&mut self, graph: &Graph) -> bool {
        let mut changed = self.refresh_items(graph);
        let links = self.found(graph);
        // an item not in the graph now keeps its lines until it is back
        let absent: HashSet<&str> = self
            .items
            .iter()
            .filter(|item| !item.present)
            .map(|item| item.path.as_str())
            .collect();
        let mut links = links;
        links.extend(
            self.links
                .iter()
                .filter(|link| {
                    absent.contains(link.from.as_str()) || absent.contains(link.to.as_str())
                })
                .cloned(),
        );
        links.sort();
        links.dedup();
        if links != self.links {
            self.links = links;
            changed = true;
        }
        changed | self.arrange()
    }

    /// The relations the graph has among the items now, as links.
    pub fn found(&self, graph: &Graph) -> Vec<Link> {
        let ids = self.ids(graph);
        relations(graph, &ids)
            .into_iter()
            .map(|(from, to, kind, count)| {
                Link::found(
                    self.items[from].path.clone(),
                    self.items[to].path.clone(),
                    kind,
                    count,
                )
            })
            .collect()
    }

    /// The links as item indices, directed ones only.
    fn edges(&self) -> Vec<(usize, usize)> {
        let index: HashMap<&str, usize> = self
            .items
            .iter()
            .enumerate()
            .map(|(at, item)| (item.path.as_str(), at))
            .collect();
        let mut edges: Vec<(usize, usize)> = self
            .links
            .iter()
            .filter(|link| link.kind.directed())
            .map(|link| (index[link.from.as_str()], index[link.to.as_str()]))
            .filter(|(from, to)| from != to)
            .collect();
        edges.sort_unstable();
        edges.dedup();
        edges
    }

    /// Lays out what needs it: new items get a slot (right of what they use, left of what uses
    /// them, near their neighbours' rows; with no relation, in the column with the fewest
    /// cards), then any item a relation says must be further right moves there, the fewest
    /// columns (relations within a cycle don't count). Nothing else moves. Returns whether
    /// a slot changed.
    pub fn arrange(&mut self) -> bool {
        let before: Vec<Option<Slot>> = self.items.iter().map(|item| item.slot).collect();
        let edges = self.edges();
        let n = self.items.len();
        let neighbours = |at: usize| -> Vec<usize> {
            let mut out: Vec<usize> = edges
                .iter()
                .filter_map(|&(from, to)| {
                    (from == at)
                        .then_some(to)
                        .or_else(|| (to == at).then_some(from))
                })
                .collect();
            // an undirected relation (changes with) pulls to the same rows
            for link in self.links.iter().filter(|link| !link.kind.directed()) {
                let (Some(from), Some(to)) = (self.position(&link.from), self.position(&link.to))
                else {
                    continue;
                };
                if from == at {
                    out.push(to);
                } else if to == at {
                    out.push(from);
                }
            }
            out
        };
        let neighbours: Vec<Vec<usize>> = (0..n).map(neighbours).collect();
        // columns first: right of what it uses, left of what uses it
        let mut fresh = Vec::new();
        for at in 0..n {
            if self.items[at].slot.is_some() {
                continue;
            }
            let column_of = |other: usize, items: &[Item]| items[other].slot.map(|s| s.column);
            let preds: Vec<i32> = edges
                .iter()
                .filter(|&&(_, to)| to == at)
                .filter_map(|&(from, _)| column_of(from, &self.items))
                .collect();
            let succs: Vec<i32> = edges
                .iter()
                .filter(|&&(from, _)| from == at)
                .filter_map(|&(_, to)| column_of(to, &self.items))
                .collect();
            let mut column = if let Some(&most) = preds.iter().max() {
                most + 1
            } else if let Some(&least) = succs.iter().min() {
                least - 1
            } else {
                self.emptiest_column()
            };
            if column < 0 {
                // everything moves right together: the page grows a column on the left
                for item in &mut self.items {
                    if let Some(slot) = &mut item.slot {
                        slot.column -= column;
                    }
                }
                column = 0;
            }
            self.items[at].slot = Some(Slot { column, row: UNSET });
            fresh.push(at);
        }
        // the relations' direction: a target right of its source (within a cycle, no rule)
        let component = components(n, &edges);
        for at in topological(n, &edges, &component) {
            let Some(slot) = self.items[at].slot else {
                continue;
            };
            let needed = edges
                .iter()
                .filter(|&&(from, to)| to == at && component[from] != component[at])
                .filter_map(|&(from, _)| self.items[from].slot.map(|s| s.column + 1))
                .max();
            if let Some(needed) = needed.filter(|&needed| needed > slot.column) {
                let row = match slot.row {
                    UNSET => UNSET,
                    row => self.free_row(needed, row, at),
                };
                self.items[at].slot = Some(Slot {
                    column: needed,
                    row,
                });
            }
        }
        // then the new items' rows, once the columns hold: near their neighbours', the heaviest
        // first (the most relations on the Folio; among cards with none, the most lines), so
        // that they get the rows they want and the lighter ones make room. Ties keep the order
        // the items came in, which follows the relations as they were sent.
        fresh.sort_by_key(|&at| {
            let relations = neighbours[at].len();
            let lines = if relations == 0 {
                self.items[at].lines
            } else {
                0
            };
            Reverse((relations, lines))
        });
        for at in fresh {
            let Some(Slot { column, .. }) = self.items[at].slot else {
                continue;
            };
            let rows: Vec<i32> = neighbours[at]
                .iter()
                .filter_map(|&other| self.items[other].slot.map(|slot| slot.row))
                .filter(|&row| row != UNSET)
                .collect();
            let wanted = if rows.is_empty() {
                self.items
                    .iter()
                    .filter_map(|item| item.slot)
                    .filter(|slot| slot.column == column && slot.row != UNSET)
                    .map(|slot| slot.row + 1)
                    .max()
                    .unwrap_or(0)
            } else {
                let sum: i32 = rows.iter().sum();
                (sum as f64 / rows.len() as f64).round() as i32
            };
            let row = self.free_row(column, wanted, at);
            self.items[at].slot = Some(Slot { column, row });
        }
        // the first column is 0
        let least = self
            .items
            .iter()
            .filter_map(|item| item.slot.map(|slot| slot.column))
            .min()
            .unwrap_or(0);
        if least != 0 {
            for item in &mut self.items {
                if let Some(slot) = &mut item.slot {
                    slot.column -= least;
                }
            }
        }
        let after: Vec<Option<Slot>> = self.items.iter().map(|item| item.slot).collect();
        before != after
    }

    /// The column with the fewest cards (the leftmost of those), 0 on an empty page.
    fn emptiest_column(&self) -> i32 {
        let mut counts: BTreeMap<i32, usize> = BTreeMap::new();
        for slot in self.items.iter().filter_map(|item| item.slot) {
            *counts.entry(slot.column).or_default() += 1;
        }
        counts
            .iter()
            .min_by_key(|&(column, count)| (*count, *column))
            .map_or(0, |(&column, _)| column)
    }

    /// The free row of `column` nearest `wanted` (below it first), for `at`.
    fn free_row(&self, column: i32, wanted: i32, at: usize) -> i32 {
        let taken: HashSet<i32> = self
            .items
            .iter()
            .enumerate()
            .filter(|&(other, _)| other != at)
            .filter_map(|(_, item)| item.slot)
            .filter(|slot| slot.column == column && slot.row != UNSET)
            .map(|slot| slot.row)
            .collect();
        let wanted = wanted.max(0);
        for distance in 0.. {
            for row in [wanted + distance, wanted - distance] {
                if row >= 0 && !taken.contains(&row) {
                    return row;
                }
            }
        }
        unreachable!()
    }
}

/// The relations among `items` (their nodes; `None` for one not in the graph now): for every
/// edge of the graph, the innermost items holding its two ends, when both are on the Folio and
/// differ, as `(from, to, kind, count)` by item index, sorted. One per direction of a pair, the
/// most telling kind; `changes with` only where nothing else joins the pair, once per pair.
pub fn relations(
    graph: &Graph,
    items: &[Option<NodeId>],
) -> Vec<(usize, usize, RelationKind, u32)> {
    let found = found_kinds(graph, items);
    relations_of(&found)
}

/// Every relation among `items`, each kind of each direction of a pair (a call is a reference
/// too: both are there), as `(from, to, kind)` by item index, sorted. What a stored diagram is
/// compared with: a relation it stored is still found when the graph has it among the others.
pub fn all_relations(graph: &Graph, items: &[Option<NodeId>]) -> Vec<(usize, usize, RelationKind)> {
    let mut out = Vec::new();
    for (&(from, to), kinds) in &found_kinds(graph, items) {
        for &kind in kinds.keys() {
            out.push((from, to, kind));
        }
    }
    out
}

/// The kinds of edges between each directed pair of items, with their counts.
fn found_kinds(
    graph: &Graph,
    items: &[Option<NodeId>],
) -> BTreeMap<(usize, usize), BTreeMap<RelationKind, u32>> {
    // each node under an item belongs to the innermost one
    let mut order: Vec<(usize, usize, NodeId)> = items
        .iter()
        .enumerate()
        .filter_map(|(at, id)| Some((graph.depth((*id)?), at, (*id)?)))
        .collect();
    order.sort();
    let mut owner: HashMap<NodeId, usize> = HashMap::new();
    for &(_, at, id) in &order {
        let mut stack = vec![id];
        while let Some(node) = stack.pop() {
            owner.insert(node, at);
            stack.extend(graph.node(node).children.iter().copied());
        }
    }
    let kind_of =
        |at: usize| -> Option<ItemKind> { items[at].and_then(|id| ItemKind::of(graph, id)) };
    let mut found: BTreeMap<(usize, usize), BTreeMap<RelationKind, u32>> = BTreeMap::new();
    for edge in graph.edges() {
        let (Some(&from), Some(&to)) = (owner.get(&edge.from), owner.get(&edge.to)) else {
            continue;
        };
        if from == to {
            continue;
        }
        let (Some(from_kind), Some(to_kind)) = (kind_of(from), kind_of(to)) else {
            continue;
        };
        let kind = match edge.kind {
            EdgeKind::Imports if to_kind.is_symbol() => RelationKind::Uses,
            EdgeKind::Imports => RelationKind::Imports,
            EdgeKind::Calls if from_kind.is_function() && to_kind.is_function() => {
                RelationKind::Calls
            }
            EdgeKind::Calls | EdgeKind::References => RelationKind::Uses,
            EdgeKind::Implements => RelationKind::Implements,
            EdgeKind::TypeDefinition => RelationKind::TypeOf,
            EdgeKind::ChangesWith => RelationKind::ChangesWith,
            EdgeKind::Definition => continue,
        };
        *found
            .entry((from, to))
            .or_default()
            .entry(kind)
            .or_default() += edge.count.max(1);
    }
    found
}

/// One relation per direction of a pair, from [`found_kinds`]: see [`relations`].
fn relations_of(
    found: &BTreeMap<(usize, usize), BTreeMap<RelationKind, u32>>,
) -> Vec<(usize, usize, RelationKind, u32)> {
    let mut out = Vec::new();
    for (&(from, to), kinds) in found {
        let Some((&kind, &count)) = kinds.iter().next() else {
            continue;
        };
        if kind == RelationKind::ChangesWith {
            // only where nothing else joins the pair, and once per pair
            let back = found.get(&(to, from));
            let other = back.is_some_and(|kinds| kinds.keys().any(|kind| kind.directed()));
            let twice = back.is_some_and(|kinds| kinds.contains_key(&kind)) && to < from;
            if other || twice {
                continue;
            }
        }
        out.push((from, to, kind, count));
    }
    out
}

/// The strongly connected components of a directed graph of `n` nodes (Tarjan's, iterative):
/// each node's component number.
fn components(n: usize, edges: &[(usize, usize)]) -> Vec<usize> {
    let mut next: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(from, to) in edges {
        next[from].push(to);
    }
    let mut index = vec![usize::MAX; n];
    let mut low = vec![0; n];
    let mut on_stack = vec![false; n];
    let mut stack = Vec::new();
    let mut component = vec![usize::MAX; n];
    let mut count = 0;
    let mut counter = 0;
    for start in 0..n {
        if index[start] != usize::MAX {
            continue;
        }
        let mut calls: Vec<(usize, usize)> = vec![(start, 0)];
        index[start] = counter;
        low[start] = counter;
        counter += 1;
        stack.push(start);
        on_stack[start] = true;
        while let Some(top) = calls.last_mut() {
            let node = top.0;
            if top.1 < next[node].len() {
                let child = next[node][top.1];
                top.1 += 1;
                if index[child] == usize::MAX {
                    index[child] = counter;
                    low[child] = counter;
                    counter += 1;
                    stack.push(child);
                    on_stack[child] = true;
                    calls.push((child, 0));
                } else if on_stack[child] {
                    low[node] = low[node].min(index[child]);
                }
                continue;
            }
            calls.pop();
            if let Some(&(parent, _)) = calls.last() {
                low[parent] = low[parent].min(low[node]);
            }
            if low[node] == index[node] {
                while let Some(member) = stack.pop() {
                    on_stack[member] = false;
                    component[member] = count;
                    if member == node {
                        break;
                    }
                }
                count += 1;
            }
        }
    }
    component
}

/// The nodes in an order where every edge between components goes forward (Kahn's, the lowest
/// node first among those ready).
fn topological(n: usize, edges: &[(usize, usize)], component: &[usize]) -> Vec<usize> {
    let mut incoming = vec![0usize; n];
    let mut next: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(from, to) in edges {
        if component[from] != component[to] {
            next[from].push(to);
            incoming[to] += 1;
        }
    }
    // a component is ready when none of its members waits on another component
    let mut waiting: HashMap<usize, usize> = HashMap::new();
    let mut members: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (node, (&c, &count)) in component.iter().zip(&incoming).enumerate() {
        *waiting.entry(c).or_default() += count;
        members.entry(c).or_default().push(node);
    }
    let first = |c: usize| members[&c][0];
    let mut ready: BinaryHeap<Reverse<(usize, usize)>> = waiting
        .iter()
        .filter(|&(_, &count)| count == 0)
        .map(|(&c, _)| Reverse((first(c), c)))
        .collect();
    let mut out = Vec::with_capacity(n);
    while let Some(Reverse((_, c))) = ready.pop() {
        for &node in &members[&c] {
            out.push(node);
            for &to in &next[node] {
                let count = waiting.get_mut(&component[to]).expect("a component");
                *count -= 1;
                if *count == 0 {
                    ready.push(Reverse((first(component[to]), component[to])));
                }
            }
        }
    }
    out
}

/// The row of a new item while the columns settle.
const UNSET: i32 = i32::MIN;

/// The size of every card of a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// The name and kind, the signature, the place, the lines.
    Full,
    /// The name and kind, the place and the lines on one line.
    Compact,
}

impl Tier {
    /// A card's width and height.
    pub fn size(self) -> (usize, usize) {
        match self {
            Tier::Full => (34, 5),
            Tier::Compact => (26, 3),
        }
    }
}

/// Full cards when there are at most this many and they fit.
pub const FEW: usize = 6;
/// Cells around the cards, for lines to go round them.
const MARGIN: usize = 2;
/// Rows between two cards of a column.
const ROW_GAP: usize = 2;

/// What a cell draws, for the screen's colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ink {
    #[default]
    Blank,
    /// A card's frame.
    Border,
    /// A card's name.
    Name,
    /// A card's kind.
    Kind,
    /// What a card says.
    Text,
    /// A card whose node isn't in the graph now: its frame and text.
    Absent,
    /// A line, and where its relation comes from (cells where several meet: what a server
    /// found, unless they all come from the same place).
    Line(RelationKind, Origin),
    Arrow(RelationKind, Origin),
    /// A relation's label on its line (`new`, `gone`, or yours).
    Label(Origin),
    /// The arrows and counts of a page cut short.
    Marker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    pub ch: char,
    pub ink: Ink,
}

impl Default for Mark {
    fn default() -> Self {
        Self {
            ch: ' ',
            ink: Ink::Blank,
        }
    }
}

/// A grid of marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    pub width: usize,
    pub height: usize,
    cells: Vec<Mark>,
}

impl Sheet {
    fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            cells: vec![Mark::default(); width * height],
        }
    }

    pub fn get(&self, x: usize, y: usize) -> Mark {
        self.cells[y * self.width + x]
    }

    fn put(&mut self, x: i32, y: i32, ch: char, ink: Ink) {
        if x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height {
            self.cells[y as usize * self.width + x as usize] = Mark { ch, ink };
        }
    }

    fn text(&mut self, x: i32, y: i32, text: &str, width: usize, ink: Ink) -> usize {
        let mut written = 0;
        for ch in text.chars().take(width) {
            self.put(x + written as i32, y, ch, ink);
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

/// The whole Folio drawn: its cards and lines, before the view crops it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub tier: Tier,
    pub sheet: Sheet,
    /// Each item's card, by the item's index.
    pub cards: Vec<Option<Rect>>,
    /// The kinds of the lines drawn, in the legend's order.
    pub legend: Vec<RelationKind>,
    /// Where the lines drawn come from, but what servers found (yours, new, gone).
    pub origins: Vec<Origin>,
    /// The relations kept and not drawn.
    pub hidden: usize,
}

/// The Folio drawn for a view of `width` by `height`: full cards when there are very few and
/// they fit, compact ones otherwise.
pub fn page(folio: &Folio, width: usize, height: usize) -> Page {
    if folio.items.len() <= FEW {
        let full = draw(folio, Tier::Full);
        if full.sheet.width <= width && full.sheet.height <= height {
            return full;
        }
    }
    draw(folio, Tier::Compact)
}

/// The Folio drawn with cards of `tier`.
pub fn draw(folio: &Folio, tier: Tier) -> Page {
    let (card_w, card_h) = tier.size();
    // empty columns and rows are left out
    let slots: Vec<Option<Slot>> = folio.items.iter().map(|item| item.slot).collect();
    let mut columns: Vec<i32> = slots.iter().flatten().map(|slot| slot.column).collect();
    columns.sort_unstable();
    columns.dedup();
    let mut rows: Vec<i32> = slots.iter().flatten().map(|slot| slot.row).collect();
    rows.sort_unstable();
    rows.dedup();
    let column_at = |column: i32| columns.binary_search(&column).unwrap_or(0);
    let row_at = |row: i32| rows.binary_search(&row).unwrap_or(0);
    let index: HashMap<&str, usize> = folio
        .items
        .iter()
        .enumerate()
        .map(|(at, item)| (item.path.as_str(), at))
        .collect();
    let links: Vec<(usize, usize, RelationKind, Origin, Option<String>)> = folio
        .links
        .iter()
        .filter_map(|link| {
            Some((
                *index.get(link.from.as_str())?,
                *index.get(link.to.as_str())?,
                link.kind,
                link.origin,
                line_label(link),
            ))
        })
        .collect();
    // the gap after each column: room for the lines between it and the next
    let mut crossing = vec![0usize; columns.len()];
    for &(from, to, ..) in &links {
        let (Some(a), Some(b)) = (slots[from], slots[to]) else {
            continue;
        };
        let (a, b) = (column_at(a.column), column_at(b.column));
        for count in &mut crossing[a.min(b)..a.max(b)] {
            *count += 1;
        }
    }
    let gap = |at: usize| (4 + crossing.get(at).copied().unwrap_or(0)).clamp(6, 14);
    let mut xs = Vec::with_capacity(columns.len());
    let mut x = MARGIN;
    for at in 0..columns.len() {
        xs.push(x);
        x += card_w + gap(at);
    }
    let width = if columns.is_empty() {
        2 * MARGIN
    } else {
        xs[columns.len() - 1] + card_w + MARGIN
    };
    let pitch = card_h + ROW_GAP;
    let height = if rows.is_empty() {
        2 * MARGIN
    } else {
        MARGIN + (rows.len() - 1) * pitch + card_h + MARGIN
    };
    let mut sheet = Sheet::new(width, height);
    let cards: Vec<Option<Rect>> = slots
        .iter()
        .map(|slot| {
            let slot = (*slot)?;
            Some(Rect::new(
                xs[column_at(slot.column)] as i32,
                (MARGIN + row_at(slot.row) * pitch) as i32,
                card_w as i32,
                card_h as i32,
            ))
        })
        .collect();
    for (item, rect) in folio.items.iter().zip(&cards) {
        if let Some(rect) = rect {
            card(&mut sheet, item, *rect, tier);
        }
    }
    let mut router = Router::new(width, height, &cards);
    let mut order: Vec<(i32, usize, usize, RelationKind, Origin, Option<String>)> = links
        .into_iter()
        .filter_map(|(from, to, kind, origin, label)| {
            let (a, b) = (cards[from]?, cards[to]?);
            let (ax, ay) = a.center();
            let (bx, by) = b.center();
            Some((
                (ax - bx).abs() + (ay - by).abs(),
                from,
                to,
                kind,
                origin,
                label,
            ))
        })
        .collect();
    order.sort();
    let mut legend: Vec<RelationKind> = Vec::new();
    let mut origins: Vec<Origin> = Vec::new();
    for (_, from, to, kind, origin, label) in order {
        let (Some(a), Some(b)) = (cards[from], cards[to]) else {
            continue;
        };
        if router.route(a, b, (from, to), kind, origin, label) {
            if !legend.contains(&kind) {
                legend.push(kind);
            }
            if origin != Origin::Found && !origins.contains(&origin) {
                origins.push(origin);
            }
        }
    }
    router.paint(&mut sheet);
    legend.sort();
    origins.sort();
    Page {
        tier,
        sheet,
        cards,
        legend,
        origins,
        hidden: folio.hidden,
    }
}

/// The text drawn on a link's line: `new` and `gone` before its label, yours alone.
fn line_label(link: &Link) -> Option<String> {
    let mark = match link.origin {
        Origin::New | Origin::Gone => link.origin.word(),
        Origin::Found | Origin::Mine => None,
    };
    match (mark, &link.label) {
        (Some(mark), Some(label)) => Some(format!("{mark}: {label}")),
        (Some(mark), None) => Some(mark.to_string()),
        (None, label) => label.clone(),
    }
}

/// Draws an item's card in `rect`.
fn card(sheet: &mut Sheet, item: &Item, rect: Rect, tier: Tier) {
    let (x, y, w, h) = (rect.x, rect.y, rect.w as usize, rect.h as usize);
    let (border, name_ink, kind_ink, text_ink) = if item.present {
        (Ink::Border, Ink::Name, Ink::Kind, Ink::Text)
    } else {
        (Ink::Absent, Ink::Absent, Ink::Absent, Ink::Absent)
    };
    // the frame
    sheet.put(x, y, '┌', border);
    sheet.put(x + w as i32 - 1, y, '┐', border);
    sheet.put(x, y + h as i32 - 1, '└', border);
    sheet.put(x + w as i32 - 1, y + h as i32 - 1, '┘', border);
    for dx in 1..w as i32 - 1 {
        sheet.put(x + dx, y, '─', border);
        sheet.put(x + dx, y + h as i32 - 1, '─', border);
    }
    for dy in 1..h as i32 - 1 {
        sheet.put(x, y + dy, '│', border);
        sheet.put(x + w as i32 - 1, y + dy, '│', border);
    }
    // the top: ` name ` from the left, ` kind ` at the right
    let kind = match tier {
        Tier::Full => item.kind.word(),
        Tier::Compact => item.kind.tag(),
    };
    let kind_room = if kind.is_empty() {
        0
    } else {
        kind.chars().count() + 3
    };
    let name_room = w.saturating_sub(4 + kind_room);
    let name = cards::cut(&item.name, name_room);
    sheet.put(x + 1, y, ' ', border);
    let written = sheet.text(x + 2, y, &name, name_room, name_ink);
    sheet.put(x + 2 + written as i32, y, ' ', border);
    if !kind.is_empty() {
        let at = x + w as i32 - 2 - kind.chars().count() as i32;
        sheet.put(at - 1, y, ' ', border);
        sheet.text(at, y, kind, kind.chars().count(), kind_ink);
        sheet.put(x + w as i32 - 2, y, ' ', border);
    }
    let inner = w.saturating_sub(4);
    let size = if item.lines > 0 {
        format!("{} loc", cards::count(item.lines as u64))
    } else if item.kind == ItemKind::File {
        cards::size(item.bytes)
    } else {
        String::new()
    };
    let lines: Vec<String> = match tier {
        Tier::Compact => {
            let tail = match item.kind {
                ItemKind::Package => "outside the repository".to_string(),
                ItemKind::Part => format!("of {}", item.place),
                _ => size.clone(),
            };
            let room = inner.saturating_sub(tail.chars().count() + 1);
            let place = match item.kind {
                ItemKind::Package | ItemKind::Part => String::new(),
                _ => cards::trim_path(&item.place, room),
            };
            let pad = inner.saturating_sub(place.chars().count() + tail.chars().count());
            vec![format!("{place}{}{tail}", " ".repeat(pad))]
        }
        Tier::Full => {
            let mut lines = Vec::new();
            match item.kind {
                ItemKind::Package => lines.push("a package outside the repository".to_string()),
                ItemKind::Part => {
                    lines.push(format!("part of {}", item.place));
                    lines.extend(item.detail.clone());
                }
                ItemKind::File => {
                    lines.push(if item.place.is_empty() {
                        "./".to_string()
                    } else {
                        cards::trim_path(&format!("{}/", item.place), inner)
                    });
                    lines.push(item.detail.clone().unwrap_or(size.clone()));
                }
                _ => {
                    lines.extend(item.detail.clone());
                    lines.push(cards::trim_path(&item.place, inner));
                    if !size.is_empty() {
                        lines.push(size.clone());
                    }
                }
            }
            lines
        }
    };
    for (row, line) in lines.iter().take(h.saturating_sub(2)).enumerate() {
        let text = cards::cut(line, inner);
        sheet.text(x + 2, y + 1 + row as i32, &text, inner, text_ink);
    }
}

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
struct Router {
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
    fn new(width: usize, height: usize, cards: &[Option<Rect>]) -> Self {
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
    fn route(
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
    fn paint(&self, sheet: &mut Sheet) {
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

/// What part of a page to show, and the card the cursor is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolioView {
    pub width: usize,
    pub height: usize,
    /// The cursor's item: its card is kept shown.
    pub cursor: Option<usize>,
    /// The page's cell at the view's top left, last time: it moves only as far as the cursor
    /// needs.
    pub scroll: (usize, usize),
}

/// A page cropped to a view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolioDrawing {
    pub sheet: Sheet,
    /// The page's cell at the view's top left.
    pub scroll: (usize, usize),
    /// Each item's card in the view's cells (it may be partly or wholly outside).
    pub cards: Vec<Option<Rect>>,
}

/// `page` cropped to `view`, scrolled as little as keeps the cursor's card shown, with markers
/// for the cards cut off (`^ 2 more`, `v 1 more`, `< 3 more`, `> 4 more`).
pub fn view(page: &Page, view: &FolioView) -> FolioDrawing {
    let (width, height) = (view.width, view.height);
    let keep = |scroll: usize, start: i32, end: i32, room: usize, total: usize| -> usize {
        let most = total.saturating_sub(room);
        let mut scroll = scroll.min(most) as i32;
        if end - scroll > room as i32 {
            scroll = end - room as i32;
        }
        if start < scroll {
            scroll = start;
        }
        scroll.clamp(0, most as i32) as usize
    };
    let cursor = view
        .cursor
        .and_then(|at| page.cards.get(at).copied().flatten());
    let scroll = match cursor {
        Some(rect) => (
            keep(
                view.scroll.0,
                rect.x - 1,
                rect.right() + 1,
                width,
                page.sheet.width,
            ),
            keep(
                view.scroll.1,
                rect.y - 1,
                rect.bottom() + 1,
                height,
                page.sheet.height,
            ),
        ),
        None => (
            view.scroll.0.min(page.sheet.width.saturating_sub(width)),
            view.scroll.1.min(page.sheet.height.saturating_sub(height)),
        ),
    };
    let mut sheet = Sheet::new(width, height);
    for y in 0..height.min(page.sheet.height.saturating_sub(scroll.1)) {
        for x in 0..width.min(page.sheet.width.saturating_sub(scroll.0)) {
            let mark = page.sheet.get(x + scroll.0, y + scroll.1);
            sheet.cells[y * width + x] = mark;
        }
    }
    let cards: Vec<Option<Rect>> = page
        .cards
        .iter()
        .map(|rect| {
            rect.map(|rect| {
                Rect::new(
                    rect.x - scroll.0 as i32,
                    rect.y - scroll.1 as i32,
                    rect.w,
                    rect.h,
                )
            })
        })
        .collect();
    let (w, h) = (width as i32, height as i32);
    let count = |cut: &dyn Fn(&Rect) -> bool| cards.iter().flatten().filter(|r| cut(r)).count();
    let above = count(&|r| r.bottom() <= 0);
    let below = count(&|r| r.y >= h);
    let left = count(&|r| r.right() <= 0 && r.bottom() > 0 && r.y < h);
    let right = count(&|r| r.x >= w && r.bottom() > 0 && r.y < h);
    let more = |n: usize, arrow: char| format!("{arrow} {n} more");
    if above > 0 {
        sheet.text(0, 0, &more(above, '^'), width, Ink::Marker);
    }
    if below > 0 && height > 1 {
        sheet.text(0, h - 1, &more(below, 'v'), width, Ink::Marker);
    }
    let middle = h / 2;
    if left > 0 {
        sheet.text(0, middle, &more(left, '<'), width, Ink::Marker);
    }
    if right > 0 {
        let text = more(right, '>');
        let at = w - text.chars().count() as i32;
        sheet.text(at.max(0), middle, &text, width, Ink::Marker);
    }
    FolioDrawing {
        sheet,
        scroll,
        cards,
    }
}

/// The nearest card in `direction` from item `from`'s, on screen (a row counts as two
/// columns), within a cone around the direction widened when nothing is there.
pub fn nearest(page: &Page, from: usize, direction: Direction) -> Option<usize> {
    let center = |rect: Rect| {
        (
            rect.x as f64 + rect.w as f64 / 2.0,
            (rect.y as f64 + rect.h as f64 / 2.0) * 2.0,
        )
    };
    let (fx, fy) = center(page.cards.get(from).copied().flatten()?);
    let (ux, uy) = match direction {
        Direction::Left => (-1.0, 0.0),
        Direction::Right => (1.0, 0.0),
        Direction::Up => (0.0, -1.0),
        Direction::Down => (0.0, 1.0),
    };
    for spread in [1.0, 4.0] {
        let mut found: Vec<(f64, usize)> = page
            .cards
            .iter()
            .enumerate()
            .filter(|&(at, _)| at != from)
            .filter_map(|(at, rect)| {
                let (cx, cy) = center((*rect)?);
                let (dx, dy) = (cx - fx, cy - fy);
                let along = dx * ux + dy * uy;
                let across = (dx * uy - dy * ux).abs();
                (along > 0.0 && across <= along * spread).then_some((along + 2.0 * across, at))
            })
            .collect();
        if !found.is_empty() {
            found.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            return Some(found[0].1);
        }
    }
    None
}

/// The info line of item `at`: its path, kind and lines, and its relations on the Folio
/// (`calls 2, called by 1`).
pub fn describe(folio: &Folio, at: usize) -> String {
    let Some(item) = folio.items.get(at) else {
        return String::new();
    };
    let mut parts = vec![
        item.path.trim_start_matches(" > ").to_string(),
        item.kind.word().to_string(),
    ];
    if item.lines > 0 {
        parts.push(format!("{} loc", cards::count(item.lines as u64)));
    }
    if !item.present {
        parts.push("not in the code now".to_string());
    }
    let mut relations: BTreeMap<String, usize> = BTreeMap::new();
    for link in &folio.links {
        let word = if link.from == item.path {
            link.kind.forward()
        } else if link.to == item.path {
            link.kind.inverse()
        } else {
            continue;
        };
        *relations.entry(word.to_string()).or_default() += 1;
    }
    let mut words: Vec<(usize, String)> = RelationKind::ALL
        .iter()
        .flat_map(|kind| [kind.forward(), kind.inverse()])
        .enumerate()
        .filter_map(|(order, word)| relations.get(word).map(|n| (order, format!("{word} {n}"))))
        .collect();
    words.sort();
    words.dedup_by(|a, b| a.1 == b.1);
    let words: Vec<String> = words.into_iter().map(|(_, word)| word).collect();
    if words.is_empty() {
        parts.push("no relation on the Folio".to_string());
    } else {
        parts.push(words.join(", "));
    }
    // the notes of its relations
    for link in &folio.links {
        if link.from != item.path && link.to != item.path {
            continue;
        }
        if let Some(note) = &link.note {
            parts.push(format!("note: {note}"));
        }
    }
    parts.join(" · ")
}

/// The legend of a page: each kind of line drawn, with a stretch of it (`── calls`), then where
/// the lines come from when not all were found by a server (`mine`, `new`, `gone`), and how many
/// relations are hidden.
pub fn legend(page: &Page) -> String {
    let mut parts: Vec<String> = page
        .legend
        .iter()
        .map(|kind| format!("{} {}", kind.sample(), kind.label()))
        .collect();
    for origin in &page.origins {
        let sample = match origin {
            Origin::Mine => "╭╯",
            _ => "──",
        };
        if let Some(word) = origin.word() {
            parts.push(format!("{sample} {word}"));
        }
    }
    match page.hidden {
        0 => {}
        1 => parts.push("1 hidden".to_string()),
        n => parts.push(format!("{n} hidden")),
    }
    parts.join("  ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small repository: a login flow, a session store, a trait with two implementations.
    fn graph() -> Graph {
        Graph::parse(
            "repo\tdemo
file\tsrc/auth/login.rs\t120
member\tsrc/auth/login.rs > handle\t30\tf\tfn handle(req: Request) -> Response
member\tsrc/auth/login.rs > authenticate\t42\tf\tfn authenticate(user: &User) -> bool
member\tsrc/auth/login.rs > verify\t12\tf\tfn verify(hash: &str) -> bool
file\tsrc/auth/session.rs\t80
type\tsrc/auth/session.rs > Session\t40\t\tstruct Session
member\tsrc/auth/session.rs > Session > open\t20\tf\tfn open() -> Session
member\tsrc/auth/session.rs > Session > user\t3\t\tuser: User
file\tsrc/model.rs\t50
type\tsrc/model.rs > User\t20\t\tstruct User
type\tsrc/model.rs > Auth\t10\ti\ttrait Auth
type\tsrc/model.rs > Password\t20\t\tstruct Password
type\tsrc/model.rs > Token\t20\t\tstruct Token
file\tsrc/main.rs\t40
member\tsrc/main.rs > main\t10\tf\tfn main()
edge\tcalls\tsrc/main.rs > main\tsrc/auth/login.rs > handle\t1
edge\tcalls\tsrc/auth/login.rs > handle\tsrc/auth/login.rs > authenticate\t2
edge\tcalls\tsrc/auth/login.rs > authenticate\tsrc/auth/login.rs > verify\t1
edge\tcalls\tsrc/auth/login.rs > authenticate\tsrc/auth/session.rs > Session > open\t1
edge\timports\tsrc/main.rs\tsrc/auth/login.rs\t1
edge\timports\tsrc/auth/login.rs\tsrc/auth/session.rs\t1
edge\timports\tsrc/auth/login.rs\tsrc/model.rs > User\t1
edge\treferences\tsrc/auth/login.rs > authenticate\tsrc/model.rs > User\t1\t@12
edge\treferences\tsrc/auth/session.rs > Session > open\tsrc/model.rs > User\t1\t@40
edge\ttype-definition\tsrc/auth/session.rs > Session\tsrc/model.rs > User\t1
edge\timplements\tsrc/model.rs > Password\tsrc/model.rs > Auth\t1
edge\timplements\tsrc/model.rs > Token\tsrc/model.rs > Auth\t1
",
        )
        .unwrap()
    }

    fn folio(graph: &Graph, paths: &[&str]) -> Folio {
        let mut folio = Folio::new();
        for path in paths {
            assert!(folio.add(graph, graph.find(path).unwrap()), "{path}");
        }
        folio
    }

    fn links(folio: &Folio) -> Vec<String> {
        folio
            .links
            .iter()
            .map(|link| format!("{} {} {}", link.from, link.kind.forward(), link.to))
            .collect()
    }

    fn column(folio: &Folio, path: &str) -> i32 {
        folio.items[folio.position(path).unwrap()]
            .slot
            .unwrap()
            .column
    }

    #[test]
    fn only_the_relations_among_the_items_are_found() {
        let graph = graph();
        let folio = folio(
            &graph,
            &[
                "src/auth/login.rs > handle",
                "src/auth/login.rs > authenticate",
            ],
        );
        // authenticate calls verify and open too: neither is on the Folio
        assert_eq!(
            links(&folio),
            vec!["src/auth/login.rs > handle calls src/auth/login.rs > authenticate"]
        );
    }

    #[test]
    fn each_kind_of_relation_is_found() {
        let graph = graph();
        let folio = folio(
            &graph,
            &[
                "src/main.rs",
                "src/auth/login.rs",
                "src/auth/session.rs > Session",
                "src/model.rs > User",
                "src/model.rs > Auth",
                "src/model.rs > Password",
            ],
        );
        let found = links(&folio);
        for want in [
            "src/main.rs imports src/auth/login.rs",
            // a file importing a symbol uses it
            "src/auth/login.rs uses src/model.rs > User",
            // a field's type
            "src/auth/session.rs > Session of type src/model.rs > User",
            "src/model.rs > Password implements src/model.rs > Auth",
        ] {
            assert!(found.contains(&want.to_string()), "{want} in {found:?}");
        }
        // Token is not on the Folio: nothing to it
        assert!(!found.iter().any(|link| link.contains("Token")));
    }

    #[test]
    fn a_reference_inside_a_function_is_the_functions() {
        let graph = graph();
        // open's reference to User falls inside Session (open is in it): Session uses User,
        // but the type definition says more
        let folio_with_open = folio(
            &graph,
            &[
                "src/auth/session.rs > Session > open",
                "src/model.rs > User",
            ],
        );
        assert_eq!(
            links(&folio_with_open),
            vec!["src/auth/session.rs > Session > open uses src/model.rs > User"]
        );
        // with the file only, the file uses it
        let with_file = folio(&graph, &["src/auth/session.rs", "src/model.rs > User"]);
        assert_eq!(
            links(&with_file),
            vec!["src/auth/session.rs of type src/model.rs > User"]
        );
    }

    #[test]
    fn layout_goes_by_the_direction_of_the_relations() {
        let graph = graph();
        let folio = folio(
            &graph,
            &[
                "src/auth/login.rs > authenticate",
                "src/auth/login.rs > handle",
                "src/main.rs > main",
                "src/auth/login.rs > verify",
            ],
        );
        let (main, handle, auth, verify) = (
            column(&folio, "src/main.rs > main"),
            column(&folio, "src/auth/login.rs > handle"),
            column(&folio, "src/auth/login.rs > authenticate"),
            column(&folio, "src/auth/login.rs > verify"),
        );
        assert!(main < handle && handle < auth && auth < verify);
        // implementations left of what they implement, next to it
        let traits = folio_of_trait(&graph);
        let auth = column(&traits, "src/model.rs > Auth");
        assert_eq!(column(&traits, "src/model.rs > Password"), auth - 1);
        assert_eq!(column(&traits, "src/model.rs > Token"), auth - 1);
    }

    fn folio_of_trait(graph: &Graph) -> Folio {
        folio(
            graph,
            &[
                "src/model.rs > Auth",
                "src/model.rs > Password",
                "src/model.rs > Token",
            ],
        )
    }

    #[test]
    fn adding_a_card_moves_the_fewest() {
        let graph = graph();
        let mut folio = folio(
            &graph,
            &[
                "src/auth/login.rs > handle",
                "src/auth/login.rs > authenticate",
                "src/auth/login.rs > verify",
            ],
        );
        let before: Vec<Option<Slot>> = folio.items.iter().map(|item| item.slot).collect();
        // open is called by authenticate: right of it, the others stay
        folio.add(
            &graph,
            graph.find("src/auth/session.rs > Session > open").unwrap(),
        );
        let after: Vec<Option<Slot>> = folio.items.iter().map(|item| item.slot).collect();
        assert_eq!(&after[..3], &before[..]);
        assert_eq!(
            column(&folio, "src/auth/session.rs > Session > open"),
            column(&folio, "src/auth/login.rs > authenticate") + 1
        );
        // a caller of the first column: everything moves right together, nothing else
        folio.add(&graph, graph.find("src/main.rs > main").unwrap());
        let shifted: Vec<Option<Slot>> = folio.items.iter().map(|item| item.slot).collect();
        for (old, new) in after.iter().zip(&shifted) {
            let (old, new) = (old.unwrap(), new.unwrap());
            assert_eq!((old.column + 1, old.row), (new.column, new.row));
        }
        assert_eq!(column(&folio, "src/main.rs > main"), 0);
    }

    #[test]
    fn new_cards_take_their_rows_heaviest_first() {
        let mut graph = Graph::parse(
            "repo\tdemo\nfile\ta.rs\t90\nmember\ta.rs > small\t5\tf\n\
             member\ta.rs > big\t60\tf\nmember\ta.rs > hub\t5\tf\n\
             member\ta.rs > user\t5\tf\nmember\ta.rs > other\t5\tf\n",
        )
        .unwrap();
        let find = |graph: &Graph, path: &str| graph.find(path).unwrap();
        // no relations: the bigger takes the first row, though it came second
        let mut folio = Folio::new();
        folio.add_all(
            &graph,
            &[find(&graph, "a.rs > small"), find(&graph, "a.rs > big")],
        );
        let row = |folio: &Folio, path: &str| {
            folio.items[folio.position(path).unwrap()].slot.unwrap().row
        };
        assert!(row(&folio, "a.rs > big") < row(&folio, "a.rs > small"));
        // the one with more relations on the Folio before the one with more lines
        let (hub, user, other) = (
            find(&graph, "a.rs > hub"),
            find(&graph, "a.rs > user"),
            find(&graph, "a.rs > other"),
        );
        graph.edge(user, hub, EdgeKind::Calls, 1, false);
        graph.edge(other, hub, EdgeKind::Calls, 1, false);
        let mut folio = Folio::new();
        folio.add_all(&graph, &[user, other]);
        folio.add_all(&graph, &[find(&graph, "a.rs > big"), hub]);
        assert_eq!(
            column(&folio, "a.rs > hub"),
            column(&folio, "a.rs > user") + 1
        );
        assert!(row(&folio, "a.rs > hub") <= row(&folio, "a.rs > big"));
    }

    #[test]
    fn a_relation_found_later_pushes_its_target_right() {
        let mut graph = Graph::parse(
            "repo\tdemo\nfile\ta.rs\t10\nmember\ta.rs > f\t5\tf\nmember\ta.rs > g\t5\tf\n",
        )
        .unwrap();
        let mut folio = folio(&graph, &["a.rs > f", "a.rs > g"]);
        let f = folio.items[0].slot.unwrap();
        let g = folio.items[1].slot.unwrap();
        // no relation yet: g in the column with the fewest cards (a new one is not made)
        assert_eq!(f.column, g.column);
        let (a, b) = (
            graph.find("a.rs > f").unwrap(),
            graph.find("a.rs > g").unwrap(),
        );
        graph.edge(a, b, EdgeKind::Calls, 1, false);
        assert!(folio.refresh(&graph));
        assert_eq!(folio.items[0].slot, Some(f));
        assert_eq!(folio.items[1].slot.unwrap().column, f.column + 1);
    }

    #[test]
    fn removing_and_clearing() {
        let graph = graph();
        let mut folio = folio_of_trait(&graph);
        let token = folio.items[2].slot;
        assert!(folio.remove("src/model.rs > Password"));
        assert_eq!(folio.items.len(), 2);
        assert_eq!(folio.items[1].slot, token);
        assert!(!folio
            .links
            .iter()
            .any(|link| link.from.contains("Password")));
        folio.clear();
        assert!(folio.is_empty() && folio.links.is_empty());
    }

    #[test]
    fn folders_are_not_items() {
        let graph = graph();
        let mut folio = Folio::new();
        assert!(!folio.add(&graph, graph.find("src/auth").unwrap()));
        assert!(folio.is_empty());
    }

    fn drawn(folio: &Folio, tier: Tier) -> Page {
        draw(folio, tier)
    }

    #[test]
    fn lines_are_orthogonal_with_arrows_and_cards_never_overlap() {
        let graph = graph();
        let folio = folio(
            &graph,
            &[
                "src/main.rs > main",
                "src/auth/login.rs > handle",
                "src/auth/login.rs > authenticate",
                "src/auth/login.rs > verify",
                "src/auth/session.rs > Session > open",
                "src/model.rs > User",
            ],
        );
        for tier in [Tier::Full, Tier::Compact] {
            let page = drawn(&folio, tier);
            let text = page.sheet.to_text();
            for diagonal in ['╱', '╲', '/', '\\'] {
                let lines_only: String = (0..page.sheet.height)
                    .flat_map(|y| (0..page.sheet.width).map(move |x| (x, y)))
                    .map(|(x, y)| page.sheet.get(x, y))
                    .filter(|mark| matches!(mark.ink, Ink::Line(..) | Ink::Arrow(..)))
                    .map(|mark| mark.ch)
                    .collect();
                assert!(!lines_only.contains(diagonal), "{diagonal} in\n{text}");
            }
            let arrows = (0..page.sheet.height)
                .flat_map(|y| (0..page.sheet.width).map(move |x| (x, y)))
                .filter(|&(x, y)| matches!(page.sheet.get(x, y).ink, Ink::Arrow(..)))
                .count();
            assert!(arrows >= 4, "arrows in\n{text}");
            let rects: Vec<Rect> = page.cards.iter().flatten().copied().collect();
            for (at, a) in rects.iter().enumerate() {
                for b in &rects[at + 1..] {
                    assert!(!a.intersects(b), "{a:?} {b:?}");
                }
            }
            // every line cell is outside every card
            for y in 0..page.sheet.height {
                for x in 0..page.sheet.width {
                    if matches!(page.sheet.get(x, y).ink, Ink::Line(..) | Ink::Arrow(..)) {
                        assert!(!rects.iter().any(|r| r.contains(x as i32, y as i32)));
                    }
                }
            }
        }
    }

    #[test]
    fn an_arrow_points_into_the_card_it_ends_at() {
        let graph = graph();
        let folio = folio(
            &graph,
            &[
                "src/auth/login.rs > handle",
                "src/auth/login.rs > authenticate",
            ],
        );
        let page = drawn(&folio, Tier::Compact);
        let target = page.cards[1].unwrap();
        let (x, y) = (0..page.sheet.height)
            .flat_map(|y| (0..page.sheet.width).map(move |x| (x, y)))
            .find(|&(x, y)| matches!(page.sheet.get(x, y).ink, Ink::Arrow(..)))
            .unwrap();
        let mark = page.sheet.get(x, y);
        let (dx, dy) = match mark.ch {
            '>' => (1, 0),
            '<' => (-1, 0),
            '^' => (0, -1),
            _ => (0, 1),
        };
        assert!(
            target.contains(x as i32 + dx, y as i32 + dy),
            "{}",
            page.sheet.to_text()
        );
        assert_eq!(page.legend, vec![RelationKind::Calls]);
        assert_eq!(legend(&page), "── calls");
    }

    #[test]
    fn imports_and_calls_have_their_own_line_styles() {
        let graph = graph();
        let folio = folio(&graph, &["src/main.rs", "src/auth/login.rs"]);
        let page = drawn(&folio, Tier::Compact);
        assert_eq!(page.legend, vec![RelationKind::Imports]);
        assert_eq!(legend(&page), "╌╌ imports");
        let lines: String = (0..page.sheet.height)
            .flat_map(|y| (0..page.sheet.width).map(move |x| (x, y)))
            .filter(|&(x, y)| matches!(page.sheet.get(x, y).ink, Ink::Line(..)))
            .map(|(x, y)| page.sheet.get(x, y).ch)
            .collect();
        assert!(!lines.is_empty(), "{}", page.sheet.to_text());
        // dashed on its straight runs, never the calls' solid line
        assert!(
            lines.chars().all(|ch| !matches!(ch, '─' | '│')),
            "{}",
            page.sheet.to_text()
        );
        assert_ne!(RelationKind::Imports.sample(), RelationKind::Calls.sample());
    }

    #[test]
    fn the_view_follows_the_cursor_with_markers() {
        let graph = graph();
        let folio = folio(
            &graph,
            &[
                "src/main.rs > main",
                "src/auth/login.rs > handle",
                "src/auth/login.rs > authenticate",
                "src/auth/login.rs > verify",
            ],
        );
        let page = drawn(&folio, Tier::Compact);
        let last = folio.position("src/auth/login.rs > verify").unwrap();
        let shown = view(
            &page,
            &FolioView {
                width: 40,
                height: 10,
                cursor: Some(last),
                scroll: (0, 0),
            },
        );
        let rect = shown.cards[last].unwrap();
        assert!(rect.x >= 0 && rect.right() <= 40, "{rect:?}");
        assert!(
            shown.sheet.to_text().contains("< "),
            "{}",
            shown.sheet.to_text()
        );
        // h goes back left
        assert_eq!(
            nearest(&page, last, Direction::Left),
            folio.position("src/auth/login.rs > authenticate")
        );
    }

    #[test]
    fn the_info_line_says_the_relations_on_the_folio() {
        let graph = graph();
        let folio = folio(
            &graph,
            &[
                "src/auth/login.rs > handle",
                "src/auth/login.rs > authenticate",
                "src/auth/login.rs > verify",
            ],
        );
        let at = folio.position("src/auth/login.rs > authenticate").unwrap();
        assert_eq!(
            describe(&folio, at),
            "src/auth/login.rs > authenticate · function · 42 loc · calls 1, called by 1"
        );
        // a field's line points to its type: the type is the field's type
        let typed = self::folio(
            &graph,
            &["src/auth/session.rs > Session", "src/model.rs > User"],
        );
        let user = typed.position("src/model.rs > User").unwrap();
        assert!(
            describe(&typed, user).ends_with("type of 1"),
            "{}",
            describe(&typed, user)
        );
        let session = typed.position("src/auth/session.rs > Session").unwrap();
        assert!(
            describe(&typed, session).ends_with("of type 1"),
            "{}",
            describe(&typed, session)
        );
    }
}
