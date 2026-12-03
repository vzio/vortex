//! The map of Vortex itself, drawn: `fixtures/vortex.graph` is this repository's graph as the
//! harness exported it (`vortex-codex/tests/measure.rs`, `CODEX_MEASURE_GRAPH`: files and lines
//! of code, every import resolved by rust-analyzer, and the symbols and calls of the focus files
//! below; made from a checkout without the stray `vortex-term/explorer-test-*` folders). The
//! drawings are committed in `snapshots/`; `UPDATE_SNAPSHOTS=1` writes them again.
//!
//! Also checked on that graph: the layout and the drawings are deterministic, and a node's place
//! is the same at every level (a level only scales the world and filters what is drawn).

use std::path::PathBuf;

use vortex_codex_layout::{layout, render, Graph, Kind, Level, Options, Rect};

/// The focus files: the API browser's loader, the editor, and this crate's renderer.
const FOCI: &[(&str, &str)] = &[
    ("load", "vortex-term/src/api/load.rs"),
    ("editor", "vortex-view/src/editor.rs"),
    ("render", "vortex-codex-layout/src/render.rs"),
];
/// The file drawn at the closest zoom.
const MAX_ZOOM: &str = "vortex-term/src/api/load.rs";
const SIZE: (usize, usize) = (160, 48);

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests")
}

fn fixture() -> Graph {
    let text = std::fs::read_to_string(dir().join("fixtures/vortex.graph")).expect("the fixture");
    Graph::parse(&text).expect("a graph")
}

fn draw(graph: &Graph, focus: &str, level: Level) -> String {
    let world = layout(graph);
    let focus = graph
        .find(focus)
        .unwrap_or_else(|| panic!("{focus} is in the fixture"));
    let drawing = render(graph, &world, focus, level, &Options::new(SIZE.0, SIZE.1));
    format!("{}\n{}", drawing.summary.header(), drawing.canvas.to_text())
}

fn check(name: &str, drawn: &str) -> Option<String> {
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
    let mut failures = Vec::new();
    for &(name, focus) in FOCI {
        for level in [Level::Repo, Level::Folder, Level::Neighborhood] {
            let drawn = draw(&graph, focus, level);
            failures.extend(check(&format!("{name}-{}", level.label()), &drawn));
        }
    }
    let drawn = draw(&graph, MAX_ZOOM, Level::File);
    failures.extend(check("load-file", &drawn));
    assert!(
        failures.is_empty(),
        "{failures:#?}\n(UPDATE_SNAPSHOTS=1 writes them again)"
    );
}

#[test]
fn layout_and_drawings_are_deterministic() {
    let graph = fixture();
    // the text format round trips, and the same graph is laid out and drawn the same
    let again = Graph::parse(&graph.to_text()).unwrap();
    assert_eq!(graph.to_text(), again.to_text());
    let (a, b) = (layout(&graph), layout(&again));
    for (id, _) in graph.nodes() {
        assert_eq!(a.rect(id), b.rect(id), "{}", graph.path(id));
    }
    for &(_, focus) in FOCI {
        for level in Level::ALL {
            assert_eq!(draw(&graph, focus, level), draw(&again, focus, level));
        }
    }
}

/// A level scales the world and filters: the places of folders and files don't depend on the
/// edges or the symbols known (they stream in), and scaling keeps their order on both axes, so
/// nothing changes sides between levels.
#[test]
fn places_are_the_same_at_every_level() {
    let graph = fixture();
    let world = layout(&graph);

    // the same graph without its edges and symbols: the same places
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
                world.rect(id),
                bare_world.rect(other),
                "{} moved with edges and symbols",
                graph.path(id)
            );
        }
    }

    // every level's scale keeps the order of the files
    let files: Vec<Rect> = graph
        .nodes()
        .filter(|(_, node)| node.kind == Kind::File)
        .filter_map(|(id, _)| world.rect(id))
        .collect();
    let (w, h) = SIZE;
    let divisors: Vec<i32> = Level::ALL
        .iter()
        .map(|&level| vortex_codex_layout::zoom::divisor(level, &world, w, h))
        .collect();
    for &divisor in &divisors {
        for a in &files {
            for b in files.iter().step_by(7) {
                let (sa, sb) = (a.scaled(divisor), b.scaled(divisor));
                if a.x < b.x {
                    assert!(sa.x <= sb.x, "x order at 1/{divisor}");
                }
                if a.y < b.y {
                    assert!(sa.y <= sb.y, "y order at 1/{divisor}");
                }
            }
        }
    }
}
