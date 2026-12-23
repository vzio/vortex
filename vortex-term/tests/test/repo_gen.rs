//! A generator of big git repositories for performance tests.
//!
//! The history is written as a `git fast-import` stream, so thousands of commits take a fraction
//! of a second instead of the minutes a `git commit` each would: a repository of 3,000 commits is
//! made in well under a second, 50,000 in a few seconds. Everything is deterministic: the same
//! [`RepoSpec`] always gives the same commits (same ids, since authors and dates are fixed).
//!
//! [`generate_history`] makes a history with branches, merges and every kind of change to a tree,
//! for tests of a view of the history. It is just as deterministic for a [`HistorySpec`].

use std::collections::BTreeSet;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::rc::Rc;

use tempfile::TempDir;

/// The shape of a generated repository.
///
/// The history is a straight line on the branch `main`. Every commit changes exactly one file:
/// either the tracked file (every `touch_every`th commit, from `tracked_from` on) or one of the
/// "noise" files, which the other commits go through in turn.
pub struct RepoSpec {
    /// Total number of commits on `main`.
    pub commits: usize,
    /// Number of noise files, besides the tracked one, cycled through by the other commits.
    /// They live in a few directories (`noise/a/file17.txt`), so the trees have depth.
    pub files: usize,
    /// Path of the tracked file, relative to the repository, e.g. `src/tracked.rs`.
    pub tracked_path: &'static str,
    /// Number of lines of the tracked file when it is created.
    pub tracked_lines: usize,
    /// Every `touch_every`th commit (counted from the one that creates the file) edits the
    /// tracked file, at a line that moves around: some edits insert a line, so the lines below
    /// shift. Must not be 0.
    pub touch_every: usize,
    /// The index of the commit (0 = the first) that creates the tracked file; the commits before
    /// it only touch noise files. Must be less than `commits`.
    pub tracked_from: usize,
}

/// A generated repository, deleted when this is dropped.
pub struct GeneratedRepo {
    pub dir: TempDir,
    /// The tracked file, absolute (the directory is canonicalized).
    pub tracked: PathBuf,
    /// Number of commits that changed the tracked file, the one that created it included.
    pub touches: usize,
}

/// Timestamp of the first commit (2000-01-01T00:00:00Z); each commit is a minute after the last.
const START: u64 = 946_684_800;

/// Runs `git` in `dir` with the configuration of the user and the system out of the way.
fn git(dir: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(dir)
        .args(args)
        .env_remove("GIT_DIR")
        .env("GIT_TERMINAL_PROMPT", "false")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_CONFIG_COUNT", "3")
        .env("GIT_CONFIG_KEY_0", "commit.gpgsign")
        .env("GIT_CONFIG_VALUE_0", "false")
        .env("GIT_CONFIG_KEY_1", "init.defaultBranch")
        .env("GIT_CONFIG_VALUE_1", "main")
        .env("GIT_CONFIG_KEY_2", "core.autocrlf")
        .env("GIT_CONFIG_VALUE_2", "false");
    command
}

fn run(dir: &Path, args: &[&str]) {
    let output = git(dir, args).output().expect("git can be run");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Adds a commit of one file to the `fast-import` stream.
fn commit(stream: &mut Vec<u8>, index: usize, path: &str, contents: &str) {
    let message = format!("commit {index}: {path}");
    let who = format!(
        "Jane Doe <jane@example.com> {} +0000",
        START + index as u64 * 60
    );
    write!(
        stream,
        "commit refs/heads/main\nauthor {who}\ncommitter {who}\ndata {}\n{message}\n",
        message.len()
    )
    .unwrap();
    write!(
        stream,
        "M 100644 inline {path}\ndata {}\n{contents}\n",
        contents.len()
    )
    .unwrap();
}

/// Runs `git fast-import` in `dir` on the stream that `write` writes.
fn fast_import(dir: &Path, write: impl FnOnce(&mut BufWriter<ChildStdin>) -> std::io::Result<()>) {
    // the pack is thrown away with the repository: don't spend time compressing it
    let mut import = git(
        dir,
        &[
            "-c",
            "pack.compression=0",
            "fast-import",
            "--quiet",
            // every branch of a history stays loaded
            "--active-branches=16",
        ],
    )
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .stderr(Stdio::piped())
    .spawn()
    .expect("git fast-import can be run");
    let mut out = BufWriter::with_capacity(1 << 16, import.stdin.take().unwrap());
    // if fast-import gave up, its message says more than the broken pipe
    let written = write(&mut out).and_then(|()| out.flush());
    drop(out);
    let output = import.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "git fast-import failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    written.expect("the stream can be written");
}

/// Generates the repository of `spec`, with its working tree checked out.
pub fn generate(spec: &RepoSpec) -> GeneratedRepo {
    assert!(spec.touch_every > 0, "touch_every must not be 0");
    assert!(
        spec.tracked_from < spec.commits,
        "the tracked file is never created"
    );

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    run(&root, &["init", "-q"]);

    let files = spec.files.max(1);
    let mut tracked: Vec<String> = (0..spec.tracked_lines.max(1))
        .map(|i| format!("pub fn function_{i}() -> usize {{ {i} }}"))
        .collect();
    let mut stream = Vec::new();
    let mut touches = 0;
    let mut noise = 0;
    for index in 0..spec.commits {
        let since = index.checked_sub(spec.tracked_from);
        match since {
            Some(0) => {}
            Some(since) if since % spec.touch_every == 0 => {
                // an edit at a line that wanders about the file; every third one inserts a line
                let at = (touches * 7 + 3) % tracked.len();
                if touches % 3 == 0 {
                    tracked.insert(at, format!("// inserted by commit {index}"));
                } else {
                    tracked[at] = format!("pub fn edited_{index}() -> usize {{ {index} }}");
                }
            }
            _ => {
                let path = format!(
                    "noise/{}/file{}.txt",
                    ["a", "b", "c", "d"][noise % files % 4],
                    noise % files
                );
                commit(&mut stream, index, &path, &format!("noise {index}\n"));
                noise += 1;
                continue;
            }
        }
        touches += 1;
        let mut contents = tracked.join("\n");
        contents.push('\n');
        commit(&mut stream, index, spec.tracked_path, &contents);
    }

    fast_import(&root, |out| out.write_all(&stream));
    // HEAD is the unborn `main`: this puts the files of the last commit in the working tree
    run(&root, &["reset", "-q", "--hard", "main"]);

    GeneratedRepo {
        tracked: root.join(spec.tracked_path),
        dir,
        touches,
    }
}

/// The shape of a history with branches.
pub struct HistorySpec {
    /// Total number of commits reachable from `main`, merges and both roots included.
    pub commits: usize,
    /// About how many files there are at the end.
    pub files: usize,
    /// One commit in this many starts a branch, which a merge brings back later (0: a line).
    pub branch_every: usize,
    /// Everything random comes from it: the same spec gives the same commits.
    pub seed: u64,
}

/// Generates the history of `spec` on the branch `main`, with its working tree checked out.
///
/// Folders are up to five deep and some names have spaces or non-ASCII letters. A commit changes
/// one to eight files, and now and then moves a folder whole, changes up to a tenth of the files,
/// turns a file into a folder or back, brings a deleted file back, is empty, or adds a symbolic
/// link, a submodule entry (with no `.gitmodules`) or an executable. With `branch_every`, several
/// branches live at once, some started from a branch; they are merged back into `main`, some
/// together in an octopus, `main` is merged into some, and one unrelated history is merged in.
/// Dates are ten minutes apart. No ref but `main` is left.
pub fn generate_history(spec: &HistorySpec) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    run(&root, &["init", "-q"]);
    fast_import(&root, |out| History::new(spec, out).write());
    for slot in 0..=SLOTS {
        // deleting a ref that isn't there succeeds
        run(
            &root,
            &["update-ref", "-d", &format!("refs/heads/side{slot}")],
        );
    }
    run(&root, &["reset", "-q", "--hard", "main"]);
    dir
}

/// How many branches live at once, besides `main` and the unrelated history.
const SLOTS: usize = 6;

const AUTHORS: [&str; 5] = [
    "Jane Doe <jane@example.com>",
    "John Roe <john@example.com>",
    "Zoë Ångström <zoe@example.com>",
    "Kwame Mensah <kwame@example.com>",
    "山田 花子 <hanako@example.com>",
];

const FOLDERS: [&str; 12] = [
    "src", "core", "ui", "tests", "docs", "util", "net", "my notes", "café", "data", "日本", "api",
];

const STEMS: [&str; 10] = [
    "main", "lib", "view", "model", "parse", "index", "read me", "naïve", "façade", "config",
];

const EXTENSIONS: [&str; 6] = ["rs", "md", "toml", "txt", "py", "c"];

/// splitmix64
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number below `n`, which must not be 0.
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
}

/// What is at a path. The contents are made from this when they are written.
#[derive(Clone, Copy, PartialEq)]
struct Entry {
    mode: u32,
    /// Which file it was created as; a move keeps it.
    id: u32,
    version: u32,
    lines: u32,
}

/// The files of a commit, sorted by path. Cloned when a branch starts: that copies pointers.
type Tree = Vec<(Rc<str>, Entry)>;

fn find(tree: &Tree, path: &str) -> Result<usize, usize> {
    tree.binary_search_by(|(other, _)| (**other).cmp(path))
}

/// The range of the files inside the folder `path`.
fn under(tree: &Tree, path: &str) -> std::ops::Range<usize> {
    let prefix = format!("{path}/");
    let start = find(tree, &prefix).unwrap_or_else(|i| i);
    let len = tree[start..].partition_point(|(other, _)| other.starts_with(&prefix));
    start..start + len
}

/// Whether a new file can be put at `path` without removing anything.
fn is_free(tree: &Tree, path: &str) -> bool {
    find(tree, path).is_err()
        && under(tree, path).is_empty()
        && path
            .match_indices('/')
            .all(|(i, _)| find(tree, &path[..i]).is_err())
}

/// The folder of a path, with its slash, or nothing at the top.
fn folder(path: &str) -> &str {
    &path[..path.rfind('/').map_or(0, |i| i + 1)]
}

/// A line of history that is being committed to.
#[derive(Clone, Default)]
struct Line {
    tree: Tree,
    /// The mark of its last commit; 0 before the first one.
    tip: usize,
    /// The paths changed since it left `main`: what a merge brings back.
    touched: BTreeSet<Rc<str>>,
    /// How much of the log of `main` it has.
    seen: usize,
    /// The ref `side{slot}`.
    slot: usize,
    /// Commits left before it is merged.
    left: usize,
}

/// The changes of the commit being made, as `fast-import` commands.
#[derive(Default)]
struct Changes(Vec<u8>);

impl Changes {
    fn delete(&mut self, line: &mut Line, at: usize) -> (Rc<str>, Entry) {
        let (path, entry) = line.tree.remove(at);
        writeln!(self.0, "D {path}").unwrap();
        line.touched.insert(path.clone());
        (path, entry)
    }

    /// Puts `entry` at `path`, removing what is in the way: a file above it or a folder at it.
    fn put(&mut self, line: &mut Line, path: Rc<str>, entry: Entry) {
        for (i, _) in path.match_indices('/') {
            if let Ok(at) = find(&line.tree, &path[..i]) {
                self.delete(line, at);
            }
        }
        let inside = under(&line.tree, &path);
        for _ in inside.clone() {
            self.delete(line, inside.start);
        }
        match find(&line.tree, &path) {
            Ok(at) => line.tree[at].1 = entry,
            Err(at) => line.tree.insert(at, (path.clone(), entry)),
        }
        line.touched.insert(path.clone());
        self.write(&path, entry);
    }

    fn write(&mut self, path: &str, entry: Entry) {
        let Entry {
            mode,
            id,
            version,
            lines,
        } = entry;
        if mode == 0o160000 {
            writeln!(self.0, "M 160000 {id:08x}{version:032x} {path}").unwrap();
            return;
        }
        let mut contents = String::new();
        if mode == 0o120000 {
            contents = format!("target-{id}-{version}");
        } else {
            use std::fmt::Write;
            // one line differs from the version before
            let edited = version % lines.max(1);
            for i in 0..lines {
                if i == edited && version > 0 {
                    writeln!(contents, "{id}:{i} edit {version}").unwrap();
                } else {
                    writeln!(contents, "{id}:{i}").unwrap();
                }
            }
        }
        writeln!(
            self.0,
            "M {mode:o} inline {path}\ndata {}\n{contents}",
            contents.len()
        )
        .unwrap();
    }
}

struct History<'a, W> {
    spec: &'a HistorySpec,
    out: &'a mut W,
    rng: Rng,
    /// Number of commits written; also the mark of the last one.
    commits: usize,
    main: Line,
    /// The paths changed on `main`, in order.
    log: Vec<Rc<str>>,
    branches: Vec<Line>,
    /// The mark each side ref is at.
    refs: [usize; SLOTS + 1],
    /// Some deleted files, to bring back.
    deleted: Vec<(Rc<str>, Entry)>,
    next_id: u32,
    specials: usize,
    octopuses: usize,
}

impl<'a, W: Write> History<'a, W> {
    fn new(spec: &'a HistorySpec, out: &'a mut W) -> Self {
        History {
            spec,
            out,
            rng: Rng(spec.seed),
            commits: 0,
            main: Line::default(),
            log: Vec::new(),
            branches: Vec::new(),
            refs: [0; SLOTS + 1],
            deleted: Vec::new(),
            next_id: 0,
            specials: 0,
            octopuses: 0,
        }
    }

    fn write(mut self) -> std::io::Result<()> {
        let mut unrelated = self.spec.branch_every > 0;
        // every open branch still needs its merge
        while self.commits + self.branches.len() < self.spec.commits {
            let room = self.spec.commits - self.commits - self.branches.len();
            if unrelated && self.commits >= self.spec.commits / 4 && room > 4 {
                unrelated = false;
                self.unrelated()?;
            } else if let Some(done) = self.branches.iter().position(|branch| branch.left == 0) {
                self.merge(done)?;
            } else if self.spec.branch_every > 0
                && room > 2
                && self.branches.len() < SLOTS
                && self.rng.one_in(self.spec.branch_every)
            {
                self.branch()?;
            } else if !self.branches.is_empty() && self.rng.one_in(2) {
                let at = self.rng.below(self.branches.len());
                let mut branch = std::mem::take(&mut self.branches[at]);
                branch.left -= 1;
                if self.rng.one_in(12) && branch.seen < self.log.len() {
                    self.sync(&mut branch)?;
                } else {
                    self.work(&mut branch, true)?;
                }
                self.branches[at] = branch;
            } else {
                let mut main = std::mem::take(&mut self.main);
                self.work(&mut main, false)?;
                self.log.extend(std::mem::take(&mut main.touched));
                self.main = main;
            }
        }
        while !self.branches.is_empty() {
            self.merge(0)?;
        }
        Ok(())
    }

    /// Writes a commit on `main` or on a side ref, whose first parent is `from` (0: none).
    fn commit(
        &mut self,
        slot: Option<usize>,
        from: usize,
        merged: &[usize],
        message: &str,
        changes: &Changes,
    ) -> std::io::Result<usize> {
        self.commits += 1;
        let mark = self.commits;
        let who = AUTHORS[self.rng.below(AUTHORS.len())];
        let time = START + (mark as u64 - 1) * 600;
        // a ref that is already at the parent needs no `from`, which would load the tree again
        let (name, at) = match slot {
            Some(slot) => (
                format!("side{slot}"),
                std::mem::replace(&mut self.refs[slot], mark),
            ),
            None => ("main".to_string(), from),
        };
        if from == 0 {
            writeln!(self.out, "reset refs/heads/{name}")?;
        }
        write!(
            self.out,
            "commit refs/heads/{name}\nmark :{mark}\nauthor {who} {time} +0000\n\
             committer {who} {time} +0000\ndata {}\n{message}\n",
            message.len()
        )?;
        if from != at {
            writeln!(self.out, "from :{from}")?;
        }
        for parent in merged {
            writeln!(self.out, "merge :{parent}")?;
        }
        self.out.write_all(&changes.0)?;
        writeln!(self.out)?;
        Ok(mark)
    }

    /// An ordinary commit on `line`.
    fn work(&mut self, line: &mut Line, side: bool) -> std::io::Result<()> {
        let mut changes = Changes::default();
        let special = self.commits % 11 == 5 && !line.tree.is_empty() && {
            self.specials += 1;
            self.special(line, &mut changes)
        };
        if !special {
            self.ordinary(line, &mut changes);
        }
        let slot = side.then_some(line.slot);
        let message = format!("commit {}", self.commits);
        line.tip = self.commit(slot, line.tip, &[], &message, &changes)?;
        Ok(())
    }

    /// One to eight files added, edited or deleted.
    fn ordinary(&mut self, line: &mut Line, changes: &mut Changes) {
        // the files grow along the history
        let target = (self.spec.files * (self.commits + 1) / self.spec.commits.max(1)).max(1);
        let count = 1 + self.rng.below(8);
        for _ in 0..count {
            let roll = self.rng.below(100);
            let (add, delete) = if line.tree.len() < target {
                (55, 5)
            } else {
                (3, 15)
            };
            if line.tree.is_empty() || roll < add {
                self.add(line, changes, 0o100644);
            } else if roll < add + delete && line.tree.len() > 1 {
                let at = self.rng.below(line.tree.len());
                self.delete(line, changes, at);
            } else {
                let at = self.rng.below(line.tree.len());
                self.edit(line, changes, at);
            }
        }
    }

    fn delete(&mut self, line: &mut Line, changes: &mut Changes, at: usize) {
        let gone = changes.delete(line, at);
        if self.deleted.len() < 64 {
            self.deleted.push(gone);
        } else {
            let at = self.rng.below(self.deleted.len());
            self.deleted[at] = gone;
        }
    }

    fn edit(&mut self, line: &mut Line, changes: &mut Changes, at: usize) {
        let (path, mut entry) = line.tree[at].clone();
        entry.version += 1;
        if self.rng.one_in(3) {
            entry.lines += 1;
        }
        changes.put(line, path, entry);
    }

    fn entry(&mut self, mode: u32) -> Entry {
        self.next_id += 1;
        let lines = if self.rng.one_in(40) {
            100 + self.rng.below(300)
        } else {
            1 + self.rng.below(20)
        };
        Entry {
            mode,
            id: self.next_id,
            version: 0,
            lines: lines as u32,
        }
    }

    fn name(&mut self) -> String {
        format!(
            "{}_{}.{}",
            STEMS[self.rng.below(STEMS.len())],
            self.next_id,
            EXTENSIONS[self.rng.below(EXTENSIONS.len())]
        )
    }

    /// Adds a file, mostly next to another one.
    fn add(&mut self, line: &mut Line, changes: &mut Changes, mode: u32) {
        let entry = self.entry(mode);
        let name = self.name();
        let mut dir = match line.tree.len() {
            0 => String::new(),
            len => folder(&line.tree[self.rng.below(len)].0).to_string(),
        };
        // small folders: one that holds much already gets folders inside, the top above all
        let crowded = match dir.strip_suffix('/') {
            Some(dir) => under(&line.tree, dir).len() > 30,
            None => line.tree.len() > 10 && !self.rng.one_in(50),
        };
        if dir.matches('/').count() < 5
            && (crowded && (dir.is_empty() || self.rng.one_in(2)) || self.rng.one_in(30))
        {
            dir.push_str(FOLDERS[self.rng.below(FOLDERS.len())]);
            dir.push('/');
        }
        let mut path = format!("{dir}{name}");
        if !is_free(&line.tree, &path) {
            // a folder of that name has since become a file
            path = name;
        }
        changes.put(line, path.into(), entry);
    }

    /// A rarer kind of commit, each in turn. False if `line` has nothing to do it to.
    fn special(&mut self, line: &mut Line, changes: &mut Changes) -> bool {
        let at = self.rng.below(line.tree.len());
        let (path, entry) = line.tree[at].clone();
        match self.specials % 9 {
            // a folder moved
            0 => {
                let dirs: Vec<usize> = path.match_indices('/').map(|(i, _)| i).collect();
                if dirs.is_empty() {
                    return false;
                }
                let mut end = dirs[self.rng.below(dirs.len())];
                if under(&line.tree, &path[..end]).len() > 200 {
                    end = dirs[dirs.len() - 1];
                }
                let old = &path[..end];
                let range = under(&line.tree, old);
                let new = format!("{}moved-{}", folder(old), self.commits);
                let files: Vec<_> = range
                    .clone()
                    .map(|_| changes.delete(line, range.start))
                    .collect();
                for (from, entry) in files {
                    let to = format!("{new}{}", &from[end..]);
                    changes.put(line, to.into(), entry);
                }
            }
            // many files at once
            1 if self.specials % 2 == 1 => {
                let count = (self.spec.files / 10).min(500).min(line.tree.len());
                let step = line.tree.len() / count.max(1);
                for i in 0..count {
                    self.edit(line, changes, i * step);
                }
            }
            // a file becomes a folder
            2 => {
                if path.matches('/').count() >= 5 {
                    return false;
                }
                self.delete(line, changes, at);
                let entry = self.entry(0o100644);
                let inside = format!("{path}/{}", self.name());
                changes.put(line, inside.into(), entry);
            }
            // a folder becomes a file
            3 => {
                let dir = folder(&path);
                if dir.is_empty() || under(&line.tree, &dir[..dir.len() - 1]).len() > 50 {
                    return false;
                }
                let entry = self.entry(0o100644);
                // removes everything inside first
                changes.put(line, dir[..dir.len() - 1].into(), entry);
            }
            // a deleted file comes back
            4 => {
                let free = self
                    .deleted
                    .iter()
                    .position(|(path, _)| is_free(&line.tree, path));
                let Some(free) = free else { return false };
                let (path, entry) = self.deleted.swap_remove(free);
                changes.put(line, path, entry);
            }
            // nothing
            5 => {}
            6 => self.add(line, changes, 0o120000),
            7 => {
                let path: Rc<str> = format!("vendor/module-{}", self.rng.below(3)).into();
                let mut entry = self.entry(0o160000);
                if let Ok(at) = find(&line.tree, &path) {
                    entry.version = line.tree[at].1.version + 1;
                }
                changes.put(line, path, entry);
            }
            8 => {
                if entry.mode == 0o100644 {
                    let entry = Entry {
                        mode: 0o100755,
                        ..entry
                    };
                    changes.put(line, path, entry);
                } else {
                    self.add(line, changes, 0o100755);
                }
            }
            _ => return false,
        }
        true
    }

    /// Starts a branch, from `main` or from another branch, with its first commit.
    fn branch(&mut self) -> std::io::Result<()> {
        let mut branch = if !self.branches.is_empty() && self.rng.one_in(4) {
            let from = self.rng.below(self.branches.len());
            self.branches[from].clone()
        } else {
            let mut branch = self.main.clone();
            branch.seen = self.log.len();
            branch
        };
        branch.slot = (0..SLOTS)
            .find(|slot| self.branches.iter().all(|other| other.slot != *slot))
            .expect("a slot is free");
        // most are short, some live long
        branch.left = if self.rng.one_in(10) {
            20 + self.rng.below(60)
        } else {
            self.rng.below(10)
        };
        self.work(&mut branch, true)?;
        self.branches.push(branch);
        Ok(())
    }

    /// Merges `main` into `branch`.
    fn sync(&mut self, branch: &mut Line) -> std::io::Result<()> {
        let mut changes = Changes::default();
        let ours = branch.touched.clone();
        for path in &self.log[branch.seen..] {
            if ours.contains(path) {
                continue;
            }
            match find(&self.main.tree, path) {
                Ok(at) => {
                    let entry = self.main.tree[at].1;
                    if find(&branch.tree, path).map(|at| branch.tree[at].1) != Ok(entry) {
                        changes.put(branch, path.clone(), entry);
                        // `main` has it already
                        branch.touched.remove(path);
                    }
                }
                Err(_) => {
                    if let Ok(at) = find(&branch.tree, path) {
                        changes.delete(branch, at);
                    }
                }
            }
        }
        branch.seen = self.log.len();
        let main = self.main.tip;
        branch.tip = self.commit(
            Some(branch.slot),
            branch.tip,
            &[main],
            "Merge branch 'main'",
            &changes,
        )?;
        Ok(())
    }

    /// Merges the branch at `first` into `main`, now and then with others, as an octopus.
    fn merge(&mut self, first: usize) -> std::io::Result<()> {
        let mut merged = vec![self.branches.remove(first)];
        // an octopus, which adds one commit for several branches: the first chance, then rarely
        if !self.branches.is_empty() && (self.octopuses == 0 || self.rng.one_in(10)) {
            self.octopuses += 1;
            while merged.len() < 3 && !self.branches.is_empty() {
                let at = self.rng.below(self.branches.len());
                merged.push(self.branches.remove(at));
            }
        }
        self.join(&merged)
    }

    /// The merge commit on `main`: its tree with the files the lines changed put on top.
    fn join(&mut self, lines: &[Line]) -> std::io::Result<()> {
        let mut main = std::mem::take(&mut self.main);
        let mut changes = Changes::default();
        for line in lines {
            for path in &line.touched {
                match find(&line.tree, path) {
                    Ok(at) => {
                        let entry = line.tree[at].1;
                        if find(&main.tree, path).map(|at| main.tree[at].1) != Ok(entry) {
                            changes.put(&mut main, path.clone(), entry);
                        }
                    }
                    Err(_) => {
                        if let Ok(at) = find(&main.tree, path) {
                            changes.delete(&mut main, at);
                        }
                    }
                }
            }
        }
        self.log.extend(std::mem::take(&mut main.touched));
        let parents: Vec<usize> = lines.iter().map(|line| line.tip).collect();
        let message = match lines {
            [line] => format!("Merge branch 'topic-{}'", line.tip),
            _ => format!("Merge {} branches", lines.len()),
        };
        main.tip = self.commit(None, main.tip, &parents, &message, &changes)?;
        self.main = main;
        Ok(())
    }

    /// A history with a root of its own, merged into `main`.
    fn unrelated(&mut self) -> std::io::Result<()> {
        let mut line = Line {
            slot: SLOTS,
            ..Line::default()
        };
        for i in 0..3 {
            let mut changes = Changes::default();
            for _ in 0..=self.rng.below(4) {
                let entry = self.entry(0o100644);
                let path = format!("imported/{}", self.name());
                changes.put(&mut line, path.into(), entry);
            }
            let message = format!("imported {i}");
            line.tip = self.commit(Some(SLOTS), line.tip, &[], &message, &changes)?;
        }
        self.join(&[line])
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn generates_a_repository_fast() {
    let start = std::time::Instant::now();
    let repo = generate(&RepoSpec {
        commits: 3_000,
        files: 40,
        tracked_path: "src/tracked.rs",
        tracked_lines: 200,
        touch_every: 10,
        tracked_from: 5,
    });
    let took = start.elapsed();
    println!("3,000 commits in {took:?}");
    assert!(took.as_secs() < 10, "took {took:?}");

    let count = git(repo.dir.path(), &["rev-list", "--count", "HEAD"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&count.stdout).trim(), "3000");
    assert!(repo.tracked.is_file());
    // the creation and then one edit in ten: 5, 15, 25, ... 2995
    assert_eq!(repo.touches, 300);
    let log = git(
        repo.dir.path(),
        &["rev-list", "--count", "HEAD", "--", "src/tracked.rs"],
    )
    .output()
    .unwrap();
    assert_eq!(String::from_utf8_lossy(&log.stdout).trim(), "300");
    assert!(repo.dir.path().join("noise").is_dir());
    // the working tree is clean
    let status = git(repo.dir.path(), &["status", "--porcelain"])
        .output()
        .unwrap();
    assert!(status.stdout.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn generates_a_history_with_branches() {
    let spec = HistorySpec {
        commits: 400,
        files: 150,
        branch_every: 12,
        seed: 1,
    };
    let repo = generate_history(&spec);
    let out = |args: &[&str]| {
        let output = git(repo.path(), args).output().unwrap();
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };

    out(&["fsck", "--strict"]);
    assert_eq!(out(&["rev-list", "--count", "main"]).trim(), "400");
    assert_eq!(out(&["for-each-ref"]).lines().count(), 1);
    let parents: Vec<usize> = out(&["log", "--format=%P", "main"])
        .lines()
        .map(|line| line.split_whitespace().count())
        .collect();
    assert!(parents.iter().filter(|&&n| n == 2).count() > 5);
    assert!(parents.iter().any(|&n| n > 2), "no octopus");
    assert_eq!(parents.iter().filter(|&&n| n == 0).count(), 2);

    let files = out(&["ls-files"]).lines().count();
    assert!((100..=220).contains(&files), "{files} files");
    let raw = out(&["log", "-m", "--raw", "--no-renames", "--format=", "main"]);
    for mode in ["120000", "160000", "100755"] {
        assert!(raw.contains(mode), "no entry of mode {mode}");
    }
    // the submodule's folder is empty, which git takes as clean
    assert_eq!(out(&["status", "--porcelain"]), "");

    // the same spec gives the same commits
    let again = generate_history(&spec);
    let head = git(again.path(), &["rev-parse", "main"]).output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&head.stdout),
        out(&["rev-parse", "main"])
    );
}
