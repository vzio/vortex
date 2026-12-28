//! What the graph says of each node beyond its own fields: its links, and the info line.

use crate::graph::{Ancestry, EdgeKind, Graph, Kind, NodeId};
use crate::standing::Standing;
use crate::text::{count, plural, size, title, NOT_SCANNED};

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
    /// Index's sections.
    from: Links,
    to: Links,
    /// The import cycles between files (the Bibliography's `(cycle dependency)` marks).
    pub cycles: crate::cycles::Cycles,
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
        let tree = Ancestry::new(graph);
        let mut facts = Self {
            imports_in: vec![0; len],
            imports_out: vec![0; len],
            calls_in: vec![0; len],
            calls_out: vec![0; len],
            from: Links::new(graph, |edge| edge.from),
            to: Links::new(graph, |edge| edge.to),
            cycles: crate::cycles::Cycles::new(graph),
            standing: Standing::default(),
        };
        for edge in graph.edges() {
            let (ins, outs) = match edge.kind {
                EdgeKind::Imports => (&mut facts.imports_in, &mut facts.imports_out),
                EdgeKind::Calls => (&mut facts.calls_in, &mut facts.calls_out),
                _ => continue,
            };
            // every node an edge leaves or enters, up to the one holding both ends
            tree.up_to_common(edge.from, edge.to, |from_side, node| match from_side {
                true => outs[node.index()] += 1,
                false => ins[node.index()] += 1,
            });
        }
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

/// The info line of `id`: its name, path, lines of code (or size), its links, and how much it
/// may be missing.
pub fn describe(graph: &Graph, facts: &Facts, id: NodeId) -> String {
    let node = graph.node(id);
    let mut parts = vec![title(graph, id)];
    let path = graph.path(id);
    let path = path.trim_start_matches(" > ");
    if !path.is_empty() && path != node.name {
        parts.push(path.to_string());
    }
    match node.kind {
        Kind::Folder if node.unscanned => parts.push(format!("{}: Enter scans it", NOT_SCANNED)),
        Kind::File if node.lines == 0 => parts.push(size(node.bytes)),
        _ => {
            let lines = graph.total_lines(id);
            if lines > 0 {
                parts.push(format!("{} loc", count(lines)));
            }
        }
    }
    if !node.age.is_empty() {
        parts.push(node.age.clone());
    }
    if node.tests > 0 && !facts.standing.is_aside(id) {
        // why it weighs less than its lines
        parts.push(format!("{} loc of tests", count(node.tests as u64)));
    }
    if node.kind == Kind::File {
        // the Bibliography's counts: distinct files, or the import sites until resolved
        match import_links(graph, facts, id) {
            (0, Ok(imports)) if imports > 0 && node.unasked.importers => {
                parts.push(format!("imports {imports} out"))
            }
            (0, Err(sites)) if sites > 0 && node.unasked.importers => {
                parts.push(plural(sites, "import site", "import sites"))
            }
            (importers, Ok(imports)) if imports + importers > 0 => {
                parts.push(format!("imports {importers} in, {imports} out"))
            }
            (importers, Err(sites)) if sites + importers > 0 => parts.push(format!(
                "{}, {}",
                plural(sites, "import site", "import sites"),
                plural(importers, "importer", "importers")
            )),
            _ => {}
        }
    } else {
        let (imports_in, imports_out) = facts.imports(id);
        if imports_in + imports_out > 0 {
            parts.push(format!("imports {imports_in} in, {imports_out} out"));
        }
    }
    if let Some(commits) = facts.standing.hot(graph, id) {
        parts.push(format!("hot: {commits} commits in 90 days"));
    }
    let (callers, callees) = facts.calls(id);
    if node.callable || callers + callees > 0 {
        parts.extend(call_line(graph, facts, id));
    }
    match (&node.offered, &node.detail) {
        (Some(_), _) => parts.extend(crate::index::offered_lines(graph, id)),
        (None, Some(detail)) if node.kind.is_inside_file() => parts.push(detail.clone()),
        _ => {}
    }
    if node.incomplete {
        parts.push(match node.missing {
            0 => "possibly incomplete".to_string(),
            1 => "possibly incomplete (1 site)".to_string(),
            n => format!("possibly incomplete ({n} sites)"),
        });
    }
    parts.join("  ")
}

#[cfg(test)]
mod tests {
    use super::*;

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
    }

    #[test]
    fn the_links_count_the_files_a_section_lists_and_the_sites_until_then() {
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
        assert_eq!(import_links(&graph, &facts, main), (0, Err(6)));
        // six sites resolve to three files (two of them to symbols of the same file)
        for (to, count) in [(a_one, 2), (a_two, 1), (b_one, 1), (c, 2)] {
            graph.edge(main, to, EdgeKind::Imports, count, false);
        }
        let facts = Facts::new(&graph);
        assert_eq!(import_links(&graph, &facts, main), (0, Ok(3)));
        assert_eq!(
            section(&graph, &facts, main, SectionKind::Imports).count(),
            3
        );
        // importers likewise: distinct files, not edges
        assert_eq!(import_links(&graph, &facts, a), (1, Err(0)));
        assert_eq!(
            import_links(&graph, &facts, a).0,
            section(&graph, &facts, a, SectionKind::ImportedBy).count() as u64
        );
    }

    #[test]
    fn the_info_line_says_what_is_known() {
        let mut graph = Graph::new("demo");
        let a = graph.file("src/a.rs", 120);
        let b = graph.file("src/b.rs", 40);
        let run = graph.symbol(a, Kind::Member, "run", 12);
        graph.set_callable(run, true);
        graph.set_detail(run, Some("fn run()".into()));
        graph.set_missing(run, 3);
        graph.edge(a, b, EdgeKind::Imports, 2, false);
        graph.edge(run, b, EdgeKind::Calls, 1, false);
        let facts = Facts::new(&graph);
        assert_eq!(
            describe(&graph, &facts, a),
            "a.rs  src/a.rs  120 loc  imports 0 in, 1 out  0 callers, 1 callee"
        );
        assert_eq!(
            describe(&graph, &facts, run),
            "run ?  src/a.rs > run  12 loc  imports 0 in, 0 out  0 callers, 1 callee  fn run()  possibly incomplete (3 sites)"
                .replace("imports 0 in, 0 out  ", "")
        );
    }

    #[test]
    fn one_import_site_and_one_importer_are_singular() {
        let mut graph = Graph::new("demo");
        let a = graph.file("src/a.rs", 10);
        let b = graph.file("src/b.rs", 10);
        graph.set_sites(b, 1);
        graph.edge(a, b, EdgeKind::Imports, 1, false);
        let facts = Facts::new(&graph);
        assert!(describe(&graph, &facts, b).ends_with("1 import site, 1 importer"));
    }
}
