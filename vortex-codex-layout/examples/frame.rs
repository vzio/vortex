//! Times drawing a frame (`render`) of the snapshot views of Vortex's own graph:
//!
//! ```sh
//! cargo run --release -p vortex-codex-layout --example frame
//! ```

use std::time::{Duration, Instant};

use vortex_codex_layout::{layout, render, Facts, Graph, View};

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
    for focus in FOCI {
        let file = graph.find(focus).unwrap();
        let folder = graph.node(file).parent.unwrap();
        let mut views = Vec::new();
        for (level, id, zoom) in [
            ("repo", Graph::ROOT, None),
            ("folder", folder, None),
            ("file", file, None),
            ("closest", file, Some(0.0)),
        ] {
            views.push((
                format!("{level} focused"),
                View::focused(&graph, &world, &facts, id, w, h, zoom),
            ));
            let mut expanded = View::expanded(&world, id, w, h);
            if zoom.is_some() {
                expanded.camera = expanded.camera.zoomed(0.0, f64::MAX);
            }
            views.push((format!("{level} expanded"), expanded));
        }
        for (level, mut view) in views {
            view.cursor = Some(file);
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
            println!("{focus} {level}: {median:?}");
        }
    }
    all.sort();
    println!(
        "median {:?}, max {:?}",
        all[all.len() / 2],
        all.last().unwrap()
    );
}
