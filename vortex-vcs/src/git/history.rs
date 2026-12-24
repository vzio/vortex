//! The files each commit of HEAD's history changed, newest first: what Codex's change coupling
//! counts.

use std::path::{Path, PathBuf};

use anyhow::Result;
use gix::bstr::ByteSlice;
use gix::revision::walk::Sorting;
use gix::traverse::commit::simple::CommitTimeOrder;

use super::open_repo;

/// HEAD's id, in hex.
pub fn head_id(cwd: &Path, trust_full: bool) -> Result<String> {
    let repo = open_repo(cwd, trust_full)?.to_thread_local();
    Ok(repo.head_id()?.detach().to_string())
}

/// Calls `f` with the paths (relative to the working tree) each commit reachable from HEAD
/// changed, newest first, for at most `most` commits; merge commits are skipped (their changes
/// are their parents'), and so are those where a shallow clone is cut. Stops when `f` returns `false`. Returns HEAD's id, in hex, and the
/// working tree the paths are relative to.
pub fn for_each_commit_files(
    cwd: &Path,
    trust_full: bool,
    most: usize,
    mut f: impl FnMut(Vec<PathBuf>) -> bool,
) -> Result<(String, PathBuf)> {
    let repo = open_repo(cwd, trust_full)?.to_thread_local();
    let workdir = repo
        .workdir()
        .ok_or_else(|| anyhow::anyhow!("no working tree"))?
        .to_path_buf();
    let head = repo.head_id()?.detach();
    let walk = repo
        .rev_walk([head])
        .sorting(Sorting::ByCommitTime(CommitTimeOrder::NewestFirst))
        .all()?;
    let empty = repo.empty_tree();
    // where a shallow clone is cut: what these commits changed can't be known
    let cut: Vec<gix::ObjectId> = repo
        .shallow_commits()?
        .map(|commits| commits.iter().copied().collect())
        .unwrap_or_default();
    for info in walk.take(most) {
        let info = info?;
        if info.parent_ids.len() > 1 || cut.contains(&info.id) {
            continue;
        }
        let commit = info.object()?;
        let tree = commit.tree()?;
        let parent_tree = match info.parent_ids.first() {
            Some(parent) => repo.find_commit(*parent)?.tree()?,
            None => empty.clone(),
        };
        let options = gix::diff::Options::default().with_rewrites(None);
        let changes = repo.diff_tree_to_tree(Some(&parent_tree), &tree, options)?;
        let mut files: Vec<PathBuf> = changes
            .iter()
            .filter(|change| change.entry_mode().is_blob())
            .filter_map(|change| change.location().to_path().ok().map(Path::to_path_buf))
            .collect();
        files.sort();
        files.dedup();
        if !f(files) {
            break;
        }
    }
    Ok((head.to_string(), workdir))
}
