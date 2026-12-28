//! Times drawing a frame (`render`) of the snapshot views of Vortex's own graph, the ten
//! Atlas views, then the Index per keystroke at the root, a folder, a file and a function, of Vortex
//! and of a big generated repository, then the frames of the animation (a glide of the Atlas, its
//! forms held) on both:
//!
//! ```sh
//! cargo run --release -p vortex-codex-layout --example frame
//! ```

use std::time::{Duration, Instant};

use vortex_codex_layout::index::{index, order, IndexView};
use vortex_codex_layout::map::cards::Held;
use vortex_codex_layout::map::glide::Glide;
use vortex_codex_layout::{
    layout, render, Camera, EdgeKind, Facts, Graph, Kind, NodeId, Public, View, Weights, World,
};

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
    let weights = Weights::by_links(&graph);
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
            let mut view = View::fit(&world, id, w, h);
            if closest {
                view.camera = view.camera.zoomed(0.0, f64::MAX);
            }
            let runs = 30;
            let mut times: Vec<Duration> = (0..runs)
                .map(|_| {
                    let start = Instant::now();
                    let world = World {
                        graph: &graph,
                        layout: &world,
                        facts: &facts,
                        weights: &weights.refocused(&graph, view.focus),
                        public: &Public::default(),
                    };
                    std::hint::black_box(render(&world, &view, None));
                    start.elapsed()
                })
                .collect();
            times.sort();
            let median = times[runs / 2];
            all.push(median);
            println!("{focus} {level} Atlas: {median:?}");
        }
    }
    all.sort();
    println!(
        "median {:?}, max {:?}",
        all[all.len() / 2],
        all.last().unwrap()
    );

    // the Index, per keystroke, on Vortex and on a big generated repository
    let start = Instant::now();
    let big = big();
    let big_world = layout(&big);
    println!(
        "big: {} nodes, {} edges, made and laid out in {:?}",
        big.len(),
        big.edges().len(),
        start.elapsed()
    );
    for (label, graph, world) in [("vortex", &graph, &world), ("big", &big, &big_world)] {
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
        animations(label, graph, world, &facts, folder);
    }
}

/// The frames of a glide of the Atlas (160 by 48) from the repository to a folder and back, each timed
/// and drawn at its frame's camera with its forms held.
fn animations(
    label: &str,
    graph: &Graph,
    world: &vortex_codex_layout::Layout,
    facts: &Facts,
    folder: NodeId,
) {
    const FRAMES: usize = 15;
    let report = |what: &str, mut times: Vec<Duration>| {
        times.sort();
        let median = times[times.len() / 2];
        let max = *times.last().unwrap();
        println!(
            "frames {label} {what}: median {median:?}, max {max:?} ({:.0} frames a second at the slowest)",
            1.0 / max.as_secs_f64()
        );
    };
    // the Atlas: the weights made once per glide, as the screen does
    let (w, h) = (160, 48);
    let farthest = Camera::fit(world, Graph::ROOT, w, h).scale;
    let mut times = Vec::new();
    for (from, to) in [(Graph::ROOT, folder), (folder, Graph::ROOT)] {
        let (a, b) = (View::fit(world, from, w, h), View::fit(world, to, w, h));
        let glide = Glide::new(a.camera, b.camera, w, h, farthest);
        let weights = Weights::by_links(graph).refocused(graph, to);
        let mut held = Held::default();
        for i in 1..FRAMES {
            let start = Instant::now();
            let view = View {
                camera: glide.at(i as f64 / FRAMES as f64),
                ..b
            };
            let world = World {
                graph,
                layout: world,
                facts,
                weights: &weights,
                public: &Public::default(),
            };
            std::hint::black_box(render(&world, &view, Some(&mut held)));
            times.push(start.elapsed());
        }
    }
    report(&format!("Atlas {w}x{h}"), times);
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
