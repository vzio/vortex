//! What the Archive's map, the Index and the Folio draw of Vortex itself: `fixtures/vortex.graph` is
//! this repository's graph as the harness exported it (`vortex-codex/tests/measure.rs`,
//! `CODEX_MEASURE_GRAPH`: files with their lines of code and sizes, every import resolved by
//! rust-analyzer, and the symbols and calls of a few files). The drawings are committed in
//! `snapshots/`; `UPDATE_SNAPSHOTS=1` writes them again, `PRINT_SNAPSHOTS=1` prints them.
//!
//! Also checked on that graph: the map's places and drawings are deterministic; children sit near
//! their parent; the map draws belonging only (tree lines, with diagonals, and cards) and its cells
//! carry their top folder.

use std::path::PathBuf;

use vortex_codex_layout::{
    layout, render, Class, Drawing, Facts, Form, Graph, Kind, Layout, NodeId, Public, View,
    Weights, World,
};

const SIZE: (usize, usize) = (160, 48);

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests")
}

fn fixture() -> Graph {
    let text = std::fs::read_to_string(dir().join("fixtures/vortex.graph")).expect("the fixture");
    Graph::parse(&text).expect("a graph")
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

// ---- The map ----

/// What the Archive draws: folders and files alone, by their size, without the code or a link.
struct Map {
    graph: Graph,
    world: Layout,
    weights: Weights,
}

impl Map {
    fn new() -> Self {
        let whole = fixture();
        let mut graph = Graph::new(&whole.node(Graph::ROOT).name);
        let mut sizes = vec![0];
        for (id, node) in whole.nodes().skip(1) {
            match node.kind {
                Kind::Folder => _ = graph.folder(&whole.path(id)),
                Kind::File => {
                    let file = graph.file(&whole.path(id), 0);
                    let size = node.bytes.max(node.lines as u64 * 30);
                    graph.set_bytes(file, size);
                    sizes.resize(graph.len(), 0);
                    sizes[file.index()] = size;
                }
                _ => {}
            }
        }
        Self {
            world: layout(&graph),
            weights: Weights::by_size(&graph, &sizes),
            graph,
        }
    }

    /// The whole repository and a folder, each from two distances.
    fn views(&self) -> Vec<(&'static str, View)> {
        let folder = self.graph.find("vortex-term/src/codex/browse").unwrap();
        let of = |(name, focus, zoom)| {
            let mut view = View::fit(&self.world, focus, SIZE.0, SIZE.1);
            view.camera = view.camera.zoomed(zoom, f64::MAX);
            (name, view)
        };
        [
            ("map-root", Graph::ROOT, 1.0),
            ("map-root-closer", Graph::ROOT, 0.25),
            ("map-folder", folder, 1.0),
            ("map-folder-farther", folder, 8.0),
        ]
        .map(of)
        .into()
    }

    fn draw(&self, view: &View) -> Drawing {
        let world = World {
            graph: &self.graph,
            layout: &self.world,
            facts: &Facts::default(),
            weights: &self.weights.refocused(&self.graph, view.focus),
            public: &Public::default(),
        };
        render(&world, view, None)
    }
}

#[test]
fn snapshots_of_the_map() {
    let map = Map::new();
    let again = Map::new();
    let mut failures = Vec::new();
    for (name, view) in map.views() {
        let drawing = map.draw(&view);
        assert_eq!(drawing.canvas, again.draw(&view).canvas, "{name}");
        failures.extend(check(name, &drawing.canvas.to_text()));
    }
    assert!(
        failures.is_empty(),
        "{failures:#?}\n(UPDATE_SNAPSHOTS=1 writes them again)"
    );
}

/// A folder's files are closer to it than to the other folders' centers, on the whole: they
/// cluster around it.
#[test]
fn children_cluster_around_their_parent() {
    let Map { graph, world, .. } = Map::new();
    let apart = |a: NodeId, b: NodeId| world.point(a).unwrap().distance(world.point(b).unwrap());
    let folders: Vec<NodeId> = (graph.nodes())
        .filter(|(_, node)| node.kind == Kind::Folder)
        .map(|(id, _)| id)
        .collect();
    let (mut near, mut total) = (0, 0);
    for (id, node) in graph.nodes().filter(|(_, node)| node.kind == Kind::File) {
        let parent = node.parent.unwrap();
        let others = folders.iter().filter(|&&other| !graph.contains(other, id));
        let nearest = others
            .map(|&other| apart(id, other))
            .fold(f64::MAX, f64::min);
        total += 1;
        near += usize::from(apart(id, parent) <= nearest);
        assert!(apart(id, parent) <= world.radius(parent).unwrap());
    }
    // a file on the rim of a big folder can be nearer a small neighbour's center: most are not
    assert!(near * 100 >= total * 85, "{near} of {total}");
}

#[test]
fn a_block_is_a_mark_then_its_name_and_what_it_is() {
    let map = Map::new();
    let mut found = 0;
    for (name, view) in map.views() {
        let drawing = map.draw(&view);
        let blocks = drawing.placement.cards.iter();
        for card in blocks.filter(|card| card.form == Form::Block) {
            let prefix = format!("■ {}", map.graph.node(card.id).name);
            let line = &card.lines[0];
            // (a long name is cut, and the cut takes the rest)
            let whole = line.starts_with(&prefix) && line[prefix.len()..].contains(" - ");
            assert!(whole || line.ends_with('~'), "{name}: {line}");
            let (x, y) = (card.rect.x, card.rect.y);
            if x >= 0 && y >= 0 && (x as usize) < SIZE.0 && (y as usize) < SIZE.1 {
                let cell = drawing.canvas.get(x as usize, y as usize);
                assert_eq!((cell.ch, cell.class), ('■', Class::Block), "{name}: {line}");
                found += 1;
            }
        }
    }
    assert!(found > 0, "no block drawn in any view");
}

#[test]
fn the_map_draws_diagonal_tree_lines_that_can_be_turned_off() {
    let map = Map::new();
    let mut view = View::fit(&map.world, Graph::ROOT, SIZE.0, SIZE.1);
    let trees = |view: &View| -> Vec<char> {
        let cells = map.draw(view).canvas.cells;
        let trees = cells.iter().filter(|cell| cell.class == Class::Tree);
        trees.map(|cell| cell.ch).collect()
    };
    assert!(trees(&view).iter().any(|ch| matches!(ch, '╱' | '╲')));
    view.tree_lines = false;
    assert!(trees(&view).is_empty());
}

#[test]
fn cells_carry_their_top_folder() {
    let map = Map::new();
    let drawing = map.draw(&View::fit(&map.world, Graph::ROOT, SIZE.0, SIZE.1));
    let mut groups = Vec::new();
    for card in &drawing.placement.cards {
        let (x, y) = (card.rect.x, card.rect.y);
        if x >= 0 && y >= 0 && (x as usize) < SIZE.0 && (y as usize) < SIZE.1 {
            let cell = drawing.canvas.get(x as usize, y as usize);
            assert_eq!(cell.group, map.world.group(card.id), "{:?}", card.lines);
            groups.push(cell.group);
        }
    }
    groups.sort_unstable();
    groups.dedup();
    assert!(groups.len() > 3, "{groups:?}");
    // a tree line has its child's
    let cells = drawing.canvas.cells.iter();
    let trees = cells.filter(|cell| cell.class == Class::Tree);
    assert!(trees.clone().count() > 0);
    assert!(trees.clone().all(|cell| cell.group != 0));
}

#[test]
fn cards_never_overlap() {
    let map = Map::new();
    for (name, view) in map.views() {
        let cards = map.draw(&view).placement.cards;
        for (i, a) in cards.iter().enumerate() {
            for b in &cards[i + 1..] {
                assert!(!a.rect.intersects(&b.rect), "{name}: {a:?} {b:?}");
            }
        }
    }
}

// ---- The Index ----

use vortex_codex_layout::index::{index, Entry, Index, IndexView, Role};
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
    let at = |focus: NodeId, cursor: Option<(usize, NodeId)>, size: (usize, usize)| {
        let mut view = IndexView::new(focus, size.0, size.1);
        view.cursor = cursor;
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
            view: at(Graph::ROOT, first(Graph::ROOT), (200, 50)),
        },
        IndexCase {
            name: "index-folder",
            synthetic: false,
            view: at(term_src, first(term_src), (200, 50)),
        },
        IndexCase {
            name: "index-file",
            synthetic: false,
            view: at(layout_src, Some((0, render_rs)), (200, 50)),
        },
        IndexCase {
            name: "index-function",
            synthetic: true,
            view: at(login, Some((0, authenticate)), (200, 50)),
        },
        IndexCase {
            name: "index-bibliography-file",
            synthetic: true,
            view: at(auth, Some((0, login)), (200, 50)),
        },
        IndexCase {
            name: "index-bibliography-trait",
            synthetic: true,
            view: at(login, Some((0, authenticator)), (200, 50)),
        },
        IndexCase {
            name: "index-docs",
            synthetic: false,
            view: at(docs, first(docs), (160, 44)),
        },
        IndexCase {
            name: "index-symbols",
            synthetic: false,
            view: at(render_rs, first(render_rs), (160, 44)),
        },
        IndexCase {
            name: "index-narrow",
            synthetic: false,
            view: at(Graph::ROOT, first(Graph::ROOT), (100, 30)),
        },
    ]
}

/// The Index of a case, as text.
fn draw_index(graph: &Graph, facts: &Facts, case: &IndexCase) -> (Index, String) {
    let view = &case.view;
    let drawn = index(graph, facts, view);
    let columns: Vec<String> = [Role::Crumbs, Role::Middle]
        .into_iter()
        .map(|role| match drawn.column(role) {
            Some(c) => format!(
                "{role:?} {} entries {} items",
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
        "focus {} | cursor {} | {}x{} | beside {} | {}\n{}",
        if focus.is_empty() { "." } else { &focus },
        cursor,
        view.width,
        view.height,
        drawn
            .beside
            .map_or("none".to_string(), |r| format!("{}x{}", r.w, r.h)),
        columns.join(", "),
        drawn.sheet.to_text(),
    );
    (drawn, text)
}

#[test]
fn snapshots_of_the_index() {
    let graph = fixture();
    let facts = Facts::new(&graph);
    let small = synthetic();
    let small_facts = Facts::new(&small);
    let mut failures = Vec::new();
    for case in index_cases(&graph, &facts) {
        let (g, f) = match case.synthetic {
            true => (&small, &small_facts),
            false => (&graph, &facts),
        };
        let (drawn, text) = draw_index(g, f, &case);
        assert!(drawn.beside.is_some(), "{}", case.name);
        failures.extend(check(case.name, &text));
    }
    assert!(
        failures.is_empty(),
        "{failures:#?}\n(UPDATE_SNAPSHOTS=1 writes them again)"
    );
}

/// Each row of the list says its item's name first and has its number at the edge.
#[test]
fn index_rows_begin_with_the_name_and_end_with_the_number() {
    let graph = fixture();
    let facts = Facts::new(&graph);
    for case in index_cases(&graph, &facts) {
        if case.synthetic {
            continue;
        }
        let drawn = index(&graph, &facts, &case.view);
        let list = drawn.middle().expect("a list");
        for entry in list.shown.clone() {
            let Entry::Item(section, at) = list.entries[entry] else {
                continue;
            };
            let id = list.sections[section].items[at];
            let rect = list.rect(entry).unwrap();
            assert_eq!(rect.h, 1);
            let row: String = (rect.x..rect.right())
                .map(|x| drawn.sheet.get(x as usize, rect.y as usize).ch)
                .collect();
            let begin: String = graph.node(id).name.chars().take(12).collect();
            assert!(row.trim_start().starts_with(&begin), "{row:?}");
            assert!(row.trim_end().ends_with(&format!(" {}", at + 1)), "{row:?}");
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
