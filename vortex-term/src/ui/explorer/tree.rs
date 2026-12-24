//! The directories of the tree: what is in them, read once in the background and kept, and which
//! entries git ignores.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use parking_lot::{Condvar, Mutex};

use super::gitignore::{DirRules, Matcher, Outer};
use super::row::Entry;
use crate::live::GLANCE;

#[derive(Clone, Debug)]
pub struct Node {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
    /// Ignored by git, directly or because a parent directory is.
    pub ignored: bool,
}

type Listings = HashMap<PathBuf, Arc<Listing>>;

/// The entries of a directory, as listed at `stamp`.
struct Listing {
    stamp: Stamp,
    listed_at: SystemTime,
    /// Whether the directory itself was ignored, which makes all its entries ignored.
    dir_ignored: bool,
    /// The directory's own ignore rules, for listing the directories below it.
    rules: Arc<DirRules>,
    entries: Vec<Node>,
    /// The directories among the entries, and whether git ignores them.
    dirs: HashMap<PathBuf, bool>,
}

/// Modification times of a directory and of its `.gitignore`. The first changes when entries are
/// added, removed or renamed, the second when the ignore rules of the directory change.
type Stamp = (Option<SystemTime>, Option<SystemTime>);

fn stamp(dir: &Path) -> Stamp {
    let modified = |path: &Path| path.metadata().and_then(|meta| meta.modified()).ok();
    (modified(dir), modified(&dir.join(".gitignore")))
}

/// Modification times are coarse (a kernel tick on Linux), so a change made right after a listing
/// can keep the same time. Like git's "racy" entries, a listing made this soon after a change is
/// never trusted.
const RACY: Duration = Duration::from_secs(2);

impl Listing {
    fn is_current(&self, dir: &Path) -> bool {
        let (dir_time, ignore_time) = self.stamp;
        let racy = [dir_time, ignore_time]
            .into_iter()
            .flatten()
            .any(|time| time + RACY >= self.listed_at);
        !racy && stamp(dir) == self.stamp
    }
}

/// Drops the listings of the directories that changed on disk, with the ones below them: a
/// `.gitignore` applies to the whole subtree.
fn drop_changed_listings(listings: &mut Listings) {
    let changed: Vec<PathBuf> = listings
        .iter()
        .filter(|(dir, listing)| !listing.is_current(dir))
        .map(|(dir, _)| dir.clone())
        .collect();
    if !changed.is_empty() {
        listings.retain(|dir, _| !changed.iter().any(|changed| dir.starts_with(changed)));
    }
}

/// Reads directories into `listings`, with the ignore rules of the tree rooted at `root`.
struct Lister<'a> {
    root: &'a Path,
    outer: &'a Outer,
    listings: &'a mut Listings,
}

impl Lister<'_> {
    /// The listing of `dir`, unless it is already there. The directories above it up to the root
    /// are expected to be listed already, for their ignore rules.
    fn list(&mut self, dir: &Path, dir_ignored: bool) -> Option<Arc<Listing>> {
        let listed = self
            .listings
            .get(dir)
            .is_some_and(|listing| listing.dir_ignored == dir_ignored);
        if listed {
            return None;
        }
        let stamp = stamp(dir);
        let listed_at = SystemTime::now();
        // Everything inside an ignored directory is ignored, its rules don't matter.
        let (rules, entries) = if dir_ignored {
            (Arc::default(), list_dir(dir, None))
        } else {
            let rules = DirRules::read(dir);
            let mut chain = vec![rules.clone()];
            chain.extend(
                dir.ancestors()
                    .skip(1)
                    .take_while(|parent| parent.starts_with(self.root))
                    .map(|parent| match self.listings.get(parent) {
                        Some(listing) => listing.rules.clone(),
                        None => DirRules::read(parent),
                    }),
            );
            let entries = list_dir(dir, Some(&Matcher::new(&chain, self.outer)));
            (rules, entries)
        };
        let dirs = entries
            .iter()
            .filter(|entry| entry.is_dir)
            .map(|entry| (entry.path.clone(), entry.ignored))
            .collect();
        let listing = Arc::new(Listing {
            stamp,
            listed_at,
            dir_ignored,
            rules,
            entries,
            dirs,
        });
        self.listings.insert(dir.to_path_buf(), listing.clone());
        Some(listing)
    }
}

/// The expanded directories that can be seen, parents first, and whether git ignores them: the
/// ones whose parents are listed and expanded.
fn visible_dirs(
    root: &Path,
    listings: &Listings,
    expanded: &HashSet<PathBuf>,
) -> Vec<(PathBuf, bool)> {
    let mut below: HashMap<&Path, Vec<&PathBuf>> = HashMap::new();
    for dir in expanded {
        if let Some(parent) = dir.parent() {
            below.entry(parent).or_default().push(dir);
        }
    }
    let mut visible = vec![(root.to_path_buf(), false)];
    let mut at = 0;
    while let Some((dir, _)) = visible.get(at) {
        let children = below.get(dir.as_path()).into_iter().flatten();
        let found: Vec<_> = listings
            .get(dir)
            .into_iter()
            .flat_map(|listing| {
                children
                    .clone()
                    .filter_map(|&child| Some((child.clone(), *listing.dirs.get(child)?)))
            })
            .collect();
        visible.extend(found);
        at += 1;
    }
    visible
}

/// A path to expand to, and whether to go inside a directory ignored by git for it.
pub type Reveal<'a> = (&'a Path, bool);

/// What a job found, for the tree to take.
enum Found {
    Outer(Arc<Outer>),
    Listing(PathBuf, Arc<Listing>),
    /// The directories above a path that was looked for.
    Parents(Vec<PathBuf>),
}

#[cfg(test)]
type SlowDisk = Box<dyn Fn(&Path) + Send>;

/// What the jobs of a tree share with it.
#[derive(Default)]
struct Shared {
    found: Mutex<(Vec<Found>, usize)>,
    /// The number of jobs running, the second of `found`, changed.
    finished: Condvar,
    closed: AtomicBool,
    /// Called with each directory before it is read: a slow disk.
    #[cfg(test)]
    disk: Mutex<Option<SlowDisk>>,
}

impl Shared {
    fn push(&self, found: Found) {
        self.found.lock().0.push(found);
        vortex_event::request_redraw();
    }
}

/// Reads what is missing from a tree, on another thread.
struct Job {
    root: PathBuf,
    outer: Option<Arc<Outer>>,
    listings: Listings,
    expanded: HashSet<PathBuf>,
    /// Whether to read again the directories that changed on disk.
    check: bool,
    reveal: Option<(PathBuf, bool)>,
    shared: Arc<Shared>,
}

impl Job {
    fn run(mut self) {
        self.read();
        self.shared.found.lock().1 -= 1;
        self.shared.finished.notify_all();
    }

    /// Reads one directory at a time, each shown as soon as it is there.
    fn read(&mut self) {
        let shared = self.shared.clone();
        let outer = self.outer.take().unwrap_or_else(|| {
            let outer = Arc::new(Outer::read(&self.root));
            shared.push(Found::Outer(outer.clone()));
            outer
        });
        if self.check {
            drop_changed_listings(&mut self.listings);
        }
        let mut lister = Lister {
            root: &self.root,
            outer: &outer,
            listings: &mut self.listings,
        };
        let list = |lister: &mut Lister, dir: &Path, dir_ignored| {
            #[cfg(test)]
            if let Some(disk) = &*shared.disk.lock() {
                disk(dir);
            }
            if let Some(listing) = lister.list(dir, dir_ignored) {
                shared.push(Found::Listing(dir.to_path_buf(), listing));
            }
        };

        if let Some((path, into_ignored)) = &self.reveal {
            let mut dirs = Vec::new();
            let mut dir = self.root.clone();
            let mut dir_ignored = false;
            let below = path
                .parent()
                .and_then(|parent| parent.strip_prefix(&self.root).ok());
            for component in below.into_iter().flat_map(Path::components) {
                if shared.closed.load(Ordering::Relaxed) {
                    return;
                }
                let child = dir.join(component);
                list(&mut lister, &dir, dir_ignored);
                match lister.listings[&dir].dirs.get(&child) {
                    Some(&ignored) if !ignored || *into_ignored => dir_ignored = ignored,
                    // Not listed: gone, or inside `.git`.
                    _ => {
                        dirs.clear();
                        break;
                    }
                }
                dirs.push(child.clone());
                dir = child;
            }
            self.expanded.extend(dirs.iter().cloned());
            shared.push(Found::Parents(dirs));
        }

        // Each directory listed may show more of the expanded ones.
        while let Some((dir, ignored)) = visible_dirs(&self.root, lister.listings, &self.expanded)
            .into_iter()
            .find(|(dir, ignored)| is_missing(lister.listings, dir, *ignored))
        {
            if shared.closed.load(Ordering::Relaxed) {
                return;
            }
            list(&mut lister, &dir, ignored);
        }
    }
}

fn is_missing(listings: &Listings, dir: &Path, ignored: bool) -> bool {
    listings
        .get(dir)
        .is_none_or(|listing| listing.dir_ignored != ignored)
}

/// The tree of a workspace: the directories that are expanded, and the listings of the ones
/// shown. The disk is only read by its jobs ([`Job`]), on other threads: until they are done, the
/// tree is what they have found so far.
pub struct Tree {
    pub root: PathBuf,
    /// Git's ignore rules from outside the tree, once read.
    outer: Option<Arc<Outer>>,
    /// Listed directories, so expanding or collapsing one doesn't read the others again.
    listings: Listings,
    pub expanded: HashSet<PathBuf>,
    /// The directories a job was started for.
    reading: HashSet<PathBuf>,
    shared: Arc<Shared>,
}

impl Tree {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            outer: None,
            listings: HashMap::new(),
            expanded: HashSet::new(),
            reading: HashSet::new(),
            shared: Arc::default(),
        }
    }

    /// Reads what is shown and isn't read yet.
    pub fn read(&mut self) {
        self.start(false, None);
    }

    /// Reads again the directories that changed on disk since they were listed, and expands the
    /// parent directories of the path to reveal.
    pub fn refresh(&mut self, reveal: Option<Reveal>) {
        self.start(true, reveal);
    }

    /// Reads every directory again, for the changes `refresh` can't see (global git excludes,
    /// coarse modification times).
    pub fn reload(&mut self) {
        self.outer = None;
        let shown = std::mem::take(&mut self.listings);
        self.start(true, None);
        for (dir, listing) in shown {
            self.listings.entry(dir).or_insert(listing);
        }
    }

    /// Expands the parent directories of `path`. Without `into_ignored`, a path inside a
    /// directory ignored by git is left alone.
    pub fn reveal(&mut self, path: &Path, into_ignored: bool) {
        self.start(false, Some((path, into_ignored)));
    }

    /// Starts a job if there is anything to read, and takes what it found if that is quick.
    fn start(&mut self, check: bool, reveal: Option<Reveal>) {
        // Collapsed directories are listed again when expanded, instead of being checked for
        // changes on every refresh.
        self.listings
            .retain(|dir, _| *dir == self.root || self.expanded.contains(dir));
        let missing: Vec<PathBuf> = visible_dirs(&self.root, &self.listings, &self.expanded)
            .into_iter()
            .filter(|(dir, ignored)| is_missing(&self.listings, dir, *ignored))
            .map(|(dir, _)| dir)
            .filter(|dir| !self.reading.contains(dir))
            .collect();
        if missing.is_empty() && !check && reveal.is_none() {
            return;
        }
        self.reading.extend(missing);
        let job = Job {
            root: self.root.clone(),
            outer: self.outer.clone(),
            listings: self.listings.clone(),
            expanded: self.expanded.clone(),
            check,
            reveal: reveal.map(|(path, into_ignored)| (path.to_path_buf(), into_ignored)),
            shared: self.shared.clone(),
        };
        self.shared.found.lock().1 += 1;
        // On the blocking threads of the runtime when there is one, which the redraw request
        // needs in tests.
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                handle.spawn_blocking(move || job.run());
            }
            Err(_) => {
                std::thread::spawn(move || job.run());
            }
        }
        {
            let mut found = self.shared.found.lock();
            self.shared
                .finished
                .wait_while_for(&mut found, |(_, running)| *running > 0, GLANCE);
        }
        self.take();
    }

    /// Takes what the jobs have found since the last time. Whether there was anything.
    pub fn take(&mut self) -> bool {
        let (found, running) = {
            let mut found = self.shared.found.lock();
            (std::mem::take(&mut found.0), found.1)
        };
        let any = !found.is_empty();
        for found in found {
            match found {
                Found::Outer(outer) => self.outer = Some(outer),
                Found::Parents(dirs) => self.expanded.extend(dirs),
                Found::Listing(dir, listing) => {
                    self.reading.remove(&dir);
                    let newer = self
                        .listings
                        .get(&dir)
                        .is_some_and(|there| there.listed_at > listing.listed_at);
                    if newer {
                        continue;
                    }
                    let gone: Vec<PathBuf> = self
                        .expanded
                        .iter()
                        .filter(|child| {
                            child.parent() == Some(&dir) && !listing.dirs.contains_key(*child)
                        })
                        .cloned()
                        .collect();
                    self.expanded
                        .retain(|child| !gone.iter().any(|gone| child.starts_with(gone)));
                    self.listings.insert(dir, listing);
                }
            }
        }
        if running == 0 {
            self.reading.clear();
        }
        any
    }

    /// Whether something is still being read.
    pub fn is_reading(&self) -> bool {
        self.shared.found.lock().1 > 0
    }

    /// The tree as it was read so far.
    pub fn shown(&self) -> Shown {
        Shown {
            root: self.root.clone(),
            listings: self.listings.clone(),
            expanded: self.expanded.clone(),
        }
    }

    /// Reads all that is shown, however long it takes.
    #[cfg(any(test, feature = "bench"))]
    pub fn settle(&mut self) {
        self.read();
        while {
            let mut found = self.shared.found.lock();
            self.shared
                .finished
                .wait_while(&mut found, |(_, running)| *running > 0);
            !found.0.is_empty()
        } {
            self.take();
            self.read();
        }
    }

    /// Lists `dir` again, like expanding it. The directories above it are expected to be listed.
    #[cfg(feature = "bench")]
    pub fn bench_list(&mut self, dir: &Path) -> usize {
        self.listings.remove(dir);
        let mut lister = Lister {
            root: &self.root,
            outer: self.outer.as_ref().expect("a tree that was read"),
            listings: &mut self.listings,
        };
        lister
            .list(dir, false)
            .map_or(0, |listing| listing.entries.len())
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        self.shared.closed.store(true, Ordering::Relaxed);
        let listings = std::mem::take(&mut self.listings);
        let entries = listings.values().map(|listing| listing.entries.len());
        free(entries.sum(), listings);
    }
}

/// Drops what was made of `entries` entries, on another thread if they are many: it takes a few
/// frames for hundreds of thousands.
pub fn free(entries: usize, made: impl Send + 'static) {
    const MANY: usize = 10_000;
    if entries >= MANY {
        std::thread::spawn(move || drop(made));
    }
}

/// A tree at one moment, to list its rows from on any thread.
pub struct Shown {
    root: PathBuf,
    listings: Listings,
    expanded: HashSet<PathBuf>,
}

impl Shown {
    /// How many entries the listings hold.
    pub fn len(&self) -> usize {
        self.listings
            .values()
            .map(|listing| listing.entries.len())
            .sum()
    }

    /// The visible tree, flattened in display order: the entries of the root, and of the
    /// expanded directories below them.
    pub fn entries(&self, hide_ignored: bool) -> Vec<Entry> {
        let mut entries = Vec::new();
        self.push_children(&self.root, 0, hide_ignored, &mut entries);
        entries
    }

    fn push_children(
        &self,
        dir: &Path,
        depth: usize,
        hide_ignored: bool,
        entries: &mut Vec<Entry>,
    ) {
        let Some(listing) = self.listings.get(dir) else {
            return;
        };
        for node in &listing.entries {
            if hide_ignored && node.ignored {
                continue;
            }
            let expanded = node.is_dir && self.expanded.contains(&node.path);
            let mut entry = Entry::new(node.clone(), expanded);
            entry.node.depth = depth;
            entry.reading = expanded && !self.listings.contains_key(&node.path);
            entries.push(entry);
            if expanded {
                self.push_children(&node.path, depth + 1, hide_ignored, entries);
            }
        }
    }
}

/// Entries of `dir`, directories first. Without a `matcher`, the directory is ignored by git, and
/// so is everything inside it.
fn list_dir(dir: &Path, matcher: Option<&Matcher>) -> Vec<Node> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut nodes: Vec<Node> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name() != ".git")
        .map(|entry| {
            let path = entry.path();
            // Only symlinks need another stat to know where they lead.
            let is_dir = match entry.file_type() {
                Ok(file_type) if !file_type.is_symlink() => file_type.is_dir(),
                _ => path.is_dir(),
            };
            let ignored = matcher.is_none_or(|matcher| matcher.is_ignored(&path, is_dir));
            Node {
                name: entry.file_name().to_string_lossy().into_owned(),
                is_dir,
                ignored,
                depth: 0,
                path,
            }
        })
        .collect();
    // Lowercasing once per entry, not once per comparison.
    nodes.sort_by_cached_key(|node| (!node.is_dir, node.name.to_lowercase()));
    nodes
}

#[cfg(test)]
pub(super) fn test_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir(root.join(".git")).unwrap();
    std::fs::write(root.join(".gitignore"), "target/\n*.log\n").unwrap();
    std::fs::create_dir_all(root.join("src/nested")).unwrap();
    std::fs::write(root.join("src/main.rs"), "").unwrap();
    std::fs::write(root.join("src/nested/.gitignore"), "secret.txt\n").unwrap();
    std::fs::write(root.join("src/nested/secret.txt"), "").unwrap();
    std::fs::write(root.join("src/nested/public.txt"), "").unwrap();
    std::fs::create_dir_all(root.join("target/debug")).unwrap();
    std::fs::write(root.join("target/debug/app"), "").unwrap();
    std::fs::write(root.join("build.log"), "").unwrap();
    std::fs::write(root.join("README.md"), "").unwrap();
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tree with these directories expanded, all read.
    fn tree_of(root: &Path, expanded: &HashSet<PathBuf>) -> Tree {
        let mut tree = Tree::new(root.to_path_buf());
        tree.expanded = expanded.clone();
        tree.settle();
        tree
    }

    fn entries(tree: &Tree) -> Vec<Entry> {
        tree.shown().entries(false)
    }

    /// The ignored entries of `dir`, the way the `ignore` crate tells them.
    fn ignored_by_walk(dir: &Path) -> HashSet<PathBuf> {
        let not_ignored: HashSet<PathBuf> = ignore::WalkBuilder::new(dir)
            .max_depth(Some(1))
            .hidden(false)
            .ignore(false)
            .parents(true)
            .git_ignore(true)
            .git_global(true)
            .git_exclude(true)
            .build()
            .filter_map(Result::ok)
            .filter(|entry| entry.depth() == 1)
            .map(|entry| entry.into_path())
            .collect();
        std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| !not_ignored.contains(path) && !path.ends_with(".git"))
            .collect()
    }

    #[test]
    fn ignores_what_the_ignore_crate_ignores() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        let write = |path: &str, contents: &str| {
            let path = repo.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        };
        write(".git/info/exclude", "excluded.txt\n");
        write(".gitignore", "*.log\n/build\nonly_dir/\n!keep.log\n");
        write("a.log", "");
        write("keep.log", "");
        write("excluded.txt", "");
        write("build/out", "");
        write("only_dir", "");
        write("src/build/out", "");
        write("src/only_dir/x", "");
        write("src/.gitignore", "!b.log\ngenerated.rs\n");
        write("src/b.log", "");
        write("src/c.log", "");
        write("src/generated.rs", "");
        write("src/main.rs", "");
        write("src/deep/.gitignore", "*.rs\n");
        write("src/deep/lib.rs", "");
        write("src/deep/d.log", "");
        // A repository of its own: the outer rules stop at it.
        write("nested/.git/info/exclude", "");
        write("nested/a.log", "");
        write("nested/generated.rs", "");

        // From the root of the repository, and from a directory below it.
        for root in [repo.clone(), repo.join("src")] {
            let expanded: HashSet<PathBuf> =
                ["src", "src/build", "src/only_dir", "src/deep", "nested"]
                    .iter()
                    .map(|path| repo.join(path))
                    .filter(|path| path.starts_with(&root))
                    .collect();
            let tree = tree_of(&root, &expanded);
            let listings = &tree.listings;
            for dir in std::iter::once(&root).chain(&expanded) {
                let listing = &listings[dir];
                if listing.dir_ignored {
                    continue;
                }
                let ignored: HashSet<PathBuf> = listing
                    .entries
                    .iter()
                    .filter(|node| node.ignored)
                    .map(|node| node.path.clone())
                    .collect();
                assert_eq!(ignored, ignored_by_walk(dir), "in {}", dir.display());
            }
        }
    }

    fn names(entries: &[Entry]) -> Vec<(String, bool)> {
        entries
            .iter()
            .map(|entry| {
                let node = &entry.node;
                let indent = "  ".repeat(node.depth);
                (format!("{indent}{}", node.name), node.ignored)
            })
            .collect()
    }

    use super::test_repo as repo;

    #[test]
    fn lists_directories_first_and_dims_ignored_files() {
        let dir = repo();
        let root = dir.path();
        let expanded: HashSet<PathBuf> = ["src", "src/nested", "target"]
            .iter()
            .map(|path| root.join(path))
            .collect();
        let tree = entries(&tree_of(root, &expanded));
        let expected = [
            ("src", false),
            ("  nested", false),
            ("    .gitignore", false),
            ("    public.txt", false),
            ("    secret.txt", true),
            ("  main.rs", false),
            ("target", true),
            ("  debug", true),
            (".gitignore", false),
            ("build.log", true),
            ("README.md", false),
        ];
        let expected: Vec<(String, bool)> = expected
            .iter()
            .map(|(name, ignored)| (name.to_string(), *ignored))
            .collect();
        assert_eq!(names(&tree), expected);
    }

    #[test]
    fn hides_ignored_files() {
        let dir = repo();
        let root = dir.path();
        let expanded: HashSet<PathBuf> = [root.join("src"), root.join("src/nested")].into();
        let tree = tree_of(root, &expanded).shown().entries(true);
        let names: Vec<String> = names(&tree).into_iter().map(|(name, _)| name).collect();
        assert_eq!(
            names,
            [
                "src",
                "  nested",
                "    .gitignore",
                "    public.txt",
                "  main.rs",
                ".gitignore",
                "README.md"
            ]
        );
    }

    #[test]
    fn lists_again_only_what_changed() {
        let dir = repo();
        let root = dir.path();
        let expanded: HashSet<PathBuf> = [root.join("src")].into();
        let mut tree = tree_of(root, &expanded);
        let names_of = |tree: &mut Tree| -> Vec<(String, bool)> {
            tree.settle();
            names(&entries(tree))
        };

        // Unchanged directories come from the listings.
        std::fs::write(root.join("src/lib.rs"), "").unwrap();
        assert!(!names_of(&mut tree).contains(&("  lib.rs".into(), false)));
        // The directory's modification time changed, so it is listed again.
        tree.refresh(None);
        assert!(names_of(&mut tree).contains(&("  lib.rs".into(), false)));

        // A changed `.gitignore` lists its directory and everything below it again.
        std::fs::write(root.join(".gitignore"), "target/\n*.log\n*.rs\n").unwrap();
        tree.refresh(None);
        let tree = names_of(&mut tree);
        assert!(tree.contains(&("  lib.rs".into(), true)));
        assert!(tree.contains(&("  main.rs".into(), true)));
    }

    /// Opens `dir` so that its modification time can be changed.
    fn open_dir(dir: &Path) -> std::fs::File {
        std::fs::File::open(dir).unwrap()
    }

    #[test]
    fn listing_is_current_until_the_directory_changes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let an_hour_ago = SystemTime::now() - Duration::from_secs(3600);
        open_dir(root).set_modified(an_hour_ago).unwrap();
        let tree = tree_of(root, &HashSet::new());
        assert!(tree.listings[root].is_current(root));

        std::fs::write(root.join("new.txt"), "").unwrap();
        assert!(!tree.listings[root].is_current(root));
    }

    #[test]
    fn collapsed_directories_are_not_kept() {
        let dir = repo();
        let root = dir.path();
        let mut tree = Tree::new(root.to_path_buf());
        tree.reveal(&root.join("src/nested/public.txt"), true);
        tree.settle();
        assert!(tree.listings.contains_key(&root.join("src/nested")));

        tree.expanded.remove(&root.join("src"));
        tree.expanded.remove(&root.join("src/nested"));
        tree.refresh(None);
        tree.settle();
        assert_eq!(tree.listings.keys().collect::<Vec<_>>(), [root]);
    }

    #[test]
    fn reveal_expands_the_parents_but_not_into_ignored_directories() {
        let dir = repo();
        let root = dir.path();
        let mut tree = Tree::new(root.to_path_buf());
        tree.reveal(&root.join("target/debug/app"), false);
        tree.settle();
        assert!(tree.expanded.is_empty());
        tree.reveal(&root.join("target/debug/app"), true);
        tree.settle();
        assert!(tree.expanded.contains(&root.join("target/debug")));
        tree.reveal(&root.join("src/nested/public.txt"), false);
        tree.settle();
        assert!(tree.expanded.contains(&root.join("src/nested")));
        // Gone or inside `.git`: left alone.
        let before = tree.expanded.len();
        tree.reveal(&root.join("missing/file"), true);
        tree.settle();
        tree.reveal(&root.join(".git/config"), true);
        tree.settle();
        assert_eq!(tree.expanded.len(), before);
    }

    #[test]
    fn a_slow_directory_holds_neither_the_tree_nor_the_others() {
        let dir = repo();
        let root = dir.path();
        let mut tree = tree_of(root, &HashSet::new());
        // The disk doesn't answer for `src` until the test says so.
        let (answer, asked) = std::sync::mpsc::channel::<()>();
        let slow = root.join("src");
        *tree.shared.disk.lock() = Some(Box::new(move |dir| {
            if dir == slow {
                let _ = asked.recv_timeout(Duration::from_secs(60));
            }
        }));
        tree.expanded.insert(root.join("src"));
        tree.read();
        assert!(tree.is_reading());
        let shown = entries(&tree);
        assert!(shown[0].expanded && shown[0].reading);
        assert_eq!(shown[1].node.name, "target");
        // Asked again on the next key, it is still being read once.
        tree.read();
        assert_eq!(tree.shared.found.lock().1, 1);

        answer.send(()).unwrap();
        tree.settle();
        let shown = entries(&tree);
        assert!(!shown[0].reading);
        assert_eq!(shown[1].node.name, "nested");
    }

    #[test]
    fn a_directory_that_is_gone_is_no_longer_expanded() {
        let dir = repo();
        let root = dir.path();
        let expanded: HashSet<PathBuf> = [root.join("src"), root.join("src/nested")].into();
        let mut tree = tree_of(root, &expanded);
        std::fs::remove_dir_all(root.join("src")).unwrap();
        tree.refresh(None);
        tree.settle();
        assert!(tree.expanded.is_empty());
    }
}
