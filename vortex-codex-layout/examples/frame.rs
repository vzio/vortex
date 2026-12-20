//! Times drawing a frame (`render`) of the snapshot views of Vortex's own graph, the ten
//! Atlas views, then the Index per keystroke (its columns, with and without the
//! minimap) at the root, a folder, a file and a function, of Vortex and of a big generated
//! repository, then the frames of the animations (a glide of the minimap and of the Atlas, its
//! forms held) on both:
//!
//! ```sh
//! cargo run --release -p vortex-codex-layout --example frame
//! ```

use std::time::{Duration, Instant};

use vortex_codex_layout::cards::Held;
use vortex_codex_layout::glide::Glide;
use vortex_codex_layout::index::{index, order, IndexView};
use vortex_codex_layout::minimap::{self, minimap, minimap_at, MinimapView};
use vortex_codex_layout::render::{render_held, weights};
use vortex_codex_layout::{layout, render, Camera, EdgeKind, Facts, Graph, Kind, NodeId, View};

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
            println!("{focus} {level} Atlas: {median:?}");
        }
    }
    all.sort();
    println!(
        "median {:?}, max {:?}",
        all[all.len() / 2],
        all.last().unwrap()
    );

    // the Index, per keystroke: the columns alone (the minimap off or no room), then the
    // columns and the minimap, on Vortex and on a big generated repository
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
            for minimap_on in [false, true] {
                let mut view = IndexView::new(focus, 200, 50);
                view.cursor = cursor.map(|id| (0, id));
                view.minimap = minimap_on;
                let runs = 30;
                let mut times: Vec<Duration> = (0..runs)
                    .map(|_| {
                        let start = Instant::now();
                        let drawn = index(graph, &facts, &view);
                        if let (Some(room), Some((_, hovered))) = (drawn.minimap, drawn.hovered()) {
                            std::hint::black_box(minimap(
                                graph,
                                world,
                                &facts,
                                &MinimapView {
                                    hovered,
                                    level: focus,
                                    width: room.w as usize,
                                    height: room.h as usize,
                                    notes: Vec::new(),
                                },
                            ));
                        }
                        std::hint::black_box(drawn);
                        start.elapsed()
                    })
                    .collect();
                times.sort();
                let on = if minimap_on {
                    "minimap on "
                } else {
                    "minimap off"
                };
                println!("index {label} {name:8} 200x50 {on}: {:?}", times[runs / 2]);
            }
        }
        animations(label, graph, world, &facts, folder, file);
    }
}

/// The frames of a glide, each timed: the minimap's from the root to a folder (its room in a
/// 200 by 50 Index) and back, and the Atlas's (160 by 48) from the repository to a folder and
/// back, every one drawn at its frame's camera with its forms held.
fn animations(
    label: &str,
    graph: &Graph,
    world: &vortex_codex_layout::Layout,
    facts: &Facts,
    folder: NodeId,
    file: NodeId,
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
    // the minimap: the room a 200-column Index leaves it
    let room = index(graph, facts, &{
        let mut view = IndexView::new(Graph::ROOT, 200, 50);
        view.minimap = true;
        view
    })
    .minimap
    .expect("room for the minimap");
    let at = |hovered: NodeId, level: NodeId| MinimapView {
        hovered,
        level,
        width: room.w as usize,
        height: room.h as usize,
        notes: Vec::new(),
    };
    let (root_view, folder_view) = (at(folder, Graph::ROOT), at(file, folder));
    let folder_view = MinimapView {
        hovered: graph.node(file).parent.unwrap_or(folder),
        ..folder_view
    };
    let canvas = (room.w as usize, room.h as usize);
    let farthest = Camera::fit(world, Graph::ROOT, canvas.0, canvas.1).scale;
    let mut times = Vec::new();
    for (from, to) in [(&root_view, &folder_view), (&folder_view, &root_view)] {
        let (Some(a), Some(b)) = (
            minimap::camera(graph, world, from),
            minimap::camera(graph, world, to),
        ) else {
            continue;
        };
        let glide = Glide::new(a, b, canvas.0, canvas.1, farthest);
        let mut held = Held::default();
        for i in 1..FRAMES {
            let start = Instant::now();
            let camera = glide.at(i as f64 / FRAMES as f64);
            std::hint::black_box(minimap_at(
                graph,
                world,
                facts,
                to,
                Some((camera, &mut held)),
            ));
            times.push(start.elapsed());
        }
    }
    report(&format!("minimap {}x{}", canvas.0, canvas.1), times);
    // the Atlas: the weights made once per glide, as the screen does
    let (w, h) = (160, 48);
    let farthest = Camera::fit(world, Graph::ROOT, w, h).scale;
    let mut times = Vec::new();
    for (from, to) in [(Graph::ROOT, folder), (folder, Graph::ROOT)] {
        let (a, b) = (
            View::expanded(world, from, w, h),
            View::expanded(world, to, w, h),
        );
        let glide = Glide::new(a.camera, b.camera, w, h, farthest);
        let weights = weights(graph, facts, to);
        let mut held = Held::default();
        for i in 1..FRAMES {
            let start = Instant::now();
            let view = View {
                camera: glide.at(i as f64 / FRAMES as f64),
                ..b
            };
            std::hint::black_box(render_held(
                graph,
                world,
                facts,
                &weights,
                &view,
                Some(&mut held),
            ));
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
