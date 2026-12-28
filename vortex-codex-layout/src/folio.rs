//! Folios: pages where you investigate. The Index can show everything; a Folio shows only what you
//! chose, and only the relations among what you chose: five cards and the lines between them, where
//! the Index would list a thousand connections.
//!
//! - **The model** ([`Folio`]): a plain list of [`Item`]s (each named by its path in the graph,
//!   `src/auth/login.rs > Session > open`, which stays the same as the graph is made again and
//!   will name it in a saved Folio) and the [`Link`]s found among them. Each item keeps the last
//!   facts its card showed and its place on the page ([`Slot`]): automatic for now, kept so that
//!   a later editor can store places moved by hand. Nothing in it is tied to a screen.
//! - **Relations** ([`relations()`]): every edge of the graph between two items both on the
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
//! - **Drawing** ([`page`], [`view()`]): cards of one size (full when there are very few and they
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
use crate::graph::{Graph, Kind, NodeId};
use crate::index::compact_line;
use crate::sections;

mod arrange;
mod draw;
mod relations;
mod router;
#[cfg(test)]
mod tests;
mod view;

pub use draw::*;
pub use relations::*;
pub use view::*;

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
    /// Why the graph doesn't have it, when it doesn't.
    pub missing: Missing,
}

/// Why the graph doesn't have an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Missing {
    /// The code doesn't have it.
    #[default]
    Gone,
    /// Its file is still being read: nothing says yet whether the code has it.
    Loading,
    /// Nothing can say: its file can't be read, or no file read so far uses the package.
    Unknown,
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
            missing: Missing::Gone,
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
            self.missing,
        );
        let changed = before
            != (
                &kind,
                &node.name,
                &detail,
                &place,
                node.lines,
                node.bytes,
                true,
                Missing::Gone,
            );
        if changed {
            self.kind = kind;
            self.name = node.name.clone();
            self.detail = detail;
            self.place = place;
            self.lines = node.lines;
            self.bytes = node.bytes;
            self.present = true;
            self.missing = Missing::Gone;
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
            missing: Missing::Gone,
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

    /// Says why the graph doesn't have the item at `at`; returns whether that is new.
    pub fn set_missing(&mut self, at: usize, missing: Missing) -> bool {
        let item = &mut self.items[at];
        let changed = item.present || item.missing != missing;
        (item.present, item.missing) = (false, missing);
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
}
