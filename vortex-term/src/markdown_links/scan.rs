//! The backlinks and broken links pickers (this fork): a fresh scan of the work tree's Markdown
//! files each time one opens, nothing kept (no index, no cache on disk).
//!
//! The scan runs on a background thread and streams its rows into the picker as they are found,
//! so a big repository never freezes the editor; it stops as soon as the picker closes. It walks
//! the work tree once (what git ignores and hidden files skipped), which also lists the names
//! wiki links are resolved with, then reads the Markdown files, the open buffers as they are in
//! the editor. For backlinks, a file that doesn't mention the current file's name at all is
//! skipped before it is parsed.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use vortex_core::Selection;
use vortex_view::{Align, Editor};

use super::{
    parse::{self, Kind},
    resolve::{self, NameSource, Names, Open},
};
use crate::{
    commands::Context,
    ui::{overlay::overlaid, Picker, PickerColumn},
};

/// A row: a link of a file.
#[derive(Debug, Clone)]
pub struct Row {
    pub file: PathBuf,
    /// The link's line, from 0.
    pub line: usize,
    /// The line's text, trimmed.
    pub text: String,
    /// What is wrong with the link (the broken links picker).
    pub problem: Option<String>,
}

impl Row {
    /// `file:line`, the file relative to the working directory.
    pub fn place(&self) -> String {
        format!("{}:{}", super::goto::relative(&self.file), self.line + 1)
    }
}

/// The text of the open buffers, for the scan: what the editor shows, saved or not.
fn open_buffers(editor: &Editor) -> Open {
    editor
        .documents()
        .filter_map(|doc| Some((doc.path()?.to_path_buf(), doc.text().clone())))
        .collect()
}

/// Walks the work tree `root` once: its names, kept for wiki links (in memory).
fn walk(root: &Path) -> Arc<Names> {
    resolve::names(root, std::time::Duration::ZERO)
}

/// The text of `file`: its buffer's if it is open, else read from disk.
fn text_of(file: &Path, open: &Open) -> Option<String> {
    match open.get(file) {
        Some(text) => Some(text.to_string()),
        None => std::fs::read_to_string(file).ok(),
    }
}

/// The rows of the links of `text` (the file `file`) that `keep` keeps, with their lines.
fn rows_of(
    file: &Path,
    text: &str,
    mut keep: impl FnMut(&parse::Link) -> Option<Option<String>>,
) -> Vec<Row> {
    let links = parse::links(text);
    if links.is_empty() {
        return Vec::new();
    }
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(at, _)| at + 1))
        .collect();
    links
        .iter()
        .filter_map(|link| {
            let problem = keep(link)?;
            let line = starts.partition_point(|&start| start <= link.span.start) - 1;
            let end = starts.get(line + 1).map_or(text.len(), |&next| next);
            Some(Row {
                file: file.to_path_buf(),
                line,
                text: text[starts[line]..end].trim().to_string(),
                problem,
            })
        })
        .collect()
}

/// The links of the Markdown files of `root` that go to `target`, pushed to `push` as they are
/// found, until it returns `false` (the picker closed). Returns how many files were read.
pub fn backlinks(
    root: &Path,
    target: &Path,
    open: &Open,
    mut push: impl FnMut(Row) -> bool,
) -> usize {
    let names = walk(root);
    let source = NameSource {
        root,
        stale_after: std::time::Duration::MAX,
    };
    let stem = target
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let encoded = stem.replace(' ', "%20");
    let mut read = 0;
    for file in names.markdown() {
        if file == target {
            continue;
        }
        let Some(text) = text_of(file, open) else {
            continue;
        };
        read += 1;
        let lower = text.to_lowercase();
        if !lower.contains(&stem) && !lower.contains(&encoded) {
            continue;
        }
        let rows = rows_of(file, &text, |link| {
            if link.kind == Kind::Web || link.target.is_empty() {
                return None;
            }
            let goes = match link.kind {
                // any of the files of its name: it may mean this one
                Kind::Wiki => names.lookup(&link.target).contains(&target),
                _ => match resolve::resolve(link, Some(file), &source) {
                    resolve::Resolved::File { path, .. } => path == target,
                    _ => false,
                },
            };
            goes.then_some(None)
        });
        for row in rows {
            if !push(row) {
                return read;
            }
        }
    }
    read
}

/// The broken links of the Markdown files of `root`, pushed to `push` as they are found, until
/// it returns `false`. Returns how many files were read.
pub fn broken_links(root: &Path, open: &Open, mut push: impl FnMut(Row) -> bool) -> usize {
    let names = walk(root);
    let source = NameSource {
        root,
        stale_after: std::time::Duration::MAX,
    };
    let mut read = 0;
    for file in names.markdown() {
        let Some(text) = text_of(file, open) else {
            continue;
        };
        read += 1;
        let rows = rows_of(file, &text, |link| {
            if link.kind == Kind::Web {
                return None;
            }
            resolve::problem(link, Some(file), &source, open).map(Some)
        });
        for row in rows {
            if !push(row) {
                return read;
            }
        }
    }
    read
}

/// Opens the row's file at its line.
fn open_row(editor: &mut Editor, row: &Row, action: vortex_view::editor::Action) {
    if let Err(err) = editor.open(&row.file, action) {
        editor.set_error(format!("Failed to open {}: {err}", row.file.display()));
        return;
    }
    let (view, doc) = vortex_view::current!(editor);
    let text = doc.text().slice(..);
    let line = row.line.min(text.len_lines().saturating_sub(1));
    let start = text.line_to_char(line);
    let start = start
        + text
            .line(line)
            .chars()
            .take_while(|c| c.is_whitespace() && *c != '\n')
            .count();
    doc.set_selection(view.id, Selection::point(start));
    if action.align_view(view, doc.id()) {
        vortex_view::align_view(doc, view, Align::Center);
    }
}

/// `space m`: the files that link to the current one, a fresh scan of the work tree.
pub fn backlinks_picker(cx: &mut Context) {
    let Some(target) = vortex_view::doc!(cx.editor).path().map(Path::to_path_buf) else {
        cx.editor.set_error("This buffer has no file");
        return;
    };
    let (_, root) = resolve::base(Some(&target));
    let name = super::goto::relative(&target);
    let columns = [
        PickerColumn::new("file", |row: &Row, _| row.place().into()),
        PickerColumn::new("line", |row: &Row, _| row.text.as_str().into()),
    ];
    let picker = Picker::new(columns, 0, Vec::new(), (), |cx, row: &Row, action| {
        open_row(cx.editor, row, action)
    })
    .with_modes()
    .without_header()
    .with_info(format!("links to {name}"))
    .with_help(
        "Backlinks",
        vec![(
            "backlinks",
            vec![("Enter", "open the link"), ("Esc", "close")],
        )],
    )
    .with_preview(|_editor, row: &Row| {
        Some((row.file.as_path().into(), Some((row.line, row.line))))
    });
    let injector = picker.injector();
    let open = open_buffers(cx.editor);
    tokio::task::spawn_blocking(move || {
        backlinks(&root, &target, &open, |row| injector.push(row).is_ok());
    });
    cx.push_layer(Box::new(overlaid(picker)));
}

/// `space M`: every broken link of the work tree's Markdown files, a fresh scan.
pub fn broken_links_picker(cx: &mut Context) {
    let file = vortex_view::doc!(cx.editor).path().map(Path::to_path_buf);
    let (_, root) = resolve::base(file.as_deref());
    let columns = [
        PickerColumn::new("file", |row: &Row, _| row.place().into()),
        PickerColumn::new("problem", |row: &Row, _| {
            row.problem.as_deref().unwrap_or_default().into()
        }),
        PickerColumn::new("line", |row: &Row, _| row.text.as_str().into()),
    ];
    let picker = Picker::new(columns, 0, Vec::new(), (), |cx, row: &Row, action| {
        open_row(cx.editor, row, action)
    })
    .with_modes()
    .without_header()
    .with_info(format!("broken links in {}", super::goto::relative(&root)))
    .with_help(
        "Broken links",
        vec![(
            "broken links",
            vec![("Enter", "open the link"), ("Esc", "close")],
        )],
    )
    .with_preview(|_editor, row: &Row| {
        Some((row.file.as_path().into(), Some((row.line, row.line))))
    });
    let injector = picker.injector();
    let open = open_buffers(cx.editor);
    tokio::task::spawn_blocking(move || {
        broken_links(&root, &open, |row| injector.push(row).is_ok());
    });
    cx.push_layer(Box::new(overlaid(picker)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = vortex_stdx::path::canonicalize(dir.path());
        std::fs::create_dir(root.join(".git")).unwrap();
        for (file, text) in files {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        (dir, root)
    }

    #[test]
    fn backlinks_are_found_across_the_tree() {
        let (_dir, root) = tree(&[
            ("docs/setup.md", "# Setup\n\n## Install\n"),
            ("README.md", "Read [the setup](docs/setup.md#install).\n"),
            ("notes/a.md", "intro\n\nsee [[setup]] and [[setup|alias]]\n"),
            (
                "notes/b.md",
                "`[[setup]]` in code\n\n```\n[x](../docs/setup.md)\n```\n",
            ),
            ("notes/c.md", "[elsewhere](../README.md) and [[other]]\n"),
            ("ignored/d.md", "[[setup]]\n"),
            (".gitignore", "ignored/\n"),
        ]);
        let target = root.join("docs/setup.md");
        let mut rows = Vec::new();
        backlinks(&root, &target, &Open::new(), |row| {
            rows.push(row);
            true
        });
        let mut found: Vec<(String, usize, String)> = rows
            .into_iter()
            .map(|row| {
                (
                    row.file.strip_prefix(&root).unwrap().display().to_string(),
                    row.line,
                    row.text,
                )
            })
            .collect();
        found.sort();
        assert_eq!(
            found,
            [
                (
                    "README.md".into(),
                    0,
                    "Read [the setup](docs/setup.md#install).".into()
                ),
                (
                    "notes/a.md".into(),
                    2,
                    "see [[setup]] and [[setup|alias]]".into()
                ),
                (
                    "notes/a.md".into(),
                    2,
                    "see [[setup]] and [[setup|alias]]".into()
                ),
            ]
        );
    }

    #[test]
    fn the_scan_stops_when_the_picker_closes() {
        let files: Vec<(String, String)> = (0..50)
            .map(|i| (format!("n{i}.md"), "[[target]]\n".to_string()))
            .chain([("target.md".to_string(), String::new())])
            .collect();
        let refs: Vec<(&str, &str)> = files
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        let (_dir, root) = tree(&refs);
        let mut pushed = 0;
        let read = backlinks(&root, &root.join("target.md"), &Open::new(), |_| {
            pushed += 1;
            pushed < 3
        });
        assert_eq!(pushed, 3);
        assert!(read < 50, "{read}");
    }

    #[test]
    fn broken_links_are_found_and_web_links_never_checked() {
        let (_dir, root) = tree(&[
            (
                "a.md",
                "# A\n\n[ok](b.md) [gone](gone.md)\n[[b#nope]] <https://example.com/gone>\n",
            ),
            ("b.md", "# B\n"),
        ]);
        let mut rows = Vec::new();
        broken_links(&root, &Open::new(), |row| {
            rows.push(row);
            true
        });
        let found: Vec<(usize, String)> = rows
            .into_iter()
            .map(|row| (row.line, row.problem.unwrap()))
            .collect();
        assert_eq!(
            found,
            [
                (2, "No file gone.md".to_string()),
                (3, "No heading #nope in b.md".to_string()),
            ]
        );
    }

    /// The time of a backlinks scan and of a broken links scan of a work tree of `NOTES`
    /// Markdown files (about 3 KB of prose each, in 30 folders, every tenth linking to the
    /// target), with the files in the page cache. Run it in release:
    /// `cargo test --release -p vortex-term --lib -- --ignored scan_time --nocapture`.
    #[test]
    #[ignore]
    fn scan_time() {
        const NOTES: usize = 3000;
        let dir = tempfile::tempdir().unwrap();
        let root = vortex_stdx::path::canonicalize(dir.path());
        std::fs::create_dir(root.join(".git")).unwrap();
        let prose = "Notes are written in plain Markdown, with **some** emphasis, `code` and \
                     a [link to the web](https://example.com/page) now and then.\n\n"
            .repeat(20);
        for i in 0..NOTES {
            let folder = root.join(format!("area-{}", i % 30));
            std::fs::create_dir_all(&folder).unwrap();
            let mut text = format!(
                "# Note {i}\n\n{prose}See [[note-{}]] and [the next](note-{}.md).\n",
                (i + 7) % NOTES,
                (i + 1) % NOTES
            );
            if i % 10 == 0 {
                text.push_str("\nBack to [[target]] and [the target](../target.md#usage).\n");
            }
            std::fs::write(folder.join(format!("note-{i}.md")), text).unwrap();
        }
        std::fs::write(root.join("target.md"), "# Target\n\n## Usage\n").unwrap();
        let target = root.join("target.md");
        let open = Open::new();
        // once to warm the page cache, then measured
        backlinks(&root, &target, &open, |_| true);
        let mut times = Vec::new();
        let mut found = 0;
        for _ in 0..5 {
            let started = std::time::Instant::now();
            found = 0;
            let read = backlinks(&root, &target, &open, |_| {
                found += 1;
                true
            });
            assert_eq!(read, NOTES);
            times.push(started.elapsed());
        }
        times.sort();
        let started = std::time::Instant::now();
        let mut broken = 0;
        broken_links(&root, &open, |_| {
            broken += 1;
            true
        });
        let broken_time = started.elapsed();
        println!(
            "backlinks of {NOTES} notes: {found} links, median {:?} (min {:?}, max {:?}); \
             broken links: {broken} in {broken_time:?}",
            times[2], times[0], times[4]
        );
        assert_eq!(found, NOTES / 10 * 2);
    }

    #[test]
    fn an_open_buffer_is_scanned_as_it_is() {
        let (_dir, root) = tree(&[("a.md", "nothing\n"), ("b.md", "# B\n")]);
        let mut open = Open::new();
        open.insert(root.join("a.md"), vortex_core::Rope::from("[[b]]\n"));
        let mut rows = Vec::new();
        backlinks(&root, &root.join("b.md"), &open, |row| {
            rows.push(row);
            true
        });
        assert_eq!(rows.len(), 1);
    }
}
