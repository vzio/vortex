//! Two editors in one process: what a feature keeps of its session belongs to one of them.
//!
//! Each editor runs in a runtime of its own (its event loop, its jobs, its hooks) and both are
//! driven in turn by the thread of the test, so that they would share a static and a thread-local
//! alike.

use std::time::Duration;

use tokio::runtime::Runtime;
use vortex_term::{
    codex::session,
    commands::line_history::walks_running,
    folios::runs::store,
    practice::{self, session::is_exercise},
};
use vortex_view::doc;

use super::{codex, folio_runs, git_log::Session, line_history, practice::exercises};

struct Editor {
    session: Option<Session>,
    runtime: Runtime,
}

impl Editor {
    fn new(open: impl AsyncFnOnce() -> Session) -> Self {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let session = Some(runtime.block_on(open()));
        Self { session, runtime }
    }

    fn run<T>(&mut self, f: impl AsyncFnOnce(&mut Session) -> T) -> T {
        self.runtime.block_on(f(self.session.as_mut().unwrap()))
    }

    fn keys(&mut self, keys: &str) {
        self.run(async |session| session.keys(keys).await);
    }

    fn editor(&self) -> &vortex_view::Editor {
        &self.session.as_ref().unwrap().app.editor
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        let _runtime = self.runtime.enter();
        self.session = None;
    }
}

#[test]
fn codex_is_open_in_one() {
    let (repos, file) = ([codex::repo(), codex::repo()], "src/net/http.rs");
    let first = format!("{file} > get");
    let place = |editor: &Editor| codex::place(editor.session.as_ref().unwrap());
    let open = |root| Editor::new(async move || codex::open_at(root, file, 1));
    let (mut one, mut other) = (open(&repos[0].1), open(&repos[1].1));

    one.keys("V");
    one.run(async |session| {
        session.wait_for_place(file, &first).await;
    });
    assert_eq!(session::root(one.editor()), Some(repos[0].1.clone()));
    assert_eq!(session::root(other.editor()), None);
    assert!(session::in_use(one.editor()) && !session::in_use(other.editor()));

    // each its own repository, its own cursor
    other.keys("V");
    other.run(async |session| {
        session.wait_for_place(file, &first).await;
    });
    assert_eq!(session::root(other.editor()), Some(repos[1].1.clone()));
    other.keys("j");
    one.run(async |session| session.app.render().await);
    let (at, moved) = (place(&one).unwrap(), place(&other).unwrap());
    assert_eq!(at, (file.to_string(), first.clone()));
    assert_ne!(at, moved);
    assert_eq!(session::root(one.editor()), Some(repos[0].1.clone()));

    // closing one leaves the other running
    one.keys("V");
    let running = |editor: &Editor| session::with(editor.editor(), |s| s.is_running());
    assert_eq!((running(&one), running(&other)), (Some(false), Some(true)));
    drop(one);
    assert_eq!(place(&other), Some(moved));
    assert_eq!(running(&other), Some(true));
}

#[test]
fn an_exercise_counts_the_keys_of_one() {
    let progress = tempfile::tempdir().unwrap();
    let repo = folio_runs::Repo::new(&[("a.txt", "one two three\n")]);
    let file = repo.root.join("a.txt");
    let open = || Editor::new(async || folio_runs::open(&file, false).await);
    let (mut one, mut other) = (open(), open());
    one.run(async |session| {
        let editor = &mut session.app.editor;
        practice::set_progress_file(editor, progress.path().join("practice.toml"));
        practice::set_exercises(editor, exercises());
        practice::start_exercise(editor, "a/02-second").unwrap();
        session.app.render().await;
    });

    one.keys("l");
    other.keys("llll");
    one.keys("l");
    let attempt = practice::attempt(one.editor()).unwrap();
    assert_eq!((attempt.keys, attempt.commands), (2, vec!["l".into(); 2]));
    assert_eq!(practice::attempt(other.editor()), None);
    assert!(is_exercise(doc!(one.editor())));
    assert!(!is_exercise(doc!(other.editor())));
    // the panel is in one
    let rows = |editor: &Editor| folio_runs::rows(editor.session.as_ref().unwrap());
    other.run(async |session| session.app.render().await);
    assert!(rows(&one).contains("Title of a/02"), "{}", rows(&one));
    assert!(!rows(&other).contains("Title of a/02"), "{}", rows(&other));
}

#[test]
fn a_run_of_a_folio_belongs_to_one() {
    let text = "# Run\n\n```sh\necho hello\n```\n";
    let repo = folio_runs::Repo::new(&[(".vortex/folios/run.md", text)]);
    let doc = repo.doc("run");
    let open = || Editor::new(async || folio_runs::open(&doc, false).await);
    let (mut one, mut other) = (open(), open());
    one.run(async |session| {
        folio_runs::goto_line(session, 3).await;
        session.keys("<space>x").await;
        folio_runs::wait_until(session, "the run's end", |session| {
            folio_runs::result(session, &doc, 2).is_some()
        })
        .await;
    });
    other.run(async |session| {
        session.run_for(Duration::from_millis(50)).await;
        session.app.render().await;
    });
    let result = |editor: &Editor| {
        let session = editor.session.as_ref().unwrap();
        folio_runs::result_text(session, &doc, 2)
    };
    assert!(
        result(&one).unwrap().starts_with("ok"),
        "{:?}",
        result(&one)
    );
    assert_eq!(result(&other), None);
    assert!(store::with(other.editor(), |runs| !runs.has(&doc)));

    // and text typed above it in the other moves nothing here
    other.keys("ggOnew<esc>");
    assert!(
        result(&one).unwrap().starts_with("ok"),
        "{:?}",
        result(&one)
    );
}

#[test]
fn a_walk_through_the_history_belongs_to_one() {
    let repo = line_history::big(20_000, 50);
    let open = || Editor::new(async || line_history::open_file(&repo.tracked, 1));
    let (mut one, mut other) = (open(), open());
    let walks = |editor: &Editor| walks_running(editor.editor(), &repo.tracked);
    one.keys("%");
    one.run(async |session| {
        session.send("<space>L");
        let running = |s: &Session| walks_running(&s.app.editor, &repo.tracked) == 1;
        line_history::wait_until(session, "the walk", Duration::from_secs(20), running).await;
    });
    assert_eq!((walks(&one), walks(&other)), (1, 0));
    // closing what is open in the other doesn't stop it
    other.keys("<esc>q");
    assert_eq!((walks(&one), walks(&other)), (1, 0));
    drop(other);
    assert_eq!(walks(&one), 1);
}
