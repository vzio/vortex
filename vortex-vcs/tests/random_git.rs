//! Small repositories made and changed at random: the list of changes is what `git status` says,
//! staging a file leaves the index that git leaves in a copy, and staging a hunk changes that hunk
//! alone, and lines of a hunk those that a patch would (see docs/development/testing.md).
#![cfg(feature = "git")]

#[path = "random_git/lines.rs"]
mod lines;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Instant;

use vortex_vcs::staging::{
    hunk_states, line_hunks, revert_hunk, stage_hunk, undo_hunk, unstage_hunk, HunkState, LineHunk,
};
use vortex_vcs::{DiffProviderRegistry, FileChange};

/// Numbers without a pattern, the same in every run.
struct Random(u64);

impl Random {
    fn new(seed: u64) -> Self {
        let mut random = Self(0x9e37_79b9_7f4a_7c15 ^ (seed.wrapping_add(1) << 32));
        random.below(1);
        random
    }

    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit.max(1) as u64) as usize
    }

    fn one<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.below(of.len())]
    }
}

fn number(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.parse().ok()
}

fn seeds(most: u64) -> std::ops::Range<u64> {
    match (number("RANDOM_SEED"), number("RANDOM_SEEDS")) {
        (Some(seed), seeds) => seed..seed + seeds.unwrap_or(1),
        (None, seeds) => 0..seeds.unwrap_or(most),
    }
}

/// Runs `one` for each seed and fails with the first failures, all counted.
fn run(what: &str, seeds: std::ops::Range<u64>, one: impl Fn(u64) -> Result<(), String>) {
    let started = Instant::now();
    let count = seeds.end - seeds.start;
    let failures: Vec<_> = seeds
        .filter_map(|seed| Some(format!("seed {seed}: {}", one(seed).err()?)))
        .collect();
    println!(
        "{what}: {count} seeds, {} failures, {:?}",
        failures.len(),
        started.elapsed()
    );
    let shown = failures.iter().take(5).cloned().collect::<Vec<_>>();
    assert!(failures.is_empty(), "{}", shown.join("\n\n"));
}

// -- hunks -----------------------------------------------------------------------------------

/// Few different lines, so that they repeat.
fn random_text(random: &mut Random) -> String {
    let lines = ["a", "b", "c", "}", "", "  x"];
    let mut text = String::new();
    for _ in 0..random.below(9) {
        text += random.one(&lines);
        text += if random.below(12) == 0 { "\r\n" } else { "\n" };
    }
    if random.below(4) == 0 {
        text.pop();
    }
    text
}

/// `text` with some of its lines changed.
fn changed(text: &str, random: &mut Random) -> String {
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
    for _ in 0..1 + random.below(4) {
        let at = random.below(lines.len() + 1);
        match random.below(3) {
            0 if at < lines.len() => drop(lines.remove(at)),
            1 if at < lines.len() => lines[at] = random.one(&["a\n", "b\n", "new\n"]).to_string(),
            _ => lines.insert(at, random.one(&["a\n", "}\n", "new\n"]).to_string()),
        }
    }
    lines.concat()
}

/// `head` with the `chosen` hunks.
fn patched(head: &str, work: &str, hunks: &[LineHunk], chosen: &[bool]) -> String {
    let head: Vec<_> = head.split_inclusive('\n').collect();
    let work: Vec<_> = work.split_inclusive('\n').collect();
    let (mut text, mut at) = (String::new(), 0);
    for (hunk, _) in hunks.iter().zip(chosen).filter(|(_, chosen)| **chosen) {
        text += &head[at..hunk.before.start as usize].concat();
        text += &work[hunk.after.start as usize..hunk.after.end as usize].concat();
        at = hunk.before.end as usize;
    }
    text += &head[at..].concat();
    text
}

/// Whether HEAD with other hunks than the `chosen` ones is the same text: nothing says then which
/// of them are staged.
fn ambiguous(head: &str, work: &str, hunks: &[LineHunk], chosen: &[bool]) -> bool {
    let index = patched(head, work, hunks, chosen);
    let subsets = (0..1u32 << hunks.len()).filter(|subset| {
        let subset: Vec<_> = (0..hunks.len()).map(|n| subset >> n & 1 == 1).collect();
        patched(head, work, hunks, &subset) == index
    });
    subsets.count() > 1
}

/// Stages and unstages hunks of random texts, one at a time, and reverts one.
fn hunks(seed: u64) -> Result<(), String> {
    let mut random = Random::new(seed);
    let head = random_text(&mut random);
    let work = changed(&head, &mut random);
    let hunks = line_hunks(&head, &work);
    if hunks.is_empty() {
        return Ok(());
    }
    let mut chosen = vec![false; hunks.len()];
    let mut index = head.clone();
    let mut done = Vec::new();
    for _ in 0..6 {
        if ambiguous(&head, &work, &hunks, &chosen) {
            return Ok(());
        }
        let context = |what: &str, text: &str| {
            format!(
                "{what} after {done:?}: {text:?}\nhead {head:?}\nwork {work:?}\nindex {index:?}"
            )
        };
        let states = hunk_states(&head, &index, &work, &hunks);
        for (state, chosen) in states.iter().zip(&chosen) {
            let should = match chosen {
                true => HunkState::Staged,
                false => HunkState::Unstaged,
            };
            if *state != should {
                return Err(context("states", &format!("{states:?}")));
            }
        }
        let n = random.below(hunks.len());
        let reverted = revert_hunk(&head, &index, &work, &hunks[n]);
        let should = match chosen[n] {
            true => work.clone(),
            false => {
                let others: Vec<_> = (0..hunks.len()).map(|other| other != n).collect();
                patched(&head, &work, &hunks, &others)
            }
        };
        if reverted != should {
            return Err(context(&format!("revert {n}"), &reverted));
        }
        if !chosen[n] && undo_hunk(&head, &work, &hunks[n]) != should {
            return Err(context(&format!("undo {n}"), &should));
        }

        let stage = !chosen[n];
        let new = match stage {
            true => stage_hunk(&head, &index, &work, &hunks[n]),
            false => unstage_hunk(&head, &index, &work, &hunks[n]),
        };
        chosen[n] = stage;
        if new != patched(&head, &work, &hunks, &chosen) {
            return Err(context(&format!("stage {n}: {stage}"), &new));
        }
        index = new;
        done.push((n, stage));
    }
    Ok(())
}

#[test]
fn hunks_are_staged_one_by_one() {
    run("hunks", 0..2_000, hunks);
}

#[test]
#[ignore = "long: see docs/development/testing.md"]
fn hunks_long() {
    run("hunks", seeds(200_000), hunks);
}

// -- repositories ----------------------------------------------------------------------------

const NAMES: [&str; 6] = [
    "a.txt",
    "b c.txt",
    "é.txt",
    "dir/a.txt",
    "dir/sub/d.txt",
    "crlf.txt",
];

struct Repo {
    dir: tempfile::TempDir,
    /// What was done to it, for a failure.
    log: std::cell::RefCell<Vec<String>>,
}

fn git_in(dir: &Path, args: &[&str]) -> Output {
    let mut git = Command::new("git");
    git.arg("-C").arg(dir).args(args);
    git.env_remove("GIT_DIR");
    for key in ["GIT_AUTHOR_NAME", "GIT_COMMITTER_NAME"] {
        git.env(key, "someone");
    }
    for key in ["GIT_AUTHOR_EMAIL", "GIT_COMMITTER_EMAIL"] {
        git.env(key, "someone@example.com");
    }
    for key in ["GIT_CONFIG_GLOBAL", "GIT_CONFIG_SYSTEM"] {
        git.env(key, "/dev/null");
    }
    git.output().expect("git can be run")
}

impl Repo {
    fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Runs git, which may refuse.
    fn git(&self, args: &[&str]) -> bool {
        self.log.borrow_mut().push(format!("git {args:?}"));
        git_in(self.path(), args).status.success()
    }

    fn files(&self) -> Vec<String> {
        let exists = |name: &&str| self.path().join(name).is_file();
        let mut files: Vec<_> = NAMES.into_iter().filter(exists).collect();
        files.sort_unstable();
        files.into_iter().map(str::to_string).collect()
    }

    fn write(&self, name: &str, text: &str) {
        self.log.borrow_mut().push(format!("write {name} {text:?}"));
        let path = self.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// Long enough for git to see a rename.
    fn random_text(random: &mut Random) -> String {
        let end = if random.below(5) == 0 { "\r\n" } else { "\n" };
        let kind = random.below(3);
        let lines = (0..random.below(12)).map(|n| format!("line {n} of {kind}{end}"));
        lines.collect::<String>() + random_text(random).as_str()
    }

    /// One change of the working tree or the index.
    fn change(&self, random: &mut Random) {
        let files = self.files();
        let (new, file) = (*random.one(&NAMES), files.get(random.below(files.len())));
        let path = |name: &str| self.path().join(name);
        match (random.below(12), file) {
            (0..=1, _) | (_, None) => self.write(new, &Self::random_text(random)),
            (2..=5, Some(file)) => {
                let text = std::fs::read_to_string(path(file)).unwrap();
                self.write(file, &changed(&text, random));
            }
            (6, Some(file)) => {
                self.log.borrow_mut().push(format!("remove {file}"));
                std::fs::remove_file(path(file)).unwrap();
            }
            (7, Some(file)) => drop(self.git(&["add", "--", file])),
            (8, Some(file)) => drop(self.git(&["mv", file, new])),
            (9, Some(file)) => drop(self.git(&["rm", "-q", "-f", "--cached", "--", file])),
            (10, Some(file)) => drop(self.git(&["rm", "-q", "-f", "--", file])),
            (_, Some(file)) => {
                use std::os::unix::fs::PermissionsExt;
                self.log.borrow_mut().push(format!("chmod +x {file}"));
                std::fs::set_permissions(path(file), PermissionsExt::from_mode(0o755)).unwrap();
            }
        }
    }

    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", "x"]);
    }

    fn random(random: &mut Random) -> Self {
        let repo = Self {
            dir: tempfile::tempdir().unwrap(),
            log: Default::default(),
        };
        repo.git(&["init", "-q"]);
        if random.below(6) == 0 {
            // no commit yet
            return repo;
        }
        if random.below(3) == 0 {
            std::fs::write(
                repo.path().join(".gitattributes"),
                "crlf.txt text eol=crlf\n",
            )
            .unwrap();
        }
        for _ in 0..5 {
            repo.write(random.one(&NAMES), &Self::random_text(random));
        }
        repo.commit();
        if random.below(2) == 0 {
            // two sides, merged or not
            repo.git(&["checkout", "-q", "-b", "other"]);
            for _ in 0..3 {
                repo.change(random);
            }
            repo.commit();
            repo.git(&["checkout", "-q", "-"]);
            for _ in 0..3 {
                repo.change(random);
            }
            repo.commit();
            repo.git(&["merge", "-q", "other"]);
        }
        repo
    }

    /// What git says of each path compared to HEAD, without renames.
    fn status(&self) -> BTreeMap<String, &'static str> {
        let args = ["status", "--porcelain=v2", "-z", "-uall", "--no-renames"];
        let out = git_in(self.path(), &args).stdout;
        let mut in_index = BTreeMap::new();
        let mut on_disk = Vec::new();
        for line in String::from_utf8(out).unwrap().split_terminator('\0') {
            match line.as_bytes()[0] {
                b'?' => on_disk.push(line[2..].to_string()),
                b'u' => {
                    let path = line.splitn(11, ' ').last().unwrap();
                    in_index.insert(path.to_string(), "conflict");
                }
                _ => {
                    let path = line.splitn(9, ' ').last().unwrap();
                    let kind = match &line[2..4] {
                        // neither HEAD nor the disk has it
                        "AD" => continue,
                        kind if kind.starts_with('A') => "new",
                        "D." | ".D" | "MD" => "deleted",
                        _ => "modified",
                    };
                    in_index.insert(path.to_string(), kind);
                }
            }
        }
        for path in on_disk {
            let kind = match in_index.get(&path) {
                // removed from the index only
                Some(&"deleted") => "modified",
                Some(known) => known,
                None => "new",
            };
            in_index.insert(path, kind);
        }
        in_index
    }

    /// The same, as Vortex lists it.
    fn listed(&self) -> Result<BTreeMap<String, &'static str>, String> {
        let root = self.path().canonicalize().unwrap();
        let name = |path: PathBuf| path.strip_prefix(&root).unwrap().display().to_string();
        let registry = DiffProviderRegistry::default();
        let changes = registry.changed_files(&root, true);
        let mut listed = BTreeMap::new();
        for change in changes.map_err(|err| format!("no changes: {err:#}"))? {
            let kinds = match change.clone() {
                FileChange::Untracked { path } | FileChange::Added { path } => vec![(path, "new")],
                FileChange::Modified { path } => vec![(path, "modified")],
                FileChange::Conflict { path } => vec![(path, "conflict")],
                FileChange::Deleted { path } => vec![(path, "deleted")],
                FileChange::Renamed { from_path, to_path } => {
                    vec![(from_path, "deleted"), (to_path, "new")]
                }
            };
            for (path, kind) in kinds {
                let path = name(path);
                let other = listed.insert(path.clone(), kind);
                // moved in the index, and a file is there again, as `git status` shows it too
                if matches!(
                    (other, kind),
                    (Some("new"), "deleted") | (Some("deleted"), "new")
                ) {
                    listed.insert(path, "modified");
                } else if let Some(other) = other {
                    return Err(format!("listed twice, as {other} too: {change:?}"));
                }
            }
        }
        Ok(listed)
    }

    fn index(dir: &Path) -> String {
        let out = git_in(dir, &["ls-files", "-s", "-z"]);
        String::from_utf8(out.stdout).unwrap().replace('\0', "\n")
    }
}

/// `(what is said, what git says)` of the same thing.
fn same<T: PartialEq + std::fmt::Debug>(what: &str, is: T, should: T) -> Result<(), String> {
    if is == should {
        return Ok(());
    }
    Err(format!("{what}: {is:#?}\ngit: {should:#?}"))
}

fn repository(seed: u64) -> Result<(), String> {
    let mut random = Random::new(seed);
    let repo = Repo::random(&mut random);
    let steps = || repo.log.borrow().join("\n");
    for _ in 0..number("RANDOM_STEPS").unwrap_or(8) {
        repo.change(&mut random);
        repo.listed()
            .and_then(|listed| same("changes", listed, repo.status()))
            .map_err(|err| format!("{err}\n{}", steps()))?;

        // a whole file, staged or unstaged, and the same with git in a copy
        let status = repo.status();
        let Some((name, kind)) = status.iter().nth(random.below(status.len())) else {
            continue;
        };
        let copy = tempfile::tempdir().unwrap();
        let from = format!("{}/.", repo.path().display());
        let copied = Command::new("cp")
            .args(["-a", &from, copy.path().to_str().unwrap()])
            .status();
        assert!(copied.unwrap().success());
        let path = repo.path().canonicalize().unwrap().join(name);
        let registry = DiffProviderRegistry::default();
        let stage = random.below(2) == 0;
        let done = match stage {
            true => registry.stage_file(&path, true),
            false => registry.reset_index_file(&path, true),
        };
        let what = format!(
            "{} {name} ({kind})",
            if stage { "stage" } else { "unstage" }
        );
        repo.log.borrow_mut().push(what.clone());
        let before = Repo::index(copy.path());
        let refused = *kind == "conflict"
            && (!stage
                || std::fs::read_to_string(&path).is_ok_and(|text| text.contains("<<<<<<<")));
        let should = if refused {
            if done.is_ok() {
                return Err(format!("{what} was not refused\n{}", steps()));
            }
            before
        } else {
            done.map_err(|err| format!("{what}: {err:#}\n{}", steps()))?;
            let args: &[&str] = match stage {
                true => &["add", "-A", "--", name],
                false if git_in(copy.path(), &["rev-parse", "HEAD"]).status.success() => {
                    &["reset", "-q", "HEAD", "--", name]
                }
                false => &["rm", "-q", "-f", "--cached", "--ignore-unmatch", "--", name],
            };
            git_in(copy.path(), args);
            Repo::index(copy.path())
        };
        same(&what, Repo::index(repo.path()), should)
            .map_err(|err| format!("{err}\n{}", steps()))?;
    }
    Ok(())
}

#[test]
fn repositories_say_what_git_says() {
    run("repositories", 0..4, repository);
}

#[test]
#[ignore = "long: see docs/development/testing.md"]
fn repositories_long() {
    run("repositories", seeds(200), repository);
}
