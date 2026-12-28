//! The Atlas of Vortex itself, drawn: `fixtures/vortex.graph` is this repository's graph as the
//! harness exported it (`vortex-codex/tests/measure.rs`, `CODEX_MEASURE_GRAPH`: files with their
//! lines of code and sizes, every import resolved by rust-analyzer, and the symbols and calls of
//! the focus files below). The drawings are committed in `snapshots/`; `UPDATE_SNAPSHOTS=1`
//! writes them again, `PRINT_SNAPSHOTS=1` prints them.
//!
//! Also checked on that graph: the spiral and the drawings are deterministic; a node's place
//! doesn't depend on the edges or the symbols known (they stream in) nor on the zoom (it only
//! scales the world); children sit near their parent; the Atlas draws belonging only
//! (tree lines, with diagonals, and cards: no edge) and its cells carry their top folder.

use std::path::PathBuf;

use vortex_codex_layout::{
    layout, Camera, Class, Drawing, Facts, Form, Graph, Kind, Layout, NodeId, Public, View,
    Weights, World,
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

fn text() -> String {
    std::fs::read_to_string(dir().join("fixtures/vortex.graph")).expect("the fixture")
}

fn fixture() -> Graph {
    Graph::parse(&text()).expect("a graph")
}

/// What is public in the fixture's files: its symbols have `+` or `-` among their flags.
fn public(graph: &Graph) -> Public {
    let mut public = Public::default();
    for line in text().lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [kind, path, _, flags, ..] = fields[..] else {
            continue;
        };
        if !matches!(kind, "type" | "member") || !flags.contains(['+', '-']) {
            continue;
        }
        let symbol = graph.find(path).expect("in the graph");
        let file = path.split(" > ").next().and_then(|file| graph.find(file));
        let of = public.files.entry(file.expect("a file")).or_insert(None);
        let of = of.get_or_insert_default();
        if flags.contains('+') {
            of.insert(symbol);
        }
    }
    for (id, node) in graph.nodes().filter(|(_, node)| node.kind == Kind::File) {
        if !node.children.is_empty() {
            public.files.entry(id).or_insert(None);
        }
    }
    public
}

fn render(graph: &Graph, layout: &Layout, facts: &Facts, view: &View) -> Drawing {
    let world = World {
        graph,
        layout,
        facts,
        weights: &Weights::by_links(graph).refocused(graph, view.focus),
        public: &public(graph),
    };
    vortex_codex_layout::render(&world, view, None)
}

/// The views of a focus file: the repository, its folder, the file, and the closest zoom on the
/// file.
fn views(graph: &Graph, world: &Layout, file: NodeId) -> Vec<(String, View)> {
    let (w, h) = SIZE;
    let folder = graph.node(file).parent.unwrap_or(Graph::ROOT);
    let mut out = Vec::new();
    for (level, focus, closest) in [
        ("repo", Graph::ROOT, false),
        ("folder", folder, false),
        ("file", file, false),
        ("closest", file, true),
    ] {
        let mut view = View::fit(world, focus, w, h);
        if closest {
            view.camera = view.camera.zoomed(0.0, f64::MAX);
        }
        out.push((format!("{level}-atlas"), view));
    }
    out
}

fn draw(graph: &Graph, world: &Layout, facts: &Facts, view: &View) -> String {
    let drawing = render(graph, world, facts, view);
    let header = format!(
        "focus {} | scale {:.2} | {} cards ({} covered, {} hidden)",
        graph.path(view.focus),
        view.camera.scale,
        drawing.placement.cards.len(),
        drawing.placement.covered,
        drawing.placement.hidden,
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
                // one view of the repository is enough: the others are the same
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
    let world = layout(&fixture());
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
    assert!(found > 0, "no block drawn in any view");
}

#[test]
fn the_repository_view_draws_diagonal_tree_lines() {
    let graph = fixture();
    let world = layout(&graph);
    let facts = Facts::new(&graph);
    let (w, h) = SIZE;
    let view = View::fit(&world, Graph::ROOT, w, h);
    let drawing = render(&graph, &world, &facts, &view);
    let diagonals = drawing
        .canvas
        .cells
        .iter()
        .filter(|cell| cell.class == Class::Tree && matches!(cell.ch, '╱' | '╲'))
        .count();
    assert!(diagonals > 0, "{}", drawing.canvas.to_text());
    // and the tree lines can be turned off
    let mut bare = view;
    bare.tree_lines = false;
    let drawing = render(&graph, &world, &facts, &bare);
    assert!(drawing
        .canvas
        .cells
        .iter()
        .all(|cell| cell.class != Class::Tree));
}

/// No import and no call is drawn: painting the same cards for the graph with its edges and for
/// the graph without them gives the same cells, and no heavy or double line, junction or arrow
/// is anywhere (the focus's heavy border aside).
#[test]
fn edges_are_not_drawn() {
    let graph = fixture();
    let text = graph.to_text();
    assert!(text.lines().any(|line| line.starts_with("edge\timports")));
    assert!(text.lines().any(|line| line.starts_with("edge\tcalls")));
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.starts_with("edge\t"))
        .collect();
    let bare = Graph::parse(&lines.join("\n")).unwrap();
    assert!(bare.edges().is_empty());
    let world = layout(&graph);
    let facts = Facts::new(&graph);
    let file = graph.find(FOCI[0].1).unwrap();
    for (level, view) in views(&graph, &world, file) {
        let drawing = render(&graph, &world, &facts, &view);
        let again = vortex_codex_layout::map::render::paint(
            &bare,
            &world,
            drawing.placement.clone(),
            &view,
        );
        assert_eq!(drawing.canvas, again.canvas, "{level}");
        for (index, cell) in drawing.canvas.cells.iter().enumerate() {
            let own = matches!(cell.class, Class::FocusBorder);
            let heavy = matches!(
                cell.ch,
                '━' | '┃' | '═' | '║' | '┿' | '╂' | '→' | '←' | '↑' | '↓'
            );
            assert!(!heavy || own, "{level}: {:?} at {index}", cell.ch);
        }
    }
}

#[test]
fn cells_carry_their_top_folder() {
    let graph = fixture();
    let world = layout(&graph);
    let facts = Facts::new(&graph);
    let (w, h) = SIZE;
    let view = View::fit(&world, Graph::ROOT, w, h);
    let drawing = render(&graph, &world, &facts, &view);
    let mut groups: Vec<u16> = drawing
        .canvas
        .cells
        .iter()
        .filter(|cell| cell.class != Class::Blank)
        .map(|cell| cell.group)
        .collect();
    groups.sort();
    groups.dedup();
    let named = groups.iter().filter(|&&group| group != 0).count();
    assert!(named >= 3, "{groups:?}");
    // a card is its node's group (two under different top folders differ), a tree line its
    // child's
    let mut seen: Vec<(u16, NodeId)> = Vec::new();
    for card in &drawing.placement.cards {
        let (x, y) = (card.rect.x, card.rect.y);
        if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
            continue;
        }
        let cell = drawing.canvas.get(x as usize, y as usize);
        assert_eq!(cell.group, world.group(card.id), "{:?}", card.lines);
        seen.push((cell.group, card.id));
    }
    let top = |id: NodeId| graph.ancestors(id).nth(graph.depth(id).saturating_sub(1));
    let (a, b) = seen
        .iter()
        .filter(|(group, _)| *group != 0)
        .find_map(|&(ga, a)| {
            seen.iter()
                .find(|&&(gb, b)| gb != 0 && top(a) != top(b) && ga != gb)
                .map(|&(_, b)| (a, b))
        })
        .expect("cards under two top folders");
    assert_ne!(world.group(a), world.group(b));
    let tree: Vec<u16> = drawing
        .canvas
        .cells
        .iter()
        .filter(|cell| cell.class == Class::Tree)
        .map(|cell| cell.group)
        .collect();
    assert!(!tree.is_empty());
    assert!(tree.iter().filter(|&&group| group != 0).count() * 2 > tree.len());
}

#[test]
fn cards_never_overlap() {
    let world = layout(&fixture());
    all_views(|graph, facts, name, view| {
        let drawing = render(graph, &world, facts, view);
        let cards = &drawing.placement.cards;
        for (i, a) in cards.iter().enumerate() {
            for b in &cards[i + 1..] {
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
    });
}
