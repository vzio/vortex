//! What is below a node, in sections: what the Index's right column lists for the item under
//! the cursor (and the middle column for the current level), and the minimap's relations.
//!
//! - A **folder** (or the repository): its children, one section without a heading.
//! - A **file**: its symbols (types and functions), then **Imports** (the files of the
//!   repository it imports) and **Imported by** (the files that import it).
//! - A **function or method**: **Callers** and **Callees**, in the repository (calls into a
//!   package outside it are left out: they are no place to go).
//! - A **type**: its members, then the callers and callees of its methods from outside it.
//! - A data or prose file, a field or a constant, a package: nothing.
//!
//! Each section is in the Index's order (heaviest first) and numbered on its own. Names of
//! relations carry their place ([`trimmed`]): a path trimmed to the common ancestor of everything
//! shown, keeping what tells them apart.

use std::collections::HashSet;

use crate::cards::{self, Facts};
use crate::graph::{EdgeKind, Graph, Kind, NodeId};
use crate::index::{items_of, sort};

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
    Callers,
    Callees,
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
            SectionKind::Callers => "Callers",
            SectionKind::Callees => "Callees",
        })
    }

    /// A relation (its entries live elsewhere: `Enter` goes to them), not something under the
    /// node.
    pub fn is_relation(self) -> bool {
        matches!(
            self,
            SectionKind::Imports
                | SectionKind::ImportedBy
                | SectionKind::Callers
                | SectionKind::Callees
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
            SectionKind::Callers => "callers",
            SectionKind::Callees => "callees",
        }
    }
}

/// A section: its kind and its entries, heaviest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub kind: SectionKind,
    pub items: Vec<NodeId>,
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

/// The kinds of sections below `id`, before their entries: what the Index shows even while
/// they load.
pub fn kinds(graph: &Graph, id: NodeId) -> Vec<SectionKind> {
    let node = graph.node(id);
    match node.kind {
        Kind::Repo | Kind::Folder => vec![SectionKind::Children],
        Kind::File if is_code(graph, id) => vec![
            SectionKind::Symbols,
            SectionKind::Imports,
            SectionKind::ImportedBy,
        ],
        Kind::Type => vec![
            SectionKind::Members,
            SectionKind::Callers,
            SectionKind::Callees,
        ],
        Kind::Member if node.callable => vec![SectionKind::Callers, SectionKind::Callees],
        Kind::File | Kind::Member | Kind::Dependency => Vec::new(),
    }
}

/// What a node without sections says instead.
pub fn nothing_below(graph: &Graph, id: NodeId) -> String {
    let node = graph.node(id);
    match node.kind {
        Kind::File => format!("not code, {}", crate::cards::size(node.bytes)),
        Kind::Dependency => "a package outside the repository".to_string(),
        _ => match &node.detail {
            Some(detail) => detail.clone(),
            None => "nothing below".to_string(),
        },
    }
}

/// The sections below `id`, each heaviest first.
pub fn sections(graph: &Graph, facts: &Facts, id: NodeId) -> Vec<Section> {
    kinds(graph, id)
        .into_iter()
        .map(|kind| {
            let mut items = match kind {
                SectionKind::Children | SectionKind::Symbols | SectionKind::Members => {
                    items_of(graph, id)
                }
                SectionKind::Imports => imports(graph, facts, id),
                SectionKind::ImportedBy => importers(graph, facts, id),
                SectionKind::Callers => callers(graph, facts, id),
                SectionKind::Callees => callees(graph, facts, id),
            };
            sort(graph, facts, &mut items);
            Section { kind, items }
        })
        .collect()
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

/// The files of the repository a file imports (from anywhere in it).
fn imports(graph: &Graph, facts: &Facts, file: NodeId) -> Vec<NodeId> {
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
fn importers(graph: &Graph, facts: &Facts, file: NodeId) -> Vec<NodeId> {
    let mut all = Vec::new();
    subtree(graph, file, &mut all);
    let (mut out, mut seen) = (Vec::new(), HashSet::new());
    for &to in &all {
        for edge in facts.edges_in(graph, to, EdgeKind::Imports) {
            if let Some(from) = graph.file_of(edge.from).filter(|&from| from != file) {
                push_new(&mut out, &mut seen, from);
            }
        }
    }
    out
}

/// Whether a call's other end is a place of the repository (a symbol, or a file whose symbols
/// aren't known yet).
fn placed(graph: &Graph, id: NodeId) -> bool {
    matches!(graph.node(id).kind, Kind::File | Kind::Type | Kind::Member)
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

/// The relations of `id` for the minimap: what comes in (importers, callers) and what goes out
/// (imports, callees), each a section; `None` for a folder (the minimap shows the structure).
pub fn relations(graph: &Graph, facts: &Facts, id: NodeId) -> Option<(Section, Section)> {
    let (into, out) = match graph.node(id).kind {
        Kind::Repo | Kind::Folder => return None,
        Kind::File => (SectionKind::ImportedBy, SectionKind::Imports),
        _ => (SectionKind::Callers, SectionKind::Callees),
    };
    let mut all = sections(graph, facts, id);
    let mut take = |kind: SectionKind| {
        all.iter()
            .position(|section| section.kind == kind)
            .map(|at| all.remove(at))
            .unwrap_or(Section {
                kind,
                items: Vec::new(),
            })
    };
    Some((take(into), take(out)))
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

/// A path cut to `width` characters from the left at a folder: the leading folders give way to
/// `.../` (`.../auth/login.rs`); when not even the last part fits after it, that part is cut at
/// its end (its start says most).
pub fn cut_path(path: &str, width: usize) -> String {
    const MORE: &str = ".../";
    let length = |text: &str| text.chars().count();
    if length(path) <= width {
        return path.to_string();
    }
    let bare = path.strip_prefix(MORE).unwrap_or(path);
    let trailing = bare.ends_with('/');
    let parts: Vec<&str> = bare.trim_end_matches('/').split('/').collect();
    // the most trailing parts that fit after `.../`
    for from in 1..parts.len() {
        let rest = parts[from..].join("/") + if trailing { "/" } else { "" };
        if length(MORE) + length(&rest) <= width {
            return format!("{MORE}{rest}");
        }
    }
    let last = parts.last().copied().unwrap_or("").to_string() + if trailing { "/" } else { "" };
    if width > length(MORE) + 3 {
        format!("{MORE}{}", cards::cut(&last, width - length(MORE)))
    } else {
        cards::cut(&last, width)
    }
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

    #[test]
    fn paths_are_cut_at_a_folder() {
        assert_eq!(cut_path("src/auth/login.rs", 40), "src/auth/login.rs");
        assert_eq!(cut_path("vortex-codex-layout/src/", 12), ".../src/");
        assert_eq!(
            cut_path(".../src/modules/auth/login.rs", 24),
            ".../auth/login.rs"
        );
        assert_eq!(
            cut_path(".../src/server/http/routes/api.rs", 32),
            ".../server/http/routes/api.rs"
        );
        assert_eq!(cut_path("a/averyveryverylongname.rs", 14), ".../averyvery~");
        assert!(cut_path("a/b/c.rs", 3).chars().count() <= 3);
    }

    fn names(graph: &Graph, ids: &[NodeId]) -> Vec<String> {
        ids.iter().map(|&id| graph.node(id).name.clone()).collect()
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
                SectionKind::ImportedBy
            ]
        );
        assert_eq!(names(&graph, &all[0].items), ["check"]);
        // the repository's files only, each once
        assert_eq!(names(&graph, &all[1].items), ["user.rs"]);
        assert_eq!(names(&graph, &all[2].items), ["main.rs"]);
        let (into, out) = relations(&graph, &facts, login).unwrap();
        assert_eq!(
            (into.kind, out.kind),
            (SectionKind::ImportedBy, SectionKind::Imports)
        );
        assert!(relations(&graph, &facts, Graph::ROOT).is_none());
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
        assert_eq!(names(&graph, &area_sections[1].items), ["log"]);
        // a type: its members, then its methods' callers and callees from outside it
        let shape_sections = of(shape);
        assert_eq!(shape_sections[0].kind, SectionKind::Members);
        assert_eq!(names(&graph, &shape_sections[1].items), ["main"]);
        assert_eq!(names(&graph, &shape_sections[2].items), ["log"]);
        // a field has nothing below
        let width = graph.symbol(shape, Kind::Member, "width", 1);
        assert!(kinds(&graph, width).is_empty());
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
}
