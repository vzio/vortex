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
    let mut app = user_app(&file, "#[|]#\n", 0);
    test_key_sequences(
        &mut app,
        vec![
            (Some("Qixyz<esc>Q"), None),
            (
                Some(":save-macro say xyz<ret>"),
                Some(&|app| {
                    assert_eq!(status(app), "Saved macro 'say xyz' for rust");
                    assert_eq!(vortex_term::macros::saved::folder(&app.editor).path, macros);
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
    let mut app = user_app(&file, "#[|]#\n", 0);
    test_key_sequences(
        &mut app,
        vec![
            (Some("Qixyz<esc>Q"), None),
            (
                Some(":save-macro --all everywhere<ret>"),
                Some(&|app| {
                    assert_eq!(status(app), "Saved macro 'everywhere' for every language");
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
    let mut app = user_app(&file, "#[|]#\n", 0);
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
    let mut app = user_app(&file, "#[|]#\n", 0);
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
                    assert_eq!(
                        text.lines().filter(|l| *l == "[[macro]]").count(),
                        2,
                        "{text}"
                    );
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

// `"b` is spent by the `:` key (EditorView takes `selected_register` into the command's context
// and `command_mode` doesn't put it back), so `:save-macro` sees no register and saves `@`.
#[ignore = "bug: `\"b:save-macro name` saves the macro of `@`, not of `b`: `:` spends the register"]
#[tokio::test(flavor = "multi_thread")]
async fn save_macro_takes_the_register_typed_before_it() -> anyhow::Result<()> {
    let _user = USER.lock().await;
    let macros = user_macros();
    let (_dir, file) = scratch("main.rs");
    let mut app = user_app(&file, "#[|]#\n", 0);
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
    let mut app = user_app(&file, "#[|]#\n", 0);
    test_key_sequence(
        &mut app,
        Some(":save-macro nothing<ret>"),
        Some(&|app| {
            assert_eq!(
                status(app),
                "'save-macro': Register [@] empty: record a macro first"
            );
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
    let mut app = user_app(&file, "#[|]#\n", 0);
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
                Some(&|app| assert_eq!(status(app), "'delete-macro': No saved macro 'two' here")),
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
    let mut app = repo.app("#[|]#\n", 0);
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
async fn the_repo_location_writes_in_the_repository_and_excludes_it_from_git() -> anyhow::Result<()>
{
    let repo = Repo::new("main.rs");
    std::fs::write(repo.dir.path().join(".gitignore"), "target\n")?;
    let mut app = repo.app("#[|]#\n", 0);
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
                        std::fs::read_to_string(repo.dir.path().join(".git/info/exclude")).unwrap(),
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
async fn a_broken_macro_file_is_reported_with_its_line_and_not_written_over() -> anyhow::Result<()>
{
    let repo = Repo::new("main.rs");
    let broken = "[[macro]]\nname = 'a'\nkeys = 'x\n";
    repo.write_macros("rust.toml", broken);
    let mut app = repo.app("#[|]#\n", 0);
    test_key_sequences(
        &mut app,
        vec![
            (
                Some("Qixyz<esc>Q:save-macro b<ret>"),
                Some(&|app| {
                    let message = status(app);
                    assert!(message.contains("rust.toml:3:"), "{message}");
                    assert_eq!(
                        std::fs::read_to_string(repo.macros().join("rust.toml")).unwrap(),
                        broken
                    );
                }),
            ),
            // deleting from it doesn't crash either
            (
                Some(":delete-macro a<ret>"),
                Some(&|app| {
                    assert!(app.editor.get_status().is_some());
                }),
            ),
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
    let mut app = repo.app("#[|]#\n", 0);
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

// ---------------------------------------------------------------- `space a`

/// The editor on `file` (a repository's), its screen sized, ready for `space a`.
async fn actions_harness(repo: &Repo, speed: u32) -> anyhow::Result<Harness> {
    let mut harness = Harness::new(repo.builder(speed))?;
    harness.app.resize_screen(100, 30);
    harness.pump_for(Duration::from_millis(50)).await;
    harness.keys("<esc>").await?;
    Ok(harness)
}

fn macro_rows(harness: &Harness) -> Vec<String> {
    harness
        .rows()
        .into_iter()
        .filter(|row| row.contains("macro - "))
        .collect()
}

/// The titles of the saved macros the menu shows, in order (`macro - one`, `macro - one (watch)`).
fn macro_titles(harness: &Harness) -> Vec<String> {
    macro_rows(harness)
        .iter()
        .map(|row| {
            let start = row.find("macro - ").unwrap();
            let rest = &row[start..];
            let end = rest.find("  ").unwrap_or(rest.len());
            let title = rest[..end].trim_end();
            // (the source column follows the title after one space at least)
            title.strip_suffix(" macro").unwrap_or(title).to_owned()
        })
        .collect()
}

const ONE: &str = "[[macro]]\nname = 'one'\nkeys = 'ione<esc>'\n";

#[tokio::test(flavor = "multi_thread")]
async fn space_a_lists_a_macro_of_the_language_with_its_watch_twin() -> anyhow::Result<()> {
    let repo = Repo::new("main.rs");
    repo.write_macros("rust.toml", ONE);
    let mut harness = actions_harness(&repo, 0).await?;
    harness.keys("<space>a").await?;
    harness.pump_for(Duration::from_millis(200)).await;
    assert_eq!(
        macro_titles(&harness),
        vec!["macro - one", "macro - one (watch)"],
        "{}",
        harness.rows().join("\n")
    );
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_source_of_a_saved_macro_in_the_menu_is_macro() -> anyhow::Result<()> {
    let repo = Repo::new("main.rs");
    repo.write_macros("rust.toml", ONE);
    let mut harness = actions_harness(&repo, 0).await?;
    harness.keys("<space>a").await?;
    harness.pump_for(Duration::from_millis(200)).await;
    let rows = macro_rows(&harness);
    assert_eq!(rows.len(), 2, "{}", harness.rows().join("\n"));
    for row in &rows {
        let after_title = row.split("macro - ").nth(1).unwrap();
        assert!(
            after_title
                .trim_end_matches(|c: char| !c.is_alphanumeric())
                .ends_with("macro"),
            "{row:?}"
        );
    }
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn space_a_does_not_list_the_macros_of_another_language() -> anyhow::Result<()> {
    let repo = Repo::new("main.rs");
    repo.write_macros("rust.toml", ONE);
    repo.write_macros(
        "python.toml",
        "[[macro]]\nname = 'snake'\nkeys = 'isnake<esc>'\n",
    );
    let mut harness = actions_harness(&repo, 0).await?;
    harness.keys("<space>a").await?;
    harness.pump_for(Duration::from_millis(200)).await;
    let titles = macro_titles(&harness);
    assert!(
        titles.iter().any(|title| title == "macro - one"),
        "{titles:?}"
    );
    assert!(
        !titles.iter().any(|title| title.contains("snake")),
        "{titles:?}"
    );
    harness.finish().await
}

/// `file` has a macro of its own language and one for all: both show, its own first.
async fn own_then_all(file: &str, language_file: &str) -> anyhow::Result<()> {
    let repo = Repo::new(file);
    repo.write_macros(
        "all.toml",
        "[[macro]]\nname = 'everywhere'\nkeys = 'ieverywhere<esc>'\n",
    );
    repo.write_macros(
        language_file,
        "[[macro]]\nname = 'own'\nkeys = 'iown<esc>'\n",
    );
    let mut harness = actions_harness(&repo, 0).await?;
    harness.keys("<space>a").await?;
    harness.pump_for(Duration::from_millis(200)).await;
    assert_eq!(
        macro_titles(&harness),
        vec![
            "macro - own",
            "macro - own (watch)",
            "macro - everywhere",
            "macro - everywhere (watch)"
        ],
        "{file}\n{}",
        harness.rows().join("\n")
    );
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn an_all_macro_shows_in_a_rust_file_after_the_rust_ones() -> anyhow::Result<()> {
    own_then_all("main.rs", "rust.toml").await
}

#[tokio::test(flavor = "multi_thread")]
async fn an_all_macro_shows_in_a_python_file_after_the_python_ones() -> anyhow::Result<()> {
    own_then_all("script.py", "python.toml").await
}

#[tokio::test(flavor = "multi_thread")]
async fn saved_macros_come_with_the_built_in_actions() -> anyhow::Result<()> {
    let repo = Repo::new("notes.md");
    std::fs::write(&repo.file, "- [ ] task\n")?;
    repo.write_macros("markdown.toml", ONE);
    let mut harness = actions_harness(&repo, 0).await?;
    harness.keys("<space>a").await?;
    harness.pump_for(Duration::from_millis(200)).await;
    let rows = harness.rows();
    let toggle = rows.iter().position(|row| row.contains("Toggle task"));
    let saved = rows.iter().position(|row| row.contains("macro - one"));
    assert!(toggle.is_some() && saved.is_some(), "{}", rows.join("\n"));
    // (priority 0: after the built-in actions)
    assert!(toggle < saved, "{}", rows.join("\n"));
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn picking_a_saved_macro_plays_it() -> anyhow::Result<()> {
    let repo = Repo::new("main.rs");
    repo.write_macros("rust.toml", ONE);
    let mut harness = actions_harness(&repo, 0).await?;
    harness.keys("<space>a").await?;
    harness.pump_for(Duration::from_millis(200)).await;
    harness.keys("<ret>").await?;
    harness
        .until("the macro played", |app| text(app) == "one")
        .await;
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn picking_the_watch_entry_plays_it_animated_even_at_speed_0() -> anyhow::Result<()> {
    frames::take();
    let repo = Repo::new("main.rs");
    repo.write_macros("rust.toml", ONE);
    let mut harness = actions_harness(&repo, 0).await?;
    harness.keys("<space>a").await?;
    harness.pump_for(Duration::from_millis(200)).await;
    harness.keys("<down><ret>").await?;
    harness
        .until("the macro played", |app| text(app) == "one")
        .await;
    // `ione<esc>`: 5 steps, 4 frames while it plays and one at the end
    assert_eq!(frames::take().len(), 5);
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_broken_file_in_space_a_is_an_error_with_its_line_and_the_other_actions_stay(
) -> anyhow::Result<()> {
    let repo = Repo::new("notes.md");
    std::fs::write(&repo.file, "- [ ] task\n")?;
    repo.write_macros("markdown.toml", "[[macro]]\nname = 'a'\nkeys = 'x\n");
    let mut harness = actions_harness(&repo, 0).await?;
    harness.keys("<space>a").await?;
    harness.pump_for(Duration::from_millis(200)).await;
    let message = status(&harness.app);
    assert!(message.contains("markdown.toml:3:"), "{message}");
    let rows = harness.rows();
    assert!(
        rows.iter().any(|row| row.contains("Toggle task")),
        "{}",
        rows.join("\n")
    );
    assert!(macro_rows(&harness).is_empty());
    harness.finish().await
}

// `macros::actions` sets the file error while the actions are gathered; `code_action` then finds
// nothing else to offer and its "No actions here" error replaces it.
#[ignore = "bug: with nothing else to offer, `space a` shows \"No actions here\" instead of the macro file's `<file>:<line>:` error"]
#[tokio::test(flavor = "multi_thread")]
async fn a_broken_file_alone_in_space_a_does_not_crash_and_says_what_is_wrong() -> anyhow::Result<()>
{
    // nothing else is offered in a Rust file: the error must still name the file and the line
    let repo = Repo::new("main.rs");
    repo.write_macros("rust.toml", "[[macro]]\nname = 'a'\nkeys = 'x\n");
    let mut harness = actions_harness(&repo, 0).await?;
    harness.keys("<space>a").await?;
    harness.pump_for(Duration::from_millis(200)).await;
    let message = status(&harness.app);
    assert!(message.contains("rust.toml:3:"), "{message}");
    harness.finish().await
}

// ---------------------------------------------------------------- the literal register

fn rust_app(input: &str, speed: u32) -> (tempfile::TempDir, Application) {
    let (dir, file) = scratch("main.rs");
    let app = user_app(&file, input, speed);
    (dir, app)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_literal_replay_adds_no_auto_pairs() -> anyhow::Result<()> {
    // typing `(` in Rust adds `)`: the replay of a yanked `(` must not
    let (_dir, mut app) = rust_app("#[f(a|]#\n\n", 0);
    test_key_sequences(
        &mut app,
        vec![
            (Some("\"=yQ\"=pQ"), None),
            (
                // (the second line gets the text from the macro)
                Some("jq"),
                Some(&|app| assert_eq!(text(app), "f(af(a\n\nf(a")),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_literal_replay_adds_no_indentation() -> anyhow::Result<()> {
    // yank text with a newline and indentation; typed, the new line would be indented more
    let (_dir, mut app) = rust_app("fn m() {\n    #[a(\nb|]#\n}\n", 0);
    test_key_sequences(
        &mut app,
        vec![
            (Some("\"=yQ\"=pQ"), None),
            (
                Some("ggq"),
                Some(&|app| {
                    // the yanked text, exactly, pasted after the cursor on the first character
                    assert!(text(app).starts_with("fa(\nb"), "{:?}", text(app));
                }),
            ),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_literal_keeps_one_value_per_cursor() -> anyhow::Result<()> {
    let mut app = app_with_speed("#(a|)# #[b|]# c d\n", 0)?;
    test_key_sequence(
        &mut app,
        Some("\"=yQ\"=pQ"),
        Some(&|app| {
            let keys = app.editor.registers.first('@', &app.editor).unwrap();
            assert_eq!(keys, "<paste_after \"a\" \"b\">");
        }),
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn replaying_gives_each_cursor_its_recorded_value_whatever_the_register_holds_now(
) -> anyhow::Result<()> {
    let mut app = app_with_speed("#(a|)# #[b|]# c d\n", 0)?;
    test_key_sequences(
        &mut app,
        vec![
            // record the paste, undo it, put "c" and "d" in the register, select them
            (Some("\"=yQ\"=pQu%s[cd]<ret>\"=y"), None),
            (Some("q"), Some(&|app| assert_eq!(text(app), "a b ca db\n"))),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_literal_register_pastes_like_any_register_outside_recording() -> anyhow::Result<()> {
    let mut app = app_with_speed("#[ab|]#\n", 0)?;
    test_key_sequence(
        &mut app,
        Some("\"=y\"=p\"=P"),
        Some(&|app| {
            assert_eq!(text(app), "ababab\n");
            // nothing was recording: no macro in the register
            assert!(app.editor.registers.first('@', &app.editor).is_none());
        }),
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn insert_register_records_the_text_as_a_literal() -> anyhow::Result<()> {
    let mut app = app_with_speed("#[ab|]#\n", 0)?;
    test_key_sequence(
        &mut app,
        Some("\"=yQi<C-r>=<esc>Q"),
        Some(&|app| {
            let keys = app.editor.registers.first('@', &app.editor).unwrap();
            assert_eq!(keys, "i<insert_register \"ab\"><esc>");
        }),
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn replace_with_yanked_records_the_text_as_a_literal() -> anyhow::Result<()> {
    let mut app = app_with_speed("#[ab|]# cd\n", 0)?;
    test_key_sequence(
        &mut app,
        Some("\"=yQw\"=RQ"),
        Some(&|app| {
            let keys = app.editor.registers.first('@', &app.editor).unwrap();
            assert_eq!(keys, "w<replace_with_yanked \"ab\">");
        }),
        false,
    )
    .await
}

// ---------------------------------------------------------------- playback

/// An editor playing macros: `input` in a buffer, the macro register holding `keys`.
async fn playing(input: &str, speed: u32, keys: &str) -> anyhow::Result<Harness> {
    frames::take();
    let builder = AppBuilder::new()
        .with_config(config_with_speed(speed))
        .with_input_text(input);
    let mut harness = Harness::new(builder)?;
    harness.app.resize_screen(100, 30);
    harness.pump_for(Duration::from_millis(50)).await;
    harness.keys("<esc>").await?;
    harness
        .app
        .editor
        .registers
        .write('@', vec![keys.to_owned()])
        .unwrap();
    Ok(harness)
}

fn playing_now(harness: &Harness) -> bool {
    harness.app.editor.macro_playback.is_some()
}

#[tokio::test(flavor = "multi_thread")]
async fn at_speed_20_one_frame_is_drawn_per_step() -> anyhow::Result<()> {
    // 6 steps: the first 5 are drawn as they play, the last when the macro finishes
    let mut harness = playing("#[a|]#bcdef\n", 20, "~l~l~l").await?;
    harness.keys("q").await?;
    assert_eq!(text(&harness.app), "ABCdef\n");
    assert_eq!(
        frames::take(),
        vec!["Abcdef\n", "Abcdef\n", "ABcdef\n", "ABcdef\n", "ABCdef\n", "ABCdef\n"]
    );
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn speed_0_draws_no_frames() -> anyhow::Result<()> {
    let mut harness = playing("#[a|]#bcdef\n", 0, "~l~l~l").await?;
    harness.keys("q").await?;
    assert_eq!(text(&harness.app), "ABCdef\n");
    assert!(frames::take().is_empty());
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn macro_watch_draws_frames_even_at_speed_0() -> anyhow::Result<()> {
    let mut harness = playing("#[a|]#bcdef\n", 0, "~l~l").await?;
    harness.keys(":macro-watch<ret>").await?;
    assert_eq!(text(&harness.app), "ABcdef\n");
    assert_eq!(frames::take().len(), 4);
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn esc_stops_a_macro_midway_and_u_returns_to_the_text_before_it() -> anyhow::Result<()> {
    let before = "a\n".repeat(10);
    // 20 steps at 5 a second: 4 seconds, and `Esc` comes after about half a second
    let mut harness = playing(&format!("#[a|]#\n{}", &before[2..]), 5, &"~j".repeat(10)).await?;
    harness.send("q")?;
    harness.pump_for(Duration::from_millis(500)).await;
    assert!(playing_now(&harness));
    // the mode bar of the playing macro
    let rows = harness.rows().join("\n");
    assert!(rows.contains("MACRO [@]") && rows.contains("Esc"), "{rows}");
    harness.send("<esc>")?;
    harness.step(Duration::from_millis(300)).await;
    assert!(!playing_now(&harness));
    let stopped = text(&harness.app);
    assert_ne!(stopped, before);
    assert!(stopped.starts_with("A\n"), "{stopped:?}");
    assert!(stopped.ends_with("a\n"), "{stopped:?}");
    // nothing more happens
    harness.pump_for(Duration::from_millis(500)).await;
    assert_eq!(text(&harness.app), stopped);
    // what it did is one undo step
    harness.keys("u").await?;
    assert_eq!(text(&harness.app), before);
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn two_separate_edits_of_a_macro_are_one_undo_step() -> anyhow::Result<()> {
    for speed in [0, 20] {
        let mut harness = playing("#[a|]#b\ncd\nef\n", speed, "~j~").await?;
        harness.keys("q").await?;
        assert_eq!(text(&harness.app), "Ab\nCd\nef\n", "speed {speed}");
        harness.keys("u").await?;
        assert_eq!(text(&harness.app), "ab\ncd\nef\n", "speed {speed}");
        harness.finish().await?;
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_count_plays_the_macro_that_many_times_animated_as_one_undo_step() -> anyhow::Result<()> {
    let mut harness = playing("#[a|]#bcdef\n", 20, "~l").await?;
    harness.keys("3q").await?;
    assert_eq!(text(&harness.app), "ABCdef\n");
    // 6 steps, drawn one by one
    assert_eq!(frames::take().len(), 6);
    harness.keys("u").await?;
    assert_eq!(text(&harness.app), "abcdef\n");
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn esc_stops_every_repeat_of_a_counted_macro() -> anyhow::Result<()> {
    let mut harness = playing("#[a|]#bcdefghij\n", 5, "~l~l").await?;
    harness.send("5q")?;
    harness.pump_for(Duration::from_millis(500)).await;
    assert!(playing_now(&harness));
    harness.send("<esc>")?;
    harness.step(Duration::from_millis(300)).await;
    assert!(!playing_now(&harness));
    let stopped = text(&harness.app);
    assert!(
        stopped.starts_with('A') && stopped != "ABCDEFGHIj\n",
        "{stopped:?}"
    );
    harness.pump_for(Duration::from_millis(600)).await;
    assert_eq!(text(&harness.app), stopped);
    harness.keys("u").await?;
    assert_eq!(text(&harness.app), "abcdefghij\n");
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_mode_bar_is_gone_once_the_macro_finished() -> anyhow::Result<()> {
    let mut harness = playing("#[a|]#bcdef\n", 20, "~l~l").await?;
    harness.send("q")?;
    harness.step(Duration::from_millis(20)).await;
    assert!(playing_now(&harness));
    assert_eq!(vortex_term::ui::modebar::height(&harness.app.editor), 1);
    harness.keys("").await?;
    harness
        .until("the macro finished", |app| {
            app.editor.macro_playback.is_none()
        })
        .await;
    assert_eq!(vortex_term::ui::modebar::height(&harness.app.editor), 0);
    harness.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_macro_can_play_another_register_inside_it() -> anyhow::Result<()> {
    let mut harness = playing("#[a|]#bcdef\n", 20, "~l\"aq~").await?;
    harness
        .app
        .editor
        .registers
        .write('a', vec!["~l".to_owned()])
        .unwrap();
    harness.keys("q").await?;
    assert_eq!(text(&harness.app), "ABCdef\n");
    assert!(harness.app.editor.macro_replaying.is_empty());
    harness.keys("u").await?;
    assert_eq!(text(&harness.app), "abcdef\n");
    harness.finish().await
}

// ---------------------------------------------------------------- the rename

#[test]
fn the_code_action_command_is_described_as_an_action() {
    let doc = vortex_term::commands::MappableCommand::code_action.doc();
    assert!(doc.starts_with("Pick an action"), "{doc}");
    assert!(!doc.to_lowercase().contains("code action"), "{doc}");
}
