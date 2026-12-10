//! The map of Vortex itself, drawn: `fixtures/vortex.graph` is this repository's graph as the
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
    layout, render, Camera, Class, Facts, Form, Graph, Kind, Layout, NodeId, Point, View,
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
        let mut view = View::expanded(world, focus, w, h);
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
    let view = View::expanded(&world, Graph::ROOT, w, h);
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
        let again =
            vortex_codex_layout::render::paint(&bare, &world, drawing.placement.clone(), &view);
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
    let view = View::expanded(&world, Graph::ROOT, w, h);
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

// ---- The Index ----

use vortex_codex_layout::index::{index, Index, IndexView, Role, Tier};
use vortex_codex_layout::minimap::{minimap, picture, MinimapView};
use vortex_codex_layout::EdgeKind;

/// One view of the Index: on the fixture graph (Vortex itself) or on the small synthetic one.
struct IndexCase {
    name: &'static str,
    synthetic: bool,
    view: IndexView,
}

/// A small graph with a function that has callers and callees in other folders.
fn synthetic() -> Graph {
    let mut graph = Graph::new("demo");
    let login = graph.file("src/modules/auth/login.rs", 220);
    let session = graph.file("src/modules/auth/session.rs", 140);
    let user = graph.file("src/modules/account/user.rs", 180);
    let api = graph.file("src/server/http/routes/api.rs", 400);
    let cli = graph.file("src/cli/main.rs", 90);
    let audit = graph.file("src/logging/audit.rs", 60);
    let store = graph.file("src/storage/db/store.rs", 300);
    let authenticate = graph.symbol(login, Kind::Member, "authenticate", 40);
    let verify = graph.symbol(login, Kind::Member, "verify", 12);
    let handle = graph.symbol(api, Kind::Member, "handle_login", 30);
    let run = graph.symbol(cli, Kind::Member, "run", 25);
    let open = graph.symbol(session, Kind::Member, "open_session", 18);
    let lookup = graph.symbol(user, Kind::Member, "lookup_user", 22);
    let record = graph.symbol(audit, Kind::Member, "record", 9);
    let save = graph.symbol(store, Kind::Member, "save", 35);
    for id in [
        authenticate,
        verify,
        handle,
        run,
        open,
        lookup,
        record,
        save,
    ] {
        graph.set_callable(id, true);
    }
    for (from, to, count) in [
        (handle, authenticate, 2),
        (run, authenticate, 1),
        (verify, authenticate, 1),
        (authenticate, open, 1),
        (authenticate, lookup, 3),
        (authenticate, record, 2),
        (open, save, 1),
    ] {
        graph.edge(from, to, EdgeKind::Calls, count, false);
    }
    // session.rs imports login.rs back: a cycle
    for (from, to) in [
        (api, login),
        (cli, login),
        (login, session),
        (login, user),
        (session, login),
    ] {
        graph.edge(from, to, EdgeKind::Imports, 1, false);
    }
    // packages outside the repository, by their import sites
    let serde = graph.dependency("serde");
    let tokio = graph.dependency("tokio");
    let serialize = graph.symbol(serde, Kind::Member, "Serialize", 0);
    let deserialize = graph.symbol(serde, Kind::Member, "Deserialize", 0);
    let spawn = graph.symbol(tokio, Kind::Member, "spawn", 0);
    for (from, to) in [
        (login, serialize),
        (login, deserialize),
        (login, spawn),
        (session, serialize),
    ] {
        graph.edge(from, to, EdgeKind::Imports, 1, false);
    }
    // the git history: login.rs in 12 commits, 7 of them with session.rs, 4 with api.rs
    graph.set_commits(login, 12);
    graph.edge(login, session, EdgeKind::ChangesWith, 7, false);
    graph.edge(login, api, EdgeKind::ChangesWith, 4, false);
    // references to authenticate, by line
    graph.edge_at(handle, authenticate, EdgeKind::References, 1, 41);
    graph.edge_at(handle, authenticate, EdgeKind::References, 1, 57);
    graph.edge_at(run, authenticate, EdgeKind::References, 1, 12);
    graph.edge_at(verify, authenticate, EdgeKind::References, 1, 88);
    // a trait with two implementations
    let authenticator = graph.symbol(login, Kind::Type, "Authenticator", 8);
    graph.set_interface(authenticator, true);
    let password = graph.symbol(session, Kind::Type, "PasswordAuth", 30);
    let token = graph.symbol(api, Kind::Type, "TokenAuth", 24);
    for implementation in [password, token] {
        graph.edge(
            implementation,
            authenticator,
            EdgeKind::Implements,
            1,
            false,
        );
    }
    graph
}

fn index_cases(graph: &Graph, facts: &Facts) -> Vec<IndexCase> {
    let first = |id: NodeId| {
        vortex_codex_layout::index::order(graph, facts, id)
            .first()
            .map(|&first| (0, first))
    };
    let find = |path: &str| {
        graph
            .find(path)
            .unwrap_or_else(|| panic!("{path} in the fixture"))
    };
    let (docs, term_src) = (find("docs"), find("vortex-term/src"));
    let layout_src = find("vortex-codex-layout/src");
    let render_rs = find("vortex-codex-layout/src/render.rs");
    let at = |focus: NodeId, cursor: Option<(usize, NodeId)>, size: (usize, usize), map: bool| {
        let mut view = IndexView::new(focus, size.0, size.1);
        view.cursor = cursor;
        view.minimap = map;
        view
    };
    let small = synthetic();
    let login = small.find("src/modules/auth/login.rs").unwrap();
    let authenticate = small
        .find("src/modules/auth/login.rs > authenticate")
        .unwrap();
    let auth = small.find("src/modules/auth").unwrap();
    let authenticator = small
        .find("src/modules/auth/login.rs > Authenticator")
        .unwrap();
    vec![
        IndexCase {
            name: "index-root",
            synthetic: false,
            view: at(Graph::ROOT, first(Graph::ROOT), (200, 50), true),
        },
        IndexCase {
            name: "index-folder",
            synthetic: false,
            view: at(term_src, first(term_src), (200, 50), true),
        },
        IndexCase {
            name: "index-file",
            synthetic: false,
            view: at(layout_src, Some((0, render_rs)), (200, 50), true),
        },
        IndexCase {
            name: "index-function",
            synthetic: true,
            view: at(login, Some((0, authenticate)), (200, 50), true),
        },
        IndexCase {
            name: "index-bibliography-file",
            synthetic: true,
            view: at(auth, Some((0, login)), (200, 50), true),
        },
        IndexCase {
            name: "index-bibliography-trait",
            synthetic: true,
            view: at(login, Some((0, authenticator)), (200, 50), true),
        },
        IndexCase {
            name: "index-docs",
            synthetic: false,
            view: at(docs, first(docs), (160, 44), false),
        },
        IndexCase {
            name: "index-symbols",
            synthetic: false,
            view: at(render_rs, first(render_rs), (160, 44), false),
        },
        IndexCase {
            name: "index-narrow",
            synthetic: false,
            view: at(Graph::ROOT, first(Graph::ROOT), (100, 30), true),
        },
    ]
}

fn tier_name(tier: Tier) -> &'static str {
    match tier {
        Tier::Full => "full",
        Tier::Compact => "compact",
        Tier::Block => "block",
    }
}

/// The Index of a case with its minimap, as text.
fn draw_index(graph: &Graph, world: &Layout, facts: &Facts, case: &IndexCase) -> (Index, String) {
    let view = &case.view;
    let drawn = index(graph, facts, view);
    let map = drawn
        .minimap
        .zip(drawn.hovered())
        .map(|(room, (_, hovered))| {
            minimap(
                graph,
                world,
                facts,
                &MinimapView {
                    hovered,
                    level: view.focus,
                    width: room.w as usize,
                    height: room.h as usize,
                    notes: Vec::new(),
                },
            )
        });
    let columns: Vec<String> = [Role::Crumbs, Role::Middle, Role::Right]
        .into_iter()
        .map(|role| match drawn.column(role) {
            Some(c) => format!(
                "{role:?} {} {} entries {} items",
                tier_name(c.tier),
                c.entries.len(),
                c.items().count()
            ),
            None => format!("{role:?} -"),
        })
        .collect();
    let cursor = view.cursor.map_or("-".to_string(), |(section, id)| {
        format!("{section}:{}", graph.path(id))
    });
    let focus = graph.path(view.focus);
    let text = format!(
        "focus {} | cursor {} | {}x{} | minimap {} | {}\n{}",
        if focus.is_empty() { "." } else { &focus },
        cursor,
        view.width,
        view.height,
        drawn
            .minimap
            .map_or("none".to_string(), |r| format!("{}x{}", r.w, r.h)),
        columns.join(", "),
        picture(&drawn, map.as_ref()),
    );
    (drawn, text)
}

#[test]
fn snapshots_of_the_index() {
    let graph = fixture();
    let world = layout(&graph);
    let facts = Facts::new(&graph);
    let small = synthetic();
    let small_world = layout(&small);
    let small_facts = Facts::new(&small);
    let mut failures = Vec::new();
    for case in index_cases(&graph, &facts) {
        let (g, w, f) = if case.synthetic {
            (&small, &small_world, &small_facts)
        } else {
            (&graph, &world, &facts)
        };
        let (drawn, text) = draw_index(g, w, f, &case);
        // the minimap is there when it was asked for and there is room
        assert_eq!(
            drawn.minimap.is_some(),
            case.view.minimap && case.view.width >= 200,
            "{}",
            case.name
        );
        failures.extend(check(case.name, &text));
    }
    assert!(
        failures.is_empty(),
        "{failures:#?}\n(UPDATE_SNAPSHOTS=1 writes them again)"
    );
}

/// Each column of an Index is one tier (a block is one row, a compact card two, a full card
/// more), and the sections' numbers are drawn zero-padded to their digits.
#[test]
fn index_columns_are_uniform_and_numbered() {
    let graph = fixture();
    let facts = Facts::new(&graph);
    for case in index_cases(&graph, &facts) {
        if case.synthetic {
            continue;
        }
        let drawn = index(&graph, &facts, &case.view);
        assert_eq!(drawn.columns.len(), 3, "{}", case.name);
        for column in &drawn.columns {
            // the items' cards (a heading or a note is a row)
            let items = column
                .shown
                .clone()
                .zip(&column.rects)
                .filter(|&(entry, _)| column.item(entry).is_some());
            for (_, rect) in items {
                let ok = match column.tier {
                    Tier::Block => rect.h == 1,
                    Tier::Compact => rect.h == 2,
                    Tier::Full => rect.h >= 2,
                };
                assert!(
                    ok,
                    "{}: {:?} item of height {}",
                    case.name, column.tier, rect.h
                );
            }
        }
        let column = drawn.middle().expect("a middle column");
        for entry in column.shown.clone() {
            let Some((section, id)) = column.item(entry) else {
                continue;
            };
            let at = column.sections[section]
                .items
                .iter()
                .position(|&item| item == id)
                .unwrap();
            let rect = column.rect(entry).unwrap();
            let cell: String = (rect.x..rect.x + rect.w)
                .map(|x| drawn.sheet.get(x as usize, rect.y as usize).ch)
                .collect();
            let number = column.number(section, at);
            assert_eq!(number.len(), column.digits(section));
            assert!(
                cell.contains(&number),
                "{}: item {at} has no {number} in {cell:?}",
                case.name
            );
        }
    }
}

/// A Folio of the synthetic graph, as a story brings it: `center` first, then `others`
/// together; drawn for a view of 200 by 50, with its header and legend.
fn draw_folio(graph: &Graph, center: &str, others: &[&str]) -> String {
    use vortex_codex_layout::folio::{self, Folio};
    let find = |path: &str| graph.find(path).unwrap_or_else(|| panic!("{path}"));
    let mut folio = Folio::new();
    folio.add(graph, find(center));
    let others: Vec<NodeId> = others.iter().map(|path| find(path)).collect();
    folio.add_all(graph, &others);
    let page = folio::page(&folio, 200, 50);
    format!(
        "{} cards | {} relations | {:?} | {}x{} | {}\n{}",
        folio.len(),
        folio.links.len(),
        page.tier,
        page.sheet.width,
        page.sheet.height,
        folio::legend(&page),
        page.sheet.to_text()
    )
}

#[test]
fn snapshots_of_folios() {
    let graph = synthetic();
    let cases = [
        (
            // a function with its callers and its callees
            "folio-function",
            draw_folio(
                &graph,
                "src/modules/auth/login.rs > authenticate",
                &[
                    "src/server/http/routes/api.rs > handle_login",
                    "src/cli/main.rs > run",
                    "src/modules/auth/login.rs > verify",
                    "src/modules/auth/session.rs > open_session",
                    "src/modules/account/user.rs > lookup_user",
                    "src/logging/audit.rs > record",
                ],
            ),
        ),
        (
            // a trait with its implementations, and the files they are in
            "folio-trait",
            draw_folio(
                &graph,
                "src/modules/auth/login.rs > Authenticator",
                &[
                    "src/modules/auth/session.rs > PasswordAuth",
                    "src/server/http/routes/api.rs > TokenAuth",
                    "src/modules/auth/login.rs",
                    "src/cli/main.rs",
                ],
            ),
        ),
    ];
    let failures: Vec<String> = cases
        .iter()
        .filter_map(|(name, drawn)| check(name, drawn))
        .collect();
    assert!(
        failures.is_empty(),
        "{}\n(UPDATE_SNAPSHOTS=1 to accept)",
        failures.join("\n")
    );
}
