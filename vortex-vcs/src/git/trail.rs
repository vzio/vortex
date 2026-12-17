//! A file's versions from a commit to HEAD (this fork: a Folio document's snippets are pinned to
//! the commit they describe, and mapped from there to today through each commit that changed
//! their file).

use std::path::Path;

use anyhow::{Context, Result};
use gix::ObjectId;

use super::line_history::{blob_at, read};
use super::open_repo;
use crate::Trail;

/// How far back from HEAD the pin is looked for along first parents before it is taken as not
/// there (a pin on another branch).
const MOST_COMMITS: usize = 100_000;

/// The versions of `file` from commit `pin` (a full id) to HEAD: at the pin, then at each
/// commit of HEAD's first-parent line after the pin where it differs, then at HEAD. When the pin
/// isn't on that line, the pin's version and HEAD's.
pub fn file_trail(cwd: &Path, trust_full: bool, pin: &str, file: &Path) -> Result<Trail> {
    let repo = open_repo(cwd, trust_full)?.to_thread_local();
    let work_dir = repo
        .workdir()
        .context("repo has no worktree")?
        .to_path_buf();
    let file = gix::path::realpath(file).unwrap_or_else(|_| file.to_path_buf());
    let rel = file
        .strip_prefix(&work_dir)
        .context("the file is outside the working tree")?
        .to_path_buf();
    let head = repo.head_commit()?;
    let pin_id = ObjectId::from_hex(pin.as_bytes())
        .with_context(|| format!("not a full commit id: {pin}"))?;
    let pin_commit = repo.find_commit(pin_id)?;
    // HEAD's first parents back to the pin
    let mut chain: Vec<ObjectId> = Vec::new();
    let mut found = false;
    let mut commit = head.clone();
    while chain.len() < MOST_COMMITS {
        if commit.id == pin_id {
            found = true;
            break;
        }
        chain.push(commit.id);
        let parent = commit.parent_ids().next().map(|id| id.detach());
        match parent {
            Some(parent) => commit = repo.find_commit(parent)?,
            None => break,
        }
    }
    let blob =
        |commit: &gix::Commit<'_>| -> Result<Option<ObjectId>> { blob_at(&commit.tree()?, &rel) };
    let text = |blob: Option<ObjectId>| -> Result<Option<String>> {
        blob.map(|blob| read(&repo, blob)).transpose()
    };
    let mut texts = Vec::new();
    let mut last = blob(&pin_commit)?;
    texts.push(text(last)?);
    if found {
        for id in chain.into_iter().rev() {
            let now = blob(&repo.find_commit(id)?)?;
            if now != last {
                texts.push(text(now)?);
                last = now;
            }
        }
    } else {
        let now = blob(&head)?;
        if now != last {
            texts.push(text(now)?);
        }
    }
    Ok(Trail {
        head: head.id.to_string(),
        pin: pin_id.to_string(),
        texts,
        direct: !found,
    })
}
