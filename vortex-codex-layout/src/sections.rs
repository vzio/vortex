//! What is below a node, in sections: what the Index lists for the current level (its
//! Bibliography).
//!
//! - A **folder** (or the repository): its children, one section without a heading.
//! - A **file**: its symbols (types and functions), then **Imports** (the files of the
//!   repository it imports) and **Imported by** (the files that import it), **Dependencies**
//!   (the packages outside the repository it imports, with their import sites) and **Changes
//!   with** (the files that change in the same commits). A data or prose file has only the last.
//! - A **function or method**: **Callers** (with what only its name says may call it, apart) and
//!   **Callees**, in the repository (calls into a
//!   package outside it are left out: they are no place to go), **Implementations** for a method
//!   of a trait or an interface, **Definition** and **Type definition** where they are elsewhere,
//!   and **References**, grouped by file.
//! - A **type**: its members, then the callers and callees of its methods from outside it, and
//!   the same as a function from Implementations on.
//! - A function whose language tells its steps has what it does ([`SectionKind::Does`]) in the place
//!   of its callees.
//! - A field or a constant: Definition, Type definition and References.
//! - A type, a field or a variable whose language tells what is done with it: its life
//!   ([`LifePart`]) in the place of its members, its calls and its references.
//! - A **package**: **Imported by**, **Used**, the parts of it the repository uses, and
//!   **Available**, what it offers from outside, in its own order (modules, types, the rest). A
//!   module of a package has what it holds as **Available** too, a type of one its **Members**.
//!
//! Each section is in the Index's order (heaviest first, unless it says otherwise) and numbered
//! on its own. Names of relations carry their place ([`trimmed`]): a path trimmed to the common
//! ancestor of everything shown, keeping what tells them apart. Some entries carry a label
//! (`7 of 12 commits`, `(cycle dependency)`).

use std::collections::{HashMap, HashSet};

use crate::cards::Facts;
use crate::graph::{EdgeKind, Graph, Kind, NodeId, SymbolKind};
use crate::index::{items_of, sort, Paint};

/// What a section lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SectionKind {
    /// A folder's folders and files.
    Children,
    /// A file's types and functions.
    Symbols,
    /// A type's members.
    Members,
    Imports,
    ImportedBy,
    /// The packages outside the repository a file imports.
    Dependencies,
    /// The files that change in the same commits as a file.
    ChangesWith,
    Callers,
    /// The functions that call something with the name of a function where its server doesn't tell
    /// what: by the name alone. One row until it is opened ([`crate::index::IndexView::named`]).
    Named,
    Callees,
    /// What a function does, step by step: [`Text`]s given by the screen, in the place of the callees
    /// ([`crate::index::IndexView::does`]).
    Does,
    /// The types (or methods) implementing a trait or an interface (or one of its methods).
    Implementations,
    Definition,
    TypeDefinition,
    /// The places that name a symbol, by the symbol (or file) each is in.
    References,
    /// The parts of a package the repository uses.
    Used,
    /// What a package, or a module of one, offers from outside ([`Graph::offer`]).
    Available,
    /// The Folio documents of the repository (at its level), or those that mention the node (its
    /// Bibliography): entries outside the graph, given by the screen as [`Text`]s (see
    /// docs/guide/codex/folio-documents.md).
    Folios,
    /// What a Folio document holds, below one: its headings, diagrams and snippets.
    Outline,
    /// A part of the life of a type, a field or a variable: [`Text`]s given by the screen, in the
    /// place of the members, the calls and the references ([`crate::index::IndexView::life`]).
    Life(LifePart),
}

/// The parts of a life, in the order in which a page has them: of a type, then of a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LifePart {
    Has,
    Made,
    Kept,
    Used,
    /// Its functions that nobody else was seen to call.
    Inside,
    SeenToChange,
    Put,
    End,
    Named,
    Set,
    Changed,
    Lent,
    Decides,
    Read,
    /// The name that it has outside of the code, in texts.
    Outside,
    /// Places that have a name of it, and of which no server knows more.
    Unknown,
    Tests,
}

impl LifePart {
    pub fn heading(self) -> &'static str {
        match self {
            LifePart::Has => "Has",
            LifePart::Made => "Made in",
            LifePart::Kept => "Kept in",
            LifePart::Used => "Used",
            LifePart::Inside => "Its other functions",
            LifePart::SeenToChange => "Seen to change it",
            LifePart::Put => "Put there, replaced, let go",
            LifePart::End => "Its end",
            LifePart::Named => "Named elsewhere",
            LifePart::Set => "Set",
            LifePart::Changed => "Changed",
            LifePart::Lent => "Called on it, or handed out",
            LifePart::Decides => "Decides",
            LifePart::Read => "Read",
            LifePart::Outside => "Its outside name, in text",
            LifePart::Unknown => "By name",
            LifePart::Tests => "In tests",
        }
    }

    /// What one of its rows does, on a page that is too short for headings.
    pub fn does(self) -> &'static str {
        match self {
            LifePart::Has => "in it",
            LifePart::Made => "makes one",
            LifePart::Kept => "keeps one",
            LifePart::Used => "used",
            LifePart::Inside => "of its own",
            LifePart::SeenToChange => "changes it",
            LifePart::Put => "puts one there",
            LifePart::End => "its end",
            LifePart::Named => "names it",
            LifePart::Set => "sets it",
            LifePart::Changed => "changes it",
            LifePart::Lent => "may change it",
            LifePart::Decides => "decides by it",
            LifePart::Read => "reads it",
            LifePart::Outside => "its outside name",
            LifePart::Unknown => "by name",
            LifePart::Tests => "a test",
        }
    }
}

impl SectionKind {
    /// Its heading; a folder's children have none.
    pub fn heading(self) -> Option<&'static str> {
        Some(match self {
            SectionKind::Children => return None,
            SectionKind::Symbols => "Symbols",
            SectionKind::Members => "Members",
            SectionKind::Imports => "Imports",
            SectionKind::ImportedBy => "Imported by",
            SectionKind::Dependencies => "Dependencies",
            SectionKind::ChangesWith => "Changes with",
            SectionKind::Callers => "Callers",
            SectionKind::Named => "By name",
            SectionKind::Callees => "Callees",
            SectionKind::Does => "What it does",
            SectionKind::Implementations => "Implementations",
            SectionKind::Definition => "Definition",
            SectionKind::TypeDefinition => "Type definition",
            SectionKind::References => "References",
            SectionKind::Used => "Used",
            SectionKind::Available => "Available",
            SectionKind::Folios => "Folios",
            SectionKind::Outline => "Outline",
            SectionKind::Life(part) => part.heading(),
        })
    }

    /// A relation (its entries live elsewhere: `Enter` goes to them), not something under the
    /// node.
    pub fn is_relation(self) -> bool {
        !matches!(
            self,
            SectionKind::Children
                | SectionKind::Symbols
                | SectionKind::Members
                | SectionKind::Used
                | SectionKind::Available
                | SectionKind::Folios
                | SectionKind::Outline
                | SectionKind::Does
                | SectionKind::Life(_)
        )
    }

    /// Whether having none says something (that no file imports this one), so that its heading shows
    /// then too.
    pub fn says_none(self) -> bool {
        matches!(
            self,
            SectionKind::Children
                | SectionKind::Callers
                | SectionKind::ImportedBy
                | SectionKind::References
        )
    }

    /// The word for its entries, for `+12 callers`.
    pub fn noun(self) -> &'static str {
        match self {
            SectionKind::Children => "items",
            SectionKind::Symbols => "symbols",
            SectionKind::Members => "members",
            SectionKind::Imports => "imports",
            SectionKind::ImportedBy => "importers",
            SectionKind::Dependencies => "packages",
            SectionKind::ChangesWith => "files",
            SectionKind::Callers => "callers",
            SectionKind::Named => "places",
            SectionKind::Callees => "callees",
            SectionKind::Does => "rows",
            SectionKind::Implementations => "implementations",
            SectionKind::Definition => "definitions",
            SectionKind::TypeDefinition => "definitions",
            SectionKind::References => "symbols",
            SectionKind::Used => "parts",
            SectionKind::Available => "items",
            SectionKind::Folios => "documents",
            SectionKind::Outline => "parts",
            SectionKind::Life(_) => "places",
        }
    }
}

impl SectionKind {
    /// So many of its entries: `1 caller`, `12 callers`.
    pub fn some(self, n: usize) -> String {
        let nouns = self.noun();
        crate::cards::plural(n as u64, nouns.trim_end_matches('s'), nouns)
    }
}

/// A section: its kind and its entries, heaviest first, with what some of them say after
/// their name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub kind: SectionKind,
    pub items: Vec<NodeId>,
    /// What an entry says after its name: `12 sites`, `7 of 12 commits`, `(cycle dependency)`.
    pub labels: HashMap<NodeId, String>,
    /// What is said of an item in the place of where it lives: when a caller calls.
    pub said: HashMap<NodeId, String>,
    /// What its heading counts when it isn't its entries (References: the places, not the
    /// symbols they are in).
    pub total: Option<usize>,
    /// Its entries that aren't nodes (Folio documents), after its items.
    pub texts: Vec<Text>,
    /// Its heading, when it isn't its kind's.
    pub title: Option<String>,
    /// Its entries are what a package offers: in the package's order, each with its signature and
    /// the first line of its documentation.
    pub offered: bool,
}

/// An entry that isn't a node of the graph: a Folio document (`Auth flow`, `2 diagrams · 3
/// snippets`), a line of its outline.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Text {
    pub title: String,
    /// What it says under its title (or after it, as a block); may be empty.
    pub line: String,
    /// It is known by its name only.
    pub by_name: bool,
    /// The parts of its title that aren't painted as the rest.
    pub paints: Vec<(std::ops::Range<usize>, Paint)>,
    /// What stands before it, at the edge: that it opens (`▸`), that it is open.
    pub sign: Option<char>,
    /// The levels of rows that it is in.
    pub depth: usize,
}

impl Text {
    pub fn new(title: impl Into<String>, line: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            line: line.into(),
            ..Self::default()
        }
    }
}

impl Section {
    pub fn new(kind: SectionKind, items: Vec<NodeId>) -> Self {
        Self {
            kind,
            items,
            labels: HashMap::new(),
            said: HashMap::new(),
            total: None,
            texts: Vec::new(),
            title: None,
            offered: false,
        }
    }

    /// A section of entries that aren't nodes.
    pub fn of_texts(kind: SectionKind, texts: Vec<Text>) -> Self {
        Self {
            texts,
            ..Self::new(kind, Vec::new())
        }
    }

    /// Its entries: its items, then its texts.
    pub fn len(&self) -> usize {
        self.items.len() + self.texts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Entry `index` if it is a text.
    pub fn text(&self, index: usize) -> Option<&Text> {
        self.texts.get(index.checked_sub(self.items.len())?)
    }

    /// Its heading; a folder's children have none.
    pub fn heading(&self) -> Option<&str> {
        self.title.as_deref().or(self.kind.heading())
    }

    /// What its heading counts.
    pub fn count(&self) -> usize {
        self.total.unwrap_or(self.len())
    }

    /// What `id` says after its name.
    pub fn label(&self, id: NodeId) -> Option<&str> {
        self.labels.get(&id).map(String::as_str)
    }
}

/// Whether `id` is a function (a callable member).
pub fn is_function(graph: &Graph, id: NodeId) -> bool {
    let node = graph.node(id);
    node.kind == Kind::Member && node.callable
}

/// Whether a file holds code: it has lines of code, symbols or import sites (a data or prose
/// file has none of them).
fn is_code(graph: &Graph, id: NodeId) -> bool {
    let node = graph.node(id);
    node.lines > 0 || node.sites > 0 || !node.children.is_empty()
}

/// Whether `id` is a part of a package (a node under a dependency).
pub fn is_part(graph: &Graph, id: NodeId) -> bool {
    graph
        .node(id)
        .parent
        .is_some_and(|parent| graph.node(parent).kind == Kind::Dependency)
}

/// Whether `id` is in a package outside the repository (not the package itself).
pub fn in_package(graph: &Graph, id: NodeId) -> bool {
    graph.node(id).kind != Kind::Dependency && package_of(graph, id).is_some()
}

/// The section for what `id`, something in a package, holds: a module's contents, a type's
/// members; `None` for a function, and for a part of which nothing more is known.
fn held(graph: &Graph, id: NodeId) -> Option<SectionKind> {
    match graph.node(id).offered.as_ref()?.what {
        SymbolKind::Module => Some(SectionKind::Available),
        what if what.has_members() => Some(SectionKind::Members),
        _ => None,
    }
}

/// The kinds of sections below `id`, before their entries: what the Index shows even while
/// they load. Definition and Type definition only once they point elsewhere.
pub fn kinds(graph: &Graph, facts: &Facts, id: NodeId) -> Vec<SectionKind> {
    let node = graph.node(id);
    let mut kinds = match node.kind {
        Kind::Repo | Kind::Folder => return vec![SectionKind::Children],
        Kind::File if is_code(graph, id) => {
            return vec![
                SectionKind::Symbols,
                SectionKind::Imports,
                SectionKind::ImportedBy,
                SectionKind::Dependencies,
                SectionKind::ChangesWith,
            ]
        }
        Kind::File => return vec![SectionKind::ChangesWith],
        Kind::Dependency => {
            return vec![
                SectionKind::ImportedBy,
                SectionKind::Used,
                SectionKind::Available,
            ]
        }
        Kind::Type | Kind::Member if in_package(graph, id) => {
            return held(graph, id).into_iter().collect()
        }
        Kind::Type => vec![
            SectionKind::Members,
            SectionKind::Callers,
            SectionKind::Callees,
        ],
        Kind::Member if node.callable => vec![
            SectionKind::Callers,
            SectionKind::Named,
            SectionKind::Callees,
        ],
        Kind::Member => Vec::new(),
    };
    let interface = node.interface
        || (node.kind == Kind::Member
            && node
                .parent
                .is_some_and(|parent| graph.node(parent).interface));
    if interface {
        kinds.push(SectionKind::Implementations);
    }
    for (kind, edge) in [
        (SectionKind::Definition, EdgeKind::Definition),
        (SectionKind::TypeDefinition, EdgeKind::TypeDefinition),
    ] {
        if facts.edges_out(graph, id, edge).any(|edge| edge.to != id) {
            kinds.push(kind);
        }
    }
    kinds.push(SectionKind::References);
    kinds
}

/// What a node without sections says instead.
pub fn nothing_below(graph: &Graph, id: NodeId) -> String {
    let node = graph.node(id);
    match node.kind {
        Kind::File => format!("not code, {}", crate::cards::size(node.bytes)),
        Kind::Dependency => "a package outside the repository".to_string(),
        _ => match (&node.offered, &node.detail) {
            (Some(offered), _) if offered.signature.is_some() || offered.doc.is_some() => {
                let said = [&offered.signature, &offered.doc];
                let said: Vec<&str> = said.into_iter().flatten().map(String::as_str).collect();
                said.join(" - ")
            }
            (_, Some(detail)) => detail.clone(),
            _ => "nothing below".to_string(),
        },
    }
}

/// The sections below `id`, each heaviest first (or in its own order).
pub fn sections(graph: &Graph, facts: &Facts, id: NodeId) -> Vec<Section> {
    kinds(graph, facts, id)
        .into_iter()
        .map(|kind| section(graph, facts, id, kind))
        .collect()
}

/// One section below `id`.
pub fn section(graph: &Graph, facts: &Facts, id: NodeId, kind: SectionKind) -> Section {
    let sorted = |mut items: Vec<NodeId>| {
        sort(graph, facts, &mut items);
        Section::new(kind, items)
    };
    match kind {
        SectionKind::Available => offers(graph, id, kind),
        SectionKind::Members if in_package(graph, id) => offers(graph, id, kind),
        SectionKind::Children | SectionKind::Symbols | SectionKind::Members => {
            sorted(items_of(graph, id))
        }
        SectionKind::Imports => cycle_marks(facts, id, sorted(imports(graph, facts, id))),
        SectionKind::ImportedBy if graph.node(id).kind == Kind::Dependency => counted(
            graph,
            facts,
            kind,
            importers_counted(graph, facts, id),
            "site",
        ),
        SectionKind::ImportedBy => cycle_marks(facts, id, sorted(importers(graph, facts, id))),
        SectionKind::Dependencies => {
            counted(graph, facts, kind, dependencies(graph, facts, id), "site")
        }
        SectionKind::ChangesWith => changes_with(graph, facts, id),
        SectionKind::Callers => sorted(callers(graph, facts, id)),
        SectionKind::Callees => sorted(callees(graph, facts, id)),
        SectionKind::Implementations => sorted(
            facts
                .edges_in(graph, id, EdgeKind::Implements)
                .map(|edge| edge.from)
                .filter(|&from| from != id)
                .collect::<HashSet<_>>()
                .into_iter()
                .collect(),
        ),
        SectionKind::Definition | SectionKind::TypeDefinition => {
            let edge = match kind {
                SectionKind::Definition => EdgeKind::Definition,
                _ => EdgeKind::TypeDefinition,
            };
            sorted(
                facts
                    .edges_out(graph, id, edge)
                    .map(|edge| edge.to)
                    .filter(|&to| to != id)
                    .collect::<HashSet<_>>()
                    .into_iter()
                    .collect(),
            )
        }
        SectionKind::References => references(graph, facts, id, kind, EdgeKind::References),
        SectionKind::Named => references(graph, facts, id, kind, EdgeKind::Named),
        SectionKind::Used => counted(graph, facts, kind, used(graph, facts, id), "place"),
        // given by the screen
        SectionKind::Folios | SectionKind::Outline | SectionKind::Does | SectionKind::Life(_) => {
            Section::new(kind, Vec::new())
        }
    }
}

/// What `id` offers, in its order; what the repository uses says so.
fn offers(graph: &Graph, id: NodeId, kind: SectionKind) -> Section {
    let items = graph.node(id).offers.clone();
    let used = |id: &NodeId| {
        let offered = graph.node(*id).offered.as_ref();
        offered.is_some_and(|offered| offered.used)
    };
    let labels = items
        .iter()
        .filter(|id| used(id))
        .map(|&id| (id, "used".to_string()))
        .collect();
    Section {
        labels,
        offered: true,
        ..Section::new(kind, items)
    }
}

/// `1 site`, `12 sites`.
fn plural(count: u32, noun: &str) -> String {
    match count {
        1 => format!("1 {noun}"),
        n => format!("{n} {noun}s"),
    }
}

/// A section of `counts`, most first (then in the Index's order), what stands aside last, each labelled with its count.
fn counted(
    graph: &Graph,
    facts: &Facts,
    kind: SectionKind,
    counts: HashMap<NodeId, u32>,
    noun: &str,
) -> Section {
    let mut items: Vec<NodeId> = counts.keys().copied().collect();
    sort(graph, facts, &mut items);
    // a stable sort keeps the Index's order among equal counts
    items.sort_by_key(|&id| (facts.standing.is_aside(id), std::cmp::Reverse(counts[&id])));
    let labels = counts
        .iter()
        .map(|(&id, &count)| (id, plural(count, noun)))
        .collect();
    Section {
        labels,
        ..Section::new(kind, items)
    }
}

/// Marks the files of `section` in an import cycle with `file`.
fn cycle_marks(facts: &Facts, file: NodeId, mut section: Section) -> Section {
    for &id in &section.items {
        if facts.cycles.together(file, id) {
            section.labels.insert(id, "(cycle dependency)".to_string());
        }
    }
    section
}

/// `id` and everything under it.
fn subtree(graph: &Graph, id: NodeId, out: &mut Vec<NodeId>) {
    out.push(id);
    for &child in &graph.node(id).children {
        subtree(graph, child, out);
    }
}

/// Pushes `id` once.
fn push_new(out: &mut Vec<NodeId>, seen: &mut HashSet<NodeId>, id: NodeId) {
    if seen.insert(id) {
        out.push(id);
    }
}

/// Whether any import of `file` (from anywhere in it) is resolved: an edge leaves it. Until
/// then only tree-sitter's import sites are known.
pub(crate) fn imports_resolved(graph: &Graph, facts: &Facts, file: NodeId) -> bool {
    let mut all = Vec::new();
    subtree(graph, file, &mut all);
    all.iter().any(|&from| {
        facts
            .edges_out(graph, from, EdgeKind::Imports)
            .next()
            .is_some()
    })
}

/// The files of the repository a file imports (from anywhere in it).
pub(crate) fn imports(graph: &Graph, facts: &Facts, file: NodeId) -> Vec<NodeId> {
    let mut all = Vec::new();
    subtree(graph, file, &mut all);
    let (mut out, mut seen) = (Vec::new(), HashSet::new());
    for &from in &all {
        for edge in facts.edges_out(graph, from, EdgeKind::Imports) {
            if let Some(to) = graph.file_of(edge.to).filter(|&to| to != file) {
                push_new(&mut out, &mut seen, to);
            }
        }
    }
    out
}

/// The files that import a file (or something in it).
pub(crate) fn importers(graph: &Graph, facts: &Facts, file: NodeId) -> Vec<NodeId> {
    importers_counted(graph, facts, file).into_keys().collect()
}

/// The files that import `id` (or something in it), with their import sites.
fn importers_counted(graph: &Graph, facts: &Facts, id: NodeId) -> HashMap<NodeId, u32> {
    let mut all = Vec::new();
    subtree(graph, id, &mut all);
    let mut out = HashMap::new();
    for &to in &all {
        for edge in facts.edges_in(graph, to, EdgeKind::Imports) {
            if let Some(from) = graph.file_of(edge.from).filter(|&from| from != id) {
                *out.entry(from).or_insert(0) += edge.count.max(1);
            }
        }
    }
    out
}

/// The package a node is (or is part of).
fn package_of(graph: &Graph, id: NodeId) -> Option<NodeId> {
    graph
        .ancestors(id)
        .find(|&node| graph.node(node).kind == Kind::Dependency)
}

/// The packages a file imports (from anywhere in it), with their import sites.
fn dependencies(graph: &Graph, facts: &Facts, file: NodeId) -> HashMap<NodeId, u32> {
    let mut all = Vec::new();
    subtree(graph, file, &mut all);
    let mut out = HashMap::new();
    for &from in &all {
        for edge in facts.edges_out(graph, from, EdgeKind::Imports) {
            if let Some(package) = package_of(graph, edge.to) {
                *out.entry(package).or_insert(0) += edge.count.max(1);
            }
        }
    }
    out
}

/// The parts of a package the repository uses, with the places that use each.
fn used(graph: &Graph, facts: &Facts, package: NodeId) -> HashMap<NodeId, u32> {
    graph
        .node(package)
        .children
        .iter()
        .map(|&part| {
            let places = EdgeKind::ALL
                .iter()
                .filter(|kind| !matches!(kind, EdgeKind::ChangesWith | EdgeKind::Named))
                .flat_map(|&kind| facts.edges_in(graph, part, kind))
                .map(|edge| edge.count.max(1))
                .sum();
            (part, places)
        })
        .collect()
}

/// The files that change in the same commits as `file`, most shared commits first, as `7 of
/// 12 commits`.
fn changes_with(graph: &Graph, facts: &Facts, file: NodeId) -> Section {
    let commits = graph.node(file).commits;
    let shared: HashMap<NodeId, u32> = facts
        .edges_out(graph, file, EdgeKind::ChangesWith)
        .map(|edge| (edge.to, edge.count))
        .collect();
    let mut section = counted(graph, facts, SectionKind::ChangesWith, shared.clone(), "");
    section.labels = shared
        .iter()
        .map(|(&id, &count)| (id, format!("{count} of {}", plural(commits, "commit"))))
        .collect();
    section
}

/// The symbols (or files) holding references to `id`, grouped by file: the files with the
/// most references first (then by path), those that stand aside last, within a file by line. Each says where its first
/// reference is (`line 42`, `3 times, from line 42`); the heading counts the references.
fn references(
    graph: &Graph,
    facts: &Facts,
    id: NodeId,
    kind: SectionKind,
    edges: EdgeKind,
) -> Section {
    struct Holder {
        id: NodeId,
        count: u32,
        line: u32,
    }
    let mut by_file: HashMap<NodeId, Vec<Holder>> = HashMap::new();
    for edge in facts.edges_in(graph, id, edges) {
        let file = graph.file_of(edge.from).unwrap_or(edge.from);
        let holders = by_file.entry(file).or_default();
        let line = edge.line.unwrap_or(u32::MAX);
        match holders.iter_mut().find(|holder| holder.id == edge.from) {
            Some(holder) => {
                holder.count += edge.count;
                holder.line = holder.line.min(line);
            }
            None => holders.push(Holder {
                id: edge.from,
                count: edge.count,
                line,
            }),
        }
    }
    let mut files: Vec<(NodeId, u32, String)> = by_file
        .iter()
        .map(|(&file, holders)| {
            let count = holders.iter().map(|holder| holder.count).sum();
            (file, count, graph.path(file))
        })
        .collect();
    files.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.2.cmp(&b.2)));
    let mut section = Section::new(kind, Vec::new());
    let mut total = 0;
    let mut all = Vec::new();
    for (file, _, _) in files {
        let mut holders = by_file.remove(&file).unwrap_or_default();
        holders.sort_by_key(|holder| (holder.line, holder.id));
        all.extend(holders);
    }
    // (the tests after the rest, also those beside the code in its files)
    all.sort_by_key(|holder| facts.standing.is_aside(holder.id));
    for holder in all {
        total += holder.count as usize;
        let line = match holder.line {
            u32::MAX => None,
            line => Some(line + 1),
        };
        let label = match (holder.count, line) {
            (1, Some(line)) => format!("line {line}"),
            (count, Some(line)) => format!("{count} times, from line {line}"),
            (count, None) => plural(count, "time"),
        };
        section.items.push(holder.id);
        section.labels.insert(holder.id, label);
    }
    section.total = Some(total);
    section
}

/// Whether a call's other end is a place of the repository (a symbol, or a file whose symbols
/// aren't known yet).
fn placed(graph: &Graph, id: NodeId) -> bool {
    matches!(graph.node(id).kind, Kind::File | Kind::Type | Kind::Member) && !is_part(graph, id)
}

/// What calls `id` (a function, or a type's methods) from outside it.
fn callers(graph: &Graph, facts: &Facts, id: NodeId) -> Vec<NodeId> {
    let mut all = Vec::new();
    subtree(graph, id, &mut all);
    let (mut out, mut seen) = (Vec::new(), HashSet::new());
    for &to in &all {
        for edge in facts.edges_in(graph, to, EdgeKind::Calls) {
            if placed(graph, edge.from) && !graph.contains(id, edge.from) {
                push_new(&mut out, &mut seen, edge.from);
            }
        }
    }
    out
}

/// What `id` (a function, or a type's methods) calls outside it.
fn callees(graph: &Graph, facts: &Facts, id: NodeId) -> Vec<NodeId> {
    let mut all = Vec::new();
    subtree(graph, id, &mut all);
    let (mut out, mut seen) = (Vec::new(), HashSet::new());
    for &from in &all {
        for edge in facts.edges_out(graph, from, EdgeKind::Calls) {
            if placed(graph, edge.to) && !graph.contains(id, edge.to) {
                push_new(&mut out, &mut seen, edge.to);
            }
        }
    }
    out
}

/// The folder path of a file (or of the file a symbol is in), as segments.
fn folders_of(graph: &Graph, id: NodeId) -> Vec<NodeId> {
    let file = graph.file_of(id).unwrap_or(id);
    let mut folders: Vec<NodeId> = graph
        .ancestors(file)
        .skip(1)
        .filter(|&node| node != Graph::ROOT)
        .collect();
    folders.reverse();
    folders
}

/// The paths of `ids` (files, or the files symbols are in) trimmed to the common ancestor of
/// all of them: from that folder down, after `.../` (`.../modules/auth/login.rs`), or whole when
/// they share no folder. Same order as `ids`.
pub fn trimmed(graph: &Graph, ids: &[NodeId]) -> Vec<String> {
    let chains: Vec<Vec<NodeId>> = ids.iter().map(|&id| folders_of(graph, id)).collect();
    let mut common = 0;
    if let Some(first) = chains.first() {
        'depth: while common < first.len() {
            for chain in &chains {
                if chain.get(common) != Some(&first[common]) {
                    break 'depth;
                }
            }
            common += 1;
        }
    }
    // keep the common folder itself: it says where they all are
    let from = common.saturating_sub(1);
    ids.iter()
        .zip(&chains)
        .map(|(&id, chain)| {
            let file = graph.file_of(id).unwrap_or(id);
            let mut parts: Vec<&str> = chain[from.min(chain.len())..]
                .iter()
                .map(|&folder| graph.node(folder).name.as_str())
                .collect();
            parts.push(graph.node(file).name.as_str());
            let path = parts.join("/");
            if common > 0 {
                format!(".../{path}")
            } else {
                path
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(graph: &Graph, ids: &[NodeId]) -> Vec<String> {
        ids.iter().map(|&id| graph.node(id).name.clone()).collect()
    }

    #[test]
    fn one_entry_is_singular() {
        assert_eq!(SectionKind::Callers.some(1), "1 caller");
        assert_eq!(SectionKind::Callers.some(3), "3 callers");
        assert_eq!(SectionKind::Dependencies.some(1), "1 package");
        assert_eq!(SectionKind::ChangesWith.some(1), "1 file");
    }

    #[test]
    fn a_file_has_its_symbols_imports_and_importers() {
        let mut graph = Graph::new("demo");
        let login = graph.file("src/modules/auth/login.rs", 200);
        let user = graph.file("src/modules/account/user.rs", 100);
        let main = graph.file("src/main.rs", 50);
        let check = graph.symbol(login, Kind::Member, "check", 20);
        graph.set_callable(check, true);
        let session = graph.symbol(user, Kind::Member, "session", 10);
        graph.edge(login, user, EdgeKind::Imports, 1, false);
        // an import that names a symbol of the file counts as importing the file
        graph.edge(main, check, EdgeKind::Imports, 1, false);
        graph.edge(login, session, EdgeKind::Imports, 2, false);
        let serde = graph.dependency("serde");
        graph.edge(login, serde, EdgeKind::Imports, 1, false);
        let facts = Facts::new(&graph);
        let all = sections(&graph, &facts, login);
        let kinds: Vec<SectionKind> = all.iter().map(|section| section.kind).collect();
        assert_eq!(
            kinds,
            [
                SectionKind::Symbols,
                SectionKind::Imports,
                SectionKind::ImportedBy,
                SectionKind::Dependencies,
                SectionKind::ChangesWith,
            ]
        );
        assert_eq!(names(&graph, &all[0].items), ["check"]);
        // the repository's files only, each once
        assert_eq!(names(&graph, &all[1].items), ["user.rs"]);
        assert_eq!(names(&graph, &all[2].items), ["main.rs"]);
        // the packages outside it
        assert_eq!(names(&graph, &all[3].items), ["serde"]);
    }

    #[test]
    fn a_function_has_its_callers_and_callees_and_a_type_its_methods_ones() {
        let mut graph = Graph::new("demo");
        let a = graph.file("a.rs", 100);
        let b = graph.file("b.rs", 100);
        let shape = graph.symbol(a, Kind::Type, "Shape", 40);
        let area = graph.symbol(shape, Kind::Member, "area", 10);
        let draw = graph.symbol(shape, Kind::Member, "draw", 10);
        let main = graph.symbol(b, Kind::Member, "main", 10);
        let log = graph.symbol(b, Kind::Member, "log", 10);
        for id in [area, draw, main, log] {
            graph.set_callable(id, true);
        }
        graph.edge(main, area, EdgeKind::Calls, 1, false);
        graph.edge(draw, area, EdgeKind::Calls, 1, false);
        graph.edge(area, log, EdgeKind::Calls, 1, false);
        let std = graph.dependency("std");
        graph.edge(area, std, EdgeKind::Calls, 4, false);
        let facts = Facts::new(&graph);
        let of = |id: NodeId| sections(&graph, &facts, id);
        let area_sections = of(area);
        assert_eq!(area_sections[0].kind, SectionKind::Callers);
        assert_eq!(names(&graph, &area_sections[0].items), ["draw", "main"]);
        // a package is no place to go
        assert_eq!(names(&graph, &area_sections[2].items), ["log"]);
        // a type: its members, then its methods' callers and callees from outside it
        let shape_sections = of(shape);
        assert_eq!(shape_sections[0].kind, SectionKind::Members);
        assert_eq!(names(&graph, &shape_sections[1].items), ["main"]);
        assert_eq!(names(&graph, &shape_sections[2].items), ["log"]);
        // a field has nothing below
        let width = graph.symbol(shape, Kind::Member, "width", 1);
        assert_eq!(kinds(&graph, &facts, width), [SectionKind::References]);
    }

    #[test]
    fn dependencies_count_their_import_sites_and_are_nodes_with_importers_and_used_parts() {
        let mut graph = Graph::new("demo");
        let a = graph.file("src/a.rs", 100);
        let b = graph.file("src/b.rs", 100);
        let serde = graph.dependency("serde");
        let tokio = graph.dependency("tokio");
        let serialize = graph.symbol(serde, Kind::Member, "Serialize", 0);
        let deserialize = graph.symbol(serde, Kind::Member, "Deserialize", 0);
        let run = graph.symbol(a, Kind::Member, "run", 10);
        graph.edge(a, serialize, EdgeKind::Imports, 1, false);
        graph.edge(a, deserialize, EdgeKind::Imports, 1, false);
        graph.edge(run, serialize, EdgeKind::Imports, 1, false);
        graph.edge(a, tokio, EdgeKind::Imports, 1, false);
        graph.edge(b, serialize, EdgeKind::Imports, 1, false);
        let facts = Facts::new(&graph);
        let of = |id: NodeId, kind: SectionKind| section(&graph, &facts, id, kind);
        // a file's packages, most import sites first, each with its count
        let dependencies = of(a, SectionKind::Dependencies);
        assert_eq!(names(&graph, &dependencies.items), ["serde", "tokio"]);
        assert_eq!(dependencies.label(serde), Some("3 sites"));
        assert_eq!(dependencies.label(tokio), Some("1 site"));
        // a package: who imports it, and the parts used, most places first
        assert_eq!(
            kinds(&graph, &facts, serde),
            [
                SectionKind::ImportedBy,
                SectionKind::Used,
                SectionKind::Available
            ]
        );
        let importers = of(serde, SectionKind::ImportedBy);
        assert_eq!(names(&graph, &importers.items), ["a.rs", "b.rs"]);
        assert_eq!(importers.label(a), Some("3 sites"));
        let used = of(serde, SectionKind::Used);
        assert_eq!(names(&graph, &used.items), ["Serialize", "Deserialize"]);
        assert_eq!(used.label(serialize), Some("3 places"));
        // a part has nothing below
        assert!(kinds(&graph, &facts, serialize).is_empty());
    }

    #[test]
    fn files_changing_together_are_counted_and_cycles_marked() {
        let mut graph = Graph::new("demo");
        let a = graph.file("src/a.rs", 100);
        let b = graph.file("src/b.rs", 100);
        let c = graph.file("src/c.rs", 100);
        let d = graph.file("src/d.rs", 100);
        // a -> b -> c -> a is a cycle; a -> d is not
        graph.edge(a, b, EdgeKind::Imports, 1, false);
        graph.edge(b, c, EdgeKind::Imports, 1, false);
        graph.edge(c, a, EdgeKind::Imports, 1, false);
        graph.edge(a, d, EdgeKind::Imports, 1, false);
        graph.edge(a, d, EdgeKind::ChangesWith, 4, false);
        graph.edge(a, c, EdgeKind::ChangesWith, 7, false);
        graph.set_commits(a, 12);
        let facts = Facts::new(&graph);
        let imports = section(&graph, &facts, a, SectionKind::Imports);
        assert_eq!(imports.label(b), Some("(cycle dependency)"));
        assert_eq!(imports.label(d), None);
        let importers = section(&graph, &facts, a, SectionKind::ImportedBy);
        assert_eq!(names(&graph, &importers.items), ["c.rs"]);
        assert_eq!(importers.label(c), Some("(cycle dependency)"));
        let changes = section(&graph, &facts, a, SectionKind::ChangesWith);
        assert_eq!(names(&graph, &changes.items), ["c.rs", "d.rs"]);
        assert_eq!(changes.label(c), Some("7 of 12 commits"));
        // a data file has only the files changing with it
        let notes = graph.file("NOTES.md", 0);
        assert_eq!(kinds(&graph, &facts, notes), [SectionKind::ChangesWith]);
    }

    #[test]
    fn a_symbol_has_implementations_definitions_and_references_grouped_by_file() {
        let mut graph = Graph::new("demo");
        let a = graph.file("src/a.rs", 100);
        let b = graph.file("src/b.rs", 100);
        let c = graph.file("src/c.rs", 100);
        let shape = graph.symbol(a, Kind::Type, "Shape", 20);
        graph.set_interface(shape, true);
        let area = graph.symbol(shape, Kind::Member, "area", 2);
        graph.set_callable(area, true);
        let square = graph.symbol(b, Kind::Type, "Square", 20);
        let square_area = graph.symbol(square, Kind::Member, "area", 5);
        graph.set_callable(square_area, true);
        let main = graph.symbol(c, Kind::Member, "main", 20);
        let draw = graph.symbol(c, Kind::Member, "draw", 20);
        graph.edge(square, shape, EdgeKind::Implements, 1, false);
        graph.edge(square_area, area, EdgeKind::Implements, 1, false);
        // references: two in main (from line 7), one in draw, one at b's top level
        graph.edge_at(main, area, EdgeKind::References, 1, 9);
        graph.edge_at(main, area, EdgeKind::References, 1, 6);
        graph.edge_at(draw, area, EdgeKind::References, 1, 14);
        graph.edge_at(b, area, EdgeKind::References, 1, 2);
        // a field's type is defined elsewhere; its definition is itself
        let side = graph.symbol(square, Kind::Member, "side", 1);
        graph.edge(side, side, EdgeKind::Definition, 1, false);
        graph.edge(side, shape, EdgeKind::TypeDefinition, 1, false);
        let facts = Facts::new(&graph);
        assert_eq!(
            kinds(&graph, &facts, shape),
            [
                SectionKind::Members,
                SectionKind::Callers,
                SectionKind::Callees,
                SectionKind::Implementations,
                SectionKind::References,
            ]
        );
        let implementations = section(&graph, &facts, shape, SectionKind::Implementations);
        assert_eq!(names(&graph, &implementations.items), ["Square"]);
        // a method of an interface has implementations too
        assert!(kinds(&graph, &facts, area).contains(&SectionKind::Implementations));
        let areas = section(&graph, &facts, area, SectionKind::Implementations);
        assert_eq!(names(&graph, &areas.items), ["area"]);
        // references: c.rs first (three), main before draw (by line), then b.rs
        let references = section(&graph, &facts, area, SectionKind::References);
        assert_eq!(names(&graph, &references.items), ["main", "draw", "b.rs"]);
        assert_eq!(references.count(), 4);
        assert_eq!(references.label(main), Some("2 times, from line 7"));
        assert_eq!(references.label(draw), Some("line 15"));
        // only a definition elsewhere has a section
        assert_eq!(
            kinds(&graph, &facts, side),
            [SectionKind::TypeDefinition, SectionKind::References]
        );
        let types = section(&graph, &facts, side, SectionKind::TypeDefinition);
        assert_eq!(names(&graph, &types.items), ["Shape"]);
    }

    #[test]
    fn names_are_trimmed_to_the_common_ancestor_keeping_it() {
        let mut graph = Graph::new("demo");
        let login = graph.file("app/src/modules/auth/login.rs", 10);
        let user = graph.file("app/src/modules/account/user.rs", 10);
        let check = graph.symbol(login, Kind::Member, "check", 2);
        assert_eq!(
            trimmed(&graph, &[login, user, check]),
            [
                ".../modules/auth/login.rs",
                ".../modules/account/user.rs",
                ".../modules/auth/login.rs"
            ]
        );
        let main = graph.file("main.rs", 10);
        assert_eq!(
            trimmed(&graph, &[login, main]),
            ["app/src/modules/auth/login.rs", "main.rs"]
        );
        // alone, a file keeps its folder
        assert_eq!(trimmed(&graph, &[user]), [".../account/user.rs"]);
    }

    #[test]
    fn a_package_lists_what_it_offers_in_its_order_and_weighs_no_more() {
        use crate::graph::Offered;
        let mut graph = Graph::new("demo");
        let main = graph.file("src/main.rs", 10);
        let tokio = graph.dependency("tokio");
        let spawn = graph.symbol(tokio, Kind::Member, "spawn", 0);
        graph.edge(main, spawn, EdgeKind::Imports, 2, false);
        let before = (graph.total_lines(tokio), graph.node(tokio).children.len());
        let offered = |what, used| Offered {
            what,
            used,
            signature: Some("fn spawn(future: F)".to_string()),
            doc: Some("Spawns a task.".to_string()),
        };
        let module = offered(SymbolKind::Module, false);
        let sync = graph.offer(tokio, None, Kind::Type, "sync", module);
        let task = offered(SymbolKind::Function, true);
        graph.offer(tokio, Some(spawn), Kind::Member, "spawn", task);
        let mutex = offered(SymbolKind::Struct, false);
        let mutex = graph.offer(sync, None, Kind::Type, "Mutex", mutex);
        let facts = Facts::new(&graph);
        assert_eq!(
            (graph.total_lines(tokio), graph.node(tokio).children.len()),
            before
        );
        let sections = sections(&graph, &facts, tokio);
        let available = &sections[2];
        assert_eq!(available.kind, SectionKind::Available);
        // the used part is the same node, marked
        assert_eq!(available.items, [sync, spawn]);
        assert_eq!(available.label(spawn), Some("used"));
        assert_eq!(available.label(sync), None);
        assert_eq!(sections[1].items, [spawn]);
        assert_eq!(sections[1].label(spawn), Some("2 places"));
        // a module holds more of the same, a type its members, a function nothing
        assert_eq!(kinds(&graph, &facts, sync), [SectionKind::Available]);
        assert_eq!(kinds(&graph, &facts, mutex), [SectionKind::Members]);
        assert_eq!(kinds(&graph, &facts, spawn), []);
        assert_eq!(
            nothing_below(&graph, spawn),
            "fn spawn(future: F) - Spawns a task."
        );
    }
}
