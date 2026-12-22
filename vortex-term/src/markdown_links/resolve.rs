//! Resolving a link to the file (and heading) it goes to: the one resolver of `gd`, `Enter` in
//! the render mode, completion, the broken links and the backlinks.
//!
//! - A normal link is a path relative to the linking file (`docs/setup.md`, `../README.md`); one
//!   that starts with `/` is relative to the work tree, as on GitHub. `#install` alone is a
//!   heading of the linking file.
//! - A wiki link names a file: `[[setup]]` is `setup.md` (or a file named `setup`), anywhere in
//!   the work tree, matched without regard to case; `[[docs/setup]]` narrows it to a folder.
//!   Several files of that name are all offered, the closest to the linking file first: never a
//!   silent guess.
//! - The work tree is the git work tree of the linking file, and what git ignores is skipped;
//!   outside a repository, the current directory.
//! - An anchor names a heading of a Markdown file, by GitHub's slug (see
//!   [`super::parse::find_heading`]); in another file (`main.rs#L12`) it is never checked.
//!
//! The file names of a work tree (for wiki links and completion) are listed by a walk of its
//! folders, kept in memory (never on disk) and listed again only when they may be stale: see
//! [`names`].

use std::{
    collections::HashMap,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Instant, SystemTime},
};

use vortex_core::Rope;
use vortex_view::Editor;

use super::parse::{self, Heading, Kind, Link};

/// The extensions of Markdown files: those whose anchors are headings, and the notes a wiki link
/// names without an extension.
pub const MARKDOWN: &[&str] = &["md", "markdown", "mdown", "mkd", "mdx"];

/// Whether `path` is a Markdown file, by its extension.
pub fn is_markdown_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            MARKDOWN
                .iter()
                .any(|markdown| extension.eq_ignore_ascii_case(markdown))
        })
}

/// The work tree of a file in `dir`: the folder of its git repository, or the current
/// directory outside one.
pub fn work_tree(dir: &Path) -> PathBuf {
    dir.ancestors()
        .find(|dir| dir.join(".git").exists())
        .map(Path::to_path_buf)
        .unwrap_or_else(vortex_stdx::env::current_working_dir)
}

/// The folder links of `file` are relative to (the current directory for a buffer without a
/// file), and its work tree.
pub fn base(file: Option<&Path>) -> (PathBuf, PathBuf) {
    let dir = file
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(vortex_stdx::env::current_working_dir);
    let root = work_tree(&dir);
    (dir, root)
}

// The names of a work tree

/// The most files a walk lists: a work tree bigger than this (the home folder, when `vx` runs
/// there outside a repository) is listed only this far.
pub const MOST_FILES: usize = 200_000;

/// The files of a work tree, by name: what wiki links and completion look up.
#[derive(Debug)]
pub struct Names {
    pub root: PathBuf,
    /// When the walk was made.
    pub built: Instant,
    /// Every file, absolute, in the order of the walk.
    pub files: Vec<PathBuf>,
    /// The files by their lowercase name, and the Markdown ones by their lowercase stem too.
    by_name: HashMap<String, Vec<usize>>,
}

impl Names {
    /// Lists the files of `root`, skipping what git ignores and hidden files (`.git`...), up to
    /// [`MOST_FILES`].
    pub fn build(root: &Path) -> Self {
        let mut files = Vec::new();
        let walk = ignore::WalkBuilder::new(root)
            .hidden(true)
            .git_ignore(true)
            .git_exclude(true)
            .git_global(true)
            .parents(true)
            .follow_links(false)
            .build();
        for entry in walk.flatten() {
            if entry.file_type().is_some_and(|kind| kind.is_file()) {
                files.push(entry.into_path());
                if files.len() == MOST_FILES {
                    log::info!("listed the first {MOST_FILES} files of {}", root.display());
                    break;
                }
            }
        }
        Self::from_files(root, files)
    }

    pub fn from_files(root: &Path, files: Vec<PathBuf>) -> Self {
        let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, file) in files.iter().enumerate() {
            let Some(name) = file.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            by_name.entry(name.to_lowercase()).or_default().push(index);
            if is_markdown_path(file) {
                if let Some(stem) = file.file_stem().and_then(|stem| stem.to_str()) {
                    by_name.entry(stem.to_lowercase()).or_default().push(index);
                }
            }
        }
        Self {
            root: root.to_path_buf(),
            built: Instant::now(),
            files,
            by_name,
        }
    }

    /// The files a wiki link's `name` names: `setup` (`setup.md`, a file named `setup`),
    /// `setup.md`, `docs/setup` (in a folder whose path ends with `docs`).
    pub fn lookup(&self, name: &str) -> Vec<&Path> {
        let name = name.trim().trim_start_matches("./").trim_start_matches('/');
        let lower = name.to_lowercase();
        let (folder, file) = match lower.rsplit_once('/') {
            Some((folder, file)) => (Some(folder), file),
            None => (None, lower.as_str()),
        };
        let Some(found) = self.by_name.get(file) else {
            return Vec::new();
        };
        let mut paths: Vec<&Path> = found
            .iter()
            .map(|&index| self.files[index].as_path())
            .filter(|path| {
                folder.is_none_or(|folder| {
                    let parent = path.parent().unwrap_or(path);
                    let relative = parent.strip_prefix(&self.root).unwrap_or(parent);
                    let relative = relative.to_string_lossy().to_lowercase();
                    relative == folder || relative.ends_with(&format!("/{folder}"))
                })
            })
            .collect();
        paths.dedup();
        paths
    }

    /// The Markdown files.
    pub fn markdown(&self) -> impl Iterator<Item = &Path> {
        self.files
            .iter()
            .map(PathBuf::as_path)
            .filter(|path| is_markdown_path(path))
    }
}

/// What resolving links read, kept by the editor for its background threads: the names of work
/// trees, and the headings of the files linked to.
#[derive(Clone, Default)]
pub struct Cache(Arc<Kept>);

#[derive(Default)]
struct Kept {
    names: Mutex<HashMap<PathBuf, Arc<Names>>>,
    headings: Mutex<HeadingCache>,
}

impl Cache {
    pub fn of(editor: &Editor) -> Self {
        Self::clone(&editor.extensions.shared())
    }
}

/// The names of `root`, listed again when older than `max_age` (or never listed): a walk of the
/// work tree's folders, so it runs on a background thread. They are kept in memory only.
pub fn names(cache: &Cache, root: &Path, max_age: std::time::Duration) -> Arc<Names> {
    if let Some(names) = cached_names(cache, root) {
        if names.built.elapsed() <= max_age {
            return names;
        }
    }
    let names = Arc::new(Names::build(root));
    let mut kept = cache.0.names.lock().unwrap();
    kept.insert(root.to_path_buf(), names.clone());
    names
}

/// The names of `root` as last listed, if they were.
fn cached_names(cache: &Cache, root: &Path) -> Option<Arc<Names>> {
    cache.0.names.lock().unwrap().get(root).cloned()
}

// Resolving

/// Where a link goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    /// A web address: yanked, never opened or checked.
    Web(String),
    /// A file (or a folder), the link's anchor with it.
    File {
        path: PathBuf,
        anchor: Option<String>,
    },
    /// Several files have the wiki link's name, the closest to the linking file first.
    Several {
        paths: Vec<PathBuf>,
        anchor: Option<String>,
    },
    /// No such file.
    Missing,
}

/// How [`resolve`] gets the names of the work tree, for wiki links only: listed again when a
/// name isn't found and they are older than `stale_after` (a file created since).
pub struct NameSource<'a> {
    pub root: &'a Path,
    pub stale_after: std::time::Duration,
    pub cache: &'a Cache,
}

/// Resolves `link`, of the file `from` (`None` for a buffer without a file).
pub fn resolve(link: &Link, from: Option<&Path>, names: &NameSource) -> Resolved {
    let (dir, root) = base(from);
    let anchor = link.anchor.clone();
    match link.kind {
        Kind::Web => Resolved::Web(link.target.clone()),
        _ if link.target.is_empty() => match from {
            Some(from) => Resolved::File {
                path: from.to_path_buf(),
                anchor,
            },
            None => Resolved::Missing,
        },
        Kind::Normal => {
            let target = Path::new(&link.target);
            let path = if target.is_absolute() {
                // `/docs/setup.md`: from the work tree, as on GitHub, else the file system's
                let in_tree = root.join(target.strip_prefix("/").unwrap_or(target));
                if in_tree.exists() {
                    in_tree
                } else {
                    target.to_path_buf()
                }
            } else {
                dir.join(target)
            };
            let path = vortex_stdx::path::normalize(path);
            if path.exists() {
                Resolved::File { path, anchor }
            } else {
                Resolved::Missing
            }
        }
        Kind::Wiki => {
            let mut listed = names_of(names, None);
            let mut paths = existing(&listed, &link.target);
            if paths.is_empty() && listed.built.elapsed() > names.stale_after {
                listed = names_of(names, Some(std::time::Duration::ZERO));
                paths = existing(&listed, &link.target);
            }
            closest_first(&mut paths, &dir);
            match paths.len() {
                0 => Resolved::Missing,
                1 => Resolved::File {
                    path: paths.remove(0),
                    anchor,
                },
                _ => Resolved::Several { paths, anchor },
            }
        }
    }
}

/// The names of `source`: as listed, unless never listed or older than `max_age`.
fn names_of(source: &NameSource, max_age: Option<std::time::Duration>) -> Arc<Names> {
    match (cached_names(source.cache, source.root), max_age) {
        (Some(names), None) => names,
        (_, max_age) => names(
            source.cache,
            source.root,
            max_age.unwrap_or(std::time::Duration::MAX),
        ),
    }
}

/// The files of `name` that still exist (one may have been deleted since the walk).
fn existing(names: &Names, name: &str) -> Vec<PathBuf> {
    names
        .lookup(name)
        .into_iter()
        .filter(|path| path.exists())
        .map(Path::to_path_buf)
        .collect()
}

/// Sorts `paths` by their distance from the folder `dir` (the folders to go up, then down), then
/// by path.
pub fn closest_first(paths: &mut [PathBuf], dir: &Path) {
    paths.sort_by_cached_key(|path| (distance(dir, path), path.clone()));
}

fn distance(dir: &Path, path: &Path) -> usize {
    fn parts(path: &Path) -> Vec<Component<'_>> {
        path.components().collect()
    }
    let from = parts(dir);
    let to = parts(path.parent().unwrap_or(path));
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    (from.len() - common) + (to.len() - common)
}

// Headings of the files linked to

/// The text of the open buffers, by path: a link to an open file checks its headings as they are
/// in the buffer, saved or not.
pub type Open = HashMap<PathBuf, Rope>;

type HeadingCache = HashMap<PathBuf, (Option<SystemTime>, u64, Arc<Vec<Heading>>)>;

/// The headings of the Markdown file `path`: from its buffer if it is open, else from the file,
/// read again only when it changed (its modification time or size).
pub fn headings_of(cache: &Cache, path: &Path, open: &Open) -> Arc<Vec<Heading>> {
    if let Some(text) = open.get(path) {
        return Arc::new(parse::headings(&text.to_string()));
    }
    let Ok(metadata) = std::fs::metadata(path) else {
        return Arc::default();
    };
    let stamp = (metadata.modified().ok(), metadata.len());
    if let Some((modified, len, headings)) = cache.0.headings.lock().unwrap().get(path) {
        if (*modified, *len) == stamp {
            return headings.clone();
        }
    }
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let headings = Arc::new(parse::headings(&text));
    let mut kept = cache.0.headings.lock().unwrap();
    kept.insert(path.to_path_buf(), (stamp.0, stamp.1, headings.clone()));
    headings
}

/// What is wrong with a link, if anything: the message of its diagnostic. A web link, a link to
/// a file that exists (with its heading, for a Markdown file), several files of a wiki link's
/// name: nothing.
pub fn problem(
    link: &Link,
    from: Option<&Path>,
    names: &NameSource,
    open: &Open,
) -> Option<String> {
    match resolve(link, from, names) {
        Resolved::Web(_) | Resolved::Several { .. } => None,
        Resolved::Missing => Some(match link.kind {
            Kind::Wiki => format!("No file named {}", link.target),
            _ if link.target.is_empty() => "No file for this link".to_string(),
            _ => format!("No file {}", link.target),
        }),
        Resolved::File { path, anchor } => {
            let anchor = anchor.filter(|anchor| !anchor.is_empty())?;
            if path.is_dir() || !is_markdown_path(&path) && !link.target.is_empty() {
                return None;
            }
            let headings = headings_of(names.cache, &path, open);
            if parse::find_heading(&headings, &anchor).is_some() {
                return None;
            }
            Some(if link.target.is_empty() {
                format!("No heading #{anchor}")
            } else {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                format!("No heading #{anchor} in {name}")
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(files: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".git")).unwrap();
        for file in files {
            let path = dir.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, format!("# {file}\n\n## Install steps\n")).unwrap();
        }
        dir
    }

    fn link(text: &str) -> Link {
        parse::links(text).remove(0)
    }

    fn source<'a>(root: &'a Path, cache: &'a Cache) -> NameSource<'a> {
        NameSource {
            root,
            stale_after: std::time::Duration::ZERO,
            cache,
        }
    }

    #[test]
    fn normal_links_are_relative_to_the_linking_file() {
        let dir = tree(&["docs/guide.md", "docs/setup.md", "README.md"]);
        let root = vortex_stdx::path::canonicalize(dir.path());
        let from = root.join("docs/guide.md");
        let cache = Cache::default();
        let names = source(&root, &cache);
        assert_eq!(
            resolve(&link("[a](setup.md#install-steps)"), Some(&from), &names),
            Resolved::File {
                path: root.join("docs/setup.md"),
                anchor: Some("install-steps".into())
            }
        );
        assert_eq!(
            resolve(&link("[a](../README.md)"), Some(&from), &names),
            Resolved::File {
                path: root.join("README.md"),
                anchor: None
            }
        );
        assert_eq!(
            resolve(&link("[a](/README.md)"), Some(&from), &names),
            Resolved::File {
                path: root.join("README.md"),
                anchor: None
            },
            "from the work tree, as on GitHub"
        );
        assert_eq!(
            resolve(&link("[a](#install-steps)"), Some(&from), &names),
            Resolved::File {
                path: from.clone(),
                anchor: Some("install-steps".into())
            }
        );
        assert_eq!(
            resolve(&link("[a](nope.md)"), Some(&from), &names),
            Resolved::Missing
        );
        assert_eq!(
            resolve(&link("<https://example.com/a>"), Some(&from), &names),
            Resolved::Web("https://example.com/a".into())
        );
    }

    #[test]
    fn wiki_links_find_files_by_name_closest_first() {
        let dir = tree(&[
            "notes/today.md",
            "notes/setup.md",
            "archive/old/setup.md",
            "Logo.PNG",
            "docs/unique.md",
        ]);
        let root = vortex_stdx::path::canonicalize(dir.path());
        let from = root.join("notes/today.md");
        let cache = Cache::default();
        let names = source(&root, &cache);
        assert_eq!(
            resolve(&link("[[unique]]"), Some(&from), &names),
            Resolved::File {
                path: root.join("docs/unique.md"),
                anchor: None
            }
        );
        assert_eq!(
            resolve(&link("[[UNIQUE.md|alias]]"), Some(&from), &names),
            Resolved::File {
                path: root.join("docs/unique.md"),
                anchor: None
            }
        );
        assert_eq!(
            resolve(&link("[[logo.png]]"), Some(&from), &names),
            Resolved::File {
                path: root.join("Logo.PNG"),
                anchor: None
            }
        );
        // two files of that name: both, the closest first
        assert_eq!(
            resolve(&link("[[setup#Install steps]]"), Some(&from), &names),
            Resolved::Several {
                paths: vec![
                    root.join("notes/setup.md"),
                    root.join("archive/old/setup.md")
                ],
                anchor: Some("Install steps".into())
            }
        );
        // a folder narrows it
        assert_eq!(
            resolve(&link("[[old/setup]]"), Some(&from), &names),
            Resolved::File {
                path: root.join("archive/old/setup.md"),
                anchor: None
            }
        );
        assert_eq!(
            resolve(&link("[[nothing]]"), Some(&from), &names),
            Resolved::Missing
        );
    }

    #[test]
    fn ignored_and_hidden_files_are_skipped() {
        let dir = tree(&["notes/a.md", "build/out.md", ".hidden/secret.md"]);
        std::fs::write(dir.path().join(".gitignore"), "build/\n").unwrap();
        let root = vortex_stdx::path::canonicalize(dir.path());
        let from = root.join("notes/a.md");
        let cache = Cache::default();
        let names = source(&root, &cache);
        for name in ["[[out]]", "[[secret]]"] {
            assert_eq!(resolve(&link(name), Some(&from), &names), Resolved::Missing);
        }
    }

    #[test]
    fn a_file_created_after_the_walk_is_found() {
        let dir = tree(&["a.md"]);
        let root = vortex_stdx::path::canonicalize(dir.path());
        let from = root.join("a.md");
        let cache = Cache::default();
        let names = source(&root, &cache);
        assert_eq!(
            resolve(&link("[[b]]"), Some(&from), &names),
            Resolved::Missing
        );
        std::fs::write(root.join("b.md"), "# B\n").unwrap();
        assert!(matches!(
            resolve(&link("[[b]]"), Some(&from), &names),
            Resolved::File { .. }
        ));
    }

    #[test]
    fn problems_name_the_missing_file_or_heading() {
        let dir = tree(&["docs/guide.md", "docs/setup.md", "src/main.rs"]);
        let root = vortex_stdx::path::canonicalize(dir.path());
        let from = root.join("docs/guide.md");
        let cache = Cache::default();
        let names = source(&root, &cache);
        let open = Open::new();
        let problem = |text: &str| super::problem(&link(text), Some(&from), &names, &open);
        assert_eq!(problem("[a](setup.md)"), None);
        assert_eq!(problem("[a](setup.md#install-steps)"), None);
        assert_eq!(
            problem("[a](setup.md#nope)"),
            Some("No heading #nope in setup.md".into())
        );
        assert_eq!(
            problem("[a](missing.md)"),
            Some("No file missing.md".into())
        );
        assert_eq!(problem("[[missing]]"), Some("No file named missing".into()));
        assert_eq!(problem("[[setup#Install steps]]"), None);
        assert_eq!(problem("[a](#nope)"), Some("No heading #nope".into()));
        assert_eq!(
            problem("[a](https://example.com/nope)"),
            None,
            "never checked"
        );
        assert_eq!(
            problem("[a](../src/main.rs#L3)"),
            None,
            "not a Markdown file"
        );
        // an open buffer's headings count, saved or not
        let mut open = Open::new();
        open.insert(root.join("docs/setup.md"), Rope::from("# Fresh\n"));
        assert_eq!(
            super::problem(&link("[a](setup.md#fresh)"), Some(&from), &names, &open),
            None
        );
    }
}
