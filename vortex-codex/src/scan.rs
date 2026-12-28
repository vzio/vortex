//! The repository at once: its folders and files with their lines of code, in one walk of the
//! disk (ignore files applied), before any language server runs. It is all the layout needs.
//!
//! Repositories inside it (submodules, clones: a folder with a `.git` of its own) are nodes
//! whose contents are scanned only when asked ([`scan_folder`]): they are often most of the
//! folders, and their files are not this repository's.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use vortex_core::syntax::Loader;
use vortex_core::{Language, Rope};

use vortex_codex_layout::SymbolKind;

#[cfg(test)]
use crate::model::Nested;
use crate::model::{Model, Span, Stamp, Why};

/// Whether files of `language` are code: its tags query names functions or methods. Data
/// (TOML, JSON) and prose (Markdown) don't, so their lines don't count.
///
/// It reads the query's text: compiling it takes longer than the rest of the scan, and what needs it
/// compiled comes later, in the background.
pub fn is_code(loader: &Loader, language: Language) -> bool {
    let config = loader.language(language).config();
    let name = &config.language_id;
    let text = vortex_core::syntax::read_query(name, "tags.scm");
    let code = text
        .lines()
        .map(|line| line.split(';').next().unwrap_or(""));
    let mut words = code.flat_map(|line| line.split(|c: char| c.is_whitespace() || c == ')'));
    let names_functions =
        words.any(|word| matches!(word, "@definition.function" | "@definition.method"));
    let grammar = config.grammar.as_deref().unwrap_or(name);
    names_functions && matches!(vortex_loader::grammar::get_language(grammar), Ok(Some(_)))
}

/// Non-blank lines.
pub fn count_lines(text: &str) -> u32 {
    text.lines().filter(|line| !line.trim().is_empty()).count() as u32
}

/// Whether `dir` holds a repository of its own: a `.git` directory, or the `.git` file of a
/// submodule or a linked worktree.
pub fn is_repository(dir: &Path) -> bool {
    dir.join(".git").exists()
}

/// How far a scan is, for a screen to say so while it runs: the files found so far, then the
/// list of them, and how many of it were read, from the first.
#[derive(Debug, Default)]
pub struct Reading {
    found: AtomicUsize,
    files: OnceLock<Vec<ReadFile>>,
    read: AtomicUsize,
}

/// A file of a [`Reading`].
#[derive(Debug)]
pub struct ReadFile {
    /// Its path in the repository.
    pub path: PathBuf,
    /// Its lines of code, once it was read; 0 for one that isn't code.
    lines: AtomicU32,
}

impl ReadFile {
    pub fn new(path: PathBuf, lines: u32) -> Self {
        let lines = AtomicU32::new(lines);
        Self { path, lines }
    }

    pub fn lines(&self) -> u32 {
        self.lines.load(Ordering::Relaxed)
    }
}

impl Reading {
    /// The files found so far: all there are once [`Self::files`] has them.
    pub fn found(&self) -> usize {
        self.found.load(Ordering::Relaxed)
    }

    /// The files, sorted, once they are all found.
    pub fn files(&self) -> Option<&[ReadFile]> {
        self.files.get().map(Vec::as_slice)
    }

    /// How many of [`Self::files`] were read.
    pub fn read(&self) -> usize {
        self.read.load(Ordering::Acquire)
    }
}

/// The files under `folder` the ignore files keep (hidden ones skipped), sorted, and the
/// folders below it holding another repository, which the walk doesn't enter unless `descend`
/// lists them (their files are that repository's). `found_file` hears of each file.
fn walk(
    folder: &Path,
    descend: &HashSet<PathBuf>,
    found_file: impl Fn(),
) -> (Vec<(PathBuf, Stamp)>, Vec<PathBuf>) {
    let nested = Arc::new(Mutex::new(Vec::new()));
    let found = nested.clone();
    let descend = descend.clone();
    let mut files: Vec<_> = ignore::WalkBuilder::new(folder)
        .hidden(true)
        .require_git(false)
        .filter_entry(move |entry| {
            let dir = entry.file_type().is_some_and(|kind| kind.is_dir());
            if entry.depth() == 0 || !dir || !is_repository(entry.path()) {
                return true;
            }
            if descend.contains(entry.path()) {
                return true;
            }
            found
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .push(entry.path().to_path_buf());
            false
        })
        .build()
        .flatten()
        .filter(|entry| entry.file_type().is_some_and(|kind| kind.is_file()))
        .map(|entry| {
            let metadata = entry.metadata().ok();
            let stamp = Stamp {
                modified: metadata.as_ref().and_then(|data| data.modified().ok()),
                bytes: metadata.map_or(0, |data| data.len()),
            };
            found_file();
            (entry.into_path(), stamp)
        })
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut nested = std::mem::take(&mut *nested.lock().unwrap_or_else(|e| e.into_inner()));
    nested.sort();
    (files, nested)
}

/// Whether [`walk`] leaves `folder`, below `root`, out for what it is or what the ignore files say
/// of it. The folders it is in are asked about on their own.
pub(crate) fn leaves_out(root: &Path, folder: &Path) -> bool {
    use ignore::{gitignore::Gitignore, Match};
    let hidden = folder
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with('.'));
    if hidden {
        return true;
    }
    // the nearest file that says something wins, as in the walk
    let holding = folder.ancestors().skip(1);
    let said = holding
        .take_while(|dir| dir.starts_with(root))
        .flat_map(|dir| [dir.join(".ignore"), dir.join(".gitignore")])
        .chain([root.join(".git/info/exclude")])
        .filter(|file| file.is_file())
        .find_map(|file| {
            // (the patterns of `.git/info/exclude` are relative to the repository)
            let mut rules = ignore::gitignore::GitignoreBuilder::new(
                file.parent()
                    .filter(|dir| !dir.ends_with(".git/info"))
                    .unwrap_or(root),
            );
            rules.add(&file);
            match rules.build().ok()?.matched(folder, true) {
                Match::Ignore(_) => Some(true),
                Match::Whitelist(_) => Some(false),
                Match::None => None,
            }
        });
    said.unwrap_or_else(|| Gitignore::global().0.matched(folder, true).is_ignore())
}

/// Whether the file is code (and its language's id), and its lines of code read from disk.
struct Reader<'a> {
    loader: &'a Loader,
    code: HashMap<Language, bool>,
}

impl Reader<'_> {
    fn read(&mut self, path: &Path) -> (Option<String>, bool, u32) {
        let loader = self.loader;
        let language = loader.language_for_filename(path);
        let is_code = language.is_some_and(|language| {
            *self
                .code
                .entry(language)
                .or_insert_with(|| is_code(loader, language))
        });
        let lines = if is_code {
            std::fs::read_to_string(path)
                .map(|text| count_lines(&text))
                .unwrap_or(0)
        } else {
            0
        };
        let name = language.map(|language| loader.language(language).config().language_id.clone());
        (name, is_code, lines)
    }
}

/// What a scan of a folder found: its files with their language, whether they are code, their
/// lines of code and stamps, and the folders below it holding another repository (not entered).
#[derive(Debug, Default)]
pub struct Found {
    pub files: Vec<(PathBuf, Option<String>, bool, u32, Stamp)>,
    pub nested: Vec<PathBuf>,
}

impl Found {
    /// Adds what was found to `model`.
    pub fn add_to(self, model: &mut Model) {
        for (path, language, code, lines, stamp) in self.files {
            let id = model.add_file(&path, language, code, lines);
            model.set_stamp(id, stamp);
        }
        for path in self.nested {
            model.add_nested(&path);
        }
    }
}

/// Scans `folder` (the repository, or a repository inside it): every file the ignore files
/// keep (hidden ones skipped), with its language, lines of code, size and modification time;
/// the repositories inside it are found but not entered.
pub fn scan_folder(folder: &Path, loader: &Loader) -> Found {
    scan_folder_with(folder, loader, &Reading::default(), &|| ())
}

/// [`scan_folder`], which says how far it is in `reading`, and calls `went_on` after each file.
fn scan_folder_with(
    folder: &Path,
    loader: &Loader,
    reading: &Reading,
    went_on: &dyn Fn(),
) -> Found {
    let mut reader = Reader {
        loader,
        code: HashMap::new(),
    };
    let (files, nested) = walk(folder, &HashSet::new(), || {
        reading.found.fetch_add(1, Ordering::Relaxed);
        went_on();
    });
    let list = reading.files.get_or_init(|| {
        let file =
            |path: &Path| ReadFile::new(path.strip_prefix(folder).unwrap_or(path).to_path_buf(), 0);
        files.iter().map(|(path, _)| file(path)).collect()
    });
    let files = files
        .into_iter()
        .zip(list)
        .map(|((path, stamp), listed)| {
            let (language, code, lines) = reader.read(&path);
            listed.lines.store(lines, Ordering::Relaxed);
            reading.read.fetch_add(1, Ordering::Release);
            went_on();
            (path, language, code, lines, stamp)
        })
        .collect();
    Found { files, nested }
}

/// What tree-sitter counts in a file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counts {
    /// The program starts there.
    pub entry: bool,
    /// The places that import something.
    pub imports: u32,
    /// The types, functions and other definitions its tags query names.
    pub symbols: u32,
    /// Their names, to find them by before a server is asked about the file.
    pub names: Vec<Name>,
    /// Its lines of code that are tests.
    pub tests: u32,
    /// A tool wrote it, by its own words.
    pub generated: bool,
}

/// The name of a definition and where it is (line and column, in the file's text).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    pub name: Box<str>,
    pub at: (u32, u32),
    pub what: SymbolKind,
    /// Its file's tests have it.
    pub test: bool,
}

/// Whether `text` says that a tool wrote it: a notice at its beginning, or lines of C that name the
/// file they were made of (`#line 3 "parser.y"`).
pub fn is_generated(text: &Rope) -> bool {
    text.lines_at(0).take(100).enumerate().any(|(at, line)| {
        let line = line.slice(..line.len_chars().min(300)).to_string();
        let notice = ["@generated", "DO NOT EDIT", "Code generated by"];
        at < 20 && notice.iter().any(|notice| line.contains(notice)) || line.starts_with("#line ")
    })
}

/// The lines of `text` that are not blank and are in one of `spans`.
pub(crate) fn lines_in(text: &Rope, spans: &[Span]) -> u32 {
    let mut spans: Vec<(u32, u32)> = spans.iter().map(|s| (s.start.0, s.end.0)).collect();
    spans.sort_unstable();
    let mut spans = spans.into_iter().peekable();
    // where the spans that started so far end
    let mut end = None;
    let lines = text.lines().zip(0u32..).filter(|&(line, at)| {
        while let Some((_, last)) = spans.next_if(|&(start, _)| start <= at) {
            end = end.max(Some(last));
        }
        end.is_some_and(|end| at <= end) && !line.chars().all(char::is_whitespace)
    });
    lines.count() as u32
}

/// The import sites and the symbols of `files` (code files on disk), counted by tree-sitter on
/// `threads` threads; a file that can't be read or parsed counts none. Each batch of results goes
/// to `found` as soon as it is counted.
pub fn count_sites(
    files: &[PathBuf],
    loader: &Loader,
    threads: usize,
    found: &(dyn Fn(Vec<(PathBuf, Counts)>) + Sync),
) {
    const BATCH: usize = 32;
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..threads.max(1) {
            scope.spawn(|| loop {
                let start = next.fetch_add(BATCH, std::sync::atomic::Ordering::Relaxed);
                if start >= files.len() {
                    return;
                }
                let batch = files[start..(start + BATCH).min(files.len())]
                    .iter()
                    .map(|path| {
                        let count = std::fs::read_to_string(path)
                            .ok()
                            .and_then(|text| {
                                let rope = Rope::from(text.as_str());
                                crate::syntax::counts(loader, path, &rope)
                            })
                            .unwrap_or_default();
                        (path.clone(), count)
                    })
                    .collect();
                found(batch);
            });
        }
    });
}

/// The model of the repository at `root` (see [`scan_folder`]).
pub fn scan(root: &Path, loader: &Loader) -> Model {
    let mut model = Model::new(root.to_path_buf());
    scan_folder(root, loader).add_to(&mut model);
    model
}

/// [`scan`], which says how far it is in `reading`, and calls `went_on` after each file; the
/// error of a `root` that can't be listed.
pub fn scan_with(
    root: &Path,
    loader: &Loader,
    reading: &Reading,
    went_on: &dyn Fn(),
) -> std::io::Result<Model> {
    std::fs::read_dir(root)?;
    let mut model = Model::new(root.to_path_buf());
    scan_folder_with(root, loader, reading, went_on).add_to(&mut model);
    Ok(model)
}

/// What changed on disk since `model` was made or last brought up to date: files created,
/// changed (another modification time or size) and deleted, with their new lines of code and
/// stamps; and repositories inside it that are new. One walk of the disk (into the nested
/// repositories already scanned, not the others); only the changed files are read.
pub fn changes(model: &Model, loader: &Loader) -> Changes {
    let mut reader = Reader {
        loader,
        code: HashMap::new(),
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let (files, nested) = walk(&model.root, &model.scanned_nested(), || ());
    for (path, stamp) in files {
        match model.file(&path) {
            Some(id) => {
                seen.insert(id);
                if model.stamp(id) != Some(stamp) {
                    let (_, _, lines) = reader.read(&path);
                    out.push((path, Why::Changed { lines }, Some(stamp)));
                }
            }
            None => {
                let (_, code, lines) = reader.read(&path);
                out.push((path, Why::Created { lines, code }, Some(stamp)));
            }
        }
    }
    for id in model.files() {
        if !seen.contains(&id) && model.unscanned_holding(&model.path(id)).is_none() {
            out.push((model.root.join(model.path(id)), Why::Deleted, None));
        }
    }
    let nested = nested
        .into_iter()
        .filter(|path| model.find(path).is_none())
        .collect();
    Changes { files: out, nested }
}

/// What [`changes`] found.
#[derive(Debug, Default)]
pub struct Changes {
    pub files: Vec<(PathBuf, Why, Option<Stamp>)>,
    /// Repositories inside the repository that the model doesn't know yet.
    pub nested: Vec<PathBuf>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.nested.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_of_tests_are_counted_once() {
        let text = &Rope::from("a\n\nb\nc\nd\ne\n");
        let span = |start, end| Span {
            start: (start, 0),
            end: (end, 1),
        };
        assert_eq!(lines_in(text, &[]), 0);
        // the one inside another, and the blank line, don't count
        assert_eq!(lines_in(text, &[span(1, 3), span(2, 2)]), 2);
        assert_eq!(lines_in(text, &[span(5, 5), span(0, 0)]), 2);
    }

    #[test]
    fn changes_on_disk_are_found_by_their_stamps() {
        let dir = std::env::temp_dir().join(format!("vortex_codex_scan_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/a.txt"), "one\n").unwrap();
        std::fs::write(dir.join("src/b.txt"), "two\n").unwrap();
        let config = vortex_loader::config::default_lang_config();
        let loader = Loader::new(config.try_into().unwrap());
        let model = scan(&dir, &loader);
        assert!(changes(&model, &loader).is_empty());
        std::fs::write(dir.join("src/a.txt"), "one, longer\n").unwrap();
        std::fs::remove_file(dir.join("src/b.txt")).unwrap();
        std::fs::write(dir.join("src/c.txt"), "three\n").unwrap();
        let mut found: Vec<_> = changes(&model, &loader)
            .files
            .into_iter()
            .map(|(path, why, _)| (path.strip_prefix(&dir).unwrap().to_path_buf(), why))
            .collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            found,
            vec![
                (PathBuf::from("src/a.txt"), Why::Changed { lines: 0 }),
                (PathBuf::from("src/b.txt"), Why::Deleted),
                (
                    PathBuf::from("src/c.txt"),
                    Why::Created {
                        lines: 0,
                        code: false
                    }
                ),
            ]
        );
    }

    #[test]
    fn a_scan_says_how_far_it_is() {
        let dir = std::env::temp_dir().join(format!("vortex_codex_reading_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/a.txt"), "one\n").unwrap();
        std::fs::write(dir.join("src/b.txt"), "two\n").unwrap();
        let config = vortex_loader::config::default_lang_config();
        let loader = Loader::new(config.try_into().unwrap());
        let reading = Reading::default();
        let seen = std::cell::RefCell::new(Vec::new());
        let model = scan_with(&dir, &loader, &reading, &|| {
            let listed = reading.files().map(<[ReadFile]>::len);
            seen.borrow_mut()
                .push((reading.found(), listed, reading.read()));
        });
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(model.unwrap().files().count(), 2);
        // the number of files is known only once all are found
        assert_eq!(
            seen.into_inner(),
            [(1, None, 0), (2, None, 0), (2, Some(2), 1), (2, Some(2), 2)]
        );
        assert_eq!(reading.files().unwrap()[1].path, Path::new("src/b.txt"));
        // it is gone now: no model, and why
        assert!(scan_with(&dir, &loader, &Reading::default(), &|| ()).is_err());
    }

    #[test]
    fn repositories_inside_are_nodes_scanned_only_when_asked() {
        let dir = std::env::temp_dir().join(format!("vortex_codex_nested_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for folder in ["src", "sub/inner", "sub/deep"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        std::fs::write(dir.join("src/a.txt"), "a\n").unwrap();
        // a submodule's `.git` is a file; a clone's, a folder
        std::fs::write(dir.join("sub/.git"), "gitdir: ../.git/modules/sub\n").unwrap();
        std::fs::write(dir.join("sub/b.txt"), "b\n").unwrap();
        std::fs::write(dir.join("sub/inner/c.txt"), "c\n").unwrap();
        std::fs::create_dir_all(dir.join("sub/deep/.git")).unwrap();
        std::fs::write(dir.join("sub/deep/d.txt"), "d\n").unwrap();
        let config = vortex_loader::config::default_lang_config();
        let loader = Loader::new(config.try_into().unwrap());

        let mut model = scan(&dir, &loader);
        let sub = model.find(Path::new("sub")).unwrap();
        assert!(model.file(Path::new("src/a.txt")).is_some());
        assert_eq!(model.node(sub).nested, Nested::Unscanned);
        assert!(model.node(sub).children.is_empty(), "not entered");
        assert_eq!(
            model.unscanned_holding(Path::new("sub/inner/c.txt")),
            Some(sub)
        );
        assert!(changes(&model, &loader).is_empty(), "still not entered");

        let found = scan_folder(&dir.join("sub"), &loader);
        model.set_scanned(sub);
        found.add_to(&mut model);
        assert_eq!(model.node(sub).nested, Nested::Scanned);
        assert!(model.file(Path::new("sub/b.txt")).is_some());
        assert!(model.file(Path::new("sub/inner/c.txt")).is_some());
        let deep = model.find(Path::new("sub/deep")).unwrap();
        assert_eq!(model.node(deep).nested, Nested::Unscanned);
        assert!(model.file(Path::new("sub/deep/d.txt")).is_none());
        // a later walk goes into the scanned one, and not into the other
        assert!(changes(&model, &loader).is_empty());
        std::fs::write(dir.join("sub/b.txt"), "b, longer\n").unwrap();
        std::fs::write(dir.join("sub/deep/d.txt"), "d, longer\n").unwrap();
        let found = changes(&model, &loader);
        std::fs::remove_dir_all(&dir).unwrap();
        let paths: Vec<_> = found
            .files
            .iter()
            .map(|(path, _, _)| path.clone())
            .collect();
        assert_eq!(paths, vec![dir.join("sub/b.txt")]);
    }

    #[test]
    fn files_without_lines_of_code_show_their_size() {
        let dir = std::env::temp_dir().join(format!("vortex_codex_sizes_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("notes.md"), "# Notes\n\n".repeat(200)).unwrap();
        std::fs::write(dir.join("data.json"), "{\"a\": 1}\n").unwrap();
        let config = vortex_loader::config::default_lang_config();
        let loader = Loader::new(config.try_into().unwrap());
        let model = scan(&dir, &loader);
        std::fs::remove_dir_all(&dir).unwrap();
        let (graph, _) = model.graph();
        let facts = vortex_codex_layout::Facts::new(&graph);
        let card = |path: &str| {
            let id = graph.find(path).unwrap();
            (
                vortex_codex_layout::cards::block_line(&graph, &facts, id),
                vortex_codex_layout::cards::contents(&graph, &facts, id),
            )
        };
        assert_eq!(card("notes.md").0, "notes.md - 2 KB");
        assert_eq!(card("notes.md").1, vec!["2 KB"]);
        assert_eq!(card("data.json").0, "data.json - 9 B");
    }

    #[test]
    fn blank_lines_dont_count() {
        assert_eq!(count_lines("fn a() {\n\n    1\n}\n\n"), 3);
    }
}
