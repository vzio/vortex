//! The walk of HEAD's history for Codex's change coupling.

use std::fs;
use std::path::{Path, PathBuf};

use super::test::{create_commit_with_message, empty_git_repo, exec_git_args};
use crate::git;

fn write(repo: &Path, path: &str, text: &str) {
    let path = repo.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn walk(repo: &Path, most: usize) -> (Vec<Vec<PathBuf>>, String, PathBuf) {
    let mut commits = Vec::new();
    let walked = git::for_each_commit_files(repo, true, most, |commit| {
        commits.push(commit.files);
        true
    })
    .unwrap();
    (commits, walked.head, walked.workdir)
}

fn paths(files: &[PathBuf]) -> Vec<String> {
    files
        .iter()
        .map(|file| file.to_string_lossy().replace('\\', "/"))
        .collect()
}

#[test]
fn each_commit_gives_the_files_it_changed_and_merges_are_skipped() {
    let tmp = empty_git_repo();
    let repo = tmp.path();
    write(repo, "src/a.rs", "a");
    write(repo, "src/b.rs", "b");
    create_commit_with_message(repo, true, "first");
    write(repo, "src/a.rs", "a2");
    write(repo, "docs/c.md", "c");
    create_commit_with_message(repo, true, "second");
    // a branch merged back with a merge commit: its commit counts, the merge doesn't
    exec_git_args(&["checkout", "-b", "side"], repo);
    write(repo, "src/b.rs", "b2");
    create_commit_with_message(repo, true, "side");
    exec_git_args(&["checkout", "main"], repo);
    write(repo, "src/d.rs", "d");
    create_commit_with_message(repo, true, "main");
    exec_git_args(&["merge", "--no-ff", "-m", "merge", "side"], repo);
    // a deletion is a change too
    fs::remove_file(repo.join("docs/c.md")).unwrap();
    create_commit_with_message(repo, true, "delete");

    let (commits, head, workdir) = walk(repo, 100);
    let mut all: Vec<Vec<String>> = commits.iter().map(|files| paths(files)).collect();
    all.sort();
    assert_eq!(
        all,
        [
            vec!["docs/c.md"],
            vec!["docs/c.md", "src/a.rs"],
            vec!["src/a.rs", "src/b.rs"],
            vec!["src/b.rs"],
            vec!["src/d.rs"],
        ]
    );
    assert_eq!(head, git::head_id(repo, true).unwrap());
    assert_eq!(
        workdir.canonicalize().unwrap(),
        repo.canonicalize().unwrap()
    );
}

#[test]
fn a_shallow_clone_gives_the_commits_it_has() {
    let tmp = empty_git_repo();
    let repo = tmp.path();
    for n in 0..5 {
        write(repo, "a.txt", &n.to_string());
        create_commit_with_message(repo, true, &format!("commit {n}"));
    }
    let to = tempfile::tempdir().unwrap();
    let url = format!("file://{}", repo.display());
    exec_git_args(&["clone", "--depth", "3", &url, "cut"], to.path());
    // the third is where it is cut: its parent isn't there to compare it with
    assert_eq!(walk(&to.path().join("cut"), 100).0.len(), 2);
}

#[test]
fn the_walk_stops_at_its_window_or_when_asked() {
    let tmp = empty_git_repo();
    let repo = tmp.path();
    for n in 0..5 {
        write(repo, "a.txt", &n.to_string());
        create_commit_with_message(repo, true, &format!("commit {n}"));
    }
    // at most three commits
    assert_eq!(walk(repo, 3).0.len(), 3);
    // stopped after the second
    let mut seen = 0;
    git::for_each_commit_files(repo, true, 100, |_| {
        seen += 1;
        seen < 2
    })
    .unwrap();
    assert_eq!(seen, 2);
}

#[test]
fn no_repository_is_an_error() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(git::for_each_commit_files(tmp.path(), true, 10, |_| true).is_err());
}

#[test]
fn a_commit_says_when_it_was_made_and_a_walk_whether_it_was_cut() {
    let tmp = empty_git_repo();
    let repo = tmp.path();
    for n in 0..3 {
        write(repo, "a.txt", &n.to_string());
        create_commit_with_message(repo, true, &format!("commit {n}"));
    }
    let mut times = Vec::new();
    let mut walk = |repo: &Path, most: usize| {
        times.clear();
        let walked = git::for_each_commit_files(repo, true, most, |commit| {
            assert!(commit.time > 0 && commit.time <= commit.newest);
            times.push(commit.time);
            true
        });
        (walked.unwrap().cut, times.len())
    };
    assert_eq!(walk(repo, 100), (false, 3));
    assert_eq!(walk(repo, 2), (true, 2));

    // where a shallow clone is cut, what the commit changed isn't known: every file would seem
    // its own
    let clone = tempfile::tempdir().unwrap();
    let url = format!("file://{}", repo.display());
    let shallow = clone.path().join("shallow");
    let args = ["clone", "--depth", "2", &url, shallow.to_str().unwrap()];
    exec_git_args(&args, clone.path());
    assert_eq!(walk(&shallow, 100), (true, 1));
}
