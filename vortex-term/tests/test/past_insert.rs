//! Insert mode on a past version: every command that starts it is refused before it changes
//! anything, and the places where it could still get in (`.`, a macro, a window gained while
//! typing) end it cleanly.

use termina::event::{Event, Modifiers, MouseButton, MouseEvent, MouseEventKind};
use vortex_term::application::Application;
use vortex_view::document::Mode;

use super::git_log::{id, Repo, Session};
use super::past_versions::{
    assert_open, focused, lines24_changed, make_story, open_after, open_log, register, said,
};

const COMMIT: &str = "Change three places";

fn past_name() -> String {
    format!("notes.txt @ {}", id(COMMIT))
}

fn refused() -> (String, bool) {
    (
        format!("{} is a past version: it can't be edited", past_name()),
        true,
    )
}

/// What a refused key must leave as it was: the text, the mode, the revision of the history,
/// whether the buffer is modified, and the default register.
#[derive(Debug, PartialEq)]
struct Snapshot {
    text: String,
    revision: usize,
    modified: bool,
    register: Vec<String>,
}

fn snapshot(app: &mut Application) -> Snapshot {
    let register = register(app, '"');
    let editor = &mut app.editor;
    let doc = editor.tree.get(editor.tree.focus).doc;
    let doc = editor.documents.get_mut(&doc).unwrap();
    Snapshot {
        text: doc.text().to_string(),
        revision: doc.get_current_revision(),
        modified: doc.is_modified(),
        register,
    }
}

/// The past version of "Change three places", open and focused.
async fn open_past() -> Session {
    let mut session = open_log().await;
    open_after(&mut session, COMMIT).await;
    assert_open(&session, &past_name(), &lines24_changed(), 3);
    session
}

/// Puts a known value in the default register (a yank of line 3).
async fn yank_line(session: &mut Session) {
    session.keys("xy").await;
    assert_eq!(register(&session.app, '"'), ["line 03 changed\n"]);
    session.keys("<esc>").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn each_command_that_starts_insert_mode_is_refused_on_a_past_version() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "each_command_that_starts_insert_mode_is_refused_on_a_past_version",
        make_story,
    ) else {
        return;
    };
    let mut session = open_past().await;
    yank_line(&mut session).await;
    let before = snapshot(&mut session.app);
    assert!(!before.modified);

    // (keys, the mode after: a refused key leaves the mode it found)
    let cases = [
        ("i", Mode::Normal),
        ("a", Mode::Normal),
        ("I", Mode::Normal),
        ("A", Mode::Normal),
        ("o", Mode::Normal),
        ("O", Mode::Normal),
        ("wc", Mode::Normal),
        ("xc", Mode::Normal),
        ("x<A-c>", Mode::Normal),
        ("w<A-c>", Mode::Normal),
        // a line break is a space you can see: `a` there adds none
        ("xa", Mode::Normal),
        ("gla", Mode::Normal),
        ("vc", Mode::Select),
        ("vi", Mode::Select),
        ("va", Mode::Select),
        ("v<A-c>", Mode::Select),
        ("vwc", Mode::Select),
    ];
    for (keys, mode) in cases {
        session.app.editor.clear_status();
        // the last key is the one that is refused: the ones before it only move
        let (moves, last) = match keys.strip_suffix("<A-c>") {
            Some(moves) => (moves, "<A-c>"),
            None => keys.split_at(keys.len() - 1),
        };
        if !moves.is_empty() {
            session.keys(moves).await;
        }
        session.app.editor.clear_status();
        session.keys(last).await;
        assert_eq!(said(&session.app), refused(), "{keys}");
        assert_eq!(session.app.editor.mode(), mode, "{keys}");
        assert_eq!(snapshot(&mut session.app), before, "{keys}");
        // back to normal mode for the next one
        session.keys("<esc>").await;
        assert_eq!(session.app.editor.mode(), Mode::Normal, "{keys}");
    }
    assert_eq!(focused(&session.app.editor).1, lines24_changed());
}

/// A mouse press on a cell, handled until the editor is idle again.
async fn click(session: &mut Session, column: u16, row: u16) {
    let event = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: Modifiers::NONE,
    };
    session.tx.send(Ok(Event::Mouse(event))).unwrap();
    assert!(session.app.event_loop_until_idle(&mut session.input).await);
}

/// Two windows: the past version on the left, `new.txt` (a normal file) on the right, focused.
async fn open_past_beside_a_file() -> Session {
    let mut session = open_past().await;
    session.keys("<C-w>v:o new.txt<ret>").await;
    let (name, text, _) = focused(&session.app.editor);
    assert_eq!(name, "new.txt");
    assert!(text.starts_with("first\n"), "{text:?}");
    session
}

fn text_of_focused(session: &Session) -> String {
    focused(&session.app.editor).1
}

#[tokio::test(flavor = "multi_thread")]
async fn typing_after_a_refused_key_changes_nothing() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "typing_after_a_refused_key_changes_nothing",
        make_story,
    ) else {
        return;
    };
    let mut session = open_past().await;
    yank_line(&mut session).await;
    let before = snapshot(&mut session.app);
    session.app.editor.clear_status();
    // the letters are normal mode keys now: `h` `e` `l` `l` move, `o` is refused as well
    session.keys("ihello").await;
    assert_eq!(session.app.editor.mode(), Mode::Normal);
    assert_eq!(said(&session.app), refused());
    session.keys("<esc>").await;
    assert_eq!(session.app.editor.mode(), Mode::Normal);
    assert_eq!(snapshot(&mut session.app), before);
    // a whole sentence, with the keys that would delete or change if they got in
    session.keys("ichange all of it<esc>").await;
    assert_eq!(session.app.editor.mode(), Mode::Normal);
    assert_eq!(text_of_focused(&session), lines24_changed());
    assert!(!snapshot(&mut session.app).modified);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repeat_of_an_insert_on_a_past_version_is_refused() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "a_repeat_of_an_insert_on_a_past_version_is_refused",
        make_story,
    ) else {
        return;
    };
    let mut session = open_past_beside_a_file().await;
    // the insert to repeat is made in the file
    session.keys("ifoo<esc>").await;
    let typed = text_of_focused(&session);
    assert!(typed.starts_with("foofirst\n"), "{typed:?}");
    session.keys("<C-w>w").await;
    assert_eq!(focused(&session.app.editor).0, past_name());
    let before = snapshot(&mut session.app);

    for keys in [".", "3."] {
        session.app.editor.clear_status();
        session.keys(keys).await;
        assert_eq!(said(&session.app), refused(), "{keys}");
        assert_eq!(session.app.editor.mode(), Mode::Normal, "{keys}");
        assert_eq!(snapshot(&mut session.app), before, "{keys}");
        assert_eq!(
            session.app.editor.get_status().map(|(m, _)| m.to_string()),
            Some(refused().0),
            "{keys}"
        );
    }

    // the file got nothing more than what was typed
    session.keys("<C-w>w").await;
    assert_eq!(text_of_focused(&session), typed);
    // and the repeat still works there, once and with a count
    session.keys("j.").await;
    assert_eq!(text_of_focused(&session).matches("foo").count(), 2);
    session.keys("2.").await;
    assert_eq!(text_of_focused(&session).matches("foo").count(), 4);
    assert_eq!(session.app.editor.mode(), Mode::Normal);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_macro_stops_where_the_past_version_refuses_insert_mode() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "a_macro_stops_where_the_past_version_refuses_insert_mode",
        make_story,
    ) else {
        return;
    };
    let mut session = open_past_beside_a_file().await;
    // (`q` on a past version closes it: the macro starts in the file and goes there)
    session
        .app
        .editor
        .registers
        .write('@', vec!["iXYZ<esc>jj".to_string()])
        .unwrap();
    // control: in the file it types and moves two lines
    session.keys("q").await;
    let (_, text, line) = focused(&session.app.editor);
    assert!(text.starts_with("XYZfirst\n"), "{text:?}");
    assert_eq!(line, 3);
    assert!(session.app.editor.macros.playback.is_none());

    session
        .app
        .editor
        .registers
        .write('@', vec!["<C-w>wiXYZ<esc>jj".to_string()])
        .unwrap();
    session.app.editor.clear_status();
    session.keys("q").await;
    assert_eq!(session.app.editor.mode(), Mode::Normal);
    assert_eq!(said(&session.app), refused());
    // the past version is focused, as it was left, and `jj` didn't run
    assert_open(&session, &past_name(), &lines24_changed(), 3);
    assert!(session.app.editor.macros.playback.is_none());
    assert!(!snapshot(&mut session.app).modified);
}

#[tokio::test(flavor = "multi_thread")]
async fn insert_mode_starts_on_a_normal_buffer_beside_a_past_version() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "insert_mode_starts_on_a_normal_buffer_beside_a_past_version",
        make_story,
    ) else {
        return;
    };
    let mut session = open_past_beside_a_file().await;
    for keys in ["i", "a", "I", "A", "o", "O", "xc", "x<A-c>", "wc"] {
        let (moves, last) = match keys.strip_suffix("<A-c>") {
            Some(moves) => (moves, "<A-c>"),
            None => keys.split_at(keys.len() - 1),
        };
        if !moves.is_empty() {
            session.keys(moves).await;
        }
        session.app.editor.clear_status();
        session.keys(last).await;
        assert_eq!(session.app.editor.mode(), Mode::Insert, "{keys}");
        assert!(!said(&session.app).1, "{keys}: {:?}", said(&session.app));
        session.keys("<esc>").await;
        assert_eq!(session.app.editor.mode(), Mode::Normal, "{keys}");
        session.keys("u").await;
    }
    // `.` repeats an insert
    session.keys("gg").await;
    session.keys("ifoo<esc>j.").await;
    assert_eq!(text_of_focused(&session).matches("foo").count(), 2);
    assert_eq!(session.app.editor.mode(), Mode::Normal);
}

#[tokio::test(flavor = "multi_thread")]
async fn moving_to_a_past_version_while_typing_ends_insert_mode_without_an_error() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "moving_to_a_past_version_while_typing_ends_insert_mode_without_an_error",
        make_story,
    ) else {
        return;
    };
    let mut session = open_past_beside_a_file().await;
    session.keys("ihello").await;
    assert_eq!(session.app.editor.mode(), Mode::Insert);
    let (column, row) = {
        let editor = &session.app.editor;
        let (view, _) = editor
            .tree
            .views()
            .find(|(view, _)| editor.documents[&view.doc].past().is_some())
            .unwrap();
        (view.area.x + 8, view.area.y + 1)
    };
    session.app.editor.clear_status();
    click(&mut session, column, row).await;
    assert_eq!(session.app.editor.mode(), Mode::Normal);
    assert_eq!(focused(&session.app.editor).0, past_name());
    assert_eq!(text_of_focused(&session), lines24_changed());
    assert!(!snapshot(&mut session.app).modified);
    assert!(!said(&session.app).1, "{:?}", said(&session.app));

    // what was typed in the file stays there, and its insert mode ended
    session.keys("<C-w>w").await;
    let (name, text, _) = focused(&session.app.editor);
    assert_eq!(name, "new.txt");
    assert!(text.starts_with("hellofirst\n"), "{text:?}");
    assert_eq!(session.app.editor.mode(), Mode::Normal);
    session.keys("i").await;
    assert_eq!(session.app.editor.mode(), Mode::Insert);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_frame_ends_an_insert_mode_that_got_into_a_past_version() {
    let Some(_) = Repo::enter_with(
        module_path!(),
        "a_frame_ends_an_insert_mode_that_got_into_a_past_version",
        make_story,
    ) else {
        return;
    };
    let mut session = open_past().await;
    session.app.editor.clear_status();
    session.app.editor.mode = Mode::Insert;
    session.app.render().await;
    assert_eq!(session.app.editor.mode(), Mode::Normal);
    assert_eq!(text_of_focused(&session), lines24_changed());
    assert!(!snapshot(&mut session.app).modified);
    assert!(!said(&session.app).1, "{:?}", said(&session.app));
}
