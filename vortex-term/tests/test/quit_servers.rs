//! What the language servers hear of a save that finishes while the editor quits.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use serde_json::{json, Value};

use super::{
    debug::harness::Harness,
    fake_lsp::{fake_languages_toml, Log, Script},
    helpers::{test_config, test_syntax_loader, AppBuilder},
};

struct Fixture {
    harness: Harness,
    log: PathBuf,
    file: PathBuf,
    _dir: tempfile::TempDir,
}

/// An editor on `lib.rs`, whose server `script` describes, once the server has it open and
/// watches the files.
async fn fixture(script: Script) -> anyhow::Result<Fixture> {
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("Cargo.toml"), "[package]\nname = \"x\"\n")?;
    let file = std::fs::canonicalize(dir.path())?.join("lib.rs");
    std::fs::write(&file, "fn main() {}\n")?;
    let script = script
        .capabilities(json!({"textDocumentSync": {"openClose": true, "change": 1, "save": true}}))
        .watch_files("**/*.rs");
    let path = script.write(dir.path());
    let mut config = test_config();
    config.editor.lsp.enable = true;
    let builder = AppBuilder::new()
        .with_config(config)
        .with_lang_loader(test_syntax_loader(Some(fake_languages_toml(&path, "rust"))))
        .with_file(&file, None);
    let mut fixture = Fixture {
        harness: Harness::new(builder)?,
        log: Script::log_path(dir.path()),
        file,
        _dir: dir,
    };
    let log = fixture.log.clone();
    let opened = move |_: &_| Log::load(&log).count("textDocument/didOpen") > 0;
    fixture.harness.until("the file is open", opened).await;
    Ok(fixture)
}

/// What the server heard about the saved file, once it was told to exit.
async fn heard(fixture: &Fixture) -> Vec<(String, Value)> {
    let start = Instant::now();
    loop {
        let log = Log::load(&fixture.log);
        if log.count("exit") > 0 || start.elapsed() > Duration::from_secs(5) {
            return log
                .0
                .iter()
                .filter_map(|line| line.get("message"))
                .filter_map(|message| {
                    let method = message["method"].as_str()?;
                    ["textDocument/didSave", "workspace/didChangeWatchedFiles"]
                        .contains(&method)
                        .then(|| (method.to_string(), message["params"].clone()))
                })
                .collect();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_save_while_quitting_is_told_like_any_other() -> anyhow::Result<()> {
    // several times: what is lost may depend on which task runs first
    for _ in 0..10 {
        let mut fixture = fixture(Script::new()).await?;
        // the registration is answered once the editor took it in
        let log = fixture.log.clone();
        let registered = move |_: &_| {
            let log = Log::load(&log);
            log.0.iter().any(|line| line["message"]["id"] == "watch")
        };
        fixture
            .harness
            .until("the files are watched", registered)
            .await;
        fixture.harness.keys("i// <esc>:wq<ret>").await?;
        assert!(fixture.harness.app.editor.should_close());
        assert!(fixture.harness.app.close().await.is_empty());
        let heard = heard(&fixture).await;
        let methods: Vec<_> = heard.iter().map(|(method, _)| method.as_str()).collect();
        assert_eq!(
            methods,
            ["textDocument/didSave", "workspace/didChangeWatchedFiles"],
            "{heard:?}"
        );
        assert!(heard[1].1.to_string().contains("lib.rs"), "{heard:?}");
        assert!(std::fs::read_to_string(&fixture.file)?.starts_with("// "));
    }
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_reads_nothing_does_not_hold_the_exit() -> anyhow::Result<()> {
    let mut fixture = fixture(Script::new().deaf(60_000)).await?;
    // more than a pipe holds, so that writing to the server waits for it
    std::fs::write(&fixture.file, "// a line of the file\n".repeat(20_000))?;
    fixture.harness.keys(":reload<ret>i// <esc>").await?;
    let start = Instant::now();
    fixture.harness.keys(":wq<ret>").await?;
    fixture.harness.app.close().await;
    // it would be a minute
    assert!(
        start.elapsed() < Duration::from_secs(20),
        "{:?}",
        start.elapsed()
    );
    assert!(std::fs::read_to_string(&fixture.file)?.starts_with("// // "));
    Ok(())
}
