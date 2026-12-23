//! `space H`: the inlay hints of the language servers, on and off for the session.

use serde_json::json;
use vortex_term::{application::Application, config::Config};

use crate::test::{
    debug::harness::Harness,
    fake_lsp::{fake_languages_toml, Script},
    helpers::{test_config, test_syntax_loader, AppBuilder},
};

/// The rows of the screen that show the hint.
fn hinted_rows(app: &Application) -> usize {
    let screen = app.screen();
    (0..screen.area.height)
        .map(|y| {
            let row: String = (0..screen.area.width)
                .map(|x| screen.get(x, y).map_or(" ", |cell| cell.symbol.as_str()))
                .collect();
            row.matches("let x: i32 = 1;").count()
        })
        .sum()
}

/// On, the hint shows in every window without another key; off, it is gone at once.
#[tokio::test(flavor = "multi_thread")]
async fn space_h_turns_inlay_hints_on_and_off() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    std::fs::create_dir(dir.path().join("src"))?;
    std::fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname = \"fake\"\n",
    )?;
    let file = dir.path().join("src/lib.rs");
    std::fs::write(&file, "fn f() {\n    let x = 1;\n}\n")?;

    let script = Script::new()
        .capabilities(json!({"inlayHintProvider": true}))
        .inlay_hints(
            "src/lib.rs",
            json!([{"position": {"line": 1, "character": 9}, "label": ": i32", "kind": 1}]),
        )
        .write(dir.path());

    let mut config: Config = test_config();
    config.editor.lsp.enable = true;
    let builder = AppBuilder::new()
        .with_config(config)
        .with_lang_loader(test_syntax_loader(Some(fake_languages_toml(
            &script, "rust",
        ))))
        .with_file(&file, None);
    let mut harness = Harness::new(builder)?;
    harness.app.resize_screen(100, 30);
    harness
        .until("the fake language server is initialized", |app| {
            app.editor
                .language_servers
                .iter_clients()
                .any(|client| client.is_initialized())
        })
        .await;
    harness.keys("<C-w>v").await?;
    assert_eq!(hinted_rows(&harness.app), 0);

    harness.keys("<space>H").await?;
    harness
        .until("the hint in both windows", |app| hinted_rows(app) == 2)
        .await;

    harness.keys("<space>H").await?;
    assert_eq!(hinted_rows(&harness.app), 0);
    assert!(!harness.app.editor.config().lsp.display_inlay_hints);
    harness.finish().await
}
