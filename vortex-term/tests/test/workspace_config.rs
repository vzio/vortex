//! A workspace's `.vortex/` configuration: what is said about it at startup, and what
//! `vx --health` reads of it.
//!
//! Each test keeps its trust in a data directory of its own.

use std::path::{Path, PathBuf};

use vortex_loader::workspace_trust::WorkspaceTrust;

use super::git_log::{status, Repo, Session};
use super::helpers::{test_config, AppBuilder};

fn make_workspace(parent: &Path) -> PathBuf {
    let work = parent.join("work");
    std::fs::create_dir_all(work.join(".vortex")).unwrap();
    std::fs::write(work.join(".vortex").join("config.toml"), "[editor]\n").unwrap();
    std::fs::write(work.join("a.txt"), "a\n").unwrap();
    work
}

/// The message that the configuration changed since it was trusted is not covered by the number
/// of files loaded.
#[tokio::test(flavor = "multi_thread")]
async fn a_changed_workspace_config_is_said_at_startup() {
    let Some(work) = Repo::enter_with(
        module_path!(),
        "a_changed_workspace_config_is_said_at_startup",
        make_workspace,
    ) else {
        return;
    };
    // (the test is alone in its process)
    std::env::set_var("XDG_DATA_HOME", work.join("data"));
    WorkspaceTrust::new(Default::default()).trust(&work);
    std::fs::write(
        work.join(".vortex").join("config.toml"),
        "[editor]\nscrolloff = 1\n",
    )
    .unwrap();

    let app = AppBuilder::new()
        .with_config(test_config())
        .with_file(work.join("a.txt"), None)
        .build()
        .unwrap();
    let mut session = Session::with_app(app);
    session.first_frame().await;
    assert!(
        status(&session.app).contains("changed since `:workspace-trust`"),
        "{}",
        status(&session.app)
    );
}
