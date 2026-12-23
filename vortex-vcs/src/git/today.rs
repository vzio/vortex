//! Where a file of an old commit is today.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use gix::ObjectId;

use super::line_history::{blob_at, renamed_to};
use super::open_repo;

/// The path in HEAD of `file` as it was in the commit `id`, through the renames since; `None`
/// when it was deleted, or when HEAD doesn't come from that commit. Reads the commits since then:
/// not for the main thread.
pub fn path_today(cwd: &Path, trust_full: bool, id: &str, file: &Path) -> Result<Option<PathBuf>> {
    let mut repo = open_repo(cwd, trust_full)?.to_thread_local();
    repo.object_cache_size_if_unset(64 * 1024 * 1024);
    let work_dir = repo
        .workdir()
        .context("repo has no worktree")?
        .to_path_buf();
    // the file may be gone, and its directory
    let file = file
        .strip_prefix(&work_dir)
        .context("the file is outside of the repository")?
        .to_path_buf();
    let old = ObjectId::from_hex(id.as_bytes())?;
    let head = repo.head_id()?.detach();

    // the commits since the old one, each with its parents
    let mut parents: HashMap<ObjectId, Vec<ObjectId>> = HashMap::new();
    for info in repo.rev_walk([head]).with_hidden([old]).all()? {
        let info = info?;
        parents.insert(info.id, info.parent_ids.to_vec());
    }
    // the path in each of them that comes from the old one, parents first
    let mut paths: HashMap<ObjectId, Option<PathBuf>> = HashMap::from([(old, Some(file))]);
    let mut seen = HashSet::new();
    let mut stack = vec![head];
    while let Some(&id) = stack.last() {
        let known = parents.get(&id).map_or(&[][..], Vec::as_slice);
        if seen.insert(id) {
            let new = known
                .iter()
                .filter(|id| parents.contains_key(*id) && !seen.contains(*id));
            stack.extend(new);
            continue;
        }
        stack.pop();
        if paths.contains_key(&id) {
            continue;
        }
        let mut path = None;
        for parent in known {
            let Some(Some(before)) = paths.get(parent) else {
                continue;
            };
            let tree = repo.find_commit(id)?.tree()?;
            path = match blob_at(&tree, before)? {
                Some(_) => Some(before.clone()),
                None => renamed_to(&repo, &repo.find_commit(*parent)?.tree()?, &tree, before),
            };
            if path.is_some() {
                break;
            }
        }
        paths.insert(id, path);
    }
    let path = paths.remove(&head).flatten();
    Ok(path.map(|path| work_dir.join(path)))
}
