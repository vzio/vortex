//! Codex's spike screen (this fork, hidden): `:codex-spike` opens the map around the buffer's
//! file, `+` `-` step through the levels, `Esc` closes; the command is not offered by the
//! palette or the command line's completion. (Plain text files, no language server: the
//! scan's boxes only.)

use std::time::{Duration, Instant};

use vortex_codex_layout::Level;
use vortex_term::codex_spike::CodexSpike;
use vortex_view::screen::ScreenKind;

use super::git_log::{screen_rows, Session};
use super::helpers::{test_config, AppBuilder};

fn repo() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::create_dir_all(root.join("src/net")).unwrap();
    let body = "fn f() {\n    let x = 1;\n}\n".repeat(20);
    for file in [
        "src/main.txt",
        "src/lib.txt",
        "src/net/http.txt",
        "src/net/tcp.txt",
    ] {
        std::fs::write(root.join(file), &body).unwrap();
    }
    (dir, root)
}

fn level(session: &Session) -> Option<Level> {
    let screen = session.app.editor.focused_screen()?;
    (screen.kind == ScreenKind::Codex).then_some(())?;
    screen.state::<CodexSpike>().map(CodexSpike::level)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_spike_opens_steps_through_levels_and_closes() {
    let (_dir, root) = repo();
    let app = AppBuilder::new()
        .with_config(test_config())
        .with_file(root.join("src/net/http.txt"), None)
        .build()
        .unwrap();
    let mut session = Session::with_app(app);
    session.keys(":codex-spike<ret>").await;
    assert_eq!(level(&session), Some(Level::File));

    // the scan arrives: the header says the level and the focus
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        session.app.event_loop_until_idle(&mut session.input).await;
        let rows = screen_rows(&session.app);
        if rows
            .iter()
            .any(|row| row.contains("around src/net/http.txt"))
        {
            break;
        }
        assert!(Instant::now() < deadline, "no map:\n{}", rows.join("\n"));
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    session.keys("-").await;
    assert_eq!(level(&session), Some(Level::Neighborhood));
    session.keys("--").await;
    assert_eq!(level(&session), Some(Level::Repo));
    // (the far end stays)
    session.keys("-").await;
    assert_eq!(level(&session), Some(Level::Repo));
    session.keys("+").await;
    assert_eq!(level(&session), Some(Level::Folder));
    let rows = screen_rows(&session.app);
    assert!(
        rows.iter().any(|row| row.starts_with("folder (1/16)")),
        "{rows:#?}"
    );
    // panning is the spike's own: the buffer under it doesn't move
    session.keys("jjll").await;
    assert_eq!(level(&session), Some(Level::Folder));

    session.keys("<esc>").await;
    assert_eq!(level(&session), None);
    assert!(session.app.editor.focused_screen().is_none());
    assert!(session.app.editor.screens.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_spike_is_hidden_from_completion_and_the_palette() {
    let mut session = Session::new();
    session.keys(":codex-sp").await;
    let rows = screen_rows(&session.app);
    assert!(
        !rows.iter().any(|row| row.contains("codex-spike")),
        "{rows:#?}"
    );
    session.keys("<esc><space>?codex").await;
    let rows = screen_rows(&session.app);
    assert!(
        !rows.iter().any(|row| row.contains("codex-spike")),
        "{rows:#?}"
    );
}
