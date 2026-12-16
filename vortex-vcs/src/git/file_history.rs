//! The walk of the file history: the commits that changed a file, like `git log --follow <path>`
//! (see [`crate::line_history`], whose events it reports, without lines).
//!
//! It starts at HEAD and goes from each commit to its parents in the order of the line history
//! (the sections of the commit log, newest first in each), carrying the file's path. A commit
//! costs a lookup of the path in its tree and in its parents' trees: the file is only read for a
//! commit that is listed, for its diff.
//!
//! Merges follow the default simplification of `git log <path>`: a commit whose file is the same
//! (the same path and blob, or absent from both) as in one of its parents isn't listed, and only
//! the first such parent is followed; a commit whose file differs from every parent's is listed,
//! and every parent is followed. So a commit with one parent is listed when it changed the file.
//!
//! The file is followed across renames: where a commit has the file and its parent doesn't, the
//! rename detection of the lists of changes (50% similar) finds the path it had there. Where none
//! is found, the commit added the file; the walk goes on with the file absent, so that a commit
//! that deleted it earlier, and its history before that, are found too. A walk of a file with
//! such a gap goes through all the history behind it; others end where their history does too,
//! at the root commits.

use std::collections::{BinaryHeap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use gix::{ObjectId, Repository};

use super::line_history::{blob_at, read, renamed_from, Queued, Sections};
use super::{commit_info, open_repo};
use crate::line_history::{LineCommit, LineEvent};
use crate::staging::line_hunks;

/// The file in a commit: its path (relative to the working tree), and its blob, `None` where the
/// commit doesn't have it.
#[derive(Clone, PartialEq, Eq)]
struct File {
    path: PathBuf,
    blob: Option<ObjectId>,
}

/// The commits waiting to be looked at, with the file in each.
#[derive(Default)]
struct Queue {
    heap: BinaryHeap<Queued>,
    files: HashMap<ObjectId, File>,
    /// The commits looked at: a file that reaches one of them late (a commit dated before its
    /// parent) is dropped.
    done: HashSet<ObjectId>,
    seq: u64,
}

impl Queue {
    fn push(&mut self, id: ObjectId, time: i64, section: usize, file: File) {
        if self.done.contains(&id) {
            return;
        }
        if let Some(queued) = self.files.get_mut(&id) {
            // from another child: the file it has wins over its absence (two sides renamed it
            // differently: the first one is kept)
            if queued.blob.is_none() && file.blob.is_some() {
                *queued = file;
            }
            return;
        }
        self.seq += 1;
        self.heap.push(Queued {
            section,
            time,
            seq: self.seq,
            id,
        });
        self.files.insert(id, file);
    }

    fn pop(&mut self) -> Option<(Queued, File)> {
        while let Some(queued) = self.heap.pop() {
            if let Some(file) = self.files.remove(&queued.id) {
                self.done.insert(queued.id);
                return Some((queued, file));
            }
        }
        None
    }
}

/// A parent of the commit looked at, with its file. `file` is `None` for a parent that isn't in
/// the repository (a shallow clone): it isn't followed.
struct Parent {
    id: ObjectId,
    time: i64,
    section: usize,
    file: Option<File>,
}

/// The parent `id` of the commit looked at (whose tree is `tree` and file `file`), with the file
/// it has: the same path, or where the commit has the file and the parent doesn't, the path it
/// was renamed from.
fn parent(
    repo: &Repository,
    sections: &Sections,
    tree: &gix::Tree<'_>,
    file: &File,
    id: ObjectId,
) -> Result<Parent> {
    let section = sections.of(&id);
    let Ok(commit) = repo.find_commit(id) else {
        return Ok(Parent {
            id,
            time: 0,
            section,
            file: None,
        });
    };
    let parent_tree = commit.tree()?;
    let mut found = File {
        path: file.path.clone(),
        blob: blob_at(&parent_tree, &file.path)?,
    };
    if found.blob.is_none() && file.blob.is_some() {
        if let Some(old) = renamed_from(repo, &parent_tree, tree, &file.path) {
            if let Some(blob) = blob_at(&parent_tree, &old)? {
                found = File {
                    path: old,
                    blob: Some(blob),
                };
            }
        }
    }
    Ok(Parent {
        id,
        time: commit.time()?.seconds,
        section,
        file: Some(found),
    })
}

fn text(repo: &Repository, blob: Option<ObjectId>) -> Result<String> {
    blob.map_or(Ok(String::new()), |blob| read(repo, blob))
}

/// Calls `f` with the commits that changed `file` (absolute), from HEAD back, newest first in
/// the sections of the commit log, each section after its divider, and with the number of
/// commits looked at before each; see the module documentation. Each commit comes with all the
/// hunks of its diff from its first parent and no lines. Stops when `f` returns `false`, or at
/// the end of the history.
pub fn for_each_file_commit(
    cwd: &Path,
    trust_full: bool,
    file: &Path,
    mut f: impl FnMut(LineEvent<'_>) -> bool,
) -> Result<()> {
    let mut repo = open_repo(cwd, trust_full)?.to_thread_local();
    repo.object_cache_size_if_unset(64 * 1024 * 1024);
    let work_dir = repo
        .workdir()
        .context("repo has no worktree")?
        .to_path_buf();
    let file = gix::path::realpath(file).unwrap_or_else(|_| file.to_path_buf());
    let path = file
        .strip_prefix(&work_dir)
        .context("the file is outside the working tree")?
        .to_path_buf();
    let head = repo.head_commit()?;
    let blob = blob_at(&head.tree()?, &path)?.context("the file isn't in HEAD")?;
    let sections = Sections::read(&repo)?;

    let mut queue = Queue::default();
    let start = File {
        path,
        blob: Some(blob),
    };
    queue.push(head.id, head.time()?.seconds, sections.of(&head.id), start);
    let mut searched = 0;
    let mut divider = None;
    while let Some((queued, file)) = queue.pop() {
        searched += 1;
        if !f(LineEvent::Searched(searched)) {
            return Ok(());
        }
        let commit = repo.find_commit(queued.id)?;
        let tree = commit.tree()?;
        let parent_ids: Vec<ObjectId> = commit.parent_ids().map(|id| id.detach()).collect();

        // the parents in order, up to the first with the same file
        let mut parents = Vec::with_capacity(parent_ids.len());
        let mut same = None;
        for id in parent_ids {
            let parent = parent(&repo, &sections, &tree, &file, id)?;
            let is_same = parent.file.as_ref() == Some(&file);
            parents.push(parent);
            if is_same {
                same = parents.pop();
                break;
            }
        }
        if let Some(parent) = same {
            if let Some(file) = parent.file {
                queue.push(parent.id, parent.time, parent.section, file);
            }
            continue;
        }
        // a root commit without the file, or a shallow one: nothing happened to it here
        if file.blob.is_none()
            && parents
                .iter()
                .all(|parent| parent.file.as_ref().is_none_or(|file| file.blob.is_none()))
        {
            continue;
        }

        if divider != Some(queued.section) {
            divider = Some(queued.section);
            if !f(LineEvent::Divider(&sections.dividers[queued.section])) {
                return Ok(());
            }
        }
        let first = parents.first().and_then(|parent| parent.file.as_ref());
        let before = text(&repo, first.and_then(|first| first.blob))?;
        let after = text(&repo, file.blob)?;
        let in_parents = parents
            .iter()
            .filter_map(|parent| parent.file.as_ref())
            .any(|file| file.blob.is_some());
        let old_path = first
            .filter(|first| first.blob.is_some() && first.path != file.path)
            .map(|first| work_dir.join(&first.path));
        let shown = LineCommit {
            info: commit_info(&commit)?,
            path: work_dir.join(&file.path),
            old_path,
            lines: Vec::new(),
            added: file.blob.is_some() && !in_parents,
            deleted: file.blob.is_none(),
            hunks: line_hunks(&before, &after),
            before: &before,
            after: &after,
        };
        if !f(LineEvent::Commit(Box::new(shown))) {
            return Ok(());
        }
        for parent in parents {
            if let Some(file) = parent.file {
                queue.push(parent.id, parent.time, parent.section, file);
            }
        }
    }
    Ok(())
}
