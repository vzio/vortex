//! Times drawing a frame (`render`) of the snapshot views of Vortex's own graph, the ten
//! constellation views:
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
}
