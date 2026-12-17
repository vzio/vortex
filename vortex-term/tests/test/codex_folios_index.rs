//! Folio documents in Codex's Index (this fork, see FORK.md, "Folio documents"): the Folios
//! section at the repository's level, a document's outline and first diagram under the cursor,
//! `in 2 folios` on what they mention, the Bibliography's Folios section, `Enter` on each, and
//! the documents read again after a save.
//!
//! The documents are plain files under `.vortex/folios/` of the repository made by
//! `codex::repo` (no language server: what they mention is matched by path).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use vortex_codex_layout::index::{Index, Role};
use vortex_codex_layout::sections::{Section, SectionKind};
use vortex_term::codex::Codex;

use super::codex::{codex, open_at, place, repo};
use super::git_log::{screen_rows, Session};

const DEADLINE: Duration = Duration::from_secs(20);

const AUTH: &str = "# Auth flow

Login starts in src/main.rs:1-4 and ends in `src/lib.rs > close`.

src/lib.rs:1-4

```codex
codex 1
fn 0,0 src/main.rs > main
fn 1,0 src/lib.rs > init
rel calls src/main.rs > main -> src/lib.rs > init
```
";

const NOTES: &str = "# Notes

Only a sentence about src/lib.rs:5-8 here.
";

/// The repository of `codex::repo` with two Folio documents (and an export, which isn't one).
fn folio_repo() -> (tempfile::TempDir, PathBuf) {
    let (dir, root) = repo();
    let folios = root.join(".vortex/folios");
    std::fs::create_dir_all(&folios).unwrap();
    std::fs::write(folios.join("auth.md"), AUTH).unwrap();
    std::fs::write(folios.join("notes.md"), NOTES).unwrap();
    std::fs::write(folios.join("auth.export.md"), "# Exported\n").unwrap();
    (dir, root)
}

fn index(session: &Session) -> Option<&Index> {
    codex(session).and_then(Codex::index)
}

fn section<'a>(session: &'a Session, role: Role, kind: SectionKind) -> Option<&'a Section> {
    index(session)?
        .column(role)?
        .sections
        .iter()
        .find(|section| section.kind == kind)
}

/// The titles and lines of a section's documents.
fn texts(session: &Session, role: Role) -> Vec<(String, String)> {
    section(session, role, SectionKind::Folios)
        .map(|section| {
            section
                .texts
                .iter()
                .map(|text| (text.title.clone(), text.line.clone()))
                .collect()
        })
        .unwrap_or_default()
}

fn sheet(session: &Session) -> String {
    index(session)
        .map(|index| index.sheet.to_text())
        .unwrap_or_default()
}

async fn wait_until(session: &mut Session, what: &str, check: impl Fn(&Session) -> bool) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        session.run_for(Duration::from_millis(30)).await;
        if check(session) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for: {what}\nplace: {:?}\nrows:\n{}",
            place(session),
            screen_rows(&session.app).join("\n")
        );
    }
}

/// Codex open on `path` of the repository (`""` for its root).
async fn open(root: &Path, path: &str) -> Session {
    let mut session = open_at(root, "src/main.rs", 1);
    session
        .keys(&format!(":codex {}/{path}<ret>", root.display()))
        .await;
    wait_until(&mut session, "the Index is drawn", |session| {
        index(session).is_some()
    })
    .await;
    session
}

/// Moves the cursor down (`j`) until `check` holds.
async fn down_until(session: &mut Session, what: &str, check: impl Fn(&Session) -> bool) {
    for _ in 0..40 {
        if check(session) {
            return;
        }
        session.keys("j").await;
        session.run_for(Duration::from_millis(30)).await;
    }
    assert!(
        check(session),
        "never reached: {what}\n{}",
        screen_rows(&session.app).join("\n")
    );
}

/// Whether the cursor is on the document titled `title` in the middle column.
fn on_document(session: &Session, title: &str) -> bool {
    index(session)
        .and_then(Index::middle)
        .and_then(|column| column.text(column.marked?))
        .is_some_and(|(_, _, text)| text.title == title)
}

/// The editor's buffer in front and its cursor line (from 0).
fn editor_place(session: &Session) -> (String, usize) {
    let (view, doc) = vortex_view::current_ref!(session.app.editor);
    let text = doc.text().slice(..);
    let line = text.char_to_line(doc.selection(view.id).primary().cursor(text));
    let path = doc
        .path()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    (path, line)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_repository_lists_its_documents_after_its_folders_and_files() {
    let (_dir, root) = folio_repo();
    let mut session = open(&root, "").await;
    wait_until(&mut session, "the Folios section", |session| {
        texts(session, Role::Middle).len() == 2
    })
    .await;
    assert_eq!(
        texts(&session, Role::Middle),
        [
            ("Auth flow".to_string(), "1 diagram · 1 snippet".to_string()),
            ("Notes".to_string(), "text only".to_string()),
        ],
        "titles with counts, by name; the export isn't one"
    );
    let middle = index(&session).unwrap().middle().unwrap();
    let kinds: Vec<SectionKind> = middle.sections.iter().map(|s| s.kind).collect();
    assert_eq!(kinds, [SectionKind::Children, SectionKind::Folios]);
    assert!(
        sheet(&session).contains("Folios (2)"),
        "{}",
        sheet(&session)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_document_under_the_cursor_shows_its_outline_and_enter_opens_it() {
    let (_dir, root) = folio_repo();
    let mut session = open(&root, "").await;
    wait_until(&mut session, "the Folios section", |session| {
        texts(session, Role::Middle).len() == 2
    })
    .await;
    down_until(&mut session, "the cursor on Auth flow", |session| {
        on_document(session, "Auth flow")
    })
    .await;
    let outline: Vec<String> = section(&session, Role::Right, SectionKind::Outline)
        .expect("the outline in the right column")
        .texts
        .iter()
        .map(|text| text.title.clone())
        .collect();
    assert_eq!(
        outline,
        ["# Auth flow", "src/lib.rs:1-4", "diagram 1 · 2 items"]
    );
    // its first diagram in the minimap's room, and what it is in the info line
    let rows = screen_rows(&session.app).join("\n");
    assert!(
        rows.contains("main"),
        "the diagram's cards are drawn:\n{rows}"
    );
    assert!(
        rows.contains("Auth flow · .vortex/folios/auth.md · 1 diagram · 1 snippet"),
        "{rows}"
    );
    // `k` goes back to the items, `j` to the next document
    session.keys("j").await;
    session.run_for(Duration::from_millis(30)).await;
    assert!(on_document(&session, "Notes"));
    session.keys("<ret>").await;
    wait_until(&mut session, "the document opened", |session| {
        editor_place(session).0.ends_with(".vortex/folios/notes.md")
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_documents_mention_says_so_and_lists_them_in_its_bibliography() {
    let (_dir, root) = folio_repo();
    let mut session = open(&root, "src").await;
    // src/lib.rs is mentioned by both, src/main.rs by one
    wait_until(&mut session, "the marks", |session| {
        sheet(session).contains("in 2 folios") && sheet(session).contains("in 1 folio")
    })
    .await;
    down_until(&mut session, "the cursor on src/lib.rs", |session| {
        place(session).is_some_and(|(_, cursor)| cursor == "src/lib.rs")
    })
    .await;
    let rows = screen_rows(&session.app).join("\n");
    assert!(
        rows.contains("in 2 folios"),
        "the info line says so:\n{rows}"
    );
    // into the file: its Bibliography lists the documents, with the line of their first mention
    session.keys("l").await;
    wait_until(&mut session, "the file's Folios section", |session| {
        texts(session, Role::Middle).len() == 2
    })
    .await;
    assert_eq!(
        texts(&session, Role::Middle),
        [
            ("Auth flow".to_string(), "line 3".to_string()),
            ("Notes".to_string(), "line 3".to_string()),
        ]
    );
    down_until(&mut session, "the cursor on Notes", |session| {
        on_document(session, "Notes")
    })
    .await;
    session.keys("<ret>").await;
    wait_until(
        &mut session,
        "the document opened at its mention",
        |session| {
            let (path, line) = editor_place(session);
            path.ends_with(".vortex/folios/notes.md") && line == 2
        },
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_symbol_lists_the_documents_that_name_it() {
    let (_dir, root) = folio_repo();
    let mut session = open(&root, "src/lib.rs").await;
    down_until(&mut session, "the cursor on close", |session| {
        place(session).is_some_and(|(_, cursor)| cursor == "src/lib.rs > close")
    })
    .await;
    wait_until(&mut session, "close's Folios section", |session| {
        texts(session, Role::Right) == [("Auth flow".to_string(), "line 3".to_string())]
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_saved_document_is_read_again() {
    let (_dir, root) = folio_repo();
    let mut session = open_at(&root, ".vortex/folios/notes.md", 1);
    // a new title, saved, then Codex
    session.keys("%c# Renamed<ret><esc>:w<ret>").await;
    session.run_for(Duration::from_millis(100)).await;
    session
        .keys(&format!(":codex {}/<ret>", root.display()))
        .await;
    wait_until(&mut session, "the renamed document", |session| {
        texts(session, Role::Middle)
            .iter()
            .any(|(title, _)| title == "Renamed")
    })
    .await;
    // saved while Codex is open: read again
    let notes = root.join(".vortex/folios/notes.md");
    session.keys("<esc>").await;
    session.run_for(Duration::from_millis(60)).await;
    session
        .keys(&format!(
            ":o {}<ret>%c# Again<ret><esc>:w<ret>",
            notes.display()
        ))
        .await;
    session.run_for(Duration::from_millis(100)).await;
    session
        .keys(&format!(":codex {}/<ret>", root.display()))
        .await;
    wait_until(&mut session, "the document read again", |session| {
        texts(session, Role::Middle)
            .iter()
            .any(|(title, _)| title == "Again")
    })
    .await;
}
