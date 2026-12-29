//! Codex, the Atlas: nothing of it is made before `e`, and what is made then is kept as long as
//! Codex is open; `e` goes there from every page, and back to the same page and row.

use std::time::Duration;

use vortex_codex_layout::sections::{LifePart, SectionKind};
use vortex_core::Position;
use vortex_term::application::Application;
use vortex_term::codex::{session, Codex};

use super::codex_facts::Fixture;
use super::codex_list::{middle_has, until};
use super::codex_streaming::{codex_of, place_of};
use super::git_log::screen_rows;
use super::{codex_available, codex_beside, codex_does, codex_lives};

const STORE: &str = "\
pub struct Store {
    pub name: String,
}

pub fn open(name: &str) -> Store {
    check(name);
    Store { name: name.to_string() }
}

fn check(name: &str) {
    println!(\"[store] has no place for {name}\");
}
";
const MAIN: &str = "mod store;\n\nfn main() {\n    store::open(\"a\");\n}\n";

async fn fixture() -> Fixture {
    let files = [
        ("src/main.rs", MAIN),
        ("src/store.rs", STORE),
        ("docs/notes.md", "# Notes\n"),
    ];
    let mut fixture = Fixture::start(&files, None, "src/main.rs", Position::new(0, 0)).await;
    open(&mut fixture, "").await;
    fixture
}

async fn open(fixture: &mut Fixture, path: &str) {
    let command = format!(":codex {}/{path}<ret>", fixture.root.display());
    fixture.keys(&command).await;
    until(fixture, "the Index", |app| {
        place_of(app).is_some_and(|(focus, _)| focus == path)
            && codex_of(app).is_some_and(|codex| codex.index().is_some())
    })
    .await;
}

fn screen(app: &Application) -> String {
    screen_rows(app).join("\n")
}

fn atlas<R>(app: &Application, of: impl FnOnce(&session::atlas::Atlas) -> R) -> R {
    session::with(&app.editor, |session| of(&session.atlas)).expect("Codex was opened")
}

/// How many times the layout was made.
fn laid_out(fixture: &Fixture) -> usize {
    atlas(&fixture.harness.app, |atlas| atlas.laid_out())
}

fn is_drawn(app: &Application) -> bool {
    codex_of(app).and_then(Codex::drawing).is_some()
}

/// The text of the cards that are drawn.
fn cards(app: &Application) -> String {
    let drawing = codex_of(app).and_then(Codex::drawing);
    let cards = &drawing.expect("the Atlas").placement.cards;
    let cards: Vec<String> = cards.iter().map(|card| card.lines.join("|")).collect();
    cards.join("\n")
}

/// Until nothing arrives any more.
async fn settled(fixture: &mut Fixture) {
    until(fixture, "everything read", |app| {
        let done = session::with(&app.editor, |session| {
            let known = session.names_read().is_none() && session.maps_behind() == 0;
            known && !session.is_pending(|_| true)
        });
        done == Some(true)
    })
    .await;
    // (what is read in the background may be drawn a frame after it came)
    for _ in 0..2 {
        fixture.harness.pump_for(Duration::from_millis(100)).await;
        vortex_event::request_redraw();
    }
    fixture.harness.pump_for(Duration::from_millis(100)).await;
}

/// Until the screen is `page` again. The Atlas asks for the calls of what it shows: a function that
/// the server has no answer for is marked as such from then on.
async fn same_page(fixture: &mut Fixture, page: &str) {
    let what = format!("the page that was left:\n{page}\n");
    let unmarked = |page: &str| page.replace("() ? ", "()   ");
    until(fixture, &what, |app| {
        unmarked(&screen(app)) == unmarked(page)
    })
    .await;
}

/// `e` opens the Atlas at `focus` and `cursor`, `e` again gives the same screen back.
async fn there_and_back(fixture: &mut Fixture, focus: &str, cursor: &str) {
    settled(fixture).await;
    let (page, place) = (screen(&fixture.harness.app), place_of(&fixture.harness.app));
    fixture.keys("e").await;
    until(fixture, "the Atlas", is_drawn).await;
    let at = place_of(&fixture.harness.app).unwrap();
    assert_eq!((at.0.as_str(), at.1.as_str()), (focus, cursor), "{page}");
    // the cursor's card is there to be seen
    let codex = codex_of(&fixture.harness.app).unwrap();
    assert!(
        codex.atlas_cursor().is_some(),
        "{}",
        cards(&fixture.harness.app)
    );
    fixture.keys("e").await;
    same_page(fixture, &page).await;
    assert_eq!(place_of(&fixture.harness.app), place);
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_made_before_e_and_then_once() {
    let mut fixture = fixture().await;
    // the Index, a type, a function, the search
    for (path, name) in [("src/store.rs", "Store"), ("src/store.rs", "open")] {
        open(&mut fixture, path).await;
        settled(&mut fixture).await;
        fixture.keys(&format!("s{name}")).await;
        until(&mut fixture, "found", |app| {
            screen_rows(app)[1].contains(name)
        })
        .await;
        fixture.keys("<ret>").await;
        until(&mut fixture, "at it", |app| {
            place_of(app).is_some_and(|(_, cursor)| cursor.ends_with(name))
        })
        .await;
        fixture.keys("l").await;
        until(&mut fixture, "its page", |app| {
            place_of(app).is_some_and(|(focus, _)| focus.ends_with(name))
        })
        .await;
        settled(&mut fixture).await;
        fixture.keys("jkh").await;
    }
    open(&mut fixture, "src/main.rs").await;
    settled(&mut fixture).await;
    open(&mut fixture, "").await;
    fixture.keys("jk").await;
    settled(&mut fixture).await;
    assert_eq!(laid_out(&fixture), 0);
    assert!(!atlas(&fixture.harness.app, |atlas| atlas.keeps_any()));

    fixture.keys("e").await;
    until(&mut fixture, "the Atlas", is_drawn).await;
    settled(&mut fixture).await;
    assert_eq!(laid_out(&fixture), 1);
    fixture.keys("e").await;
    settled(&mut fixture).await;
    fixture.keys("e").await;
    // (nothing arrived meanwhile: it is there with the key)
    assert!(is_drawn(&fixture.harness.app));
    settled(&mut fixture).await;
    assert_eq!(laid_out(&fixture), 1);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn out_of_sight_nothing_is_made_and_with_codex_it_goes() {
    let mut fixture = fixture().await;
    settled(&mut fixture).await;
    fixture.keys("e").await;
    until(&mut fixture, "the Atlas", is_drawn).await;
    settled(&mut fixture).await;
    fixture.keys("e").await;
    settled(&mut fixture).await;
    let before = laid_out(&fixture);
    // a file more, and one that is much longer
    let long = format!("{STORE}{}", "// more\n".repeat(400));
    std::fs::write(fixture.root.join("src/store.rs"), long).unwrap();
    std::fs::write(fixture.root.join("docs/more.md"), "# More\n").unwrap();
    session::disk_changed(&fixture.harness.app.editor);
    until(&mut fixture, "the change", |app| {
        let found = session::with(&app.editor, |session| {
            let map = session.map.as_ref()?;
            map.graph.find("docs/more.md")
        });
        found.flatten().is_some()
    })
    .await;
    settled(&mut fixture).await;
    assert_eq!(laid_out(&fixture), before);
    // brought up to date when it is opened again
    fixture.keys("e").await;
    until(&mut fixture, "the new file on the Atlas", |app| {
        let has_it = |drawn: &std::sync::Arc<session::atlas::Drawn>| {
            let more = drawn.map.graph.find("docs/more.md");
            more.is_some_and(|more| drawn.layout().contains(more))
        };
        is_drawn(app) && atlas(app, |atlas| atlas.drawn().is_some_and(has_it))
    })
    .await;
    assert!(laid_out(&fixture) > before);
    // out of Codex, nothing is kept
    fixture.keys("V").await;
    assert!(!atlas(&fixture.harness.app, |atlas| atlas.keeps_any()));
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn e_and_esc_leave_before_there_is_anything_to_see() {
    // enough that no map of it is made between two keys
    let paths = (0..4000).map(|at| format!("src/part{}/file{at}.txt", at / 50));
    let paths: Vec<String> = paths.collect();
    let files: Vec<(&str, &str)> = paths.iter().map(|path| (path.as_str(), "text\n")).collect();
    let mut fixture = Fixture::start(&files, None, &paths[0], Position::new(0, 0)).await;
    open(&mut fixture, "").await;
    settled(&mut fixture).await;
    let page = screen(&fixture.harness.app);
    for out in ["e", "<esc>"] {
        fixture.keys(&format!("e{out}")).await;
        assert!(codex_of(&fixture.harness.app).is_some_and(|codex| !codex.expanded()));
        same_page(&mut fixture, &page).await;
        settled(&mut fixture).await;
        // the work ended with it
        assert!(!atlas(&fixture.harness.app, |atlas| atlas.keeps_any()));
    }
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_names_its_public_functions_only() {
    let mut fixture = fixture().await;
    open(&mut fixture, "src/store.rs").await;
    settled(&mut fixture).await;
    fixture.keys("e").await;
    until(&mut fixture, "the public functions", |app| {
        is_drawn(app) && cards(app).contains("|fn open")
    })
    .await;
    assert!(!cards(&fixture.harness.app).contains("fn check"));
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn e_from_the_repository_a_file_and_what_a_search_finds() {
    let mut fixture = fixture().await;
    there_and_back(&mut fixture, "", "src").await;
    open(&mut fixture, "src/store.rs").await;
    let first = place_of(&fixture.harness.app).unwrap().1;
    there_and_back(&mut fixture, "src/store.rs", &first).await;
    // a message: the function that writes it, its line marked beside
    fixture.keys("s[store] has no place for apples").await;
    until(&mut fixture, "the line", |app| screen(app).contains("▌")).await;
    fixture.keys("<ret>").await;
    until(&mut fixture, "at it", |app| {
        place_of(app).is_some_and(|(_, cursor)| cursor == "src/store.rs > check")
    })
    .await;
    there_and_back(&mut fixture, "src/store.rs", "src/store.rs > check").await;
    // where one goes on the Atlas is where the Index is then
    fixture.keys("e").await;
    until(&mut fixture, "the Atlas", is_drawn).await;
    fixture.keys("<esc><esc>").await;
    assert_eq!(
        place_of(&fixture.harness.app).unwrap(),
        (String::new(), "src".to_string())
    );
    fixture.keys("e").await;
    until(&mut fixture, "the Index there", |app| {
        codex_of(app).is_some_and(|codex| !codex.expanded())
            && place_of(app) == Some((String::new(), "src".to_string()))
    })
    .await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn e_from_the_steps_of_a_function() {
    let mut fixture = codex_does::fixture(Some(&codex_does::script)).await;
    codex_does::serve(&mut fixture).await;
    let serve = "src/lib.rs > serve";
    fixture.keys("gg").await;
    there_and_back(&mut fixture, serve, serve).await;
    // on the call, opened where it stands: the function that it calls
    for _ in 0..12 {
        if screen(&fixture.harness.app).contains("▌     let pool = open_pool(limit);") {
            break;
        }
        fixture.keys("j").await;
    }
    fixture.keys("l").await;
    until(&mut fixture, "what it does", |app| {
        screen(app).contains("Pool::with(limit)")
    })
    .await;
    let open = "src/pool.rs > open";
    there_and_back(&mut fixture, open, open).await;
    // a page reached with `d`, and still the way back
    fixture.keys("d").await;
    until(&mut fixture, "the page of `open`", |app| {
        place_of(app).unwrap().0 == open
    })
    .await;
    let on = place_of(&fixture.harness.app).unwrap().1;
    there_and_back(&mut fixture, &on, &on).await;
    fixture.keys("<esc>").await;
    assert_eq!(place_of(&fixture.harness.app).unwrap().0, serve);
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn e_from_the_life_of_a_type_and_of_a_field() {
    let mut fixture = codex_lives::fixture(None).await;
    codex_lives::open_page(&mut fixture).await;
    let transport = "src/transport.rs > Transport";
    fixture.keys("gg").await;
    there_and_back(&mut fixture, transport, transport).await;
    // a field of it, unfolded: a type has the card of its fields
    fixture.keys("l").await;
    until(&mut fixture, "the fields", |app| {
        codex_lives::has(app, LifePart::Has, 5)
    })
    .await;
    fixture.keys("jj").await;
    there_and_back(&mut fixture, transport, transport).await;
    fixture.keys("jjl").await;
    until(&mut fixture, "the life of the field", |app| {
        place_of(app).is_some_and(|(focus, _)| focus.ends_with("> limit"))
            && screen(app).contains("self.limit = to;")
    })
    .await;
    // on a place that no symbol known holds: the file it is in
    there_and_back(&mut fixture, "src/transport.rs", "src/transport.rs").await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn e_from_pages_reached_with_u() {
    // the callers of a function: the one that the cursor is on
    let mut fixture = codex_beside::fixture(|script| script).await;
    open(&mut fixture, "src/util.rs").await;
    until(&mut fixture, "on target", |app| {
        place_of(app).is_some_and(|(_, cursor)| cursor == "src/util.rs > target")
    })
    .await;
    let from = place_of(&fixture.harness.app);
    fixture.keys("u").await;
    until(&mut fixture, "the three callers", |app| {
        middle_has(app, SectionKind::Callers, 3)
    })
    .await;
    let (focus, caller) = place_of(&fixture.harness.app).unwrap();
    assert_eq!(focus, "src/util.rs > target");
    there_and_back(&mut fixture, &caller, &caller).await;
    // and still the way back
    fixture.keys("h").await;
    assert_eq!(place_of(&fixture.harness.app), from);
    fixture.finish().await;

    // the first that keeps a type: its file, whose symbols nobody asked for yet
    let mut fixture = codex_lives::fixture(None).await;
    codex_lives::open_page(&mut fixture).await;
    fixture.keys("ggu").await;
    until(&mut fixture, "on its first keeper", |app| {
        screen(app).contains("src/check.rs:4  Checker.checks")
    })
    .await;
    there_and_back(&mut fixture, "src/check.rs", "src/check.rs").await;
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn e_from_a_package_and_from_what_it_offers() {
    let package = codex_available::package();
    let mut fixture = codex_available::offered(&package).await;
    settled(&mut fixture).await;
    // on what it offers, which is only listed: the package
    let there = place_of(&fixture.harness.app).unwrap().1;
    assert!(there.starts_with("serde_like"), "{there}");
    there_and_back(&mut fixture, "serde_like", "serde_like").await;
    fixture.finish().await;
}
