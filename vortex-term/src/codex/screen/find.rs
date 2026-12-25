//! `s`: finding a file or a symbol by its name.
//!
//! What can be found is what the map has (folders, files, packages, the symbols of the files that
//! were asked about) and, for the other files, the names that tree-sitter saw when Codex read them.
//! Going to one of those goes to its file, and to the symbol once the file's are known.

use vortex_codex::model::{Load, NodeId, NodeKind};
use vortex_codex_layout::{Graph, NodeId as GraphId};

use super::session::Session;

/// What a name leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Found {
    Node(GraphId),
    /// A definition of `file` at a line and a column, not a node yet.
    Name {
        file: NodeId,
        at: (u32, u32),
    },
}

#[derive(Debug, Clone)]
pub(super) struct Candidate {
    pub found: Found,
    pub name: String,
    /// `src/net/http.rs > get`: finds it as well as its name.
    pub path: String,
}

/// How well `query` (lowercase) names something, 0 the best.
fn rank(query: &str, name: &str, path: impl FnOnce() -> String) -> Option<u8> {
    let name = name.to_lowercase();
    // `render` is exactly `render.rs` too
    let stem = name
        .rsplit_once('.')
        .map_or(name.as_str(), |(stem, _)| stem);
    if name == query || stem == query {
        return Some(0);
    }
    if name.starts_with(query) {
        return Some(1);
    }
    if name.contains(query) {
        return Some(2);
    }
    // a path, or the end of one
    if !query.contains(['/', '>']) {
        return None;
    }
    let path = path().to_lowercase();
    // a symbol of a file: by its name alone there, which a server may write longer than the
    // completion did (`(*Packer).Save` for `Save`), under a type or not
    if let Some((file, symbol)) = query.rsplit_once('>') {
        let (file, symbol) = (file.trim(), symbol.trim());
        let before = path.strip_suffix(name.as_str())?.trim_end();
        let within = before.strip_suffix('>')?.trim_end();
        let named = match name.strip_suffix(symbol) {
            Some("") => 0,
            Some(before) if before.ends_with(['.', ')', ' ', ':']) => 1,
            _ => return None,
        };
        let in_file = within.split(" > ").next().unwrap_or(within);
        return (ends(within, file) || ends(in_file, file)).then_some(named);
    }
    let query = query.trim_end_matches('/');
    match ends(&path, query) {
        true if path == query => Some(0),
        true => Some(1),
        false => path.contains(query).then_some(2),
    }
}

/// Whether `path` is `end`, or ends with it from one of its parts on.
fn ends(path: &str, end: &str) -> bool {
    path.strip_suffix(end)
        .is_some_and(|before| before.is_empty() || before.ends_with('/') || before.ends_with("> "))
}

/// What `query` names, best first: the exact name, then those that start with it, then those that
/// hold it, the heaviest first.
pub(super) fn candidates(session: &Session, query: &str) -> Vec<Candidate> {
    let (Some(map), Some(model)) = (&session.map, &session.model) else {
        return Vec::new();
    };
    let query = query.trim().to_lowercase();
    let mut found = ranked(&map.graph, &query);
    for (&file, names) in &session.names {
        let node = model.node(file);
        let known = model
            .state(file)
            .is_some_and(|state| matches!(state.symbols, Load::Ready { .. }));
        if known || node.gone || !matches!(node.kind, NodeKind::File { .. }) {
            continue;
        }
        let folder = std::cell::OnceCell::new();
        let folder =
            || folder.get_or_init(|| model.path(file).to_string_lossy().replace('\\', "/"));
        for name in names {
            let path = || format!("{} > {}", folder(), name.name);
            if let Some(rank) = rank(&query, &name.name, path) {
                let candidate = Candidate {
                    found: Found::Name { file, at: name.at },
                    name: name.name.to_string(),
                    path: path(),
                };
                found.push((rank, std::cmp::Reverse(0), candidate));
            }
        }
    }
    // a package as the code imports it
    if let Some(&id) = model.package(&query).and_then(|id| map.to_graph.get(&id)) {
        if !found.iter().any(|(_, _, one)| one.found == Found::Node(id)) {
            let name = map.graph.node(id).name.clone();
            let candidate = Candidate {
                found: Found::Node(id),
                name,
                path: map.graph.path(id),
            };
            found.push((0, std::cmp::Reverse(0), candidate));
        }
    }
    // (the hash map gives the files in any order: the path decides between equals)
    found.sort_by(|a, b| {
        (a.0, a.1, a.2.path.len(), &a.2.path).cmp(&(b.0, b.1, b.2.path.len(), &b.2.path))
    });
    found.into_iter().map(|(_, _, found)| found).collect()
}

/// The nodes of the map matching `query` (lowercase), each with its rank and weight.
fn ranked(graph: &Graph, query: &str) -> Vec<(u8, std::cmp::Reverse<u64>, Candidate)> {
    graph
        .nodes()
        // what packages offer is known only where it was looked at
        .filter(|(id, _)| !graph.is_apart(*id))
        .filter_map(|(id, node)| {
            let rank = rank(query, &node.name, || graph.path(id))?;
            let candidate = Candidate {
                found: Found::Node(id),
                name: node.name.clone(),
                path: graph.path(id),
            };
            Some((rank, std::cmp::Reverse(graph.total_lines(id)), candidate))
        })
        .collect()
}

/// What to offer for `query`, at most `most`: names, and paths for those that several have.
pub(super) fn completions(session: &Session, query: &str, most: usize) -> Vec<String> {
    let found = candidates(session, query);
    let mut times = std::collections::HashMap::new();
    for candidate in &found {
        *times.entry(candidate.name.as_str()).or_insert(0) += 1;
    }
    let mut labels: Vec<String> = Vec::new();
    for candidate in &found {
        let label = match times[candidate.name.as_str()] {
            1 => &candidate.name,
            _ => &candidate.path,
        };
        if !labels.contains(label) {
            labels.push(label.clone());
        }
        if labels.len() == most {
            break;
        }
    }
    labels
}

/// Why [`candidates`] has nothing for `query`: no such name, or not everything is read.
pub(super) fn nothing(session: &Session, query: &str) -> String {
    let (resolved, imports) = session.plan.imports;
    match session.names_read() {
        Some((done, files)) if done < files => {
            format!("Nothing is called '{query}' in the {done} of {files} files read so far")
        }
        // the packages are known as the imports lead to them
        _ if resolved < imports => format!(
            "No file or symbol is called '{query}', nor a package so far \
             (the imports of {resolved} of {imports} files are read)"
        ),
        _ => format!("No file, symbol or package is called '{query}'"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_found_exact_first_then_by_start_then_inside() {
        let mut graph = Graph::new("demo");
        graph.file("src/render.rs", 100);
        graph.file("src/renderer.rs", 300);
        graph.file("src/prerender.rs", 900);
        let names = |query: &str| -> Vec<String> {
            let mut found = ranked(&graph, query);
            found.sort_by_key(|(rank, weight, _)| (*rank, *weight));
            found.into_iter().map(|(_, _, found)| found.name).collect()
        };
        assert_eq!(
            names("render"),
            vec!["render.rs", "renderer.rs", "prerender.rs"]
        );
        assert_eq!(names("render.rs"), vec!["render.rs", "prerender.rs"]);
        // a path, or the end of one
        assert_eq!(names("src/renderer.rs"), vec!["renderer.rs"]);
        assert_eq!(names("rc/render.rs"), vec!["render.rs"]);
    }

    #[test]
    fn a_symbol_is_found_by_its_file_however_its_name_is_written() {
        let path = "src/repo/packer.go > (*Packer).Save";
        let found = |query: &str| rank(query, "(*Packer).Save", || path.to_string());
        assert_eq!(found("src/repo/packer.go > save"), Some(1));
        assert_eq!(found("packer.go > save"), Some(1));
        assert_eq!(found("packer.go > (*packer).save"), Some(0));
        assert_eq!(found("other.go > save"), None);
        assert_eq!(found("packer.go > ave"), None);
        // under its type
        let found = |query: &str| rank(query, "run", || "src/a.rs > Task > run".to_string());
        assert_eq!(found("src/a.rs > run"), Some(0));
        assert_eq!(found("task > run"), Some(0));
        assert_eq!(found("a.rs > task > run"), Some(0));
    }
}
