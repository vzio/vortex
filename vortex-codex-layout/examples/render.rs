//! Draws a graph file (the text format of `Graph::to_text`) at a level, for looking at:
//!
//! ```sh
//! cargo run -p vortex-codex-layout --example render -- graph.txt src/main.rs file 160 48
//! ```

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [path, focus, level, width, height] = &args[..] else {
        eprintln!(
            "usage: render <graph> <focus path> <repo|folder|neighbours|file> <width> <height>"
        );
        std::process::exit(2);
    };
    let text = std::fs::read_to_string(path).expect("graph file");
    let start = std::time::Instant::now();
    let graph = vortex_codex_layout::Graph::parse(&text).expect("graph");
    let parsed = start.elapsed();
    let start = std::time::Instant::now();
    let layout = vortex_codex_layout::layout(&graph);
    let laid = start.elapsed();
    if std::env::var_os("DEBUG_RECTS").is_some() {
        debug_rects(&graph, &layout);
    }
    let focus = graph.find(focus).expect("focus path");
    let level = vortex_codex_layout::Level::ALL
        .into_iter()
        .find(|l| l.label() == level)
        .expect("level");
    let options =
        vortex_codex_layout::Options::new(width.parse().unwrap(), height.parse().unwrap());
    let start = std::time::Instant::now();
    let drawing = vortex_codex_layout::render(&graph, &layout, focus, level, &options);
    let drawn = start.elapsed();
    println!("{}", drawing.summary.header());
    print!("{}", drawing.canvas.to_text());
    eprintln!(
        "{} nodes, {} edges: parse {:?}, layout {:?}, render {:?}",
        graph.len(),
        graph.edges().len(),
        parsed,
        laid,
        drawn
    );
}

#[allow(dead_code)]
fn debug_rects(graph: &vortex_codex_layout::Graph, layout: &vortex_codex_layout::Layout) {
    for (id, node) in graph.nodes() {
        if graph.depth(id) <= 2 && node.kind != vortex_codex_layout::Kind::File {
            eprintln!("{:40} {:?}", graph.path(id), layout.rect(id));
        }
    }
}
