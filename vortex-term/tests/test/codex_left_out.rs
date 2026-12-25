//! Codex: generated and vendored code weighs nothing in the Index: by the settings' patterns, by the
//! lockfiles, and by git's attributes.

use std::path::Path;

use vortex_core::Position;

use super::codex_facts::Fixture;
use super::codex_index::{column, settled};
use super::codex_minimap::until;

#[tokio::test(flavor = "multi_thread")]
async fn patterns_lockfiles_and_attributes_keep_code_out_of_the_weights() {
    let long = "pub fn made() {}\n".repeat(40);
    let files = [
        ("work.rs", "pub fn work() {}\n"),
        ("api.pb.go", "package api\n\nfunc Made() {}\n"),
        ("said.rs", &*long),
        ("Cargo.lock", "# many\n"),
        ("notes.txt", "a\n"),
        ("vendor/lib.rs", &*long),
        (".gitattributes", "said.rs linguist-generated=true\n"),
    ];
    let prepare = |root: &Path| {
        std::fs::remove_dir(root.join(".git")).unwrap();
        let init = std::process::Command::new("git")
            .arg("init")
            .arg("-q")
            .current_dir(root)
            .status();
        assert!(init.expect("git runs").success());
    };
    let mut fixture =
        Fixture::start_with(&files, None, "work.rs", Position::new(0, 0), prepare).await;
    let root = fixture.root.clone();
    let open = format!(":codex {}<ret>", root.display());
    fixture.keys(&open).await;
    until(&mut fixture, "the order settled", settled).await;
    let column = column(&fixture.harness.app);
    // what has its own weight first, whatever the length of the others
    assert_eq!(column[0], "work.rs");
    let rest = &column[column.len() - 4..];
    assert_eq!(rest, ["vendor", "said.rs", "api.pb.go", "Cargo.lock"]);
    fixture.finish().await;
}
