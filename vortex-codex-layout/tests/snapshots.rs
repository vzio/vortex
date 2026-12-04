//! The map of Vortex itself, drawn: `fixtures/vortex.graph` is this repository's graph as the
//! harness exported it (`vortex-codex/tests/measure.rs`, `CODEX_MEASURE_GRAPH`: files with their
//! lines of code and sizes, every import resolved by rust-analyzer, and the symbols and calls of
//! the focus files below). The drawings are committed in `snapshots/`; `UPDATE_SNAPSHOTS=1`
//! writes them again, `PRINT_SNAPSHOTS=1` prints them.
//!
//! Also checked on that graph: the spiral and the drawings are deterministic; a node's place
//! doesn't depend on the edges or the symbols known (they stream in) nor on the zoom (it only
//! scales the world); children sit near their parent.

use std::path::PathBuf;

use vortex_codex_layout::{
    layout, render, Camera, Facts, Graph, Kind, Layout, NodeId, Point, View,
};

/// The focus files: the browser's loader, the editor, and this crate's renderer.
const FOCI: &[(&str, &str)] = &[
    ("load", "vortex-term/src/codex/browse/load.rs"),
    ("editor", "vortex-view/src/editor.rs"),
    ("render", "vortex-codex-layout/src/render.rs"),
];
const SIZE: (usize, usize) = (160, 48);

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests")
}

fn fixture() -> Graph {
    let text = std::fs::read_to_string(dir().join("fixtures/vortex.graph")).expect("the fixture");
    Graph::parse(&text).expect("a graph")
}

/// The views of a focus file, focused and expanded: the repository, its folder, the file, and
/// the closest zoom on the file.
fn views(graph: &Graph, world: &Layout, file: NodeId) -> Vec<(String, View)> {
    let (w, h) = SIZE;
    let facts = Facts::new(graph);
    let folder = graph.node(file).parent.unwrap_or(Graph::ROOT);
    let mut out = Vec::new();
    for (level, focus, closest) in [
        ("repo", Graph::ROOT, false),
        ("folder", folder, false),
        ("file", file, false),
        ("closest", file, true),
    ] {
        let mut focused = View::focused(graph, world, &facts, focus, w, h, None);
        let mut expanded = View::expanded(world, focus, w, h);
        if closest {
            focused = View::focused(graph, world, &facts, focus, w, h, Some(0.0));
            expanded.camera = expanded.camera.zoomed(0.0, f64::MAX);
        }
        for view in [&mut focused, &mut expanded] {
            if focus != file {
                view.cursor = Some(file);
            }
        }
        out.push((format!("{level}-focused"), focused));
        out.push((format!("{level}-expanded"), expanded));
    }
    out
}

fn draw(graph: &Graph, world: &Layout, facts: &Facts, view: &View) -> String {
    let drawing = render(graph, world, facts, view);
    let header = format!(
        "focus {} | {} | scale {:.2} | {} cards ({} covered, {} hidden) | {} edges (+{}) | {} stubs (+{})",
        graph.path(view.focus),
        if view.is_expanded() { "expanded" } else { "focused" },
        view.camera.scale,
        drawing.placement.cards.len() - drawing.placement.stubs.len(),
        drawing.placement.covered,
        drawing.placement.hidden,
        drawing.edges.len(),
        drawing.more_edges,
        drawing.stubs.len(),
        drawing.stubs_hidden,
    );
    format!("{header}\n{}", drawing.canvas.to_text())
}

fn check(name: &str, drawn: &str) -> Option<String> {
    if std::env::var_os("PRINT_SNAPSHOTS").is_some() {
        println!("== {name}\n{drawn}");
    }
    let path = dir().join("snapshots").join(format!("{name}.txt"));
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, drawn).unwrap();
        return None;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    (committed != drawn).then(|| format!("{name} differs from {}", path.display()))
}

#[test]
fn snapshots_of_vortex() {
    let graph = fixture();
    let world = layout(&graph);
    let facts = Facts::new(&graph);
    let mut failures = Vec::new();
    for &(name, focus) in FOCI {
        let file = graph.find(focus).expect("the focus is in the fixture");
        for (level, view) in views(&graph, &world, file) {
            if name != "load" && level.starts_with("repo") {
                // one view of the repository is enough: the others differ by the cursor only
                continue;
            }
            let drawn = draw(&graph, &world, &facts, &view);
            failures.extend(check(&format!("{name}-{level}"), &drawn));
        }
    }
    assert!(
        failures.is_empty(),
        "{failures:#?}\n(UPDATE_SNAPSHOTS=1 writes them again)"
    );
}

#[test]
fn the_spiral_and_the_drawings_are_deterministic() {
    let graph = fixture();
    // the text format round trips, and the same graph is laid out and drawn the same
    let again = Graph::parse(&graph.to_text()).unwrap();
    assert_eq!(graph.to_text(), again.to_text());
    let (a, b) = (layout(&graph), layout(&again));
    assert_eq!(a, b);
    let (fa, fb) = (Facts::new(&graph), Facts::new(&again));
    for &(_, focus) in FOCI {
        let file = graph.find(focus).unwrap();
        for ((_, va), (_, vb)) in views(&graph, &a, file)
            .into_iter()
            .zip(views(&again, &b, file))
        {
            assert_eq!(
                render(&graph, &a, &fa, &va).canvas,
                render(&again, &b, &fb, &vb).canvas
            );
        }
    }
}

/// The world without the edges and the symbols (they stream in) has the same places; zooming
/// only scales the world around the camera, so a node stays where it was relative to the others.
#[test]
fn places_dont_move_with_what_streams_in_or_with_zoom() {
    let graph = fixture();
    let world = layout(&graph);
    let mut bare = Graph::new(&graph.node(Graph::ROOT).name);
    for (id, node) in graph.nodes() {
        match node.kind {
            Kind::Folder => {
                bare.folder(&graph.path(id));
            }
            Kind::File => {
                bare.file(&graph.path(id), node.lines);
            }
            _ => {}
        }
    }
    let bare_world = layout(&bare);
    for (id, node) in graph.nodes() {
        if matches!(node.kind, Kind::Folder | Kind::File) {
            let other = bare.find(&graph.path(id)).unwrap();
            assert_eq!(
                world.point(id).unwrap(),
                bare_world.point(other).unwrap(),
                "{} moved with edges and symbols",
                graph.path(id)
            );
        }
    }
    // between the views of a focus, a node's cell moves only by the scale around the center
    let file = graph.find(FOCI[0].1).unwrap();
    let (w, h) = SIZE;
    let near = Camera::fit(&world, file, w, h);
    let far = near.zoomed(8.0, f64::MAX);
    for (id, _) in graph.nodes().step_by(13) {
        let p = world.point(id).unwrap();
        let (x1, y1) = near.to_canvas(p, w, h);
        let (x2, y2) = far.to_canvas(p, w, h);
        let ratio = near.scale / far.scale;
        let (cx, cy) = (w as f64 / 2.0, h as f64 / 2.0);
        assert!(((x2 - cx) - (x1 - cx) * ratio).abs() < 1e-6);
        assert!(((y2 - cy) - (y1 - cy) * ratio).abs() < 1e-6);
    }
}

/// A folder's files are closer to it than to the other folders' centers, on the whole: they
/// cluster around it.
#[test]
fn children_cluster_around_their_parent() {
    let graph = fixture();
    let world = layout(&graph);
    let mut near = 0;
    let mut total = 0;
    for (id, node) in graph.nodes() {
        if node.kind != Kind::File {
            continue;
        }
        let parent = node.parent.unwrap();
        let d = world
            .point(id)
            .unwrap()
            .distance(world.point(parent).unwrap());
        let mut nearest_other = f64::MAX;
        for (other, other_node) in graph.nodes() {
            if other_node.kind == Kind::Folder && other != parent && !graph.contains(other, id) {
                nearest_other = nearest_other.min(
                    world
                        .point(id)
                        .unwrap()
                        .distance(world.point(other).unwrap()),
                );
            }
        }
        total += 1;
        near += (d <= nearest_other) as usize;
        assert!(
            d <= world.radius(parent).unwrap(),
            "{} is out of its folder",
            graph.path(id)
        );
    }
    // a file on the rim of a big folder can be nearer a small neighbour's center: most are not
    assert!(
        near * 100 >= total * 85,
        "{near} of {total} files nearest their folder"
    );
    let _ = Point::default();
}
