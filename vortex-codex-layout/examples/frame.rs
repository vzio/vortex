//! Times drawing a frame (`render`) of the snapshot views of Vortex's own graph, the ten
//! constellation views, then `index()` for the five Index views:
//!
//! ```sh
//! cargo run --release -p vortex-codex-layout --example frame
//! ```

use std::time::{Duration, Instant};

use vortex_codex_layout::index::{index, items_of, order, IndexView};
use vortex_codex_layout::{layout, render, Facts, Graph, Kind, NodeId, View};

const FOCI: &[&str] = &[
    "vortex-term/src/codex/browse/load.rs",
    "vortex-view/src/editor.rs",
    "vortex-codex-layout/src/render.rs",
];

fn main() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/vortex.graph");
    let graph = Graph::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let world = layout(&graph);
    let facts = Facts::new(&graph);
    let (w, h) = (160, 48);
    let mut all = Vec::new();
    for (index, focus) in FOCI.iter().enumerate() {
        let file = graph.find(focus).unwrap();
        let folder = graph.node(file).parent.unwrap();
        for (level, id, closest) in [
            ("repo", Graph::ROOT, false),
            ("folder", folder, false),
            ("file", file, false),
            ("closest", file, true),
        ] {
            // one view of the repository is enough
            if index > 0 && level == "repo" {
                continue;
            }
            let mut view = View::expanded(&world, id, w, h);
            if closest {
                view.camera = view.camera.zoomed(0.0, f64::MAX);
            }
            let runs = 30;
            let mut times: Vec<Duration> = (0..runs)
                .map(|_| {
                    let start = Instant::now();
                    std::hint::black_box(render(&graph, &world, &facts, &view));
                    start.elapsed()
                })
                .collect();
            times.sort();
            let median = times[runs / 2];
            all.push(median);
            println!("{focus} {level} constellation: {median:?}");
        }
    }
    all.sort();
    println!(
        "median {:?}, max {:?}",
        all[all.len() / 2],
        all.last().unwrap()
    );

    // the Index: the root, docs, the busiest folder, a file's symbols, the root on a small screen
    let first = |id: NodeId| order(&graph, &facts, id).first().copied();
    let many = graph
        .nodes()
        .filter(|(_, node)| node.kind == Kind::Folder)
        .map(|(id, _)| id)
        .max_by_key(|&id| (items_of(&graph, id).len(), std::cmp::Reverse(id)))
        .unwrap();
    let many_items = order(&graph, &facts, many);
    let docs = graph.find("docs").unwrap();
    let file = graph.find("vortex-codex-layout/src/render.rs").unwrap();
    let views = [
        ("root", Graph::ROOT, first(Graph::ROOT), (160, 44)),
        ("docs", docs, first(docs), (160, 44)),
        (
            "many",
            many,
            many_items.get(many_items.len() / 2).copied(),
            (160, 44),
        ),
        ("symbols", file, first(file), (160, 44)),
        ("narrow", Graph::ROOT, first(Graph::ROOT), (80, 24)),
    ];
    let mut all = Vec::new();
    for (name, focus, cursor, (w, h)) in views {
        let mut view = IndexView::new(focus, w, h);
        view.cursor = cursor;
        let runs = 30;
        let mut times: Vec<Duration> = (0..runs)
            .map(|_| {
                let start = Instant::now();
                std::hint::black_box(index(&graph, &facts, &view));
                start.elapsed()
            })
            .collect();
        times.sort();
        let median = times[runs / 2];
        all.push(median);
        println!("index {name} ({w}x{h}): {median:?}");
    }
    all.sort();
    println!(
        "index median {:?}, max {:?}",
        all[all.len() / 2],
        all.last().unwrap()
    );
}
