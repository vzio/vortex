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
    layout, render, Camera, Class, Facts, Form, Graph, Kind, Layout, NodeId, Point, Rect, View,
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

/// Every view of every focus file, with its graph, world and facts.
fn all_views(mut each: impl FnMut(&Graph, &Facts, &str, &View)) {
    let graph = fixture();
    let world = layout(&graph);
    let facts = Facts::new(&graph);
    for &(name, focus) in FOCI {
        let file = graph.find(focus).expect("the focus is in the fixture");
        for (level, view) in views(&graph, &world, file) {
            each(&graph, &facts, &format!("{name}-{level}"), &view);
        }
    }
}

#[test]
fn a_block_is_a_mark_then_its_name_and_what_it_is() {
    let graph = fixture();
    let world = layout(&graph);
    let facts = Facts::new(&graph);
    let mut found = 0;
    all_views(|graph, facts, name, view| {
        let drawing = render(graph, &world, facts, view);
        for card in &drawing.placement.cards {
            if card.form != Form::Block {
                continue;
            }
            let node = graph.node(card.id);
            let line = &card.lines[0];
            let prefix = format!("■ {}", node.name);
            if line.ends_with('~') {
                // a long name is cut, and the cut takes the rest
                assert!(line.starts_with("■ "), "{name}: {line}");
            } else {
                assert!(line.starts_with(&prefix), "{name}: {line}");
                assert!(line[prefix.len()..].contains(" - "), "{name}: {line}");
            }
            // drawn: the canvas shows the line, led by the mark in the block's class
            let (x, y) = (card.rect.x, card.rect.y);
            if x >= 0 && y >= 0 && (x as usize) < SIZE.0 && (y as usize) < SIZE.1 {
                let cell = drawing.canvas.get(x as usize, y as usize);
                assert_eq!(cell.ch, '■', "{name}: {line}");
                assert!(
                    matches!(cell.class, Class::Block | Class::FocusTitle),
                    "{name}: {line}: {:?}",
                    cell.class
                );
                found += 1;
            }
        }
    });
    let _ = facts;
    assert!(found > 0, "no block drawn in any view");
}

#[test]
fn no_view_draws_a_diagonal() {
    all_views(|graph, facts, name, view| {
        let world = layout(graph);
        let drawing = render(graph, &world, facts, view);
        for cell in &drawing.canvas.cells {
            assert!(!matches!(cell.ch, '╱' | '╲' | '╳'), "{name}");
        }
    });
}

#[test]
fn a_focused_view_covers_nothing_and_its_cards_never_overlap() {
    let graph = fixture();
    let world = layout(&graph);
    let (w, h) = SIZE;
    let screen = Rect::new(0, 0, w as i32, h as i32);
    all_views(|graph, facts, name, view| {
        if view.is_expanded() {
            return;
        }
        let drawing = render(graph, &world, facts, view);
        assert_eq!(drawing.placement.covered, 0, "{name}");
        let drawn: Vec<_> = drawing
            .placement
            .cards
            .iter()
            .filter(|card| card.rect.intersects(&screen))
            .collect();
        for (i, a) in drawn.iter().enumerate() {
            for b in &drawn[i + 1..] {
                assert!(
                    !a.rect.intersects(&b.rect),
                    "{name}: {:?} {:?} overlaps {:?} {:?}",
                    a.lines,
                    a.rect,
                    b.lines,
                    b.rect
                );
            }
        }
        for card in &drawn {
            let r = card.rect;
            assert!(
                r.x >= 0 && r.y >= 0 && r.right() <= w as i32 && r.bottom() <= h as i32,
                "{name}: {:?} {:?} sticks out of the canvas",
                card.lines,
                r
            );
        }
    });
}

#[test]
fn stubs_sit_on_the_border_one_per_far_node() {
    let graph = fixture();
    let world = layout(&graph);
    let facts = Facts::new(&graph);
    let (w, h) = SIZE;
    let file = graph.find("vortex-view/src/editor.rs").unwrap();
    let view = View::focused(&graph, &world, &facts, file, w, h, None);
    let drawing = render(&graph, &world, &facts, &view);
    assert!(!drawing.stubs.is_empty(), "{}", drawing.canvas.to_text());
    let mut seen = Vec::new();
    for stub in &drawing.stubs {
        assert!(!seen.contains(&stub.far), "{} twice", stub.text);
        seen.push(stub.far);
        assert!(stub.count > 0, "{}", stub.text);
        assert!(
            stub.text.starts_with(['→', '←', '↑', '↓']),
            "{}",
            stub.text
        );
        let name = &graph.node(stub.far).name;
        let cut = stub.text.contains('~');
        assert!(cut || stub.text.contains(name.as_str()), "{}", stub.text);
        assert!(
            stub.text.ends_with(&format!(" {}", stub.count)),
            "{}",
            stub.text
        );
        let r = stub.rect;
        assert!(
            r.x == 0 || r.y == 0 || r.right() == w as i32 || r.bottom() == h as i32,
            "{} at {r:?} is not on the border",
            stub.text
        );
        // its count is the edges' weights between what the view shows of the focus and the
        // far node's subtree: never more than all the edges leaving or entering the focus's
        // subtree for it
        let total: u32 = graph
            .edges()
            .iter()
            .filter(|edge| {
                let (from, to) = (edge.from, edge.to);
                (graph.contains(file, from) && graph.contains(stub.far, to))
                    || (graph.contains(file, to) && graph.contains(stub.far, from))
            })
            .map(|edge| edge.count)
            .sum();
        assert!(
            stub.count <= total,
            "{}: {} > {total}",
            stub.text,
            stub.count
        );
    }
}
