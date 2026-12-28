//! Tests of the Index.

use crate::cards::Facts;
use crate::graph::{EdgeKind, Graph, Kind, NodeId};
use crate::sections::{Section, SectionKind, Text};

use super::*;

/// A repository with `src/` holding `count` files, the first the heaviest.
fn files(count: usize) -> Graph {
    let mut graph = Graph::new("demo");
    for i in 0..count {
        let file = graph.file(&format!("src/f{i:03}.rs"), (count - i) as u32 * 10);
        for name in ["open", "read", "close"] {
            let function = graph.symbol(file, Kind::Member, name, 3);
            graph.set_callable(function, true);
            graph.set_public(function, Some(true));
        }
    }
    graph.file("README.md", 0);
    graph
}

fn draw(graph: &Graph, focus: &str, width: usize, height: usize) -> Index {
    let facts = Facts::new(graph);
    let focus = graph.find(focus).unwrap_or(Graph::ROOT);
    index(graph, &facts, &IndexView::new(focus, width, height))
}

fn names(graph: &Graph, ids: &[NodeId]) -> Vec<String> {
    ids.iter().map(|&id| graph.node(id).name.clone()).collect()
}

#[test]
fn texts_follow_a_nodes_sections_and_take_the_cursor() {
    let graph = files(3);
    let facts = Facts::new(&graph);
    let mut view = IndexView::new(Graph::ROOT, 160, 30);
    let documents = vec![
        Text::new("Auth flow", "2 diagrams · 1 snippet"),
        Text::new("Notes", "text only"),
    ];
    let folios = Section::of_texts(SectionKind::Folios, documents);
    view.texts.push((Graph::ROOT, folios));
    let src = graph.find("src").unwrap();
    view.in_folios.push((src, 2));
    let drawn = index(&graph, &facts, &view);
    let middle = drawn.middle().unwrap();
    let kinds: Vec<SectionKind> = middle.sections.iter().map(|s| s.kind).collect();
    assert_eq!(kinds, [SectionKind::Children, SectionKind::Folios]);
    assert_eq!(middle.sections[0].label(src), Some("in 2 folios"));
    let text = drawn.sheet.to_text();
    for said in [
        "src/",
        "in 2 folios 1",
        "Folios  2",
        "Auth flow",
        "text only 2",
    ] {
        assert!(text.contains(said), "{said}:\n{text}");
    }
    view.text_cursor = Some((1, 1));
    let drawn = index(&graph, &facts, &view);
    let middle = drawn.middle().unwrap();
    let (_, index, text) = middle.text(middle.marked.unwrap()).unwrap();
    assert_eq!((index, text.title.as_str()), (1, "Notes"));
    assert_eq!(middle.marked_item(), None);
}

#[test]
fn the_items_on_the_folio_are_marked() {
    let graph = files(4);
    let facts = Facts::new(&graph);
    let src = graph.find("src").unwrap();
    let marked = graph.find("src/f001.rs").unwrap();
    let mut view = IndexView::new(src, 160, 44);
    let plain = index(&graph, &facts, &view);
    let all = |sheet: &Sheet| -> Vec<(usize, usize)> {
        (0..sheet.height)
            .flat_map(|y| (0..sheet.width).map(move |x| (x, y)))
            .filter(|&(x, y)| sheet.get(x, y).paint == Paint::Folio)
            .collect()
    };
    assert!(all(&plain.sheet).is_empty());
    view.on_folio = vec![marked];
    let drawn = index(&graph, &facts, &view);
    let column = drawn.middle().unwrap();
    let entry = column
        .shown
        .clone()
        .find(|&e| column.item(e).map(|(_, id)| id) == Some(marked))
        .unwrap();
    let rect = column.rect(entry).unwrap();
    let folio = all(&drawn.sheet);
    assert!(!folio.is_empty());
    // only the marked row, and the same characters as without the mark
    for &(x, y) in &folio {
        assert!(
            rect.contains(x as i32, y as i32),
            "{x},{y} outside {rect:?}"
        );
        assert_eq!(drawn.sheet.get(x, y).ch, plain.sheet.get(x, y).ch);
    }
}

#[test]
fn order_is_folders_files_symbols_each_heaviest_first() {
    let mut graph = Graph::new("demo");
    graph.file("small.rs", 5);
    graph.file("big.rs", 500);
    graph.file("lib/a.rs", 1);
    graph.file("app/a.rs", 900);
    let file = graph.file("mid.rs", 50);
    let light = graph.symbol(file, Kind::Member, "light", 2);
    let heavy = graph.symbol(file, Kind::Type, "Heavy", 40);
    let facts = Facts::new(&graph);
    assert_eq!(
        names(&graph, &order(&graph, &facts, Graph::ROOT)),
        ["app", "lib", "big.rs", "mid.rs", "small.rs"]
    );
    assert_eq!(order(&graph, &facts, file), vec![heavy, light]);
}

#[test]
fn import_sites_and_importers_weigh_too() {
    let mut graph = Graph::new("demo");
    let a = graph.file("a.rs", 10);
    let b = graph.file("b.rs", 12);
    let c = graph.file("c.rs", 1);
    graph.edge(c, a, EdgeKind::Imports, 1, false);
    let d = graph.file("d.rs", 1);
    graph.edge(d, a, EdgeKind::Imports, 1, false);
    graph.edge(a, d, EdgeKind::Calls, 1, false);
    graph.set_sites(c, 3);
    let facts = Facts::new(&graph);
    // a: 10 lines + 2 importers beats b's 12 lines; c: 1 line + 3 import sites beats d;
    // calls don't weigh
    assert_eq!(order(&graph, &facts, Graph::ROOT), vec![a, b, c, d]);
    assert_eq!(weight(&facts, a), 12);
}

#[test]
fn a_function_lists_its_callers_and_callees_numbered_each() {
    let mut graph = Graph::new("demo");
    let a = graph.file("src/auth/login.rs", 100);
    let b = graph.file("src/main.rs", 100);
    let check = graph.symbol(a, Kind::Member, "check", 10);
    let hash = graph.symbol(a, Kind::Member, "hash", 10);
    let run = graph.symbol(b, Kind::Member, "run", 10);
    let serve = graph.symbol(b, Kind::Member, "serve", 30);
    for id in [check, hash, run, serve] {
        graph.set_callable(id, true);
    }
    graph.edge(run, check, EdgeKind::Calls, 1, false);
    graph.edge(serve, check, EdgeKind::Calls, 1, false);
    graph.edge(check, hash, EdgeKind::Calls, 1, false);
    let facts = Facts::new(&graph);
    let mut view = IndexView::new(check, 160, 40);
    view.cursor = Some((2, hash));
    let drawn = index(&graph, &facts, &view);
    let middle = drawn.middle().unwrap();
    assert_eq!(middle.marked_item(), Some((2, hash)));
    assert_eq!(names(&graph, &middle.sections[0].items), ["serve", "run"]);
    let text = drawn.sheet.to_text();
    // a relation's entry says where it lives, and each section is numbered from 1
    let rows = [
        "Callers  2",
        ".../src/main.rs 1",
        "Callees  1",
        "auth/login.rs 1",
    ];
    for said in rows {
        assert!(text.contains(said), "{said}:\n{text}");
    }
}

/// The life of a type or a variable comes first in its list, and often last from the server: the
/// cursor doesn't go to what is under it meanwhile.
#[test]
fn the_cursor_waits_for_a_life_that_is_not_told_yet() {
    let mut graph = Graph::new("demo");
    let a = graph.file("a.rs", 100);
    let limit = graph.symbol(a, Kind::Member, "LIMIT", 1);
    let number = graph.symbol(a, Kind::Type, "Number", 10);
    graph.edge(limit, number, EdgeKind::TypeDefinition, 1, false);
    let facts = Facts::new(&graph);
    let mut view = IndexView::new(limit, 100, 20);
    view.cursor = Some((0, limit));
    view.waits = true;
    view.life = Some(Vec::new());
    let drawn = index(&graph, &facts, &view);
    let middle = drawn.middle().unwrap();
    assert_eq!(middle.sections[0].kind, SectionKind::TypeDefinition);
    assert_eq!(middle.marked_item(), None);
    view.life = None;
    let drawn = index(&graph, &facts, &view);
    assert_eq!(drawn.middle().unwrap().marked_item(), Some((0, number)));
}

#[test]
fn the_path_the_list_and_the_room_beside_share_the_width() {
    assert_eq!(columns(200, Holds::Names), (16, 56, 128));
    assert_eq!(columns(120, Holds::Names), (16, 36, 68));
    assert_eq!(columns(80, Holds::Names), (0, 28, 52));
    // with little room, the list has it all
    assert_eq!(columns(50, Holds::Names), (0, 50, 0));
    let graph = files(4);
    let drawn = draw(&graph, "src", 120, 20);
    assert_eq!(drawn.beside, Some(Rect::new(52, 0, 68, 20)));
    let path = drawn.column(Role::Crumbs).unwrap();
    assert_eq!(path.marked, Some(1));
    let text = drawn.sheet.to_text();
    assert!(text.starts_with(" demo            f000.rs"), "{text}");
    assert!(text.contains("\n  src/           f001.rs"), "{text}");
    let narrow = draw(&graph, "src", 80, 20);
    assert!(narrow.column(Role::Crumbs).is_none());
}

#[test]
fn a_row_is_its_name_then_a_fact_then_its_number() {
    let graph = files(12);
    let drawn = draw(&graph, "src", 80, 20);
    let text = drawn.sheet.to_text();
    let mut rows = text.lines();
    assert_eq!(rows.next().unwrap(), " f000.rs         120 loc  1");
    assert_eq!(rows.nth(9).unwrap(), " f010.rs          20 loc 11");
    // a name that needs the room has it, and keeps its number
    let mut graph = files(1);
    graph.file("src/a_file_with_a_long_name_here.rs", 900);
    let text = draw(&graph, "src", 80, 20).sheet.to_text();
    let row = text.lines().next().unwrap();
    assert_eq!(row, " a_file_with_a_long_name~ 1");
}

#[test]
fn a_long_path_keeps_the_repository_and_the_nearest() {
    let mut graph = Graph::new("demo");
    let folders: Vec<String> = (0..12).map(|n| format!("folder{n:02}")).collect();
    let file = graph.file(&format!("{}/a.rs", folders.join("/")), 10);
    let facts = Facts::new(&graph);
    let text = index(&graph, &facts, &IndexView::new(file, 120, 8))
        .sheet
        .to_text();
    let path: Vec<&str> = text
        .lines()
        .map(|line| line.get(..16).unwrap_or(line).trim())
        .collect();
    assert_eq!(path[..3], ["demo", "...", "folder07/"], "{text}");
    assert_eq!(path[7], "a.rs", "{text}");
}

#[test]
fn an_empty_section_is_one_row_or_none() {
    let mut graph = files(1);
    let file = graph.find("src/f000.rs").unwrap();
    let alone = graph.symbol(file, Kind::Member, "alone", 10);
    graph.set_callable(alone, true);
    let facts = Facts::new(&graph);
    let mut view = IndexView::new(alone, 120, 20);
    view.absent = vec![(alone, SectionKind::References)];
    let text = index(&graph, &facts, &view).sheet.to_text();
    assert!(text.contains("Callers  none"), "{text}");
    assert!(!text.contains("Callees"), "{text}");
    // what loads says so, all under each other
    view.notes = vec![
        (alone, SectionKind::Callers, "loading...".into()),
        (
            alone,
            SectionKind::Callees,
            "no server\nsee the docs".into(),
        ),
    ];
    let drawn = index(&graph, &facts, &view);
    let entries = &drawn.middle().unwrap().entries;
    assert_eq!(entries[..2], [Entry::Heading(0), Entry::Heading(2)]);
    let text = drawn.sheet.to_text();
    assert!(text.contains("Callers  loading..."), "{text}");
    // what to do about it is under it
    assert!(text.contains("Callees  no server\n"), "{text}");
    assert!(text.contains("  see the docs"), "{text}");
    assert_eq!(entries[2], Entry::More(2, 1));
}

#[test]
fn calls_that_only_have_the_name_are_a_row_of_the_callers_until_it_is_opened() {
    let mut graph = files(2);
    let file = graph.find("src/f000.rs").unwrap();
    let other = graph.find("src/f001.rs").unwrap();
    let go = graph.symbol(file, Kind::Member, "go", 10);
    let run = graph.symbol(other, Kind::Member, "run", 10);
    let stop = graph.symbol(other, Kind::Member, "stop", 10);
    for id in [go, run, stop] {
        graph.set_callable(id, true);
    }
    graph.edge(run, go, EdgeKind::Calls, 1, false);
    graph.edge(stop, go, EdgeKind::Named, 1, false);
    let facts = Facts::new(&graph);
    let mut view = IndexView::new(go, 120, 20);
    let title = "+1 by name, unconfirmed";
    view.named = Some((go, title.to_string(), false));
    let drawn = index(&graph, &facts, &view);
    let middle = drawn.middle().unwrap();
    let rows = [Entry::Heading(0), Entry::Item(0, 0), Entry::Item(1, 0)];
    assert_eq!(middle.entries[..3], rows);
    assert_eq!(middle.text(2).unwrap().2.title, title);
    let text = drawn.sheet.to_text();
    assert!(
        text.contains("Callers  1") && !text.contains("stop"),
        "{text}"
    );
    // opened, the functions are under it, apart from the callers
    view.named = Some((go, title.to_string(), true));
    let drawn = index(&graph, &facts, &view);
    let middle = drawn.middle().unwrap();
    assert_eq!(names(&graph, &middle.sections[1].items), ["stop"]);
    assert_eq!(middle.sections[1].heading(), Some(title));
    // and what nobody asked about isn't said
    view.named = None;
    let text = index(&graph, &facts, &view).sheet.to_text();
    assert!(!text.contains("name"), "{text}");
}

#[test]
fn a_cursor_that_waits_for_a_section_goes_to_no_other() {
    let mut graph = files(1);
    let file = graph.find("src/f000.rs").unwrap();
    let go = graph.symbol(file, Kind::Member, "go", 10);
    let log = graph.symbol(file, Kind::Member, "log", 10);
    for id in [go, log] {
        graph.set_callable(id, true);
    }
    graph.edge(go, log, EdgeKind::Calls, 1, false);
    let facts = Facts::new(&graph);
    let mut view = IndexView::new(go, 120, 20);
    view.cursor = Some((0, go));
    view.waits = true;
    assert_eq!(index(&graph, &facts, &view).hovered(), None);
    view.waits = false;
    assert_eq!(index(&graph, &facts, &view).hovered(), Some((2, log)));
}

#[test]
fn constants_of_one_line_come_after_what_does_something() {
    use crate::graph::SymbolKind;
    let mut graph = files(0);
    let file = graph.file("src/jv.c", 900);
    let mut add = |name: &str, lines: u32, what: SymbolKind| {
        let id = graph.symbol(file, Kind::Member, name, lines);
        graph.set_what(id, what);
        graph.set_callable(id, what == SymbolKind::Function);
    };
    add("DEAD_KEY", 1, SymbolKind::Macro);
    add("table", 40, SymbolKind::Variable);
    add("jv_free", 30, SymbolKind::Function);
    add("jv_true", 1, SymbolKind::Function);
    let order = names(&graph, &order(&graph, &Facts::new(&graph), file));
    assert_eq!(order, ["table", "jv_free", "jv_true", "DEAD_KEY"]);
}

#[test]
fn a_column_without_room_scrolls_with_arrows_and_its_position() {
    let graph = files(250);
    let facts = Facts::new(&graph);
    let src = graph.find("src").unwrap();
    let mut view = IndexView::new(src, 70, 24);
    let items = order(&graph, &facts, src);
    view.cursor = Some((0, items[120]));
    let drawn = index(&graph, &facts, &view);
    let column = drawn.middle().unwrap();
    assert!(column.shown.contains(&120));
    let text = drawn.sheet.to_text();
    assert!(
        text.contains(&format!("^ {}  v ", column.shown.start)),
        "{text}"
    );
    assert!(text.contains("121 / 250"), "{text}");
    // the cursor further down moves the window only as far as needed
    view.scroll = drawn.scroll();
    view.cursor = Some((0, items[column.shown.end]));
    let next = index(&graph, &facts, &view);
    assert_eq!(next.scroll(), drawn.scroll() + 1);
}

#[test]
fn the_empty_sections_below_the_last_item_come_into_sight_with_it() {
    let mut graph = Graph::new("demo");
    let a = graph.file("src/a.rs", 100);
    let b = graph.file("src/b.rs", 900);
    let target = graph.symbol(a, Kind::Member, "target", 10);
    graph.set_callable(target, true);
    let callers: Vec<NodeId> = (0..60)
        .map(|n| {
            let caller = graph.symbol(b, Kind::Member, &format!("caller{n:02}"), 100 - n);
            graph.set_callable(caller, true);
            graph.edge(caller, target, EdgeKind::Calls, 1, false);
            caller
        })
        .collect();
    let facts = Facts::new(&graph);
    let mut view = IndexView::new(target, 100, 24);
    view.cursor = Some((0, callers[59]));
    let drawn = index(&graph, &facts, &view);
    let column = drawn.middle().unwrap();
    assert_eq!(column.shown.end, column.entries.len());
    // and back at the first item, its heading
    view.scroll = drawn.scroll();
    view.cursor = Some((0, callers[0]));
    assert_eq!(index(&graph, &facts, &view).scroll(), 0);
}

#[test]
fn keep_visible_moves_as_little_as_it_can() {
    assert_eq!(keep_visible(0, Some(5), 10, 100), 0);
    assert_eq!(keep_visible(0, Some(10), 10, 100), 1);
    assert_eq!(keep_visible(50, Some(10), 10, 100), 10);
    assert_eq!(keep_visible(95, Some(99), 10, 100), 90);
    assert_eq!(keep_visible(0, Some(30), 30, 100), 1);
    assert_eq!(keep_visible(0, None, 30, 20), 0);
}

#[test]
fn a_settled_order_holds_and_takes_new_items_last() {
    let mut graph = files(3);
    let facts = Facts::new(&graph);
    let src = graph.find("src").unwrap();
    let mut held = order(&graph, &facts, src);
    held.reverse();
    let new = graph.file("src/zzz.rs", 1000);
    let facts = Facts::new(&graph);
    let mut view = IndexView::new(src, 120, 40);
    view.order = Some(vec![held.clone()]);
    let drawn = index(&graph, &facts, &view);
    let mut expected = held;
    expected.push(new);
    assert_eq!(drawn.middle().unwrap().sections[0].items, expected);
}

#[test]
fn the_columns_draw_no_connections() {
    let mut graph = files(6);
    let ids: Vec<NodeId> = graph.nodes().map(|(id, _)| id).collect();
    for pair in ids.windows(2).skip(2) {
        graph.edge(pair[0], pair[1], EdgeKind::Imports, 7, false);
    }
    let text = draw(&graph, "src", 160, 40).sheet.to_text();
    for glyph in ['━', '┃', '═', '║', '╱', '╲', '╌', '╎', '→', '←', '<'] {
        assert!(!text.contains(glyph), "{glyph} in\n{text}");
    }
}

#[test]
fn an_entry_a_package_offers_has_its_signature_and_its_documentation() {
    use crate::graph::{Offered, SymbolKind};
    let mut graph = files(1);
    let tokio = graph.dependency("tokio");
    let offered = Offered {
        what: SymbolKind::Function,
        signature: Some("fn spawn(F)".to_string()),
        doc: Some("Spawns a task.".to_string()),
        used: true,
    };
    let spawn = graph.offer(tokio, None, Kind::Member, "spawn", offered);
    graph.set_callable(spawn, true);
    let facts = Facts::new(&graph);
    let view = IndexView::new(tokio, 100, 30);
    let text = index(&graph, &facts, &view).sheet.to_text();
    assert!(text.contains("Available  1"), "{text}");
    assert!(text.contains("spawn()"), "{text}");
    assert!(text.contains("used 1"), "{text}");
    let said = offered_lines(&graph, spawn);
    assert_eq!(said, ["fn spawn(F)", "Spawns a task."]);
}

#[test]
fn what_stands_aside_comes_last_and_faded_and_keeps_its_number() {
    let mut graph = files(3);
    let src = graph.find("src").unwrap();
    let big = graph.file("src/big/big.rs", 5000);
    let small = graph.file("src/small.rs", 40);
    graph.set_aside(big, true);
    graph.set_aside(small, true);
    let facts = Facts::new(&graph);
    // the folder holds nothing else: after the files, before the shorter one
    let order = names(&graph, &order(&graph, &facts, src));
    assert_eq!(order[3..], ["big", "small.rs"]);
    let drawn = index(&graph, &facts, &IndexView::new(src, 160, 44));
    let column = drawn.middle().unwrap();
    for entry in column.shown.clone() {
        let (Some((_, id)), Some(rect)) = (column.item(entry), column.rect(entry)) else {
            continue;
        };
        let name = &graph.node(id).name;
        let paints: Vec<Paint> = (rect.x..rect.right())
            .map(|x| drawn.sheet.get(x as usize, rect.y as usize).paint)
            .collect();
        let faded = paints.contains(&Paint::Aside);
        assert_eq!(faded, facts.standing.is_aside(id), "{name}");
        assert_ne!(faded, paints.contains(&Paint::Name), "{name}");
        assert!(paints.contains(&Paint::Number), "{name}");
    }
}

#[test]
fn references_from_what_stands_aside_come_after_the_others() {
    let mut graph = files(1);
    let file = graph.find("src/f000.rs").unwrap();
    let used = graph.symbol(file, Kind::Member, "used", 3);
    let (test, code) = (graph.file("t/a.rs", 9), graph.file("b.rs", 1));
    graph.set_aside(test, true);
    graph.edge_at(test, used, EdgeKind::References, 40, 1);
    graph.edge_at(code, used, EdgeKind::References, 1, 1);
    let sections = crate::sections::sections(&graph, &Facts::new(&graph), used);
    let mut references = sections
        .iter()
        .filter(|s| s.kind == SectionKind::References);
    assert_eq!(references.next().unwrap().items, [code, test]);
}

/// `run`, that `main` calls, on a page that says what it does; its callers closed or not.
fn doing(closed: bool, width: usize) -> (Graph, Index) {
    let mut graph = files(1);
    let file = graph.find("src/f000.rs").unwrap();
    let main = graph.symbol(file, Kind::Member, "main", 9);
    let run = graph.symbol(file, Kind::Member, "run", 9);
    graph.set_callable(main, true);
    graph.set_callable(run, true);
    graph.edge_at(main, run, EdgeKind::Calls, 4, 1);
    let row = |sign, depth, title: &str, line: &str| Text {
        sign: Some(sign),
        depth,
        paints: vec![(0..2, Paint::Word)],
        ..Text::new(title, line)
    };
    let mut view = IndexView::new(run, width, 24);
    view.does = Some(Does {
        called: "Called at 1 place".into(),
        closed: closed.then(|| "by main".to_string()),
        ways: match closed {
            true => Vec::new(),
            false => vec![(main, "if ready, for each of them that is there".into())],
        },
        rows: vec![
            row('▾', 0, "if peer.is_new()", ""),
            row(' ', 1, "peer.greet()", ""),
            row('▸', 0, "if last", "→ close  +2"),
        ],
    });
    let drawn = index(&graph, &Facts::new(&graph), &view);
    (graph, drawn)
}

#[test]
fn a_function_says_what_it_does_under_the_row_of_its_callers() {
    let (_, drawn) = doing(true, 120);
    let text = drawn.sheet.to_text();
    let rows: Vec<&str> = text.lines().map(|row| row.trim_end()).collect();
    let at = |text: &str| rows.iter().position(|row| row.contains(text)).unwrap();
    assert!(rows[at("Called at")].starts_with("▸ Called at 1 place  by main"));
    let does = at("What it does");
    assert!(at("Called at") < does, "{text}");
    assert!(rows[does + 1].starts_with("▾ if peer.is_new()"), "{text}");
    assert!(rows[does + 2].starts_with("    peer.greet()"), "{text}");
    assert!(
        rows[does + 3].starts_with("▸ if last  → close  +2"),
        "{text}"
    );
    assert!(!text.contains("Callees"), "{text}");
    // what decides is told apart, and so is what opens
    let paint = |x: usize, y: usize| drawn.sheet.get(x, y).paint;
    assert_eq!(paint(2, does + 1), Paint::Word);
    assert_eq!(paint(0, does + 1), Paint::Marker);
    assert_eq!(paint(8, does + 2), Paint::Name);
}

#[test]
fn a_caller_says_when_it_calls_and_not_where_it_lives() {
    let (_, drawn) = doing(false, 120);
    let text = drawn.sheet.to_text();
    assert!(text.contains(" Called at 1 place"), "{text}");
    assert!(
        text.contains(" main()  if ready, for each of them that is there"),
        "{text}"
    );
    // cut off where there is less room, and it shows
    let (_, drawn) = doing(false, 80);
    let text = drawn.sheet.to_text();
    assert!(
        text.contains(" main()  if ready, for each of them"),
        "{text}"
    );
}

#[test]
fn a_list_of_code_gets_its_room_and_leaves_some_to_the_code_beside() {
    assert_eq!(columns(120, Holds::Code).0, 0);
    let (path, list, beside) = columns(120, Holds::Code);
    assert!(list >= 56 && beside >= 59, "{path} {list} {beside}");
    let (_, list, beside) = columns(80, Holds::Code);
    assert!(list >= 44 && beside >= 30, "{list} {beside}");
    assert!(columns(160, Holds::Code).0 > 0);
    assert_eq!(code_room(120), columns(120, Holds::Code).1 - 5);
}
