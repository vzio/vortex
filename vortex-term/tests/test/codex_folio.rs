//! Codex (this fork): the Folio through the real editor (smoke test, extended below).

use std::time::Duration;

use vortex_term::application::Application;
use vortex_term::codex::{folio::FolioScreen, session};
use vortex_view::screen::ScreenKind;

use super::codex_bibliography::{cursor_is, cursor_to, open_codex, traits_fixture};
use super::codex_minimap::until;

fn folio_screen(app: &Application) -> Option<&FolioScreen> {
    app.editor
        .screens
        .iter()
        .find(|screen| screen.kind == ScreenKind::Folio)?
        .state::<FolioScreen>()
}

fn folio_paths() -> Vec<String> {
    session::with(|session| {
        let state = session.folio.as_ref()?;
        Some(state.folio.items.iter().map(|i| i.path.clone()).collect())
    })
    .flatten()
    .unwrap_or_default()
}

fn folio_links() -> Vec<String> {
    session::with(|session| {
        let state = session.folio.as_ref()?;
        Some(
            state
                .folio
                .links
                .iter()
                .map(|l| format!("{} {} {}", l.from, l.kind.label(), l.to))
                .collect(),
        )
    })
    .flatten()
    .unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn smoke_a_trait_with_its_implementations() {
    let mut fixture = traits_fixture(false, "src/shape.rs").await;
    open_codex(&mut fixture, "src/shape.rs").await;
    until(&mut fixture, "the cursor on the trait", |app| {
        cursor_is(app, "src/shape.rs > Shape")
    })
    .await;
    fixture.keys("I").await;
    until(&mut fixture, "the implementations on the Folio", |_| {
        folio_paths().len() >= 3
    })
    .await;
    until(&mut fixture, "the implements lines", |_| {
        folio_links()
            .iter()
            .filter(|l| l.contains("implements"))
            .count()
            >= 2
    })
    .await;
    fixture.harness.pump_for(Duration::from_millis(200)).await;
    let app = &fixture.harness.app;
    assert_eq!(
        app.editor.focused_screen().map(|s| s.kind),
        Some(ScreenKind::Codex),
        "the focus stays in Codex"
    );
    assert!(folio_screen(app).is_some());
    eprintln!("{:?}\n{:?}", folio_paths(), folio_links());
    eprintln!("{}", fixture.rows().join("\n"));
    // up to the folder, then the main file
    fixture.keys("h").await;
    cursor_to(&mut fixture, "src/main.rs").await;
    fixture.keys("f").await;
    until(&mut fixture, "main.rs on the Folio", |_| {
        folio_paths().contains(&"src/main.rs".to_string())
    })
    .await;
    // into the Folio: F focuses it
    fixture.keys("F").await;
    fixture.harness.pump_for(Duration::from_millis(100)).await;
    assert_eq!(
        fixture.harness.app.editor.focused_screen().map(|s| s.kind),
        Some(ScreenKind::Folio)
    );
    fixture.keys("h").await;
    fixture.harness.pump_for(Duration::from_millis(100)).await;
    eprintln!("{}", fixture.rows().join("\n"));
    // Esc closes the window, F in Codex shows the same Folio
    fixture.keys("<esc>").await;
    fixture.harness.pump_for(Duration::from_millis(100)).await;
    assert!(folio_screen(&fixture.harness.app).is_none());
    assert_eq!(folio_paths().len(), 4);
    fixture.keys("F").await;
    fixture.harness.pump_for(Duration::from_millis(200)).await;
    assert!(folio_screen(&fixture.harness.app).is_some());
    fixture.keys("d").await;
    fixture.harness.pump_for(Duration::from_millis(100)).await;
    assert_eq!(folio_paths().len(), 3);
    fixture.keys("<ret>").await;
    fixture.harness.pump_for(Duration::from_millis(200)).await;
    eprintln!("{}", fixture.rows().join("\n"));
    fixture.finish().await;
}
