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
fn texts_follow_a_nodes_sections_and_take_the_cursor_with_their_outline() {
    let graph = files(3);
    let facts = Facts::new(&graph);
    let mut view = IndexView::new(Graph::ROOT, 100, 30);
    let documents = vec![
        Text::new("Auth flow", "2 diagrams · 1 snippet"),
        Text::new("Notes", "text only"),
    ];
    view.texts.push((
        Graph::ROOT,
        Section::of_texts(SectionKind::Folios, documents),
    ));
    let src = graph.find("src").unwrap();
    view.in_folios.push((src, 2));
    let drawn = index(&graph, &facts, &view);
    let middle = drawn.middle().unwrap();
    let kinds: Vec<SectionKind> = middle.sections.iter().map(|s| s.kind).collect();
    assert_eq!(kinds, [SectionKind::Children, SectionKind::Folios]);
    assert_eq!(middle.sections[0].label(src), Some("in 2 folios"));
    let text = drawn.sheet.to_text();
    assert!(text.contains("Folios (2)"), "{text}");
    assert!(text.contains("Auth flow"), "{text}");
    // the cursor on the second document: no node under it, its outline on the right
    view.text_cursor = Some((1, 1));
    view.outline = vec![Text::new("# Notes", "")];
    let drawn = index(&graph, &facts, &view);
    let middle = drawn.middle().unwrap();
    let (section, at, marked) = middle.text(middle.marked.unwrap()).unwrap();
    assert_eq!((section, at, marked.title.as_str()), (1, 1, "Notes"));
    assert_eq!(drawn.hovered(), None);
    let right = drawn.column(Role::Right).unwrap();
    assert_eq!(right.sections[0].kind, SectionKind::Outline);
    assert!(drawn.sheet.to_text().contains("# Notes"));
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
fn numbers_are_padded_to_the_section() {
    assert_eq!((digits(4), number(0, digits(4))), (1, "1".to_string()));
    assert_eq!(number(6, digits(250)), "007");
    assert_eq!(number(249, digits(250)), "250");
    assert_eq!(number(9, digits(10)), "10");
}

#[test]
fn the_tier_is_the_richest_that_fits_and_one_per_column() {
    for (count, tier) in [(4, Tier::Full), (12, Tier::Compact), (250, Tier::Block)] {
        let graph = files(count);
        let drawn = draw(&graph, "src", 160, 44);
        let column = drawn.middle().unwrap();
        assert_eq!(column.sections[0].items.len(), count);
        assert_eq!(column.tier, tier, "{count} items");
        let heights: Vec<i32> = column.rects.iter().map(|rect| rect.h).collect();
        assert!(
            heights.windows(2).all(|pair| pair[0] == pair[1]),
            "{heights:?}"
        );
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
fn three_columns_the_breadcrumbs_the_current_level_and_below_the_cursor() {
    let mut graph = Graph::new("demo");
    graph.file("src/ui/widgets/view.rs", 100);
    let file = graph.file("src/ui/widgets/editor_component.rs", 300);
    graph.symbol(file, Kind::Member, "render", 30);
    graph.file("src/main.rs", 50);
    let drawn = draw(&graph, "src/ui/widgets", 200, 40);
    let roles: Vec<(Role, String)> = drawn
        .columns
        .iter()
        .map(|column| (column.role, graph.path(column.parent)))
        .collect();
    assert_eq!(
        roles,
        [
            (Role::Crumbs, "src/ui/widgets".to_string()),
            (Role::Middle, "src/ui/widgets".to_string()),
            (
                Role::Right,
                "src/ui/widgets/editor_component.rs".to_string()
            ),
        ]
    );
    // every ancestor, the root first, the focus marked, whole names
    let crumbs = drawn.column(Role::Crumbs).unwrap();
    assert_eq!(
        names(&graph, &crumbs.sections[0].items),
        ["demo", "src", "ui", "widgets"]
    );
    assert_eq!(crumbs.marked, Some(3));
    let text = drawn.sheet.to_text();
    for line in ["■ demo", "■ src/", "■ ui/", "■ widgets/"] {
        assert!(text.contains(line), "{line}\n{text}");
    }
    // a file's right column: its symbols, then imports, importers, dependencies and the
    // files changing with it, each with a heading
    let right = drawn.column(Role::Right).unwrap();
    let kinds: Vec<SectionKind> = right.sections.iter().map(|section| section.kind).collect();
    assert_eq!(
        kinds,
        [
            SectionKind::Symbols,
            SectionKind::Imports,
            SectionKind::ImportedBy,
            SectionKind::Dependencies,
            SectionKind::ChangesWith,
        ]
    );
    assert!(text.contains("Symbols (1)"), "{text}");
    assert!(text.contains("Imported by"), "{text}");
    assert!(text.contains("none"), "{text}");
    // exactly three columns, however deep
    assert_eq!(drawn.columns.len(), 3);
}

#[test]
fn the_breadcrumbs_keep_whole_names_however_deep() {
    let mut graph = Graph::new("demo");
    let deep = "a_long_folder_name/second_level/third/fourth/fifth/sixth/seventh";
    graph.file(&format!("{deep}/leaf.rs"), 10);
    let drawn = draw(&graph, deep, 200, 40);
    let crumbs = drawn.column(Role::Crumbs).unwrap();
    assert_eq!(crumbs.sections[0].items.len(), 8);
    let text = drawn.sheet.to_text();
    assert!(text.contains("■ a_long_folder_name/"), "{text}");
    assert!(text.contains("■ seventh/"), "{text}");
    // on a short screen: the root, then the nearest
    let short = draw(&graph, deep, 200, 5);
    let text = short.sheet.to_text();
    assert!(text.contains("■ demo"), "{text}");
    assert!(text.contains("..."), "{text}");
    assert!(text.contains("■ seventh/"), "{text}");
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
    // the cursor on check, in the file's symbols: the right column is its calls
    let mut view = IndexView::new(a, 200, 40);
    view.cursor = Some((0, check));
    let drawn = index(&graph, &facts, &view);
    let right = drawn.column(Role::Right).unwrap();
    assert_eq!(right.sections[0].kind, SectionKind::Callers);
    assert_eq!(names(&graph, &right.sections[0].items), ["serve", "run"]);
    assert_eq!(names(&graph, &right.sections[1].items), ["hash"]);
    // into check: the middle column is its callers and callees, each numbered from 1
    let mut view = IndexView::new(check, 200, 40);
    view.cursor = Some((1, hash));
    let drawn = index(&graph, &facts, &view);
    let middle = drawn.middle().unwrap();
    assert_eq!(middle.marked_item(), Some((1, hash)));
    assert_eq!(middle.number(1, 0), "1");
    let text = drawn.sheet.to_text();
    assert!(text.contains("Callers (2)"), "{text}");
    assert!(text.contains("Callees (1)"), "{text}");
    // a relation's entry says where it lives
    assert!(text.contains(".../src/main.rs"), "{text}");
}

#[test]
fn the_minimap_takes_the_rest_when_it_is_enough() {
    let graph = files(4);
    let facts = Facts::new(&graph);
    let src = graph.find("src").unwrap();
    let mut view = IndexView::new(src, 200, 40);
    view.minimap = true;
    let wide = index(&graph, &facts, &view);
    let room = wide.minimap.expect("room for the minimap");
    assert!(room.w as usize >= MINIMAP_MIN);
    assert_eq!(room.right() as usize, 200);
    // the separator just before it
    let separator = wide.sheet.get(room.x as usize - 1, 0);
    assert_eq!((separator.ch, separator.paint), ('│', Paint::Separator));
    // too narrow: no minimap
    view.width = 90;
    assert!(index(&graph, &facts, &view).minimap.is_none());
    // not wanted: none
    view.width = 200;
    view.minimap = false;
    assert!(index(&graph, &facts, &view).minimap.is_none());
}

#[test]
fn the_middle_column_flows_into_sub_columns_and_numbers_go_on() {
    let graph = files(80);
    let drawn = draw(&graph, "src", 200, 30);
    let column = drawn.middle().unwrap();
    assert!(column.sub_columns >= 3, "{}", column.sub_columns);
    assert_eq!(column.shown, 0..80, "all shown, no scrolling");
    let text = drawn.sheet.to_text();
    assert!(text.contains("01 ■ f000.rs"), "{text}");
    assert!(text.contains("80 ■ f079.rs"), "{text}");
    assert!(!text.contains(" more"), "{text}");
}

#[test]
fn a_column_without_room_scrolls_with_arrows_and_its_position() {
    let graph = files(250);
    let facts = Facts::new(&graph);
    let src = graph.find("src").unwrap();
    // one sub-column of blocks
    let mut view = IndexView::new(src, 70, 24);
    let items = order(&graph, &facts, src);
    view.cursor = Some((0, items[120]));
    let drawn = index(&graph, &facts, &view);
    let column = drawn.middle().unwrap();
    assert_eq!(column.tier, Tier::Block);
    assert!(column.shown.contains(&120));
    let text = drawn.sheet.to_text();
    assert!(
        text.contains(&format!("^ {} more", column.shown.start)),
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
    assert_eq!(keep_visible(0, Some(5), 10, 1, 100), 0);
    assert_eq!(keep_visible(0, Some(10), 10, 1, 100), 1);
    assert_eq!(keep_visible(50, Some(10), 10, 1, 100), 10);
    assert_eq!(keep_visible(95, Some(99), 10, 1, 100), 90);
    assert_eq!(keep_visible(0, Some(30), 30, 10, 100), 10);
    assert_eq!(keep_visible(0, None, 30, 10, 20), 0);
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
fn full_and_compact_cards_carry_their_number_and_name_on_their_border() {
    let graph = files(4);
    let text = draw(&graph, "src", 120, 40).sheet.to_text();
    assert!(text.contains("┌ 1 f000.rs ─"), "{text}");
    assert!(text.contains("├ 2 f001.rs ─"), "{text}");
    assert!(text.contains("│ 40 loc"), "{text}");
    let graph = files(12);
    let text = draw(&graph, "src", 120, 40).sheet.to_text();
    assert!(text.contains("┌ 01 f000.rs ─"), "{text}");
}

#[test]
fn a_reference_keeps_whole_segments_and_its_label_in_a_narrow_card() {
    let place = ".../server/http/api.rs";
    let label = "2 times";
    assert_eq!(
        joined_cut(place, label, 40),
        ".../server/http/api.rs, 2 times"
    );
    assert_eq!(joined_cut(place, label, 26), ".../http/api.rs, 2 times");
    assert_eq!(joined_cut(place, label, 19), ".../api.rs, 2 times");
    // no room for `.../`: the name alone, never `.../api.~`
    assert_eq!(joined_cut(place, label, 18), "api.rs, 2 times");
    // from the name alone and the label up, a name is never cut
    for room in 15..40 {
        let text = joined_cut(place, label, room);
        assert!(text.chars().count() <= room, "{text}");
        assert!(!text.contains("api.~"), "{text}");
        assert!(text.ends_with(label), "{room}: {text}");
    }
}

#[test]
fn an_entry_a_package_offers_has_its_signature_and_its_documentation_on_the_card() {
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
    let text = |height| {
        let view = IndexView::new(tokio, 100, height);
        index(&graph, &facts, &view).sheet.to_text()
    };
    let full = text(30);
    assert!(full.contains("Available (1)"), "{full}");
    for line in ["1 spawn()", "used", "fn spawn(F)", "Spawns a task."] {
        assert!(full.contains(line), "{line}:\n{full}");
    }
    let block = text(6);
    assert!(block.contains("spawn() - used, fn spawn(F)"), "{block}");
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
    assert_eq!(column.number(0, 3), "4");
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
