//! Draws a graph file (the text format of `Graph::to_text`) around a focus, for looking at:
//!
//! ```sh
//! cargo run -p vortex-codex-layout --example render -- graph.txt src/main.rs 160 48 [zoom]
//! ```
//!
//! The Atlas of the focus's system; `zoom` (a factor, default 1) scales it, `0` for the
//! closest.

use vortex_codex_layout::{layout, render, Facts, Graph, Public, View, Weights, World};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (path, focus, width, height, zoom) = match args.as_slice() {
        [path, focus, width, height] => (path, focus, width, height, 1.0),
        [path, focus, width, height, zoom] => (
            path,
            focus,
            width,
            height,
            zoom.parse().expect("a zoom factor"),
        ),
        _ => {
            eprintln!("usage: render <graph> <focus path> <width> <height> [zoom]");
            std::process::exit(2);
        }
    };
    let (width, height): (usize, usize) = (width.parse().unwrap(), height.parse().unwrap());
    let text = std::fs::read_to_string(path).expect("graph file");
    let start = std::time::Instant::now();
    let graph = Graph::parse(&text).expect("graph");
    let parsed = start.elapsed();
    let start = std::time::Instant::now();
    let world = layout(&graph);
    let laid = start.elapsed();
    let focus = graph.find(focus).expect("focus path");
    let facts = Facts::new(&graph);
    let mut view = View::fit(&world, focus, width, height);
    view.camera = view.camera.zoomed(zoom, f64::MAX);
    let start = std::time::Instant::now();
    let world = World {
        graph: &graph,
        layout: &world,
        facts: &facts,
        weights: &Weights::by_links(&graph).refocused(&graph, focus),
        public: &Public::default(),
    };
    let drawing = render(&world, &view, None);
    let drawn = start.elapsed();
    print!("{}", drawing.canvas.to_text());
    eprintln!(
        "{} nodes, {} edges, {} cards: parse {parsed:?}, layout {laid:?}, render {drawn:?}",
        graph.len(),
        graph.edges().len(),
        drawing.placement.cards.len(),
    );
}
