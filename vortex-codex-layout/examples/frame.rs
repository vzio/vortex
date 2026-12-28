//! Times the Index per keystroke at the root, a folder, a file and a function, of Vortex and of a big
//! generated repository:
//!
//! ```sh
//! cargo run --release -p vortex-codex-layout --example frame
//! ```

use std::time::{Duration, Instant};

use vortex_codex_layout::index::{index, order, IndexView};
use vortex_codex_layout::{EdgeKind, Facts, Graph, Kind, NodeId};

fn main() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/vortex.graph");
    let graph = Graph::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let start = Instant::now();
    let big = big();
    println!(
        "big: {} nodes, {} edges, made in {:?}",
        big.len(),
        big.edges().len(),
        start.elapsed()
    );
    for (label, graph) in [("vortex", &graph), ("big", &big)] {
        let facts = Facts::new(graph);
        let heaviest = |id: NodeId, kind: Kind| {
            order(graph, &facts, id)
                .into_iter()
                .find(|&id| graph.node(id).kind == kind)
        };
        let top = heaviest(Graph::ROOT, Kind::Folder).unwrap();
        let mut folder = top;
        while let Some(sub) = heaviest(folder, Kind::Folder) {
            if heaviest(sub, Kind::File).is_some() {
                folder = sub;
                break;
            }
            folder = sub;
        }
        let file = heaviest(folder, Kind::File).unwrap();
        let function = order(graph, &facts, file)
            .into_iter()
            .find(|&id| graph.node(id).callable)
            .unwrap_or(file);
        let first = |id: NodeId| order(graph, &facts, id).first().copied();
        let views = [
            ("root", Graph::ROOT, first(Graph::ROOT)),
            ("folder", folder, first(folder)),
            ("file", folder, Some(file)),
            ("function", file, Some(function)),
        ];
        for (name, focus, cursor) in views {
            let mut view = IndexView::new(focus, 200, 50);
            view.cursor = cursor.map(|id| (0, id));
            let runs = 30;
            let mut times: Vec<Duration> = (0..runs)
                .map(|_| {
                    let start = Instant::now();
                    std::hint::black_box(index(graph, &facts, &view));
                    start.elapsed()
                })
                .collect();
            times.sort();
            println!("index {label} {name:8} 200x50: {:?}", times[runs / 2]);
        }
    }
}

/// A big repository: 40 top folders, 25 sub-folders each, 40 files each (40 000 files), five
/// functions per file, each file importing three others and each function calling two.
fn big() -> Graph {
    let mut graph = Graph::new("big");
    let mut files = Vec::new();
    let mut functions = Vec::new();
    let mut seed: u64 = 7;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for top in 0..40 {
        for sub in 0..25 {
            for file in 0..40 {
                let lines = 20 + (next() % 800) as u32;
                let id = graph.file(&format!("pkg{top:02}/mod{sub:02}/file{file:02}.rs"), lines);
                files.push(id);
                for f in 0..5 {
                    let function = graph.symbol(id, Kind::Member, &format!("fn{f}"), lines / 6);
                    graph.set_callable(function, true);
                    functions.push(function);
                }
            }
        }
    }
    for &file in &files {
        for _ in 0..3 {
            let to = files[(next() % files.len() as u64) as usize];
            if to != file {
                graph.edge(file, to, EdgeKind::Imports, 1, false);
            }
        }
    }
    for &function in &functions {
        for _ in 0..2 {
            let to = functions[(next() % functions.len() as u64) as usize];
            if to != function {
                graph.edge(function, to, EdgeKind::Calls, 1, false);
            }
        }
    }
    graph
}
