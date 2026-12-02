//! Macros you keep (this fork): the literal register, playback one step at a time, saved macros.

use super::*;

use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Duration,
};

use vortex_term::{application::Application, macros::play::frames};
use vortex_view::editor::MacroLocation;

use super::debug::harness::Harness;

fn config_with_speed(speed: u32) -> Config {
    let mut config = test_config();
    config.editor.macro_speed = speed;
    config
}

fn app_with_speed(text: &str, speed: u32) -> anyhow::Result<Application> {
    AppBuilder::new()
        .with_config(config_with_speed(speed))
        .with_input_text(text)
        .build()
}

fn text(app: &Application) -> String {
    vortex_view::doc!(app.editor).text().to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_literal_paste_replays_what_was_yanked_when_recording() -> anyhow::Result<()> {
    // yank "one" to the literal register, record a macro that pastes it at the end of the line,
    // then yank "two" into the same register and replay on the next line
    let mut app = app_with_speed("#[one|]#\ntwo\n", 0)?;
    test_key_sequence(
        &mut app,
        // yank "one", record pasting it, yank the line "two" over it, replay
        Some("\"=yQ\"=pQjx\"=yq"),
        Some(&|app| assert_eq!(text(app), "oneone\ntwo\none")),
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_macro_register_keeps_the_literal_text() -> anyhow::Result<()> {
    let mut app = app_with_speed("#[a|]#bc\n", 0)?;
    test_key_sequence(
        &mut app,
        Some("\"=yQ\"=pQ"),
        Some(&|app| {
            let keys = app.editor.registers.first('@', &app.editor).unwrap();
            assert_eq!(keys, "<paste_after \"a\">");
        }),
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn steps_are_drawn_one_at_a_time_and_the_macro_is_one_undo_step() -> anyhow::Result<()> {
    let mut app = app_with_speed("#[|]#\n", 20)?;
    // record instantly-typed keys, then play: one frame per step
    test_key_sequences(
        &mut app,
        vec![
            (Some("Qiab<esc>Q"), None),
            (
                Some("q"),
                Some(&|app| {
                    assert_eq!(text(app), "abab\n");
                    let drawn = frames::take();
                    eprintln!("frames: {drawn:?}");
                    assert_eq!(drawn.len(), 4);
                }),
            ),
            (Some("u"), Some(&|app| assert_eq!(text(app), "ab\n"))),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn esc_stops_a_playing_macro_and_other_keys_are_dropped() -> anyhow::Result<()> {
    let mut app = app_with_speed("#[|]#\n", 20)?;
    test_key_sequences(
        &mut app,
        vec![
            (Some("Qixyz<esc>Q"), None),
            // the first step plays with `q`; `<esc>` stops it right after
            (
                Some("uq<esc>"),
                Some(&|app| {
                    assert_eq!(app.editor.mode, vortex_view::document::Mode::Normal);
                    assert!(app.editor.macro_playback.is_none());
                    assert_eq!(text(app), "\n");
                }),
            ),
        ],
        false,
    )
    .await?;

    let mut app = app_with_speed("#[|]#\n", 20)?;
    test_key_sequences(
        &mut app,
        vec![
            (Some("Qixyz<esc>Qu"), None),
            // `d` while it plays doesn't reach the buffer
            (Some("qdd"), Some(&|app| assert_eq!(text(app), "xyz\n"))),
        ],
        false,
    )
    .await
}

// ---------------------------------------------------------------- helpers

fn status(app: &Application) -> String {
    app.editor
        .get_status()
        .map(|(message, _)| message.to_string())
        .unwrap_or_default()
}

/// The `(name, keys)` of the macros a saved-macros file holds, in order.
fn saved_in(path: &Path) -> Vec<(String, String)> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|err| panic!("{path:?}: {err}"));
    let table: toml::Table = toml::from_str(&text).unwrap();
    table
        .get("macro")
        .and_then(|value| value.as_array())
        .map(|tables| {
            tables
                .iter()
                .map(|table| {
                    (
                        table["name"].as_str().unwrap().to_owned(),
                        table["keys"].as_str().unwrap().to_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A repository on disk (a `.git/info` folder is all `.vortex/` needs) with one file in it.
struct Repo {
    dir: tempfile::TempDir,
    file: PathBuf,
}

impl Repo {
    fn new(file: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".git/info")).unwrap();
        let file = dir.path().join(file);
        std::fs::write(&file, "").unwrap();
        Self { dir, file }
    }

    fn macros(&self) -> PathBuf {
        self.dir.path().join(".vortex/macros")
    }

    /// Writes a macro file by hand.
    fn write_macros(&self, name: &str, text: &str) {
        std::fs::create_dir_all(self.macros()).unwrap();
        std::fs::write(self.macros().join(name), text).unwrap();
    }

    fn builder(&self, speed: u32) -> AppBuilder {
        let mut config = config_with_speed(speed);
        config.editor.macros = MacroLocation::Repo;
        AppBuilder::new()
            .with_config(config)
            .with_file(&self.file, None)
    }

    fn app(&self, input: &str, speed: u32) -> Application {
        self.builder(speed).with_input_text(input).build().unwrap()
    }
}

/// The config folder of these tests: `XDG_CONFIG_HOME` points at a temporary folder, so that
/// nothing here touches the real `~/.config/vortex`. The environment is the process's, so the
/// tests that use it take [`USER`] and start from an empty `macros/` folder.
fn user_macros() -> PathBuf {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    let home = HOME.get_or_init(|| {
        let home = std::env::temp_dir().join(format!("vortex-macro-tests-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        std::env::set_var("XDG_CONFIG_HOME", &home);
        home
    });
    let macros = home.join("vortex").join("macros");
    assert_eq!(vortex_loader::config_dir().join("macros"), macros);
    let _ = std::fs::remove_dir_all(&macros);
    macros
}

static USER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn user_app(file: &Path, input: &str, speed: u32) -> Application {
    AppBuilder::new()
        .with_config(config_with_speed(speed))
        .with_file(file, None)
        .with_input_text(input)
        .build()
        .unwrap()
}

/// A scratch file in a folder that is no repository.
fn scratch(name: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(name);
    std::fs::write(&file, "").unwrap();
    (dir, file)
}

// ---------------------------------------------------------------- saving and deleting

#[tokio::test(flavor = "multi_thread")]
async fn save_macro_writes_the_language_file_in_the_config_folder() -> anyhow::Result<()> {
    let _user = USER.lock().await;
    let macros = user_macros();
    let (_dir, file) = scratch("main.rs");
    let mut app = user_app(&file, "\n", 0);
    test_key_sequences(
        &mut app,
        vec![
            (Some("Qixyz<esc>Q"), None),
            (
                Some(":save-macro say xyz<ret>"),
                Some(&|app| {
                    assert_eq!(status(app), "Saved macro 'say xyz' for rust");
                    assert_eq!(
                        vortex_term::macros::saved::folder(&app.editor).path,
                        macros
                    );
                    assert_eq!(
                        saved_in(&macros.join("rust.toml")),
                        vec![("say xyz".to_owned(), "ixyz<esc>".to_owned())]
                    );
                    assert!(!macros.join("all.toml").exists());
                }),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn save_macro_all_writes_the_file_for_every_language() -> anyhow::Result<()> {
    let _user = USER.lock().await;
    let macros = user_macros();
    let (_dir, file) = scratch("main.rs");
    let mut app = user_app(&file, "\n", 0);
    test_key_sequences(
        &mut app,
        vec![
            (Some("Qixyz<esc>Q"), None),
            (
                Some(":save-macro --all everywhere<ret>"),
                Some(&|app| {
                    assert_eq!(
                        status(app),
                        "Saved macro 'everywhere' for every language"
                    );
                    assert_eq!(
                        saved_in(&macros.join("all.toml")),
                        vec![("everywhere".to_owned(), "ixyz<esc>".to_owned())]
                    );
                    assert!(!macros.join("rust.toml").exists());
                }),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_without_a_language_saves_as_text() -> anyhow::Result<()> {
    let _user = USER.lock().await;
    let macros = user_macros();
    let (_dir, file) = scratch("notes.unknownext");
    let mut app = user_app(&file, "\n", 0);
    test_key_sequences(
        &mut app,
        vec![
            (Some("Qixyz<esc>Q"), None),
            (
                Some(":save-macro plain<ret>"),
                Some(&|app| {
                    assert_eq!(status(app), "Saved macro 'plain' for text");
                    assert_eq!(saved_in(&macros.join("text.toml")).len(), 1);
                }),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn saving_a_name_again_replaces_the_macro() -> anyhow::Result<()> {
    let _user = USER.lock().await;
    let macros = user_macros();
    let (_dir, file) = scratch("main.rs");
    let mut app = user_app(&file, "\n", 0);
    test_key_sequences(
        &mut app,
        vec![
            (Some("Qixyz<esc>Q:save-macro m<ret>"), None),
            (Some("Qiabc<esc>Q:save-macro other<ret>"), None),
            (
                Some("Qi123<esc>Q:save-macro m<ret>"),
                Some(&|app| {
                    assert_eq!(status(app), "Replaced macro 'm' for rust");
                    let text = std::fs::read_to_string(macros.join("rust.toml")).unwrap();
                    assert_eq!(text.matches("[[macro]]").count(), 2, "{text}");
                    assert_eq!(
                        saved_in(&macros.join("rust.toml")),
                        vec![
                            ("m".to_owned(), "i123<esc>".to_owned()),
                            ("other".to_owned(), "iabc<esc>".to_owned()),
                        ]
                    );
                }),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn save_macro_takes_the_register_typed_before_it() -> anyhow::Result<()> {
    let _user = USER.lock().await;
    let macros = user_macros();
    let (_dir, file) = scratch("main.rs");
    let mut app = user_app(&file, "\n", 0);
    test_key_sequences(
        &mut app,
        vec![
            (Some("Qiat@<esc>Q\"bQiin b<esc>Q"), None),
            (
                Some("\"b:save-macro from b<ret>"),
                Some(&|app| {
                    assert_eq!(status(app), "Saved macro 'from b' for rust");
                    assert_eq!(
                        saved_in(&macros.join("rust.toml")),
                        vec![("from b".to_owned(), "iin b<esc>".to_owned())]
                    );
                }),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn saving_with_an_empty_register_is_an_error() -> anyhow::Result<()> {
    let _user = USER.lock().await;
    let macros = user_macros();
    let (_dir, file) = scratch("main.rs");
    let mut app = user_app(&file, "\n", 0);
    test_key_sequence(
        &mut app,
        Some(":save-macro nothing<ret>"),
        Some(&|app| {
            assert_eq!(status(app), "Register [@] empty: record a macro first");
            assert!(!macros.exists());
        }),
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn delete_macro_removes_it_from_the_language_file_then_from_all() -> anyhow::Result<()> {
    let _user = USER.lock().await;
    let macros = user_macros();
    let (_dir, file) = scratch("main.rs");
    let mut app = user_app(&file, "\n", 0);
    test_key_sequences(
        &mut app,
        vec![
            (
                Some("Qixyz<esc>Q:save-macro one<ret>:save-macro --all two<ret>"),
                None,
            ),
            (
                Some(":delete-macro one<ret>"),
                Some(&|app| {
                    assert_eq!(status(app), "Deleted macro 'one' for rust");
                    assert!(saved_in(&macros.join("rust.toml")).is_empty());
                    assert_eq!(saved_in(&macros.join("all.toml")).len(), 1);
                }),
            ),
            (
                Some(":delete-macro two<ret>"),
                Some(&|app| {
                    assert_eq!(status(app), "Deleted macro 'two' for every language");
                    assert!(saved_in(&macros.join("all.toml")).is_empty());
                }),
            ),
            (
                Some(":delete-macro two<ret>"),
                Some(&|app| assert_eq!(status(app), "No saved macro 'two' here")),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_a_macro_leaves_the_rest_of_the_file_as_written() -> anyhow::Result<()> {
    let repo = Repo::new("main.rs");
    let mine = "# mine\n\n# about one\n[[macro]]\nname = 'one'\nkeys = 'x'\n\n# about two\n[[macro]]\nname = 'two'\nkeys = 'y'\n";
    repo.write_macros("rust.toml", mine);
    let mut app = repo.app("\n", 0);
    test_key_sequence(
        &mut app,
        Some(":delete-macro one<ret>"),
        Some(&|app| {
            assert_eq!(status(app), "Deleted macro 'one' for rust");
            assert_eq!(
                std::fs::read_to_string(repo.macros().join("rust.toml")).unwrap(),
                "# mine\n\n# about two\n[[macro]]\nname = 'two'\nkeys = 'y'\n"
            );
        }),
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_repo_location_writes_in_the_repository_and_excludes_it_from_git() -> anyhow::Result<()> {
    let repo = Repo::new("main.rs");
    std::fs::write(repo.dir.path().join(".gitignore"), "target\n")?;
    let mut app = repo.app("\n", 0);
    test_key_sequences(
        &mut app,
        vec![
            (Some("Qixyz<esc>Q:save-macro first<ret>"), None),
            (
                Some("Qiabc<esc>Q:save-macro --all second<ret>:save-macro third<ret>"),
                Some(&|app| {
                    assert_eq!(status(app), "Saved macro 'third' for rust");
                    assert_eq!(
                        vortex_term::macros::saved::folder(&app.editor).path,
                        repo.macros()
                    );
                    assert_eq!(saved_in(&repo.macros().join("rust.toml")).len(), 2);
                    assert_eq!(saved_in(&repo.macros().join("all.toml")).len(), 1);
                    // excluded once, however many times it was saved; .gitignore is not touched
                    assert_eq!(
                        std::fs::read_to_string(repo.dir.path().join(".git/info/exclude"))
                            .unwrap(),
                        ".vortex/\n"
                    );
                    assert_eq!(
                        std::fs::read_to_string(repo.dir.path().join(".gitignore")).unwrap(),
                        "target\n"
                    );
                }),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_broken_macro_file_is_reported_with_its_line_and_not_written_over() -> anyhow::Result<()> {
    let repo = Repo::new("main.rs");
    let broken = "[[macro]]\nname = 'a'\nkeys = 'x\n";
    repo.write_macros("rust.toml", broken);
    let mut app = repo.app("\n", 0);
    test_key_sequences(
        &mut app,
        vec![
            (Some("Qixyz<esc>Q:save-macro b<ret>"), Some(&|app| {
                let message = status(app);
                assert!(message.contains("rust.toml:3:"), "{message}");
                assert_eq!(
                    std::fs::read_to_string(repo.macros().join("rust.toml")).unwrap(),
                    broken
                );
            })),
            // deleting from it doesn't crash either
            (Some(":delete-macro a<ret>"), Some(&|app| {
                assert!(app.editor.get_status().is_some());
            })),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_macro_with_keys_that_do_not_parse_is_an_error_at_its_line() -> anyhow::Result<()> {
    let repo = Repo::new("main.rs");
    repo.write_macros(
        "rust.toml",
        "[[macro]]\nname = 'ok'\nkeys = 'x'\n\n[[macro]]\nname = 'bad'\nkeys = '<nope'\n",
    );
    let mut app = repo.app("\n", 0);
    test_key_sequence(
        &mut app,
        Some("Qixyz<esc>Q:save-macro b<ret>"),
        Some(&|app| {
            let message = status(app);
            assert!(message.contains("rust.toml:5:"), "{message}");
            assert!(message.contains("'bad'"), "{message}");
        }),
        false,
    )
    .await
}
