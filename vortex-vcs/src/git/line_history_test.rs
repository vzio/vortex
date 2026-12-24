//! Tests of the line history walk on throwaway repositories made with the `git` command line.
#![allow(clippy::single_range_in_vec_init)]

use std::cell::Cell;
use std::ops::Range;
use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

use crate::line_history::LineEvent;

/// A repository with a bare "remote" and commits with increasing dates, so that the order of the
/// log is the order they were made in.
struct Repo {
    remote: TempDir,
    dir: TempDir,
    minute: Cell<u32>,
}

fn run_raw(dir: &Path, args: &[&str], minute: u32) -> Output {
    let date = format!("2000-01-01T00:{minute:02}:00+00:00");
    Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env_remove("GIT_DIR")
        .env("GIT_TERMINAL_PROMPT", "false")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_AUTHOR_EMAIL", "author@example.com")
        .env("GIT_AUTHOR_NAME", "author")
        .env("GIT_COMMITTER_DATE", &date)
        .env("GIT_COMMITTER_EMAIL", "committer@example.com")
        .env("GIT_COMMITTER_NAME", "committer")
        .env("GIT_CONFIG_COUNT", "3")
        .env("GIT_CONFIG_KEY_0", "commit.gpgsign")
        .env("GIT_CONFIG_VALUE_0", "false")
        .env("GIT_CONFIG_KEY_1", "init.defaultBranch")
        .env("GIT_CONFIG_VALUE_1", "main")
        .env("GIT_CONFIG_KEY_2", "core.autocrlf")
        .env("GIT_CONFIG_VALUE_2", "false")
        .output()
        .expect("git can be run")
}

fn run(dir: &Path, args: &[&str], minute: u32) -> String {
    let output = run_raw(dir, args, minute);
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

impl Repo {
    fn new() -> Self {
        let remote = tempfile::tempdir().unwrap();
        run(remote.path(), &["init", "-q", "--bare"], 0);
        let dir = tempfile::tempdir().unwrap();
        run(dir.path(), &["init", "-q"], 0);
        Self {
            remote,
            dir,
            minute: Cell::new(0),
        }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn git(&self, args: &[&str]) -> String {
        run(self.path(), args, self.minute.get())
    }

    fn connect(&self) {
        let remote = self.remote.path().to_str().unwrap().to_string();
        self.git(&["remote", "add", "origin", &remote]);
    }

    fn write(&self, file: &str, contents: &str) {
        let path = self.path().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    fn write_lines(&self, file: &str, lines: &[&str]) {
        let mut text = lines.join("\n");
        text.push('\n');
        self.write(file, &text);
    }

    /// Commits whatever is in the working tree, one minute after the last commit.
    fn commit(&self, message: &str) {
        self.minute.set(self.minute.get() + 1);
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", message]);
    }

    /// Writes the lines of `file` and commits them.
    fn commit_lines(&self, message: &str, file: &str, lines: &[&str]) {
        self.write_lines(file, lines);
        self.commit(message);
    }

    /// Merges `branch` with a merge commit. When it conflicts, `resolved` is written to `file`.
    fn merge(&self, message: &str, branch: &str, resolved: Option<(&str, &[&str])>) {
        self.minute.set(self.minute.get() + 1);
        let output = run_raw(
            self.path(),
            &["merge", "-q", "--no-ff", "-m", message, branch],
            self.minute.get(),
        );
        match resolved {
            None => assert!(output.status.success(), "merge failed"),
            Some((file, lines)) => {
                assert!(!output.status.success(), "the merge should conflict");
                self.write_lines(file, lines);
                self.git(&["add", file]);
                self.git(&["commit", "-q", "--no-edit", "-m", message]);
            }
        }
    }

    fn abs(&self, file: &str) -> std::path::PathBuf {
        self.path().canonicalize().unwrap().join(file)
    }

    /// Walks the history of `ranges` of `file`.
    fn walk(&self, file: &str, ranges: Vec<Range<u32>>) -> Walk {
        self.walk_with(file, Some(ranges))
    }

    /// Walks the history of the whole `file` (the file history).
    fn walk_file(&self, file: &str) -> Walk {
        self.walk_with(file, None)
    }

    fn walk_with(&self, file: &str, ranges: Option<Vec<Range<u32>>>) -> Walk {
        let root = self.path().canonicalize().unwrap();
        let relative = |path: &Path| path.strip_prefix(&root).unwrap().display().to_string();
        let mut walk = Walk::default();
        let on_event = |event: LineEvent<'_>| {
            match event {
                LineEvent::Searched(n) => walk.searched = n,
                LineEvent::Divider(divider) => {
                    walk.events.push(Event::Divider(divider.label.clone()))
                }
                LineEvent::Commit(commit) => walk.events.push(Event::Commit(Row {
                    summary: commit.info.summary.clone(),
                    added: commit.added,
                    deleted: commit.deleted,
                    lines: commit.lines.clone(),
                    path: relative(&commit.path),
                    old_path: commit.old_path.as_deref().map(relative),
                    hunks: commit
                        .hunks
                        .iter()
                        .map(|hunk| (hunk.before.clone(), hunk.after.clone()))
                        .collect(),
                })),
            }
            true
        };
        match ranges {
            Some(ranges) => {
                super::for_each_line_commit(self.path(), true, &self.abs(file), ranges, on_event)
            }
            None => super::for_each_file_commit(self.path(), true, &self.abs(file), on_event),
        }
        .unwrap();
        walk
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Row {
    summary: String,
    added: bool,
    deleted: bool,
    lines: Vec<Range<u32>>,
    path: String,
    old_path: Option<String>,
    /// `(before, after)` of the hunks touching the lines
    hunks: Vec<(Range<u32>, Range<u32>)>,
}

#[derive(Debug, PartialEq, Eq)]
enum Event {
    Divider(String),
    Commit(Row),
}

#[derive(Default)]
struct Walk {
    events: Vec<Event>,
    /// The last number of commits looked at
    searched: usize,
}

impl Walk {
    fn rows(&self) -> impl Iterator<Item = &Row> {
        self.events.iter().filter_map(|event| match event {
            Event::Commit(row) => Some(row),
            Event::Divider(_) => None,
        })
    }

    /// The summaries of the commits listed, in order.
    fn summaries(&self) -> Vec<&str> {
        self.rows().map(|row| row.summary.as_str()).collect()
    }

    fn row(&self, summary: &str) -> &Row {
        self.rows()
            .find(|row| row.summary == summary)
            .unwrap_or_else(|| panic!("{summary} isn't listed: {:?}", self.summaries()))
    }

    /// Dividers and commits in order, a divider as `"== label"`.
    fn outline(&self) -> Vec<String> {
        self.events
            .iter()
            .map(|event| match event {
                Event::Divider(label) => format!("== {label}"),
                Event::Commit(row) => row.summary.clone(),
            })
            .collect()
    }
}

const FILE: &str = "src/tracked.rs";

#[test]
fn the_history_of_the_cursor_line() {
    let repo = Repo::new();
    let mut lines = ["alpha", "beta", "gamma", "delta", "epsilon"];
    repo.commit_lines("add file", FILE, &lines);
    lines[4] = "epsilon edited";
    repo.commit_lines("edit another line", FILE, &lines);
    lines[1] = "beta edited";
    repo.commit_lines("edit the line", FILE, &lines);

    let walk = repo.walk(FILE, vec![1..2]);
    assert_eq!(walk.summaries(), ["edit the line", "add file"]);
    let edit = walk.row("edit the line");
    assert!(!edit.added);
    assert_eq!(edit.lines, [1..2]);
    assert_eq!(edit.path, FILE);
    assert_eq!(edit.old_path, None);
    assert_eq!(edit.hunks, [(1..2, 1..2)]);
    let add = walk.row("add file");
    assert!(add.added);
    assert_eq!(add.lines, [1..2]);
    assert_eq!(add.hunks, [(0..0, 0..5)]);
}

#[test]
fn lines_moved_by_inserts_above_are_found_at_their_old_place() {
    let repo = Repo::new();
    let mut lines = vec!["one", "two", "three", "four", "five"];
    repo.commit_lines("add file", FILE, &lines);
    lines[2] = "three edited";
    repo.commit_lines("edit three", FILE, &lines);
    lines.splice(0..0, ["use a;", "use b;", "use c;"]);
    repo.commit_lines("insert above", FILE, &lines);

    // "three edited" is line 5 now
    let walk = repo.walk(FILE, vec![5..6]);
    assert_eq!(walk.summaries(), ["edit three", "add file"]);
    assert_eq!(walk.row("edit three").lines, [2..3]);
    assert_eq!(walk.row("add file").lines, [2..3]);
}

#[test]
fn a_split_line_is_followed_to_the_line_it_was() {
    let repo = Repo::new();
    repo.commit_lines("add file", FILE, &["a", "let x = f(1, 2);", "z"]);
    repo.commit_lines(
        "split the call",
        FILE,
        &["a", "let x = f(", "    1, 2", ");", "z"],
    );

    let walk = repo.walk(FILE, vec![1..4]);
    assert_eq!(walk.summaries(), ["split the call", "add file"]);
    assert!(!walk.row("split the call").added);
    assert_eq!(walk.row("split the call").lines, [1..4]);
    let add = walk.row("add file");
    assert!(add.added);
    assert_eq!(add.lines, [1..2]);

    // one of the three lines is enough
    let walk = repo.walk(FILE, vec![2..3]);
    assert_eq!(walk.summaries(), ["split the call", "add file"]);
}

#[test]
fn joined_lines_are_followed_to_both_lines_they_were() {
    let repo = Repo::new();
    repo.commit_lines("add first", FILE, &["a", "first", "z"]);
    repo.commit_lines("add second", FILE, &["a", "first", "second", "z"]);
    repo.commit_lines("join them", FILE, &["a", "first second", "z"]);

    let walk = repo.walk(FILE, vec![1..2]);
    assert_eq!(walk.summaries(), ["join them", "add second", "add first"]);
    assert_eq!(walk.row("join them").lines, [1..2]);
    assert_eq!(walk.row("add second").lines, [1..3]);
    assert!(walk.row("add first").added);
    // the lines at the commit that added the first one
    assert_eq!(walk.row("add first").lines, [1..2]);
}

/// Lines long enough for the rename to be detected as one when a line changes.
fn long_lines() -> Vec<String> {
    (0..8)
        .map(|i| format!("pub fn function_number_{i}() -> usize {{ {i} * 1000 + 17 }}"))
        .collect()
}

#[test]
fn history_goes_back_through_a_rename() {
    let repo = Repo::new();
    let mut lines = long_lines();
    let write = |message: &str, file: &str, lines: &[String]| {
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        repo.commit_lines(message, file, &refs);
    };
    write("create old", "old.rs", &lines);
    lines[1] = "pub fn function_number_1() -> usize { 1 * 2000 + 17 }".to_string();
    write("edit in old", "old.rs", &lines);

    // renamed, with another line changed
    repo.git(&["mv", "old.rs", "new.rs"]);
    lines[6] = "pub fn function_number_6() -> usize { 6 * 3000 + 17 }".to_string();
    repo.write_lines(
        "new.rs",
        &lines.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    repo.commit("rename");

    lines[1] = "pub fn function_number_1() -> usize { 1 * 4000 + 17 }".to_string();
    write("edit in new", "new.rs", &lines);

    let walk = repo.walk("new.rs", vec![1..2]);
    // the rename didn't change the line
    assert_eq!(
        walk.summaries(),
        ["edit in new", "edit in old", "create old"]
    );
    assert_eq!(walk.row("edit in new").path, "new.rs");
    assert_eq!(walk.row("edit in new").old_path, None);
    assert_eq!(walk.row("edit in old").path, "old.rs");
    assert_eq!(walk.row("edit in old").old_path, None);
    assert_eq!(walk.row("create old").path, "old.rs");
    assert!(walk.row("create old").added);
}

#[test]
fn a_rename_that_changed_the_lines_is_listed_with_the_old_path() {
    let repo = Repo::new();
    let mut lines = long_lines();
    let write = |message: &str, file: &str, lines: &[String]| {
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        repo.commit_lines(message, file, &refs);
    };
    write("create old", "old.rs", &lines);
    repo.git(&["mv", "old.rs", "new.rs"]);
    lines[3] = "pub fn function_number_3() -> usize { 3 * 2000 + 17 }".to_string();
    repo.write_lines(
        "new.rs",
        &lines.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    repo.commit("rename and edit");
    lines[6] = "pub fn function_number_6() -> usize { 6 * 3000 + 17 }".to_string();
    write("edit elsewhere", "new.rs", &lines);

    let walk = repo.walk("new.rs", vec![3..4]);
    assert_eq!(walk.summaries(), ["rename and edit", "create old"]);
    let rename = walk.row("rename and edit");
    assert_eq!(rename.path, "new.rs");
    assert_eq!(rename.old_path.as_deref(), Some("old.rs"));
    assert!(!rename.added);
    let create = walk.row("create old");
    assert_eq!(create.path, "old.rs");
    assert_eq!(create.old_path, None);
    assert!(create.added);
}

#[test]
fn the_walk_stops_at_the_commit_that_added_the_lines() {
    let repo = Repo::new();
    for i in 1..=4 {
        repo.write("other.txt", &format!("{i}\n"));
        repo.commit(&format!("other {i}"));
    }
    repo.commit_lines("add tracked", FILE, &["a", "b", "c"]);
    for i in 6..=10 {
        repo.write("other.txt", &format!("{i}\n"));
        repo.commit(&format!("other {i}"));
    }

    let walk = repo.walk(FILE, vec![0..3]);
    assert_eq!(walk.summaries(), ["add tracked"]);
    assert!(walk.row("add tracked").added);
    assert!(walk.searched <= 6, "searched {} commits", walk.searched);
}

#[test]
fn a_merge_that_took_the_line_from_one_side_is_not_listed() {
    let repo = Repo::new();
    repo.commit_lines("add file", FILE, &["a", "b", "c"]);
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.commit_lines("branch edits b", FILE, &["a", "b edited", "c"]);
    repo.git(&["checkout", "-q", "main"]);
    repo.commit_lines("main edits another file", "other.txt", &["x"]);
    repo.merge("merge feature", "feature", None);

    let walk = repo.walk(FILE, vec![1..2]);
    assert_eq!(walk.summaries(), ["branch edits b", "add file"]);
}

#[test]
fn a_merge_that_changed_the_line_from_both_sides_is_listed() {
    let repo = Repo::new();
    repo.commit_lines("add file", FILE, &["a", "b", "c"]);
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.commit_lines("branch edits b", FILE, &["a", "b from branch", "c"]);
    repo.git(&["checkout", "-q", "main"]);
    repo.commit_lines("main edits b", FILE, &["a", "b from main", "c"]);
    repo.merge(
        "merge feature",
        "feature",
        Some((FILE, &["a", "b resolved", "c"])),
    );

    let walk = repo.walk(FILE, vec![1..2]);
    assert_eq!(
        walk.summaries(),
        [
            "merge feature",
            "main edits b",
            "branch edits b",
            "add file"
        ]
    );
    assert!(!walk.row("merge feature").added);
    assert_eq!(walk.row("merge feature").lines, [1..2]);
    // the commit that added the lines is reached from both sides, and listed once
    assert!(walk.row("add file").added);
}

#[test]
fn several_ranges_are_followed_together() {
    let repo = Repo::new();
    let names: Vec<String> = (0..30).map(|i| format!("line {i:02}")).collect();
    let mut lines: Vec<String> = names.clone();
    let write = |message: &str, lines: &[String]| {
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        repo.commit_lines(message, FILE, &refs);
    };
    write("add file", &lines);
    lines[2] = "line 02 edited".to_string();
    write("edit near the top", &lines);
    lines[24] = "line 24 edited".to_string();
    write("edit near the bottom", &lines);
    // above the bottom range, below the top one
    lines.insert(12, "an inserted line".to_string());
    write("insert in the middle", &lines);
    lines[2] = "line 02 edited twice".to_string();
    lines[25] = "line 24 edited twice".to_string();
    write("edit both", &lines);

    let walk = repo.walk(FILE, vec![25..26, 2..3]);
    assert_eq!(
        walk.summaries(),
        [
            "edit both",
            "edit near the bottom",
            "edit near the top",
            "add file"
        ]
    );
    assert_eq!(walk.row("edit both").lines, [2..3, 25..26]);
    // the insert in the middle moved the bottom range
    assert_eq!(walk.row("edit near the bottom").lines, [2..3, 24..25]);
    assert_eq!(walk.row("add file").lines, [2..3, 24..25]);
}

#[test]
fn the_walk_stops_when_asked_to() {
    let repo = Repo::new();
    let mut lines = ["a", "b", "c"];
    repo.commit_lines("add file", FILE, &lines);
    for (i, text) in ["one", "two", "three"].into_iter().enumerate() {
        lines[1] = text;
        repo.commit_lines(&format!("edit {i}"), FILE, &lines);
    }

    let mut events = Vec::new();
    super::for_each_line_commit(repo.path(), true, &repo.abs(FILE), vec![1..2], |event| {
        let (name, keep_going) = match event {
            LineEvent::Searched(n) => (format!("searched {n}"), n < 2),
            LineEvent::Divider(divider) => (format!("divider {}", divider.label), true),
            LineEvent::Commit(commit) => (commit.info.summary.clone(), true),
        };
        events.push(name);
        keep_going
    })
    .unwrap();
    assert_eq!(
        events,
        [
            "searched 1",
            "divider main (unpushed · no upstream)",
            "edit 2",
            "searched 2"
        ]
    );
}

#[test]
fn commits_are_listed_in_the_sections_of_the_log() {
    let repo = Repo::new();
    repo.commit_lines("add file", FILE, &["a", "b", "c"]);
    repo.connect();
    repo.commit_lines("main edit", FILE, &["a", "b main", "c"]);
    repo.git(&["push", "-q", "-u", "origin", "main"]);
    repo.git(&["remote", "set-head", "origin", "main"]);
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.git(&["push", "-q", "-u", "origin", "feature"]);
    repo.commit_lines("unpushed one", FILE, &["a", "b one", "c"]);
    repo.commit_lines("unpushed two", FILE, &["a", "b two", "c"]);

    let walk = repo.walk(FILE, vec![1..2]);
    assert_eq!(
        walk.outline(),
        [
            "== feature (unpushed)",
            "unpushed two",
            "unpushed one",
            "== origin/main",
            "main edit",
            "add file",
        ]
    );
}

#[test]
fn a_deletion_inside_the_range_is_listed_and_one_above_it_is_not() {
    let repo = Repo::new();
    repo.commit_lines("add file", FILE, &["a", "b", "x", "c", "d"]);
    repo.commit_lines("delete x", FILE, &["a", "b", "c", "d"]);

    // `b` and `c` had `x` between them
    let walk = repo.walk(FILE, vec![1..3]);
    assert_eq!(walk.summaries(), ["delete x", "add file"]);
    assert_eq!(walk.row("delete x").lines, [1..3]);
    assert_eq!(walk.row("delete x").hunks, [(2..3, 2..2)]);
    assert_eq!(walk.row("add file").lines, [1..4]);

    // `c` alone: `x` was right above it
    let walk = repo.walk(FILE, vec![2..3]);
    assert_eq!(walk.summaries(), ["add file"]);
    assert_eq!(walk.row("add file").lines, [3..4]);
    // and `b` alone: right below it
    let walk = repo.walk(FILE, vec![1..2]);
    assert_eq!(walk.summaries(), ["add file"]);
}

// The file history: the walk of the whole file.

#[test]
fn the_file_history_lists_every_commit_that_changed_the_file() {
    let repo = Repo::new();
    let mut lines = ["alpha", "beta", "gamma"];
    repo.commit_lines("add file", FILE, &lines);
    lines[0] = "alpha edited";
    repo.commit_lines("edit alpha", FILE, &lines);
    repo.commit_lines("another file", "other.txt", &["x"]);
    // a change gone today: added, then removed again
    repo.commit_lines(
        "add delta",
        FILE,
        &["alpha edited", "beta", "gamma", "delta"],
    );
    repo.commit_lines("remove delta", FILE, &lines);

    let walk = repo.walk_file(FILE);
    assert_eq!(
        walk.summaries(),
        ["remove delta", "add delta", "edit alpha", "add file"]
    );
    // every hunk of each, and no lines
    let edit = walk.row("edit alpha");
    assert_eq!(edit.hunks, [(0..1, 0..1)]);
    assert!(edit.lines.is_empty());
    assert!(!edit.added && !edit.deleted);
    let add = walk.row("add file");
    assert!(add.added);
    assert_eq!(add.hunks, [(0..0, 0..3)]);
    // the line history of the whole file misses the change that's gone
    let lines = repo.walk(FILE, vec![0..3]);
    assert_eq!(lines.summaries(), ["edit alpha", "add file"]);
    // every commit was looked at
    assert_eq!(walk.searched, 5);
}

#[test]
fn the_file_history_goes_back_through_renames() {
    let repo = Repo::new();
    let lines = long_lines();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    repo.commit_lines("add old", "src/old.rs", &lines);
    let mut edited = lines.clone();
    edited[2] = "edited in the old place";
    repo.commit_lines("edit old", "src/old.rs", &edited);
    repo.git(&["mv", "src/old.rs", FILE]);
    repo.commit("rename");
    edited[5] = "edited in the new place";
    repo.commit_lines("edit new", FILE, &edited);

    let walk = repo.walk_file(FILE);
    assert_eq!(
        walk.summaries(),
        ["edit new", "rename", "edit old", "add old"]
    );
    // the rename is listed, without hunks, under both paths
    let rename = walk.row("rename");
    assert_eq!(rename.path, FILE);
    assert_eq!(rename.old_path.as_deref(), Some("src/old.rs"));
    assert!(rename.hunks.is_empty());
    assert_eq!(walk.row("edit old").path, "src/old.rs");
    assert!(walk.row("add old").added);
}

#[test]
fn a_file_deleted_and_added_again_has_its_whole_history() {
    let repo = Repo::new();
    repo.commit_lines("first life", FILE, &["one"]);
    repo.commit_lines("edit in the first life", FILE, &["one", "two"]);
    repo.git(&["rm", "-q", FILE]);
    repo.commit("delete");
    repo.commit_lines("unrelated", "other.txt", &["x"]);
    repo.commit_lines("second life", FILE, &["something else"]);
    repo.commit_lines("edit in the second life", FILE, &["something else", "more"]);

    let walk = repo.walk_file(FILE);
    assert_eq!(
        walk.summaries(),
        [
            "edit in the second life",
            "second life",
            "delete",
            "edit in the first life",
            "first life"
        ]
    );
    assert!(walk.row("second life").added);
    let delete = walk.row("delete");
    assert!(delete.deleted && !delete.added);
    assert_eq!(delete.path, FILE);
    assert_eq!(delete.hunks, [(0..2, 0..0)]);
    assert!(walk.row("first life").added);
}

#[test]
fn a_merge_with_the_file_of_one_parent_follows_only_that_parent() {
    let repo = Repo::new();
    repo.commit_lines("add file", FILE, &["a", "b", "c"]);
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.commit_lines("branch edits b", FILE, &["a", "b edited", "c"]);
    repo.git(&["checkout", "-q", "main"]);
    repo.commit_lines("main edits another file", "other.txt", &["x"]);
    repo.merge("merge feature", "feature", None);

    // the merge has the branch's file: only the branch is followed, and the merge isn't listed
    let walk = repo.walk_file(FILE);
    assert_eq!(walk.summaries(), ["branch edits b", "add file"]);
    // as git log does
    let git = repo.git(&["log", "--format=%s", "--", FILE]);
    assert_eq!(git.lines().collect::<Vec<_>>(), walk.summaries());
}

#[test]
fn a_merge_that_differs_from_every_parent_is_listed_and_both_sides_followed() {
    let repo = Repo::new();
    repo.commit_lines("add file", FILE, &["a", "b", "c"]);
    repo.git(&["checkout", "-q", "-b", "feature"]);
    repo.commit_lines("branch edits c", FILE, &["a", "b", "c from branch"]);
    repo.git(&["checkout", "-q", "main"]);
    repo.commit_lines("main edits a", FILE, &["a from main", "b", "c"]);
    repo.merge("merge feature", "feature", None);

    let walk = repo.walk_file(FILE);
    assert_eq!(
        walk.summaries(),
        [
            "merge feature",
            "main edits a",
            "branch edits c",
            "add file"
        ]
    );
    // the merge's hunks are those from its first parent
    assert_eq!(walk.row("merge feature").hunks, [(2..3, 2..3)]);
    let git = repo.git(&["log", "--format=%s", "--", FILE]);
    assert_eq!(git.lines().collect::<Vec<_>>(), walk.summaries());
}

#[test]
fn the_file_history_stops_when_asked_to() {
    let repo = Repo::new();
    for i in 0..5 {
        repo.commit_lines(&format!("version {i}"), FILE, &[&i.to_string()]);
    }
    let mut seen = 0;
    super::for_each_file_commit(repo.path(), true, &repo.abs(FILE), |event| {
        if let LineEvent::Commit(_) = event {
            seen += 1;
        }
        seen < 2
    })
    .unwrap();
    assert_eq!(seen, 2);
}

/// A commit dated later than one of its children is reached through the other child first: the
/// lines that come late are followed too, and a commit is listed once.
#[test]
fn lines_that_reach_a_commit_late_are_followed() {
    let repo = Repo::new();
    let mid = ["a", "b", "c", "d"];
    let file = |first: &[&'static str], last: &[&'static str]| -> Vec<&'static str> {
        [first, &mid, last].concat()
    };
    repo.commit_lines("base", FILE, &file(&["one"], &["five"]));
    repo.minute.set(9);
    repo.commit_lines("change five", FILE, &file(&["one"], &["five v2"]));
    repo.git(&["checkout", "-q", "-b", "early"]);
    repo.minute.set(4);
    repo.commit_lines("drop one, early", FILE, &file(&[], &["five v2"]));
    repo.git(&["checkout", "-q", "main"]);
    repo.minute.set(19);
    repo.commit_lines("drop five", FILE, &file(&["one"], &[]));
    repo.minute.set(29);
    repo.git(&["merge", "-q", "--no-ff", "--no-commit", "early"]);
    repo.commit_lines("keep both", FILE, &file(&["one"], &["five v2"]));

    let walk = repo.walk(FILE, vec![0..1, 5..6]);
    assert_eq!(walk.summaries(), ["keep both", "change five", "base"]);
}

#[test]
fn lines_without_others() {
    use super::line_history::without;
    assert_eq!(without(vec![0..10], &[]), [0..10]);
    assert_eq!(without(vec![0..10], &[0..10]), []);
    assert_eq!(without(vec![0..10], &[2..4, 6..12]), [0..2, 4..6]);
    assert_eq!(without(vec![0..3, 5..8], &[2..6]), [0..2, 6..8]);
    assert_eq!(without(vec![4..6], &[0..4, 6..9]), [4..6]);
}

#[test]
fn the_path_of_an_old_file_today() {
    let repo = Repo::new();
    let lines = long_lines();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    repo.commit_lines("add", "old.rs", &lines);
    let first = repo.git(&["rev-parse", "HEAD"]).trim().to_string();
    let today = |id: &str, file: &str| {
        super::path_today(
            &repo.path().canonicalize().unwrap(),
            true,
            id,
            &repo.abs(file),
        )
        .unwrap()
    };
    assert_eq!(today(&first, "old.rs"), Some(repo.abs("old.rs")));

    // renamed twice, once on a branch that was merged
    repo.git(&["checkout", "-q", "-b", "side"]);
    std::fs::create_dir_all(repo.path().join("src")).unwrap();
    repo.git(&["mv", "old.rs", "src/new.rs"]);
    repo.commit("rename");
    repo.git(&["checkout", "-q", "main"]);
    repo.commit_lines("unrelated", "other.rs", &["x"]);
    repo.merge("merge", "side", None);
    repo.git(&["mv", "src/new.rs", "src/newest.rs"]);
    repo.commit("rename again");
    assert_eq!(today(&first, "old.rs"), Some(repo.abs("src/newest.rs")));

    repo.git(&["rm", "-q", "src/newest.rs"]);
    repo.commit("delete");
    assert_eq!(today(&first, "old.rs"), None);
}
