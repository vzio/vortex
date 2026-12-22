//! Codex (this fork) on a repository with a great many folders, most of them in submodules:
//! the screen must answer while the scan, the map and the facts load in the background, and a
//! nested repository (a folder with a `.git`) is a node scanned only when Codex focuses it.
//!
//! The responsiveness budget, for this debug build on a busy machine (the release build is
//! several times faster):
//!
//! * the map (the header and the cards) is on the screen within [`FIRST_FRAME`] of the start;
//! * every key (`?`, `Esc`, `j`, ...) is handled within [`KEY`], while the facts still load;
//! * `Esc` at the top and `V` close Codex at once: the screen is gone when the key returns.
//!
//! [`big_repo`] makes the repository, [`add_vendor`] only its `vendor/` folder.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::json;
use vortex_codex::model::{Model, Nested};
use vortex_core::Position;
use vortex_term::application::Application;

use super::codex_facts::Fixture;
use super::codex_streaming::{codex_of, place_of};
use super::debug::harness::Harness;
use super::fake_lsp::Script;
use super::helpers::{test_config, AppBuilder};

/// The map is drawn this long after the start, at most.
const FIRST_FRAME: Duration = Duration::from_secs(2);
/// A key is handled this long after it is sent, at most. (`Harness::keys` itself waits about
/// 250 ms for the editor to be idle: that is the floor of every measure here.)
const KEY: Duration = Duration::from_millis(500);

/// Submodules of the generated `vendor/` folder.
const SUBMODULES: usize = 40;
/// Folders of a submodule: `lib{a}` for `a < LIBS`, each with `mod{b}` for `b < MODS`.
const LIBS: usize = 20;
const MODS: usize = 19;
/// Folders of a submodule's own nested repository, `inner`.
const PARTS: usize = 8;

/// The folders [`add_vendor`] makes: a submodule, its `lib`s and `mod`s, its `inner` repository
/// with its parts, and the repository nested in that.
const FOLDERS_PER_SUBMODULE: usize = 1 + LIBS + LIBS * MODS + 1 + PARTS + 1;

/// Adds the folder `vendor/` to the repository at `root`: [`SUBMODULES`] submodules (`sub00`...,
/// each with a `.git` file of the kind `git submodule` writes, the first with a `.git`
/// directory like a clone), each with `lib{a}/mod{b}/f{c}.rs` (one to three small Rust files per
/// folder) and a nested repository `inner` (a `.git` file) of [`PARTS`] folders with another
/// one, `deeper`, in its first. Returns the number of folders made (about 16,000), none of
/// them `.git`.
pub(super) fn add_vendor(root: &Path) -> usize {
    let mut folders = 0;
    let mut dir = |path: &Path| {
        std::fs::create_dir_all(path).unwrap();
        folders += 1;
    };
    for n in 0..SUBMODULES {
        let sub = root.join(format!("vendor/sub{n:02}"));
        dir(&sub);
        if n == 0 {
            std::fs::create_dir_all(sub.join(".git")).unwrap();
            std::fs::write(sub.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        } else {
            std::fs::write(
                sub.join(".git"),
                format!("gitdir: ../../.git/modules/sub{n:02}\n"),
            )
            .unwrap();
        }
        for a in 0..LIBS {
            dir(&sub.join(format!("lib{a}")));
            for b in 0..MODS {
                let module = sub.join(format!("lib{a}/mod{b}"));
                dir(&module);
                for c in 0..1 + (a + b) % 3 {
                    std::fs::write(
                        module.join(format!("f{c}.rs")),
                        format!("pub fn f{a}_{b}_{c}() {{\n    let x = {c};\n}}\n"),
                    )
                    .unwrap();
                }
            }
        }
        let inner = sub.join("inner");
        dir(&inner);
        std::fs::write(inner.join(".git"), "gitdir: ../../../.git/modules/inner\n").unwrap();
        for part in 0..PARTS {
            let part = inner.join(format!("part{part}"));
            dir(&part);
            std::fs::write(part.join("x.rs"), "pub fn x() {}\n").unwrap();
        }
        let deeper = inner.join("part0/deeper");
        dir(&deeper);
        // (counted above: `inner/part0/deeper` replaces nothing: it is the last folder)
        std::fs::write(
            deeper.join(".git"),
            "gitdir: ../../../../.git/modules/deeper\n",
        )
        .unwrap();
        std::fs::write(deeper.join("y.rs"), "pub fn y() {}\n").unwrap();
    }
    folders
}

/// A repository with a few small files of its own (`src/`, a `Cargo.toml`, a README) and
/// `vendor/` of [`add_vendor`]: about 16,000 folders, nearly all inside submodules.
pub(super) struct BigRepo {
    /// Keeps the directory alive: it is deleted when this is dropped.
    pub _dir: tempfile::TempDir,
    pub root: PathBuf,
    /// The folders made, `src/` and `vendor/` included.
    pub folders: usize,
}

pub(super) fn big_repo() -> BigRepo {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    for name in ["main", "lib", "util"] {
        std::fs::write(
            root.join(format!("src/{name}.rs")),
            format!("pub fn {name}() {{\n    let x = 1;\n}}\n"),
        )
        .unwrap();
    }
    std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"big\"\n").unwrap();
    std::fs::write(root.join("README.md"), "# Big\n").unwrap();
    // `vendor/` itself, and `src/`
    let folders = add_vendor(&root) + 2;
    BigRepo {
        _dir: dir,
        root,
        folders,
    }
}

/// The model's paths of all files, relative to the root.
fn file_paths(model: &Model) -> Vec<PathBuf> {
    model.files().map(|id| model.path(id)).collect()
}

fn nested(app: &Application, path: &str) -> Option<Nested> {
    session_model(app, |model| {
        Some(model.node(model.find(Path::new(path))?).nested)
    })
    .flatten()
}

fn session_model<R>(app: &Application, f: impl FnOnce(&Model) -> R) -> Option<R> {
    vortex_term::codex::session::with(&app.editor, |s| s.model.as_ref().map(f)).flatten()
}

/// Pumps the harness (frames, background messages) until `check`, at most `within`.
async fn until(
    harness: &mut Harness,
    what: &str,
    within: Duration,
    check: impl Fn(&Application) -> bool,
) {
    let start = Instant::now();
    while !check(&harness.app) {
        assert!(
            start.elapsed() < within,
            "timed out ({within:?}) waiting for: {what}\n{}",
            harness.rows().join("\n")
        );
        harness.step(Duration::from_millis(10)).await;
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

/// How long the editor takes to handle the keys.
async fn timed(harness: &mut Harness, keys: &str) -> Duration {
    let start = Instant::now();
    harness.keys(keys).await.unwrap();
    start.elapsed()
}

#[test]
fn the_generated_repository_has_about_16000_folders_and_makes_quickly() {
    let start = Instant::now();
    let big = big_repo();
    let made = start.elapsed();
    assert_eq!(big.folders, SUBMODULES * FOLDERS_PER_SUBMODULE + 2);
    assert!((15_000..18_000).contains(&big.folders), "{}", big.folders);
    eprintln!("big repo: {} folders made in {made:?}", big.folders);
    // (the first run on a cold disk cache took 14 s)
    assert!(made < Duration::from_secs(60), "{made:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repository_of_16000_folders_opens_and_answers_at_once() -> anyhow::Result<()> {
    let big = big_repo();
    let start = Instant::now();
    let mut harness = Harness::new(
        AppBuilder::new()
            .with_config(test_config())
            .with_codex(Some(big.root.clone())),
    )?;
    until(&mut harness, "the map on the screen", FIRST_FRAME, |app| {
        vortex_term::codex::session::with(&app.editor, |s| s.map.is_some()) == Some(true)
            && place_of(app).is_some()
    })
    .await;
    let first = start.elapsed();
    harness.step(Duration::from_millis(50)).await;
    let header = harness.rows()[0].clone();
    assert!(!header.contains("scanning"), "{header}");
    eprintln!("first frame with the map: {first:?}");

    // keys: the help, out of the help, moves in the Index (down, into an item, back up), the
    // Atlas (`e`) with a zoom and the tree lines, and the Index again
    for keys in ["?", "<esc>", "j", "l", "h", "e", "+", "-", "t", "t", "e"] {
        let took = timed(&mut harness, keys).await;
        eprintln!("key {keys:?}: {took:?}");
        assert!(took < KEY, "{keys:?} took {took:?} (budget {KEY:?})");
    }
    assert!(codex_of(&harness.app).is_some());

    // `Esc` at the top leaves Codex at once
    let took = timed(&mut harness, "<esc>").await;
    assert!(
        codex_of(&harness.app).is_none(),
        "{}",
        harness.rows().join("\n")
    );
    assert!(harness.app.editor.focused_screen().is_none());
    assert!(took < KEY, "Esc took {took:?}");

    // so does `V`, on the repository opened again (the session is kept: faster)
    let took = timed(&mut harness, &format!(":codex {}<ret>", big.root.display())).await;
    assert!(codex_of(&harness.app).is_some(), "{took:?}");
    let took = timed(&mut harness, "V").await;
    assert!(
        codex_of(&harness.app).is_none(),
        "{}",
        harness.rows().join("\n")
    );
    assert!(took < KEY, "V took {took:?}");
    harness.finish().await
}

/// The repository's own code (3 files) in a repository with a server, `vendor/` added after the
/// server started and before Codex opens; the server answers `delay_ms` late.
async fn vendor_fixture(delay_ms: u64) -> Fixture {
    let script = move |_: &Path| {
        Script::new()
            .capabilities(json!({
                "documentSymbolProvider": true,
                "definitionProvider": true,
                "callHierarchyProvider": true,
            }))
            .delay("textDocument/documentSymbol", delay_ms)
            .delay("textDocument/definition", delay_ms)
            .delay("textDocument/prepareCallHierarchy", delay_ms)
    };
    let files = [
        (
            "src/main.rs",
            "use crate::lib::lib;\n\npub fn main() {\n    lib();\n}\n",
        ),
        ("src/lib.rs", "pub fn lib() {}\n"),
        ("src/util.rs", "pub fn util() {}\n"),
        ("README.md", "# Big\n"),
    ];
    let fixture = Fixture::start(&files, Some(&script), "src/main.rs", Position::new(2, 4)).await;
    add_vendor(&fixture.root);
    fixture
}

/// The uris of every request and notification the server got.
fn uris_seen(fixture: &Fixture) -> Vec<String> {
    fixture
        .log()
        .0
        .iter()
        .filter_map(|line| line.get("message"))
        .filter_map(|message| {
            let params = &message["params"];
            params["textDocument"]["uri"]
                .as_str()
                .or(params["item"]["uri"].as_str())
                .map(str::to_string)
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn keys_answer_while_the_facts_of_a_big_repository_load() {
    // the server holds every answer back 1.5 s: the jobs are pending during all of the keys
    let mut fixture = vendor_fixture(1500).await;
    let start = Instant::now();
    fixture.keys("V").await;
    until(
        &mut fixture.harness,
        "the map on the screen",
        FIRST_FRAME,
        |app| {
            vortex_term::codex::session::with(&app.editor, |s| s.map.is_some()) == Some(true)
                && place_of(app).is_some()
        },
    )
    .await;
    eprintln!("first frame with the map (server): {:?}", start.elapsed());
    let pending = vortex_term::codex::session::with(&fixture.harness.app.editor, |s| {
        s.progress().iter().any(|(done, total)| done < total)
    });
    assert_eq!(
        pending,
        Some(true),
        "the facts were already loaded:\n{}",
        fixture.rows().join("\n")
    );
    for keys in ["?", "<esc>", "j", "k", "l", "h", "J", "K"] {
        let took = timed(&mut fixture.harness, keys).await;
        eprintln!("key {keys:?} (facts loading): {took:?}");
        assert!(took < KEY, "{keys:?} took {took:?} (budget {KEY:?})");
    }
    // `V` out of Codex at once, with the facts still loading
    let took = timed(&mut fixture.harness, "V").await;
    assert!(codex_of(&fixture.harness.app).is_none());
    assert!(took < KEY, "V took {took:?}");
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn submodules_are_nodes_scanned_only_when_focused() {
    let mut fixture = vendor_fixture(0).await;
    let root = fixture.root.clone();
    fixture.keys("V").await;
    fixture
        .until_model("the scan", |model, _| {
            model.find(Path::new("vendor")).is_some()
        })
        .await;

    // the submodules are nodes, none of their files are in the model
    assert_eq!(
        nested(&fixture.harness.app, "vendor/sub05"),
        Some(Nested::Unscanned)
    );
    assert_eq!(
        nested(&fixture.harness.app, "vendor/sub00"),
        Some(Nested::Unscanned),
        "a `.git` directory counts too"
    );
    assert_eq!(nested(&fixture.harness.app, "vendor"), Some(Nested::No));
    let files = session_model(&fixture.harness.app, file_paths).unwrap();
    assert!(
        files.iter().all(|path| !path.starts_with("vendor")),
        "files of the submodules before focusing: {:?}",
        files
            .iter()
            .filter(|path| path.starts_with("vendor"))
            .take(3)
            .collect::<Vec<_>>()
    );
    assert!(session_model(&fixture.harness.app, |m| m
        .find(Path::new("vendor/sub05/lib0"))
        .is_none())
    .unwrap());

    // the cursor on one: the info line says it is not scanned
    fixture.keys("ssub05<ret>").await;
    let deadline = Instant::now() + Duration::from_secs(20);
    while place_of(&fixture.harness.app) != Some(("vendor".into(), "vendor/sub05".into())) {
        fixture.harness.pump_for(Duration::from_millis(30)).await;
        assert!(
            Instant::now() < deadline,
            "{:?}\n{}",
            place_of(&fixture.harness.app),
            fixture.rows().join("\n")
        );
    }
    fixture.harness.pump_for(Duration::from_millis(200)).await;
    let rows = fixture.rows().join("\n");
    assert!(rows.contains("repository, not scanned"), "{rows}");
    // and still nothing in it
    assert_eq!(
        nested(&fixture.harness.app, "vendor/sub05"),
        Some(Nested::Unscanned)
    );
    // the server was asked about no file of `vendor/` so far
    assert!(
        uris_seen(&fixture)
            .iter()
            .all(|uri| !uri.contains("/vendor/")),
        "{:#?}",
        uris_seen(&fixture)
    );

    // Enter focuses it: its files are scanned in the background and appear
    fixture.keys("<ret>").await;
    fixture
        .until_model("the files of sub05", |model, _| {
            model
                .file(Path::new("vendor/sub05/lib0/mod0/f0.rs"))
                .is_some()
                && model
                    .file(Path::new("vendor/sub05/lib19/mod18/f0.rs"))
                    .is_some()
        })
        .await;
    assert_eq!(
        nested(&fixture.harness.app, "vendor/sub05"),
        Some(Nested::Scanned)
    );
    // its own repositories stay unscanned, and so do its siblings
    assert_eq!(
        nested(&fixture.harness.app, "vendor/sub05/inner"),
        Some(Nested::Unscanned)
    );
    assert!(session_model(&fixture.harness.app, |m| m
        .find(Path::new("vendor/sub05/inner/part0"))
        .is_none())
    .unwrap());
    assert_eq!(
        nested(&fixture.harness.app, "vendor/sub06"),
        Some(Nested::Unscanned)
    );
    let files = session_model(&fixture.harness.app, file_paths).unwrap();
    assert!(
        files
            .iter()
            .filter(|path| path.starts_with("vendor"))
            .all(|path| path.starts_with("vendor/sub05") && !path.starts_with("vendor/sub05/inner")),
        "only the focused submodule's own files: {:?}",
        files.iter().filter(|p| p.starts_with("vendor") && !p.starts_with("vendor/sub05")).take(3).collect::<Vec<_>>()
    );
    // the map places them (the drawn text has its folders), and the server is never asked about
    // a file of another submodule, nor of the nested repository inside this one
    // (the drawn text lists the `lib`s and, under them, their `mod` folders)
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        fixture.harness.pump_for(Duration::from_millis(50)).await;
        let rows = fixture.rows().join("\n");
        if rows.contains("lib1") && rows.contains("mod0/") {
            break;
        }
        assert!(Instant::now() < deadline, "{rows}");
    }
    fixture.harness.pump_for(Duration::from_millis(500)).await;
    for uri in uris_seen(&fixture) {
        if let Some(inside) = uri.strip_prefix(&format!("file://{}/vendor/", root.display())) {
            assert!(
                inside.starts_with("sub05/") && !inside.starts_with("sub05/inner"),
                "request for {uri}"
            );
        }
    }
    fixture.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_path_inside_a_submodule_opens_codex_on_that_repository() -> anyhow::Result<()> {
    // `find_workspace` takes the nearest `.git`: a file of a submodule is in the submodule's
    // repository, which is Codex's own (a session of its own, its files scanned at once)
    let big = big_repo();
    let file = big.root.join("vendor/sub07/lib3/mod4/f1.rs");
    let mut harness = Harness::new(
        AppBuilder::new()
            .with_config(test_config())
            .with_codex(Some(file.clone())),
    )?;
    until(&mut harness, "the place", Duration::from_secs(20), |app| {
        place_of(app) == Some(("lib3/mod4/f1.rs".into(), "lib3/mod4/f1.rs".into()))
    })
    .await;
    let root = vortex_term::codex::session::with(&harness.app.editor, |s| s.root.clone()).unwrap();
    assert_eq!(root, big.root.join("vendor/sub07"));
    // the repository inside this one is a node, unscanned
    assert_eq!(nested(&harness.app, "inner"), Some(Nested::Unscanned));
    harness.finish().await
}
