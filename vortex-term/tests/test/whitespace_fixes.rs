//! Tests of the whitespace fixes of a save (this fork, `src/whitespace_fixes.rs`): in a file git
//! tracks they touch only the lines you changed (and the end of the file only when it changed),
//! in a file it doesn't know they touch the whole file.
//!
//! Each test makes a git repository in a temporary directory and opens its files by absolute
//! path, so they don't depend on the working directory.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

use vortex_term::{application::Application, config::Config};
use vortex_view::editor::WhitespaceFixes;

use super::helpers::{self, test_key_sequence, test_key_sequences};

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .output()
        .expect("git can be run");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

/// A temporary git repository whose first commit has `files`.
fn repo(files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    git(&root, &["init", "-q"]);
    for (name, content) in files {
        std::fs::write(root.join(name), content).unwrap();
    }
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "first"]);
    (dir, root)
}

fn config(trim: bool, fixes: WhitespaceFixes) -> Config {
    let mut config = helpers::test_config();
    config.editor.trim_trailing_whitespace = trim;
    config.editor.whitespace_fixes = fixes;
    config
}

fn app(config: Config, files: &[&Path]) -> Application {
    let mut builder = helpers::AppBuilder::new().with_config(config);
    for file in files {
        builder = builder.with_file(file.to_path_buf(), None);
    }
    builder.build().unwrap()
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

const TRAILING: &str = "one  \ntwo \t\nthree  \nfour   \nfive  \n";

#[tokio::test(flavor = "multi_thread")]
async fn only_the_edited_line_is_trimmed() -> anyhow::Result<()> {
    let (_dir, root) = repo(&[("a.txt", TRAILING)]);
    let path = root.join("a.txt");
    let mut app = app(config(true, WhitespaceFixes::ChangedLines), &[&path]);
    // (the edit goes before the whitespace, so the line has some left to trim)
    test_key_sequence(&mut app, Some("3GI!<esc>:w<ret>"), None, false).await?;
    assert_eq!(read(&path), "one  \ntwo \t\n!three\nfour   \nfive  \n");
    // git sees only the edit: one line replaced
    assert_eq!(git(&root, &["diff", "--numstat"]).trim(), "1\t1\ta.txt");
    let diff = git(&root, &["diff", "--unified=0"]);
    assert!(diff.contains("-three  \n+!three\n"), "{diff}");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn whole_file_trims_every_line() -> anyhow::Result<()> {
    let (_dir, root) = repo(&[("a.txt", TRAILING)]);
    let path = root.join("a.txt");
    let mut app = app(config(true, WhitespaceFixes::WholeFile), &[&path]);
    test_key_sequence(&mut app, Some("3GI!<esc>:w<ret>"), None, false).await?;
    assert_eq!(read(&path), "one\ntwo\n!three\nfour\nfive\n");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn no_format_writes_what_you_see() -> anyhow::Result<()> {
    // no final newline, and whitespace at the end of the line that is edited
    let (_dir, root) = repo(&[("a.txt", "one  \ntwo  \nthree  ")]);
    let path = root.join("a.txt");
    let mut app = app(config(true, WhitespaceFixes::ChangedLines), &[&path]);
    test_key_sequence(&mut app, Some("geI!<esc>:w --no-format<ret>"), None, false).await?;
    assert_eq!(read(&path), "one  \ntwo  \n!three  ");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn no_format_applies_to_write_quit() -> anyhow::Result<()> {
    let (_dir, root) = repo(&[("a.txt", "one  \ntwo  \nthree  ")]);
    let path = root.join("a.txt");
    let mut app = app(config(true, WhitespaceFixes::ChangedLines), &[&path]);
    test_key_sequence(&mut app, Some("geI!<esc>:wq --no-format<ret>"), None, true).await?;
    assert_eq!(read(&path), "one  \ntwo  \n!three  ");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn auto_format_off_does_not_skip_the_fixes() -> anyhow::Result<()> {
    let (_dir, root) = repo(&[("a.txt", TRAILING)]);
    let path = root.join("a.txt");
    let mut config = config(true, WhitespaceFixes::ChangedLines);
    config.editor.auto_format = false;
    let mut app = app(config, &[&path]);
    test_key_sequence(&mut app, Some("3GI!<esc>:w<ret>"), None, false).await?;
    assert_eq!(read(&path), "one  \ntwo \t\n!three\nfour   \nfive  \n");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_final_newline_is_added_only_when_the_end_changed() -> anyhow::Result<()> {
    let (_dir, root) = repo(&[("a.txt", "one\ntwo\nthree")]);
    let path = root.join("a.txt");
    let mut app = app(config(false, WhitespaceFixes::ChangedLines), &[&path]);
    let after_first = {
        let path = path.clone();
        move |_: &Application| assert_eq!(read(&path), "one\n!two\nthree")
    };
    let after_second = {
        let path = path.clone();
        move |_: &Application| assert_eq!(read(&path), "one\n!two\n!three\n")
    };
    test_key_sequences(
        &mut app,
        vec![
            // a middle line: the end of the file is as in HEAD
            (Some("2GI!<esc>:w<ret>"), Some(&after_first)),
            // the last line: now the end differs
            (Some("geI!<esc>:w<ret>"), Some(&after_second)),
        ],
        false,
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn an_untracked_file_is_trimmed_whole() -> anyhow::Result<()> {
    let (_dir, root) = repo(&[("tracked.txt", "x\n")]);
    let path = root.join("new.txt");
    std::fs::write(&path, TRAILING)?;
    let mut app = app(config(true, WhitespaceFixes::ChangedLines), &[&path]);
    test_key_sequence(&mut app, Some("3GI!<esc>:w<ret>"), None, false).await?;
    assert_eq!(read(&path), "one\ntwo\n!three\nfour\nfive\n");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_outside_a_repository_is_trimmed_whole() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = std::fs::canonicalize(dir.path())?.join("plain.txt");
    std::fs::write(&path, TRAILING)?;
    let mut app = app(config(true, WhitespaceFixes::ChangedLines), &[&path]);
    test_key_sequence(&mut app, Some("3GI!<esc>:w<ret>"), None, false).await?;
    assert_eq!(read(&path), "one\ntwo\n!three\nfour\nfive\n");
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn write_all_trims_each_file_on_its_own_changed_lines() -> anyhow::Result<()> {
    let (_dir, root) = repo(&[("a.txt", TRAILING), ("b.txt", TRAILING)]);
    let (a, b) = (root.join("a.txt"), root.join("b.txt"));
    let mut app = app(config(true, WhitespaceFixes::ChangedLines), &[&a, &b]);
    test_key_sequence(
        &mut app,
        // line 1 of one file, line 4 of the other
        Some("1GI!<esc>:buffer-next<ret>4GI!<esc>:wa<ret>"),
        None,
        false,
    )
    .await?;
    let first_open_is_a = read(&a).starts_with("!one") != read(&b).starts_with("!one");
    assert!(first_open_is_a, "one file has the edit on line 1");
    let (edited_1, edited_4) = if read(&a).starts_with("!one") {
        (&a, &b)
    } else {
        (&b, &a)
    };
    assert_eq!(read(edited_1), "!one\ntwo \t\nthree  \nfour   \nfive  \n");
    assert_eq!(read(edited_4), "one  \ntwo \t\nthree  \n!four\nfive  \n");
    Ok(())
}
