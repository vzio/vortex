//! The Folio documents of a repository, read as text (see docs/guide/codex/folio-documents.md): for
//! `:folio-open`'s picker and Codex's Index. No render, no git: each file's title, its diagrams,
//! snippets and references, and the paths they name.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use vortex_codex_layout::block;

use super::doc::{self, Doc};
use super::runs::store::{State, Store};

/// A Folio document, as its text says.
#[derive(Debug, Clone)]
pub struct Entry {
    /// The file, absolute.
    pub path: PathBuf,
    /// Its name: its path under the folder, without `.md`.
    pub name: String,
    /// Its first heading, else its name.
    pub title: String,
    pub doc: Doc,
    /// Its diagrams' blocks, read.
    pub diagrams: Vec<block::Diagram>,
    /// Its shell blocks and checklist items (see docs/guide/codex/running-commands.md).
    pub runnable: super::runs::blocks::Runnable,
}

impl Entry {
    /// The repository paths it mentions (files and symbols, as Codex names them), each with the
    /// first line it is mentioned on.
    pub fn mentions(&self) -> Vec<(String, usize)> {
        let mut found: Vec<(String, usize)> = Vec::new();
        let mut push = |path: String, line: usize| {
            if !found.iter().any(|(at, _)| *at == path) {
                found.push((path, line));
            }
        };
        for (line, reference) in self.doc.all_references() {
            push(reference.codex_path().to_string(), line);
            push(reference.file().to_string(), line);
        }
        for (diagram, at) in self.diagrams.iter().zip(&self.doc.diagrams) {
            for item in &diagram.items {
                push(item.path.clone(), at.fence);
                if let Some((file, _)) = item.path.split_once(" > ") {
                    if !file.is_empty() {
                        push(file.to_string(), at.fence);
                    }
                }
            }
        }
        found
    }
}

impl Entry {
    /// What it holds, for its row: `2 diagrams · 3 snippets`.
    pub fn counts(&self, runs: &Store) -> String {
        let count = |n: usize, one: &str, many: &str| match n {
            1 => format!("1 {one}"),
            n => format!("{n} {many}"),
        };
        let mut parts = Vec::new();
        if !self.diagrams.is_empty() {
            parts.push(count(self.diagrams.len(), "diagram", "diagrams"));
        }
        if !self.doc.snippets.is_empty() {
            parts.push(count(self.doc.snippets.len(), "snippet", "snippets"));
        }
        if parts.is_empty() {
            parts.push("text only".to_string());
        }
        // the runs of its shell blocks in this session (nothing in Codex runs them)
        let runs = runs.with(|runs| super::runs::store::counts(runs, &self.path, &self.runnable));
        parts.extend(runs);
        parts.join(" · ")
    }

    /// Its checklist items with their boxes, and for those with shell blocks what their last
    /// whole runs say: `[x] build · ok`, `[ ] deploy · failed`.
    fn tasks(&self, runs: &Store) -> Vec<(usize, String)> {
        let wholes: Vec<Option<State>> = runs.with(|runs| {
            self.runnable
                .blocks
                .iter()
                .map(|block| {
                    runs.result(&self.path, &block.key)
                        .and_then(|result| result.whole.clone())
                })
                .collect()
        });
        self.runnable
            .tasks
            .iter()
            .map(|task| {
                let mark = if task.checked { "[x]" } else { "[ ]" };
                let mut line = format!("{}{mark} {}", "  ".repeat(task.depth), task.text);
                if !task.blocks.is_empty() {
                    let state = match super::runs::check::rule(
                        task.blocks.iter().map(|&block| wholes[block].as_ref()),
                    ) {
                        Some(true) => "ok",
                        Some(false) => "failed",
                        None if task.blocks.iter().any(|&block| wholes[block].is_some()) => {
                            "partly run"
                        }
                        None => "not run",
                    };
                    line.push_str(" · ");
                    line.push_str(state);
                }
                (task.line, line)
            })
            .collect()
    }

    /// Its outline, in the order of its lines: its headings (`## Login`), its diagrams
    /// (`diagram 1 · 4 items`), its snippets (`src/auth.rs:12-30`) and its checklist items
    /// (`[x] build · ok`).
    pub fn outline(&self, runs: &Store) -> Vec<(usize, String)> {
        let mut lines: Vec<(usize, String)> = Vec::new();
        for heading in &self.doc.headings {
            let marks = "#".repeat(heading.level.max(1));
            lines.push((heading.line, format!("{marks} {}", heading.text)));
        }
        for (at, (diagram, block)) in self.doc.diagrams.iter().zip(&self.diagrams).enumerate() {
            let items = match block.items.len() {
                1 => "1 item".to_string(),
                n => format!("{n} items"),
            };
            lines.push((diagram.fence, format!("diagram {} · {items}", at + 1)));
        }
        for snippet in &self.doc.snippets {
            lines.push((snippet.line, snippet.reference.text()));
        }
        lines.extend(self.tasks(runs));
        lines.sort_by_key(|(line, _)| *line);
        lines
    }

    /// The line it first mentions `path` on.
    pub fn first_mention(&self, path: &str) -> Option<usize> {
        self.mentions()
            .into_iter()
            .find(|(at, _)| at == path)
            .map(|(_, line)| line)
    }
}

/// The documents of a repository with what they mention, read once while Codex is open (see
/// [`crate::codex::session::Session::folio_docs`]).
#[derive(Debug, Clone, Default)]
pub struct Documents {
    pub entries: Vec<Entry>,
    /// For each path a document mentions, the documents that do.
    pub by_path: HashMap<String, Vec<usize>>,
}

impl Documents {
    pub fn read(root: &Path, open: &dyn Fn(&Path) -> Option<String>) -> Self {
        let entries = documents(root, open);
        let by_path = mentioned(&entries);
        Self { entries, by_path }
    }

    /// The documents that mention `path`.
    pub fn mentioning(&self, path: &str) -> &[usize] {
        self.by_path.get(path).map_or(&[], Vec::as_slice)
    }
}

/// Whether `path` is an export of a document (`<name>.export.md`), which isn't one.
pub fn is_export(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.ends_with(".export.md"))
}

/// Reads one document.
pub fn read(path: &Path, text: &str) -> Entry {
    let doc = doc::parse(text);
    let name = super::name_of(path);
    let title = doc
        .title()
        .map(str::to_string)
        .unwrap_or_else(|| name.clone());
    let diagrams = doc
        .diagrams
        .iter()
        .map(|diagram| block::parse(&diagram.text).0)
        .collect();
    Entry {
        path: path.to_path_buf(),
        name,
        title,
        doc,
        diagrams,
        runnable: super::runs::blocks::read(text),
    }
}

/// The documents of the repository at `root`, by name; `open` gives the text of those open in
/// the editor (their buffers, saved or not).
pub fn documents(root: &Path, open: &dyn Fn(&Path) -> Option<String>) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut stack = vec![super::dir(root)];
    while let Some(dir) = stack.pop() {
        let Ok(read_dir) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in read_dir.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "md") && !is_export(&path) {
                let text = open(&path).or_else(|| std::fs::read_to_string(&path).ok());
                if let Some(text) = text {
                    entries.push(read(&path, &text));
                }
            }
        }
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    entries
}

/// For each repository path a document mentions, the documents that do (indexes into
/// `entries`), in order.
pub fn mentioned(entries: &[Entry]) -> HashMap<String, Vec<usize>> {
    let mut by_path: HashMap<String, Vec<usize>> = HashMap::new();
    for (at, entry) in entries.iter().enumerate() {
        for (path, _) in entry.mentions() {
            by_path.entry(path).or_default().push(at);
        }
    }
    by_path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_says_what_it_mentions() {
        let text = "# Auth flow\n\nSee `src/auth.rs:3-4` here.\n\nsrc/main.rs:1-2\n\n```codex\ncodex 1\nfn 0,0 src/auth.rs > login\n```\n";
        let entry = read(Path::new("/r/.vortex/folios/auth.md"), text);
        assert_eq!(entry.title, "Auth flow");
        assert_eq!(entry.name, "auth");
        let mentions = entry.mentions();
        let paths: Vec<&str> = mentions.iter().map(|(path, _)| path.as_str()).collect();
        assert_eq!(paths, ["src/auth.rs", "src/main.rs", "src/auth.rs > login"]);
    }

    #[test]
    fn exports_are_not_documents() {
        assert!(is_export(Path::new("a/.vortex/folios/x.export.md")));
        assert!(!is_export(Path::new("a/.vortex/folios/x.md")));
    }
}
