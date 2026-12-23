//! The whole history of HEAD for the Archive: every commit reachable from it, and what each one
//! changed against its first parent. Trees are compared, never contents.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;

use anyhow::{Context, Result};
use gix::bstr::{BStr, BString, ByteSlice, ByteVec};
use gix::diff::tree::{visit, Visit};
use gix::objs::tree::EntryMode;
use gix::objs::TreeRefIter;
use gix::{ObjectId, Repository, ThreadSafeRepository};

use super::open_repo;
use crate::archive::{CommitId, PastCommit, PathChange, PathKind, Version};

/// The commits a thread compares before it hands them over.
const CHUNK: usize = 64;
/// The chunks that wait for one another at most, by thread: what bounds the memory of the reading
/// when the first chunk is a slow one.
const AHEAD: usize = 16;
/// The bytes of a pack's objects a thread keeps: a tree is the new side of one commit and the old
/// side of the next, and the base of the ones around it.
const CACHE: usize = 32 * 1024 * 1024;

/// A repository opened to read its history.
pub struct Reader {
    repo: ThreadSafeRepository,
}

fn id_of(id: &gix::oid) -> CommitId {
    let mut out = CommitId::default();
    out.copy_from_slice(id.as_bytes());
    out
}

impl Reader {
    pub fn open(cwd: &Path, trust_full: bool) -> Result<Self> {
        let repo = open_repo(cwd, trust_full)?;
        Ok(Self { repo })
    }

    /// How many digits of an id are shown: as many as HEAD's takes to be the only one.
    pub fn short(&self) -> usize {
        let repo = self.repo.to_thread_local();
        let short = repo.head_id().ok().and_then(|id| id.shorten().ok());
        short.map_or(7, |id| id.hex_len())
    }

    /// Calls `f` with every commit reachable from HEAD, in no particular order but HEAD first,
    /// until it returns `false`. Returns whether the history is cut (a shallow clone). Nothing
    /// is called before the first commit of the repository.
    pub fn for_each_commit(&self, mut f: impl FnMut(PastCommit<'_>) -> bool) -> Result<bool> {
        let repo = self.repo.to_thread_local();
        let head = repo.head()?;
        if head.is_unborn() {
            return Ok(false);
        }
        let head = repo.head_commit()?.id;
        // where a shallow clone is cut: these commits name parents that aren't there
        let cut: std::collections::HashSet<ObjectId> = repo
            .shallow_commits()?
            .map(|commits| commits.iter().copied().collect())
            .unwrap_or_default();
        let mut seen = std::collections::HashSet::from([head]);
        let mut next = vec![head];
        let mut parents = Vec::new();
        while let Some(id) = next.pop() {
            let commit = repo
                .find_commit(id)
                .with_context(|| format!("can't read the commit {id}"))?;
            parents.clear();
            if !cut.contains(&id) {
                for parent in commit.parent_ids() {
                    let parent = parent.detach();
                    parents.push(id_of(&parent));
                    if seen.insert(parent) {
                        next.push(parent);
                    }
                }
            }
            let decoded = commit.decode()?;
            let author = decoded.author()?;
            let time = author.time().unwrap_or_default();
            let summary = decoded.message().summary();
            let past = PastCommit {
                id: id_of(&id),
                parents: &parents,
                time: time.seconds,
                offset: time.offset,
                author: &author.name.to_str_lossy(),
                summary: &summary.to_str_lossy(),
            };
            if !f(past) {
                break;
            }
        }
        Ok(!cut.is_empty())
    }

    /// Compares each commit of `commits` with its first parent, given beside it (nothing for the
    /// first commit), on `threads` threads, and calls `f` with the changes of each, in the order
    /// of `commits`, until it returns `false`.
    pub fn for_each_change(
        &self,
        commits: &[(CommitId, Option<CommitId>)],
        threads: usize,
        mut f: impl FnMut(&[PathChange]) -> bool,
    ) -> Result<()> {
        let (next, taken, stop) = (
            AtomicUsize::new(0),
            AtomicUsize::new(0),
            AtomicBool::new(false),
        );
        let threads = threads.max(1);
        std::thread::scope(|scope| {
            let (send, results) = mpsc::channel();
            for _ in 0..threads {
                let send = send.clone();
                let (next, taken, stop) = (&next, &taken, &stop);
                scope.spawn(move || {
                    let mut comparer = Comparer::new(self.repo.to_thread_local());
                    while !stop.load(Ordering::Relaxed) {
                        let chunk = next.fetch_add(1, Ordering::Relaxed);
                        let Some(commits) = commits.chunks(CHUNK).nth(chunk) else {
                            break;
                        };
                        // not further ahead of the one that is read than the others can hold
                        while chunk > taken.load(Ordering::Acquire) + threads * AHEAD {
                            if stop.load(Ordering::Relaxed) {
                                return;
                            }
                            std::thread::park_timeout(std::time::Duration::from_millis(1));
                        }
                        let read: Result<Vec<_>> = commits
                            .iter()
                            .map(|(commit, parent)| comparer.changes(commit, parent.as_ref()))
                            .collect();
                        if send.send((chunk, read)).is_err() {
                            break;
                        }
                    }
                });
            }
            drop(send);
            let mut waiting = std::collections::BTreeMap::new();
            let mut at = 0;
            let read = || -> Result<()> {
                for (chunk, changes) in results {
                    waiting.insert(chunk, changes);
                    while let Some(changes) = waiting.remove(&at) {
                        at += 1;
                        taken.store(at, Ordering::Release);
                        for changes in changes? {
                            if !f(&changes) {
                                return Ok(());
                            }
                        }
                    }
                }
                Ok(())
            };
            let result = read();
            stop.store(true, Ordering::Relaxed);
            result
        })
    }
}

/// Compares trees on one thread.
struct Comparer {
    repo: Repository,
    state: gix::diff::tree::State,
    /// The two trees' data.
    before: Vec<u8>,
    after: Vec<u8>,
}

impl Comparer {
    fn new(mut repo: Repository) -> Self {
        repo.objects.set_pack_cache(|| {
            Box::new(gix::odb::pack::cache::lru::MemoryCappedHashmap::new(CACHE))
        });
        Self {
            repo,
            state: Default::default(),
            before: Vec::new(),
            after: Vec::new(),
        }
    }

    fn tree(repo: &Repository, commit: &CommitId, into: &mut Vec<u8>) -> Result<()> {
        let id = ObjectId::from_bytes_or_panic(commit);
        let tree = repo.find_commit(id)?.tree()?;
        into.clear();
        into.extend_from_slice(&tree.data);
        Ok(())
    }

    fn changes(&mut self, commit: &CommitId, parent: Option<&CommitId>) -> Result<Vec<PathChange>> {
        Self::tree(&self.repo, commit, &mut self.after)?;
        self.before.clear();
        if let Some(parent) = parent {
            Self::tree(&self.repo, parent, &mut self.before)?;
        }
        let mut found = Found::default();
        gix::diff::tree(
            TreeRefIter::from_bytes(&self.before, self.repo.object_hash()),
            TreeRefIter::from_bytes(&self.after, self.repo.object_hash()),
            &mut self.state,
            &self.repo.objects,
            &mut found,
        )?;
        let mut changes = found.changes;
        for change in &mut changes {
            for side in [&mut change.before, &mut change.after]
                .into_iter()
                .flatten()
            {
                if side.kind == PathKind::File {
                    let id = ObjectId::from_bytes_or_panic(&side.blob);
                    // (a partial clone may not have it: nothing is fetched)
                    side.size = self.repo.find_header(id).ok().map(|header| header.size());
                }
            }
        }
        Ok(changes)
    }
}

/// What a comparison finds: the files, not the folders they are in.
#[derive(Default)]
struct Found {
    path: BString,
    folders: std::collections::VecDeque<BString>,
    changes: Vec<PathChange>,
}

impl Found {
    fn pop(&mut self) {
        match self.path.rfind_byte(b'/') {
            Some(at) => self.path.truncate(at),
            None => self.path.clear(),
        }
    }

    fn push(&mut self, name: &BStr) {
        if !self.path.is_empty() {
            self.path.push(b'/');
        }
        self.path.push_str(name);
    }
}

fn version(mode: EntryMode, oid: &gix::oid) -> Option<Version> {
    let kind = match () {
        _ if mode.is_tree() => return None,
        _ if mode.is_commit() => PathKind::Submodule,
        _ => PathKind::File,
    };
    Some(Version {
        kind,
        blob: id_of(oid),
        size: None,
    })
}

impl Visit for Found {
    fn pop_front_tracked_path_and_set_current(&mut self) {
        self.path = self.folders.pop_front().unwrap_or_default();
    }

    fn push_back_tracked_path_component(&mut self, component: &BStr) {
        self.push(component);
        self.folders.push_back(self.path.clone());
    }

    fn push_path_component(&mut self, component: &BStr) {
        self.push(component);
    }

    fn pop_path_component(&mut self) {
        self.pop();
    }

    fn visit(&mut self, change: visit::Change) -> visit::Action {
        let (before, after) = match change {
            visit::Change::Addition {
                entry_mode, oid, ..
            } => (None, version(entry_mode, &oid)),
            visit::Change::Deletion {
                entry_mode, oid, ..
            } => (version(entry_mode, &oid), None),
            visit::Change::Modification {
                previous_entry_mode,
                previous_oid,
                entry_mode,
                oid,
            } => (
                version(previous_entry_mode, &previous_oid),
                version(entry_mode, &oid),
            ),
        };
        if before.is_some() || after.is_some() {
            self.changes.push(PathChange {
                path: self.path.to_str_lossy().into_owned(),
                before,
                after,
            });
        }
        std::ops::ControlFlow::Continue(())
    }
}

#[cfg(test)]
#[path = "archive_test.rs"]
mod test;
