//! Tests of the Folio.

use crate::graph::EdgeKind;
use crate::layout::Rect;
use crate::navigate::Direction;

use super::*;

/// A small repository: a login flow, a session store, a trait with two implementations.
fn graph() -> Graph {
    Graph::parse(
        "repo\tdemo
file\tsrc/auth/login.rs\t120
member\tsrc/auth/login.rs > handle\t30\tf\tfn handle(req: Request) -> Response
member\tsrc/auth/login.rs > authenticate\t42\tf\tfn authenticate(user: &User) -> bool
member\tsrc/auth/login.rs > verify\t12\tf\tfn verify(hash: &str) -> bool
file\tsrc/auth/session.rs\t80
type\tsrc/auth/session.rs > Session\t40\t\tstruct Session
member\tsrc/auth/session.rs > Session > open\t20\tf\tfn open() -> Session
member\tsrc/auth/session.rs > Session > user\t3\t\tuser: User
file\tsrc/model.rs\t50
type\tsrc/model.rs > User\t20\t\tstruct User
type\tsrc/model.rs > Auth\t10\ti\ttrait Auth
type\tsrc/model.rs > Password\t20\t\tstruct Password
type\tsrc/model.rs > Token\t20\t\tstruct Token
file\tsrc/main.rs\t40
member\tsrc/main.rs > main\t10\tf\tfn main()
edge\tcalls\tsrc/main.rs > main\tsrc/auth/login.rs > handle\t1
edge\tcalls\tsrc/auth/login.rs > handle\tsrc/auth/login.rs > authenticate\t2
edge\tcalls\tsrc/auth/login.rs > authenticate\tsrc/auth/login.rs > verify\t1
edge\tcalls\tsrc/auth/login.rs > authenticate\tsrc/auth/session.rs > Session > open\t1
edge\timports\tsrc/main.rs\tsrc/auth/login.rs\t1
edge\timports\tsrc/auth/login.rs\tsrc/auth/session.rs\t1
edge\timports\tsrc/auth/login.rs\tsrc/model.rs > User\t1
edge\treferences\tsrc/auth/login.rs > authenticate\tsrc/model.rs > User\t1\t@12
edge\treferences\tsrc/auth/session.rs > Session > open\tsrc/model.rs > User\t1\t@40
edge\ttype-definition\tsrc/auth/session.rs > Session\tsrc/model.rs > User\t1
edge\timplements\tsrc/model.rs > Password\tsrc/model.rs > Auth\t1
edge\timplements\tsrc/model.rs > Token\tsrc/model.rs > Auth\t1
",
    )
    .unwrap()
}

fn folio(graph: &Graph, paths: &[&str]) -> Folio {
    let mut folio = Folio::new();
    for path in paths {
        assert!(folio.add(graph, graph.find(path).unwrap()), "{path}");
    }
    folio
}

fn links(folio: &Folio) -> Vec<String> {
    folio
        .links
        .iter()
        .map(|link| format!("{} {} {}", link.from, link.kind.forward(), link.to))
        .collect()
}

fn column(folio: &Folio, path: &str) -> i32 {
    folio.items[folio.position(path).unwrap()]
        .slot
        .unwrap()
        .column
}

#[test]
fn only_the_relations_among_the_items_are_found() {
    let graph = graph();
    let folio = folio(
        &graph,
        &[
            "src/auth/login.rs > handle",
            "src/auth/login.rs > authenticate",
        ],
    );
    // authenticate calls verify and open too: neither is on the Folio
    assert_eq!(
        links(&folio),
        vec!["src/auth/login.rs > handle calls src/auth/login.rs > authenticate"]
    );
}

#[test]
fn each_kind_of_relation_is_found() {
    let graph = graph();
    let folio = folio(
        &graph,
        &[
            "src/main.rs",
            "src/auth/login.rs",
            "src/auth/session.rs > Session",
            "src/model.rs > User",
            "src/model.rs > Auth",
            "src/model.rs > Password",
        ],
    );
    let found = links(&folio);
    for want in [
        "src/main.rs imports src/auth/login.rs",
        // a file importing a symbol uses it
        "src/auth/login.rs uses src/model.rs > User",
        // a field's type
        "src/auth/session.rs > Session of type src/model.rs > User",
        "src/model.rs > Password implements src/model.rs > Auth",
    ] {
        assert!(found.contains(&want.to_string()), "{want} in {found:?}");
    }
    // Token is not on the Folio: nothing to it
    assert!(!found.iter().any(|link| link.contains("Token")));
}

#[test]
fn a_reference_inside_a_function_is_the_functions() {
    let graph = graph();
    // open's reference to User falls inside Session (open is in it): Session uses User,
    // but the type definition says more
    let folio_with_open = folio(
        &graph,
        &[
            "src/auth/session.rs > Session > open",
            "src/model.rs > User",
        ],
    );
    assert_eq!(
        links(&folio_with_open),
        vec!["src/auth/session.rs > Session > open uses src/model.rs > User"]
    );
    // with the file only, the file uses it
    let with_file = folio(&graph, &["src/auth/session.rs", "src/model.rs > User"]);
    assert_eq!(
        links(&with_file),
        vec!["src/auth/session.rs of type src/model.rs > User"]
    );
}

#[test]
fn layout_goes_by_the_direction_of_the_relations() {
    let graph = graph();
    let folio = folio(
        &graph,
        &[
            "src/auth/login.rs > authenticate",
            "src/auth/login.rs > handle",
            "src/main.rs > main",
            "src/auth/login.rs > verify",
        ],
    );
    let (main, handle, auth, verify) = (
        column(&folio, "src/main.rs > main"),
        column(&folio, "src/auth/login.rs > handle"),
        column(&folio, "src/auth/login.rs > authenticate"),
        column(&folio, "src/auth/login.rs > verify"),
    );
    assert!(main < handle && handle < auth && auth < verify);
    // implementations left of what they implement, next to it
    let traits = folio_of_trait(&graph);
    let auth = column(&traits, "src/model.rs > Auth");
    assert_eq!(column(&traits, "src/model.rs > Password"), auth - 1);
    assert_eq!(column(&traits, "src/model.rs > Token"), auth - 1);
}

fn folio_of_trait(graph: &Graph) -> Folio {
    folio(
        graph,
        &[
            "src/model.rs > Auth",
            "src/model.rs > Password",
            "src/model.rs > Token",
        ],
    )
}

#[test]
fn adding_a_card_moves_the_fewest() {
    let graph = graph();
    let mut folio = folio(
        &graph,
        &[
            "src/auth/login.rs > handle",
            "src/auth/login.rs > authenticate",
            "src/auth/login.rs > verify",
        ],
    );
    let before: Vec<Option<Slot>> = folio.items.iter().map(|item| item.slot).collect();
    // open is called by authenticate: right of it, the others stay
    folio.add(
        &graph,
        graph.find("src/auth/session.rs > Session > open").unwrap(),
    );
    let after: Vec<Option<Slot>> = folio.items.iter().map(|item| item.slot).collect();
    assert_eq!(&after[..3], &before[..]);
    assert_eq!(
        column(&folio, "src/auth/session.rs > Session > open"),
        column(&folio, "src/auth/login.rs > authenticate") + 1
    );
    // a caller of the first column: everything moves right together, nothing else
    folio.add(&graph, graph.find("src/main.rs > main").unwrap());
    let shifted: Vec<Option<Slot>> = folio.items.iter().map(|item| item.slot).collect();
    for (old, new) in after.iter().zip(&shifted) {
        let (old, new) = (old.unwrap(), new.unwrap());
        assert_eq!((old.column + 1, old.row), (new.column, new.row));
    }
    assert_eq!(column(&folio, "src/main.rs > main"), 0);
}

#[test]
fn new_cards_take_their_rows_heaviest_first() {
    let mut graph = Graph::parse(
        "repo\tdemo\nfile\ta.rs\t90\nmember\ta.rs > small\t5\tf\n\
         member\ta.rs > big\t60\tf\nmember\ta.rs > hub\t5\tf\n\
         member\ta.rs > user\t5\tf\nmember\ta.rs > other\t5\tf\n",
    )
    .unwrap();
    let find = |graph: &Graph, path: &str| graph.find(path).unwrap();
    // no relations: the bigger takes the first row, though it came second
    let mut folio = Folio::new();
    folio.add_all(
        &graph,
        &[find(&graph, "a.rs > small"), find(&graph, "a.rs > big")],
    );
    let row =
        |folio: &Folio, path: &str| folio.items[folio.position(path).unwrap()].slot.unwrap().row;
    assert!(row(&folio, "a.rs > big") < row(&folio, "a.rs > small"));
    // the one with more relations on the Folio before the one with more lines
    let (hub, user, other) = (
        find(&graph, "a.rs > hub"),
        find(&graph, "a.rs > user"),
        find(&graph, "a.rs > other"),
    );
    graph.edge(user, hub, EdgeKind::Calls, 1, false);
    graph.edge(other, hub, EdgeKind::Calls, 1, false);
    let mut folio = Folio::new();
    folio.add_all(&graph, &[user, other]);
    folio.add_all(&graph, &[find(&graph, "a.rs > big"), hub]);
    assert_eq!(
        column(&folio, "a.rs > hub"),
        column(&folio, "a.rs > user") + 1
    );
    assert!(row(&folio, "a.rs > hub") <= row(&folio, "a.rs > big"));
}

#[test]
fn a_relation_found_later_pushes_its_target_right() {
    let mut graph = Graph::parse(
        "repo\tdemo\nfile\ta.rs\t10\nmember\ta.rs > f\t5\tf\nmember\ta.rs > g\t5\tf\n",
    )
    .unwrap();
    let mut folio = folio(&graph, &["a.rs > f", "a.rs > g"]);
    let f = folio.items[0].slot.unwrap();
    let g = folio.items[1].slot.unwrap();
    // no relation yet: g in the column with the fewest cards (a new one is not made)
    assert_eq!(f.column, g.column);
    let (a, b) = (
        graph.find("a.rs > f").unwrap(),
        graph.find("a.rs > g").unwrap(),
    );
    graph.edge(a, b, EdgeKind::Calls, 1, false);
    assert!(folio.refresh(&graph));
    assert_eq!(folio.items[0].slot, Some(f));
    assert_eq!(folio.items[1].slot.unwrap().column, f.column + 1);
}

#[test]
fn removing_and_clearing() {
    let graph = graph();
    let mut folio = folio_of_trait(&graph);
    let token = folio.items[2].slot;
    assert!(folio.remove("src/model.rs > Password"));
    assert_eq!(folio.items.len(), 2);
    assert_eq!(folio.items[1].slot, token);
    assert!(!folio
        .links
        .iter()
        .any(|link| link.from.contains("Password")));
    folio.clear();
    assert!(folio.is_empty() && folio.links.is_empty());
}

#[test]
fn folders_are_not_items() {
    let graph = graph();
    let mut folio = Folio::new();
    assert!(!folio.add(&graph, graph.find("src/auth").unwrap()));
    assert!(folio.is_empty());
}

fn drawn(folio: &Folio, tier: Tier) -> Page {
    draw(folio, tier)
}

#[test]
fn lines_are_orthogonal_with_arrows_and_cards_never_overlap() {
    let graph = graph();
    let folio = folio(
        &graph,
        &[
            "src/main.rs > main",
            "src/auth/login.rs > handle",
            "src/auth/login.rs > authenticate",
            "src/auth/login.rs > verify",
            "src/auth/session.rs > Session > open",
            "src/model.rs > User",
        ],
    );
    for tier in [Tier::Full, Tier::Compact] {
        let page = drawn(&folio, tier);
        let text = page.sheet.to_text();
        for diagonal in ['╱', '╲', '/', '\\'] {
            let lines_only: String = (0..page.sheet.height)
                .flat_map(|y| (0..page.sheet.width).map(move |x| (x, y)))
                .map(|(x, y)| page.sheet.get(x, y))
                .filter(|mark| matches!(mark.ink, Ink::Line(..) | Ink::Arrow(..)))
                .map(|mark| mark.ch)
                .collect();
            assert!(!lines_only.contains(diagonal), "{diagonal} in\n{text}");
        }
        let arrows = (0..page.sheet.height)
            .flat_map(|y| (0..page.sheet.width).map(move |x| (x, y)))
            .filter(|&(x, y)| matches!(page.sheet.get(x, y).ink, Ink::Arrow(..)))
            .count();
        assert!(arrows >= 4, "arrows in\n{text}");
        let rects: Vec<Rect> = page.cards.iter().flatten().copied().collect();
        for (at, a) in rects.iter().enumerate() {
            for b in &rects[at + 1..] {
                assert!(!a.intersects(b), "{a:?} {b:?}");
            }
        }
        // every line cell is outside every card
        for y in 0..page.sheet.height {
            for x in 0..page.sheet.width {
                if matches!(page.sheet.get(x, y).ink, Ink::Line(..) | Ink::Arrow(..)) {
                    assert!(!rects.iter().any(|r| r.contains(x as i32, y as i32)));
                }
            }
        }
    }
}

#[test]
fn an_arrow_points_into_the_card_it_ends_at() {
    let graph = graph();
    let folio = folio(
        &graph,
        &[
            "src/auth/login.rs > handle",
            "src/auth/login.rs > authenticate",
        ],
    );
    let page = drawn(&folio, Tier::Compact);
    let target = page.cards[1].unwrap();
    let (x, y) = (0..page.sheet.height)
        .flat_map(|y| (0..page.sheet.width).map(move |x| (x, y)))
        .find(|&(x, y)| matches!(page.sheet.get(x, y).ink, Ink::Arrow(..)))
        .unwrap();
    let mark = page.sheet.get(x, y);
    let (dx, dy) = match mark.ch {
        '>' => (1, 0),
        '<' => (-1, 0),
        '^' => (0, -1),
        _ => (0, 1),
    };
    assert!(
        target.contains(x as i32 + dx, y as i32 + dy),
        "{}",
        page.sheet.to_text()
    );
    assert_eq!(page.legend, vec![RelationKind::Calls]);
    assert_eq!(legend(&page), "── calls");
}

#[test]
fn imports_and_calls_have_their_own_line_styles() {
    let graph = graph();
    let folio = folio(&graph, &["src/main.rs", "src/auth/login.rs"]);
    let page = drawn(&folio, Tier::Compact);
    assert_eq!(page.legend, vec![RelationKind::Imports]);
    assert_eq!(legend(&page), "╌╌ imports");
    let lines: String = (0..page.sheet.height)
        .flat_map(|y| (0..page.sheet.width).map(move |x| (x, y)))
        .filter(|&(x, y)| matches!(page.sheet.get(x, y).ink, Ink::Line(..)))
        .map(|(x, y)| page.sheet.get(x, y).ch)
        .collect();
    assert!(!lines.is_empty(), "{}", page.sheet.to_text());
    // dashed on its straight runs, never the calls' solid line
    assert!(
        lines.chars().all(|ch| !matches!(ch, '─' | '│')),
        "{}",
        page.sheet.to_text()
    );
    assert_ne!(RelationKind::Imports.sample(), RelationKind::Calls.sample());
}

#[test]
fn the_view_follows_the_cursor_with_markers() {
    let graph = graph();
    let folio = folio(
        &graph,
        &[
            "src/main.rs > main",
            "src/auth/login.rs > handle",
            "src/auth/login.rs > authenticate",
            "src/auth/login.rs > verify",
        ],
    );
    let page = drawn(&folio, Tier::Compact);
    let last = folio.position("src/auth/login.rs > verify").unwrap();
    let shown = view(
        &page,
        &FolioView {
            width: 40,
            height: 10,
            cursor: Some(last),
            scroll: (0, 0),
        },
    );
    let rect = shown.cards[last].unwrap();
    assert!(rect.x >= 0 && rect.right() <= 40, "{rect:?}");
    assert!(
        shown.sheet.to_text().contains("< "),
        "{}",
        shown.sheet.to_text()
    );
    // h goes back left
    assert_eq!(
        nearest(&page, last, Direction::Left),
        folio.position("src/auth/login.rs > authenticate")
    );
}

#[test]
fn the_info_line_says_the_relations_on_the_folio() {
    let graph = graph();
    let folio = folio(
        &graph,
        &[
            "src/auth/login.rs > handle",
            "src/auth/login.rs > authenticate",
            "src/auth/login.rs > verify",
        ],
    );
    let at = folio.position("src/auth/login.rs > authenticate").unwrap();
    assert_eq!(
        describe(&folio, at),
        "src/auth/login.rs > authenticate · function · 42 loc · calls 1, called by 1"
    );
    // a field's line points to its type: the type is the field's type
    let typed = self::folio(
        &graph,
        &["src/auth/session.rs > Session", "src/model.rs > User"],
    );
    let user = typed.position("src/model.rs > User").unwrap();
    assert!(
        describe(&typed, user).ends_with("type of 1"),
        "{}",
        describe(&typed, user)
    );
    let session = typed.position("src/auth/session.rs > Session").unwrap();
    assert!(
        describe(&typed, session).ends_with("of type 1"),
        "{}",
        describe(&typed, session)
    );
}
