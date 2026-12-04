//! Draws a graph file (the text format of `Graph::to_text`) around a focus, for looking at:
//!
//! ```sh
//! cargo run -p vortex-codex-layout --example render -- graph.txt src/main.rs 160 48 [zoom] [expanded]
//! ```
//!
//! The focused view by default, the expanded one with `expanded`; `zoom` (a factor, default 1)
//! scales it, `0` for the closest.

use vortex_codex_layout::{layout, render, Facts, Graph, View};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let expanded = args.last().is_some_and(|arg| arg == "expanded");
    let args = &args[..args.len() - expanded as usize];
    let (path, focus, width, height, zoom) = match args {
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
    let view = if expanded {
        let mut view = View::expanded(&world, focus, width, height);
        view.camera = view.camera.zoomed(zoom, f64::MAX);
        view
    } else {
        let fitted = View::focused(&graph, &world, &facts, focus, width, height, None);
        let zoomed = (zoom != 1.0).then_some(fitted.camera.scale * zoom);
        View::focused(&graph, &world, &facts, focus, width, height, zoomed)
    };
    let start = std::time::Instant::now();
    let drawing = render(&graph, &world, &facts, &view);
    let drawn = start.elapsed();
    print!("{}", drawing.canvas.to_text());
    eprintln!(
        "{} nodes, {} edges, {} cards: parse {parsed:?}, layout {laid:?}, render {drawn:?}",
        graph.len(),
        graph.edges().len(),
        drawing.placement.cards.len(),
    );
}
