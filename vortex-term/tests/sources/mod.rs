//! The tracked sources, for the guard tests that read them.
use std::path::Path;
use std::process::Command;

/// The tracked files that match the `git ls-files` pattern, by their path from the root of the
/// repository, with their text. `None`, with a message, where git can't list them: the sources of
/// a release have no repository, and a machine may have no git. A git that fails in a repository is
/// a failure, or a guard would be off without anyone noticing.
pub fn tracked(pattern: &str) -> Option<Vec<(String, String)>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let Ok(output) = Command::new("git")
        .args(["ls-files", "-z", "--", pattern])
        .current_dir(root)
        .output()
    else {
        eprintln!("skipped: git is not available");
        return None;
    };
    if !root.join(".git").exists() {
        eprintln!("skipped: not a git checkout");
        return None;
    }
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "git ls-files failed: {error}");
    let files = String::from_utf8(output.stdout).unwrap();
    Some(
        files
            .split_terminator('\0')
            // (one deleted in the working tree isn't there to read)
            .filter_map(|file| Some((file.into(), std::fs::read_to_string(root.join(file)).ok()?)))
            .collect(),
    )
}
