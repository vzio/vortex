//! Prints the Index of a graph at a focus, with the minimap where there is room:
//! `cargo run -p vortex-codex-layout --example index -- <graph> <focus path> <width> <height> [cursor path]`.

use vortex_codex_layout::index::{index, IndexView};
use vortex_codex_layout::minimap::{minimap, picture, MinimapView};
use vortex_codex_layout::{layout, Facts, Graph};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [path, focus, width, height, rest @ ..] = args.as_slice() else {
        eprintln!("usage: index <graph> <focus path> <width> <height> [cursor path]");
        std::process::exit(2);
    };
    let text = std::fs::read_to_string(path).expect("the graph");
    let graph = Graph::parse(&text).expect("a graph");
    let facts = Facts::new(&graph);
    let world = layout(&graph);
    let focus = graph.find(focus).unwrap_or(Graph::ROOT);
    let mut view = IndexView::new(focus, width.parse().unwrap(), height.parse().unwrap());
    view.cursor = rest
        .first()
        .and_then(|cursor| graph.find(cursor))
        .map(|id| (0, id));
    view.minimap = true;
    let drawn = index(&graph, &facts, &view);
    let map = drawn
        .minimap
        .zip(drawn.hovered())
        .map(|(room, (_, hovered))| {
            minimap(
                &graph,
                &world,
                &facts,
                &MinimapView {
                    hovered,
                    level: focus,
                    width: room.w as usize,
                    height: room.h as usize,
                    notes: Vec::new(),
                },
            )
        });
    print!("{}", picture(&drawn, map.as_ref()));
}
