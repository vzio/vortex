//! The Archive: the files on the map against git, at every commit; places that never change; the
//! play on a clock the test sets (`animate::set_clock`), so that no test sleeps; the keys, coming
//! back, narrow windows, and repositories with little history or none.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use vortex_codex::archive::{Age, Did, Moment, Size};
use vortex_codex_layout::Point;
use vortex_term::archive::{session, Archive, KIND};
use vortex_term::codex::animate;

use super::git_log::{on_screen, screen_rows, status, Session};
use super::helpers::{kinds, test_config, AppBuilder};
use super::repo_gen::{generate_history, HistorySpec};
use super::screen_windows::resize;

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=Ana", "-c", "user.email=ana@example.com"])
        .args(["-c", "core.quotePath=false"])
        .args(["-c", "protocol.file.allow=always"])
        .args(args)
        .env("GIT_AUTHOR_DATE", "2024-05-06 07:08:09 +0000")
        .env("GIT_COMMITTER_DATE", "2024-05-06 07:08:09 +0000")
        .env_remove("GIT_DIR")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

/// A repository with a branch and its merge: `First` - `Second` - `Merge` - `Last`, and beside
/// them `Side one` - `Side two`, begun at `First`.
fn small() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    let commit = |changes: &[(&str, Option<&str>)], message: &str| {
        for (path, text) in changes {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            match text {
                Some(text) => std::fs::write(path, text).unwrap(),
                None => std::fs::remove_file(path).unwrap(),
            }
        }
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", message]);
    };
    commit(
        &[
            ("notes.txt", Some("one\n")),
            ("src/main.rs", Some("fn main() {}\n")),
            ("src/old.rs", Some("fn old() { /* it moves */ }\n")),
        ],
        "First",
    );
    git(&root, &["checkout", "-q", "-b", "side"]);
    commit(&[("side/a.rs", Some("a\n"))], "Side one");
    commit(&[("side/b.rs", Some("b\n"))], "Side two");
    git(&root, &["checkout", "-q", "main"]);
    commit(
        &[
            ("notes.txt", Some("one\ntwo\n")),
            ("src/old.rs", None),
            ("lib/new.rs", Some("fn old() { /* it moves */ }\n")),
        ],
        "Second",
    );
    git(&root, &["merge", "-q", "--no-ff", "-m", "Merge", "side"]);
    commit(&[("notes.txt", None)], "Last");
    (dir, root)
}

/// A file of the working tree of `root`.
fn a_file(root: &Path) -> String {
    let files = git(root, &["ls-files"]);
    let mut files = files.lines().map(str::to_string);
    let is_file = |file: &String| root.join(file).is_file();
    files.find(is_file).expect("a file")
}

fn session_on(file: &Path, plays: bool) -> Session {
    let mut config = test_config();
    config.editor.codex.animations.archive = plays.into();
    let app = AppBuilder::new()
        .with_config(config)
        .with_file(file, None)
        .build()
        .unwrap();
    assert_eq!(vortex_view::doc!(app.editor).path(), Some(file));
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    Session {
        app,
        tx,
        input: tokio_stream::wrappers::UnboundedReceiverStream::new(rx),
        from_here: false,
    }
}

fn archive(session: &Session) -> Option<&Archive> {
    let screen = session.app.editor.focused_screen()?;
    (screen.kind == KIND).then_some(())?;
    screen.state::<Archive>()
}

fn screen(session: &Session) -> &Archive {
    archive(session).expect("the Archive is open")
}

async fn wait(session: &mut Session, what: &str, done: impl Fn(&Session) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done(session) {
        session.run_for(Duration::from_millis(20)).await;
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}:\n{}",
            screen_rows(&session.app).join("\n")
        );
    }
}

/// Whether all of the history of `root` was read.
fn is_read(session: &Session, root: &Path) -> bool {
    session::with(&session.app.editor, root, |session| {
        session.past.stage == session::Stage::Done
    }) == Some(true)
}

/// Opens the Archive, without its play, on HEAD.
async fn walking(root: &Path, file: &str) -> Session {
    let mut session = session_on(&root.join(file), false);
    session.keys(":archive<ret>").await;
    wait(&mut session, "HEAD", |session| {
        is_read(session, root) && screen(session).shown().is_some()
    })
    .await;
    session
}

/// The subject of the commit it is on.
fn subject(session: &Session, root: &Path) -> String {
    let at = screen(session).at().expect("a commit");
    session::with(&session.app.editor, root, |session| {
        session.past.commits.summary(at).to_string()
    })
    .unwrap()
}

/// What is lit: `+src/main.rs`.
fn lit(session: &Session, root: &Path) -> Vec<String> {
    let lit = screen(session).lit();
    let mut lit: Vec<String> = session::with(&session.app.editor, root, |session| {
        lit.into_iter()
            .map(|(node, did)| {
                let sign = match did {
                    Did::Added => '+',
                    Did::Changed => '~',
                    Did::Deleted => '-',
                };
                format!("{sign}{}", session.past.history.path(node))
            })
            .collect()
    })
    .unwrap();
    lit.sort();
    lit
}

/// The files the map draws.
fn files(session: &Session, root: &Path) -> BTreeSet<String> {
    let files = screen(session).files();
    session::with(&session.app.editor, root, |session| {
        let path = |node| session.past.history.path(node);
        files.into_iter().map(path).collect()
    })
    .unwrap()
}

/// The files of each commit as git has them, with their sizes, rounded as the Archive keeps them.
fn git_files(root: &Path, commit: &str) -> BTreeSet<(String, Option<u64>)> {
    git(root, &["ls-tree", "-r", "-l", "-z", commit])
        .split_terminator('\0')
        .map(|line| {
            let (meta, path) = line.split_once('\t').unwrap();
            let size = meta.split_whitespace().last().unwrap();
            let size = size.parse().ok().map(Size::of);
            (path.to_string(), size.and_then(Size::bytes))
        })
        .collect()
}

/// At every commit of generated histories, in order, back, and jumping about, the files are the
/// ones git has.
#[tokio::test(flavor = "multi_thread")]
async fn the_files_at_every_commit_are_the_ones_git_has() {
    for (seed, branch_every) in [(1, 0), (2, 5), (3, 12)] {
        let dir = generate_history(&HistorySpec {
            commits: 250,
            files: 120,
            branch_every,
            seed,
        });
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let mut app = walking(&root, &a_file(&root)).await;
        session::with(&app.app.editor, &root, |session| {
            let (commits, history) = (&session.past.commits, &session.past.history);
            let listed = git(&root, &["rev-list", "--count", "HEAD"]);
            assert_eq!(commits.len().to_string(), listed.trim());
            let expected: Vec<_> = (0..commits.len() as Age)
                .map(|age| git_files(&root, &commits.hex(age)))
                .collect();
            let mut moment = Moment::default();
            let mut check = |age: Age| {
                moment.go(commits, history, age, |_| {});
                let files: BTreeSet<_> = moment
                    .files()
                    .map(|file| (history.path(file), moment.size(file).bytes()))
                    .collect();
                assert_eq!(files, expected[age as usize], "seed {seed} at {age}");
            };
            let len = commits.len() as Age;
            (0..len).for_each(&mut check);
            (0..len).rev().for_each(&mut check);
            let mut at = 7;
            for _ in 0..500 {
                at = (at * 31 + 17) % len;
                check(at);
            }
        })
        .unwrap();
        // and what the screen draws, through its keys
        for keys in ["", "gg40j", "l", "13k", "ge", "h", "200G", "gg"] {
            if !keys.is_empty() {
                app.keys(keys).await;
            }
            let at = screen(&app).at().unwrap();
            assert_eq!(screen(&app).shown(), Some(at));
            let hex = session::with(&app.app.editor, &root, |it| it.past.commits.hex(at));
            let expected: BTreeSet<_> = git_files(&root, &hex.unwrap())
                .into_iter()
                .map(|(path, _)| path)
                .collect();
            assert_eq!(files(&app, &root), expected, "seed {seed} after {keys:?}");
        }
    }
}

/// The thread's clock, set by the test; back to the system's when dropped.
struct Clock(Instant);

impl Clock {
    fn new() -> Self {
        let now = Instant::now();
        animate::set_clock(Some(now));
        Self(now)
    }

    async fn frame(&mut self, session: &mut Session, millis: u64) {
        self.0 += Duration::from_millis(millis);
        animate::set_clock(Some(self.0));
        session.app.render().await;
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        animate::set_clock(None);
    }
}

/// Opens the Archive playing, at the first commit, with all of the history read.
async fn playing(root: &Path, file: &str) -> (Session, Clock) {
    let clock = Clock::new();
    let mut session = session_on(&root.join(file), true);
    session.keys(":archive<ret>").await;
    wait(&mut session, "the first commit", |session| {
        is_read(session, root) && screen(session).shown().is_some()
    })
    .await;
    assert!(screen(&session).is_playing());
    (session, clock)
}

/// The map's camera takes its time with the animation, and ends where it would be without it.
#[tokio::test(flavor = "multi_thread")]
async fn the_map_glides() {
    let (_dir, root) = small();
    let (mut session, mut clock) = playing(&root, "src/main.rs").await;
    // to the end of the play, and its lights out
    session.keys("<ret><tab>").await;
    clock.frame(&mut session, 10_000).await;
    assert!(screen(&session).is_on_map());
    assert!(screen(&session).frame_wake().is_none(), "at rest");
    let mut rests = Vec::new();
    for keys in ["+", "+", "-", "-"] {
        let before = screen_rows(&session.app);
        session.keys(keys).await;
        assert_eq!(screen_rows(&session.app), before, "{keys}: it snapped");
        for _ in 0..24 {
            clock.frame(&mut session, 10).await;
            assert!(screen(&session).frame_wake().is_some(), "{keys}: too soon");
        }
        clock.frame(&mut session, 10).await;
        assert!(screen(&session).frame_wake().is_none(), "{keys}: too late");
        rests.push(screen_rows(&session.app));
    }
    // off at once, and the same places
    session
        .keys(":set codex.animations.archive false<ret>")
        .await;
    for (keys, rest) in ["+", "+", "-", "-"].iter().zip(&rests) {
        session.keys(keys).await;
        assert!(screen(&session).frame_wake().is_none(), "{keys}");
        let rows = screen_rows(&session.app);
        assert_eq!(rows[..rows.len() - 1], rest[..rest.len() - 1], "{keys}");
    }
}

/// Through the whole play, and the walk after it, a file has one place.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_never_moves() {
    let dir = generate_history(&HistorySpec {
        commits: 300,
        files: 200,
        branch_every: 9,
        seed: 4,
    });
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let mut clock = Clock::new();
    let mut session = session_on(&root.join(a_file(&root)), true);
    session.keys(":archive<ret>").await;
    let mut places: HashMap<_, Point> = HashMap::new();
    let mut same = |session: &Session| {
        let Some(layout) = screen(session).layout() else {
            return;
        };
        for file in screen(session).files() {
            let point = layout.point(file).expect("a place");
            assert_eq!(*places.entry(file).or_insert(point), point);
        }
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    while screen(&session).is_playing() {
        session.run_for(Duration::from_millis(1)).await;
        clock.frame(&mut session, 100).await;
        same(&session);
        assert!(Instant::now() < deadline);
    }
    for keys in ["20j", "ge", "l", "gg"] {
        session.keys(keys).await;
        same(&session);
    }
    assert!(places.len() > 100);
}

#[tokio::test(flavor = "multi_thread")]
async fn it_plays_from_the_first_commit_to_head_and_rests() {
    let (_dir, root) = small();
    let (mut session, mut clock) = playing(&root, "src/main.rs").await;
    assert_eq!(subject(&session, &root), "First");
    let rows = screen_rows(&session.app);
    assert!(on_screen(&rows, "Enter skips to the end"), "{rows:#?}");
    assert!(on_screen(&rows, "commit 1 of 6"), "{rows:#?}");
    let first = ["+notes.txt", "+src/main.rs", "+src/old.rs"];
    assert_eq!(lit(&session, &root), first);
    let mut seen = vec!["First".to_string()];
    let mut frames = 0;
    while screen(&session).is_playing() {
        assert!(screen(&session).frame_wake().is_some(), "a frame is due");
        clock.frame(&mut session, 16).await;
        let now = subject(&session, &root);
        // a side branch goes by in the graph; the map waits for its merge
        if now.starts_with("Side") {
            assert!(!files(&session, &root).contains("side/a.rs"));
        }
        if seen.last() != Some(&now) {
            seen.push(now);
        }
        frames += 1;
        assert!(frames < 1000, "it never ends");
    }
    let order = ["First", "Second", "Side one", "Side two", "Merge", "Last"];
    assert_eq!(seen, order);
    let seconds = f64::from(frames) * 0.016;
    assert!((1.5..5.0).contains(&seconds), "{seconds} s");
    // on HEAD, its change lit; what went by goes out, and then nothing is asked for
    for _ in 0..60 {
        clock.frame(&mut session, 16).await;
    }
    assert_eq!(lit(&session, &root), ["-notes.txt"]);
    assert_eq!(screen(&session).frame_wake(), None);
    let rows = screen_rows(&session.app);
    assert!(!on_screen(&rows, "skips"), "{rows:#?}");
    assert!(on_screen(&rows, "Ana  Last  1 file (-1)"), "{rows:#?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_frame_passes_more_commits() {
    let (_dir, root) = small();
    let (mut session, mut clock) = playing(&root, "src/main.rs").await;
    clock.frame(&mut session, 900).await;
    clock.frame(&mut session, 900).await;
    clock.frame(&mut session, 900).await;
    clock.frame(&mut session, 900).await;
    clock.frame(&mut session, 900).await;
    assert!(!screen(&session).is_playing());
    assert_eq!(subject(&session, &root), "Last");
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_skips_to_the_end() {
    let (_dir, root) = small();
    let (mut session, mut clock) = playing(&root, "src/main.rs").await;
    clock.frame(&mut session, 16).await;
    // the keys of the walk do nothing yet
    session.keys("j<tab>gg").await;
    assert_eq!(subject(&session, &root), "First");
    assert!(!screen(&session).is_on_map());
    session.keys("<ret>").await;
    assert!(!screen(&session).is_playing());
    assert_eq!(subject(&session, &root), "Last");
    assert_eq!(screen(&session).frame_wake(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn leaving_in_the_middle_leaves_nothing_running() {
    let dir = generate_history(&HistorySpec {
        commits: 3000,
        files: 300,
        branch_every: 10,
        seed: 5,
    });
    let root = std::fs::canonicalize(dir.path()).unwrap();
    for key in ["<esc>", "V"] {
        let mut session = session_on(&root.join(a_file(&root)), true);
        session.keys(":archive<ret>").await;
        // it plays for half a minute, on the system's clock
        wait(&mut session, "a few commits", |session| {
            screen(session).at() > Some(5)
        })
        .await;
        // its frames don't put off the idle moment that ends `keys`
        session.app.editor.reset_idle_timer();
        session.keys("").await;
        assert!(screen(&session).is_playing());
        session.keys(key).await;
        assert!(archive(&session).is_none());
        // what was read of it in part is gone with it, with the reading
        let kept = session::with(&session.app.editor, &root, |session| session.reading());
        assert_ne!(kept, Some(true));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn without_the_animation_it_opens_on_head() {
    let (_dir, root) = small();
    let session = walking(&root, "src/main.rs").await;
    assert!(!screen(&session).is_playing());
    assert_eq!(subject(&session, &root), "Last");
    assert_eq!(lit(&session, &root), ["-notes.txt"]);
    assert_eq!(screen(&session).frame_wake(), None);
}

/// `"auto"` is off under SSH and on the Linux console: the rule of the other animations.
#[test]
fn it_does_not_play_where_animations_do_not_belong() {
    let animations = vortex_view::editor::CodexConfig::default().animations;
    let on = |name: &str, value: &str| {
        let var = |asked: &str| (asked == name).then(|| value.to_string());
        animations.archive.on(var)
    };
    assert!(on("TERM", "xterm-256color"));
    assert!(!on("SSH_TTY", "/dev/pts/1"));
    assert!(!on("TERM", "linux"));
}

#[tokio::test(flavor = "multi_thread")]
async fn walking_the_graph() {
    let (_dir, root) = small();
    let mut session = walking(&root, "src/main.rs").await;
    let steps = [
        ("j", "Merge"),
        ("l", "Side two"),
        ("j", "Side one"),
        ("h", "First"),
        ("l", "Side one"),
        ("k", "Side two"),
        ("h", "Merge"),
        ("h", "Merge"),
        ("ge", "First"),
        ("j", "First"),
        ("gg", "Last"),
        ("k", "Last"),
        ("4j", "Second"),
        ("2k", "Side two"),
        ("5gg", "Second"),
        ("99j", "First"),
        ("gg", "Last"),
        ("/side<ret>", "Side two"),
        ("n", "Side one"),
        ("n", "Side two"),
        ("N", "Side one"),
    ];
    for (keys, expected) in steps {
        session.keys(keys).await;
        assert_eq!(subject(&session, &root), expected, "after {keys}");
    }
    // the map follows, against the first parent
    session.keys("gg").await;
    session.keys("j").await;
    assert_eq!(lit(&session, &root), ["+side/a.rs", "+side/b.rs"]);
    session.keys("3j").await;
    let second = ["+lib/new.rs", "-src/old.rs", "~notes.txt"];
    assert_eq!(lit(&session, &root), second);
    let there: Vec<_> = files(&session, &root).into_iter().collect();
    assert_eq!(there, ["lib/new.rs", "notes.txt", "src/main.rs"]);
    let rows = screen_rows(&session.app);
    assert!(on_screen(&rows, "3 files (+1 ~1 -1)"), "{rows:#?}");

    // by its hash, and by nothing
    let first = git(&root, &["rev-parse", ":/First"]);
    session.keys(&format!("/{}<ret>", &first[..9])).await;
    assert_eq!(subject(&session, &root), "First");
    session.keys("/nothing like it<ret>").await;
    assert_eq!(subject(&session, &root), "First");
    assert!(status(&session.app).contains("No commit matches"));
    session.keys("y").await;
    let yanked = session.app.editor.registers.read('+', &session.app.editor);
    assert_eq!(yanked.unwrap().next().unwrap(), first.trim());
}

#[tokio::test(flavor = "multi_thread")]
async fn enter_lists_what_a_commit_changed() {
    let (_dir, root) = small();
    let mut session = walking(&root, "src/main.rs").await;
    session.keys("4j").await;
    session.keys("<ret>").await;
    wait(&mut session, "the list", |session| {
        on_screen(&screen_rows(&session.app), "lib/new.rs")
            && on_screen(&screen_rows(&session.app), "2 changes in 2 files")
    })
    .await;
    session.keys("<esc>").await;
    assert_eq!(subject(&session, &root), "Second");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_of_the_map_opens_as_it_was() {
    let (_dir, root) = small();
    let mut session = walking(&root, "src/main.rs").await;
    session.keys("<esc>").await;
    // on a file that is gone since `Second`: the map is at its folder until it is there
    vortex_term::archive::open_at(&mut session.app.editor, root.clone(), "src/old.rs".into());
    session.run_for(Duration::from_millis(30)).await;
    session.keys("ge").await;
    session.keys("<tab>").await;
    assert!(screen(&session).is_on_map());
    assert_eq!(screen(&session).map_cursor(), "old.rs");
    // the info line is the card's now
    let rows = screen_rows(&session.app);
    assert!(on_screen(&rows, "B, added"), "{rows:#?}");
    session.keys("<ret>").await;
    assert!(archive(&session).is_none());
    let doc = vortex_view::doc!(session.app.editor);
    assert_eq!(doc.text().to_string(), "fn old() { /* it moves */ }\n");
    assert!(doc.past().is_some());
    // closing it comes back to the map, on the same commit
    session.keys(":q<ret>").await;
    assert_eq!(subject(&session, &root), "First");
    assert!(screen(&session).is_on_map());
    // out of the folder, out of the map, then out of the Archive
    session.keys("<esc>").await;
    assert!(screen(&session).is_on_map());
    session.keys("<esc>").await;
    assert!(!screen(&session).is_on_map());
    session.keys("<esc>").await;
    assert!(archive(&session).is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn ga_comes_back_to_the_commit() {
    let (_dir, root) = small();
    let mut session = walking(&root, "src/main.rs").await;
    for leave in ["<esc>", "V"] {
        session.keys("gg4j").await;
        session.keys(leave).await;
        assert!(archive(&session).is_none());
        session.keys("ga").await;
        assert_eq!(subject(&session, &root), "Second");
        assert!(!screen(&session).is_playing());
    }
    // on the same commit, when HEAD has moved and the history is read again
    session.keys("<esc>").await;
    std::fs::write(root.join("later.txt"), "later\n").unwrap();
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "Later"]);
    session.keys("ga").await;
    wait(&mut session, "the new commit", |session| {
        on_screen(&screen_rows(&session.app), "Later") && is_read(session, &root)
    })
    .await;
    assert_eq!(subject(&session, &root), "Second");
    // gone from memory after a while, it is read again
    session.keys("<esc>").await;
    session::expire(&session.app.editor, &root);
    assert!(session::with(&session.app.editor, &root, |_| ()).is_none());
    session.keys("ga").await;
    wait(&mut session, "the history", |session| {
        is_read(session, &root) && screen(session).shown().is_some()
    })
    .await;
    assert_eq!(subject(&session, &root), "Second");
}

#[tokio::test(flavor = "multi_thread")]
async fn codex_opens_it_at_its_cursor() {
    let (_dir, root) = small();
    let mut session = session_on(&root.join("src/main.rs"), false);
    for view in ["", "e"] {
        session
            .keys(&format!(":codex {}<ret>", root.display()))
            .await;
        // on whichever folder weighs most by then
        wait(&mut session, "Codex", |session| {
            super::codex::place(session)
                .is_some_and(|(focus, cursor)| focus.is_empty() && !cursor.is_empty())
        })
        .await;
        let (_, at) = super::codex::place(&session).unwrap();
        if !view.is_empty() {
            session.keys(view).await;
        }
        session.keys("a").await;
        wait(&mut session, "the Archive", |session| {
            archive(session).is_some_and(|archive| archive.shown().is_some())
        })
        .await;
        assert_eq!(screen(&session).map_cursor(), at);
        // back to Codex, or out of both
        session.keys("<esc>").await;
        let kind = session.app.editor.focused_screen().map(|it| it.kind);
        assert_eq!(kind, Some(kinds::CODEX));
        session.keys("a").await;
        assert!(archive(&session).is_some());
        session.keys("V").await;
        assert!(session.app.editor.focused_screen().is_none());
        session.keys("ga").await;
        assert!(archive(&session).is_some(), "ga after V is the Archive");
        session.keys("V").await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn narrow_windows_keep_the_map() {
    let (_dir, root) = small();
    let mut session = walking(&root, "src/main.rs").await;
    for (cols, graph, subjects) in [(120, true, true), (60, true, false), (30, false, false)] {
        resize(&mut session, cols, 24).await;
        let rows = screen_rows(&session.app);
        // the info line has the subject of the commit it is on; `Second` is another one
        assert_eq!(on_screen(&rows, "Second"), subjects, "{cols}\n{rows:#?}");
        assert_eq!(on_screen(&rows, "●"), graph, "{cols}\n{rows:#?}");
        assert!(on_screen(&rows, "3 folders"), "{cols}\n{rows:#?}");
    }
    for (cols, height) in [(12, 5), (5, 3), (1, 1), (200, 60)] {
        resize(&mut session, cols, height).await;
        session.keys("jk<tab>l<tab>").await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repository_without_commits_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    std::fs::write(root.join("a.txt"), "a\n").unwrap();
    for plays in [false, true] {
        let mut session = session_on(&root.join("a.txt"), plays);
        session.keys(":archive<ret>").await;
        wait(&mut session, "the end", |session| {
            on_screen(&screen_rows(&session.app), "no commits yet")
        })
        .await;
        for keys in ["j", "k", "h", "l", "gg", "ge", "y", "n", "/a<ret>", "<ret>"] {
            session.keys(keys).await;
        }
        session.keys("<esc>").await;
        assert!(archive(&session).is_none());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shallow_clone_says_where_it_starts() {
    let (_dir, origin) = small();
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap().join("clone");
    let from = format!("file://{}", origin.display());
    let to = root.to_str().unwrap();
    git(&origin, &["clone", "-q", "--depth", "2", &from, to]);
    let session = walking(&root, "src/main.rs").await;
    let rows = screen_rows(&session.app);
    let note = "shallow clone: the history starts at 2024-05-06";
    assert!(on_screen(&rows, note), "{rows:#?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_submodule_is_one_mark() {
    let (_dir, root) = small();
    let (_other, lib) = small();
    git(
        &root,
        &["submodule", "add", "-q", lib.to_str().unwrap(), "vendor"],
    );
    git(&root, &["commit", "-q", "-m", "With a submodule"]);
    let session = walking(&root, "src/main.rs").await;
    assert_eq!(lit(&session, &root), ["+.gitmodules", "+vendor"]);
}

/// What the budgets of the Archive are measured with, on the repository `ARCHIVE_REPO` or on
/// 50,000 commits made for it: `ARCHIVE_REPO=<path> cargo test --release --features integration
/// -p vortex-term --test integration -- --ignored archive_measured --nocapture`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "measures: 50,000 commits, about two minutes"]
async fn archive_measured() {
    let generated = std::env::var_os("ARCHIVE_REPO").is_none().then(|| {
        generate_history(&HistorySpec {
            commits: 50_000,
            files: 20_000,
            branch_every: 20,
            seed: 1,
        })
    });
    let root = match &generated {
        Some(dir) => dir.path().to_path_buf(),
        None => PathBuf::from(std::env::var_os("ARCHIVE_REPO").unwrap()),
    };
    let root = std::fs::canonicalize(root).unwrap();
    let mut session = session_on(&root.join(a_file(&root)), true);
    resize(&mut session, 200, 55).await;
    let say = |what: &str, mut times: Vec<Duration>| {
        times.sort();
        let ms = |time: Duration| time.as_secs_f64() * 1000.0;
        println!(
            "{what}: {} times, median {:.1} ms, 95% {:.1} ms, 99% {:.1} ms, most {:.1} ms",
            times.len(),
            ms(times[times.len() / 2]),
            ms(times[times.len() * 95 / 100]),
            ms(times[times.len() * 99 / 100]),
            ms(times[times.len() - 1]),
        );
    };

    let start = Instant::now();
    vortex_term::archive::open_at(&mut session.app.editor, root.clone(), PathBuf::new());
    session.app.render().await;
    println!("first frame: {:?}", start.elapsed());
    while screen(&session).shown().is_none() {
        tokio::time::sleep(Duration::from_millis(1)).await;
        session.app.render().await;
    }
    println!("first commit: {:?}", start.elapsed());
    let (mut frames, mut read) = (Vec::new(), None);
    let half = std::env::var_os("ARCHIVE_WHOLE").is_none();
    while screen(&session).is_playing() && !(half && start.elapsed().as_secs() > 25) {
        let frame = Instant::now();
        session.app.render().await;
        frames.push(frame.elapsed());
        if is_read(&session, &root) {
            read.get_or_insert(start.elapsed());
        }
        tokio::time::sleep(animate::FRAME.saturating_sub(frame.elapsed())).await;
    }
    println!("all read: {read:?}, played {:?}", start.elapsed());
    say("frames of the play", frames);
    if screen(&session).is_playing() {
        session.keys("<ret>").await;
    }
    wait(&mut session, "HEAD", |session| {
        is_read(session, &root) && screen(session).shown().is_some()
    })
    .await;
    println!("{}", screen_rows(&session.app).join("\n"));
    let len = session::with(&session.app.editor, &root, |session| {
        let past = &session.past;
        let (paths, changes) = past.history.bytes();
        println!(
            "{} commits, {} paths ever: commits {} KB, paths {} KB, changes {} KB",
            past.commits.len(),
            past.history.nodes.len(),
            past.commits.bytes() / 1024,
            paths / 1024,
            changes / 1024,
        );
        past.commits.len()
    })
    .unwrap();
    for (what, counts) in [("j", vec![1; 300]), ("a jump", vec![0; 100])] {
        let (mut times, mut at) = (Vec::new(), 1);
        for count in counts {
            // (without the wait of `keys` for an editor that is idle)
            at = (at * 7919 + 31) % len;
            let keys = if count == 1 {
                "j".into()
            } else {
                format!("{}G", at + 1)
            };
            let mut last = Duration::ZERO;
            for key in vortex_view::input::parse_macro(&keys).unwrap() {
                let key = termina::event::Event::Key(key.into());
                let start = Instant::now();
                session.app.handle_terminal_events(Ok(key)).await;
                last = start.elapsed();
            }
            times.push(last);
        }
        say(what, times);
    }
}
