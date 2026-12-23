use std::fs;
use std::path::Path;

use super::*;
use crate::git::test::{create_commit_with_message, empty_git_repo, exec_git_args};

/// The history of `repo`, the oldest first: `summary: +added ~changed -deleted`.
fn read(repo: &Path, threads: usize) -> (bool, Vec<String>) {
    let reader = Reader::open(repo, true).unwrap();
    let mut commits = Vec::new();
    let mut names = Vec::new();
    let cut = reader
        .for_each_commit(|commit| {
            commits.push((commit.id, commit.parents.first().copied()));
            names.push(commit.summary.to_string());
            true
        })
        .unwrap();
    let mut out = Vec::new();
    reader
        .for_each_change(&commits, threads, |changes| {
            let mut line = format!("{}:", names[out.len()]);
            for change in changes {
                let sign = match (&change.before, &change.after) {
                    (None, _) => '+',
                    (_, None) => '-',
                    _ => '~',
                };
                let size = change.after.or(change.before).unwrap();
                let size = size.size.map_or("?".to_string(), |size| size.to_string());
                line.push_str(&format!(" {sign}{}({size})", change.path));
            }
            out.push(line);
            true
        })
        .unwrap();
    out.reverse();
    (cut, out)
}

#[test]
fn a_repository_without_commits_has_no_history() {
    let repo = empty_git_repo();
    assert_eq!(read(repo.path(), 2), (false, vec![]));
}

#[test]
fn commits_are_compared_with_their_first_parent() {
    let tmp = empty_git_repo();
    let repo = tmp.path();
    let write = |path: &str, text: &str| {
        let path = repo.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write("a", "a");
    write("src/deep/b", "bb");
    create_commit_with_message(repo, true, "one");
    write("src/deep/b", "bbb");
    write("src/c", "");
    fs::remove_file(repo.join("a")).unwrap();
    create_commit_with_message(repo, true, "two\n\nWith a body.");
    exec_git_args(&["checkout", "-q", "-b", "side", "HEAD~1"], repo);
    write("side", "s");
    // a commit of another repository
    let id = "1234567890123456789012345678901234567890";
    let entry = format!("160000,{id},vendor/lib");
    exec_git_args(&["update-index", "--add", "--cacheinfo", &entry], repo);
    exec_git_args(&["add", "side"], repo);
    create_commit_with_message(repo, false, "beside");
    exec_git_args(&["checkout", "-q", "main"], repo);
    exec_git_args(&["merge", "-q", "--no-ff", "-m", "merge", "side"], repo);

    let expected = [
        "one: +a(1) +src/deep/b(2)",
        "two: -a(1) +src/c(0) ~src/deep/b(3)",
        "beside: +side(1) +vendor/lib(?)",
        "merge: +side(1) +vendor/lib(?)",
    ];
    for threads in [1, 3] {
        let (cut, mut history) = read(repo, threads);
        assert!(!cut);
        history.sort_by_key(|line| {
            expected
                .iter()
                .position(|other| line.split(':').next() == other.split(':').next())
        });
        for line in &mut history {
            let (name, changes) = line.split_once(": ").unwrap();
            let mut changes: Vec<_> = changes.split(' ').collect();
            changes.sort_by_key(|change| &change[1..]);
            *line = format!("{name}: {}", changes.join(" "));
        }
        assert_eq!(history, expected);
    }
}

#[test]
fn a_shallow_clone_says_so() {
    let tmp = empty_git_repo();
    let repo = tmp.path();
    for name in ["one", "two", "three"] {
        fs::write(repo.join(name), name).unwrap();
        create_commit_with_message(repo, true, name);
    }
    let clone = tempfile::tempdir().unwrap();
    let from = format!("file://{}", repo.display());
    let args = ["clone", "-q", "--depth", "2", &from, "clone"];
    exec_git_args(&args, clone.path());
    let (cut, history) = read(&clone.path().join("clone"), 1);
    assert!(cut);
    assert_eq!(history.len(), 2);
    // the first one there is has everything
    let mut first: Vec<_> = history[0].split(' ').collect();
    first.sort();
    assert_eq!(first, ["+one(3)", "+two(3)", "two:"]);
}

#[test]
fn reading_stops_when_told() {
    let tmp = empty_git_repo();
    let repo = tmp.path();
    for name in 0..200 {
        exec_git_args(
            &["commit", "-q", "--allow-empty", "-m", &name.to_string()],
            repo,
        );
    }
    let reader = Reader::open(repo, true).unwrap();
    let mut commits = Vec::new();
    let read = reader.for_each_commit(|commit| {
        commits.push((commit.id, commit.parents.first().copied()));
        true
    });
    read.unwrap();
    assert_eq!(commits.len(), 200);
    let mut seen = 0;
    let read = reader.for_each_change(&commits, 2, |_| {
        seen += 1;
        seen < 70
    });
    read.unwrap();
    assert_eq!(seen, 70);
}
