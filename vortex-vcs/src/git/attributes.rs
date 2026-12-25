//! What git's attributes call generated or vendored.

use std::path::{Path, PathBuf};

use anyhow::Result;
use gix::worktree::stack::state::attributes::Source;

use super::open_repo;

/// What hosting sites leave out of a diff or of a repository's languages.
const ATTRIBUTES: [&str; 2] = ["linguist-generated", "linguist-vendored"];

/// Those of `files`, paths on disk, that a `.gitattributes` (or git's other files of attributes)
/// sets `linguist-generated` or `linguist-vendored` of.
pub fn set_aside(cwd: &Path, trust_full: bool, files: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let repo = open_repo(cwd, trust_full)?.to_thread_local();
    let Some(workdir) = repo.workdir() else {
        return Ok(Vec::new());
    };
    let workdir = vortex_stdx::path::canonicalize(workdir);
    let index = repo.index_or_empty()?;
    let mut stack = repo.attributes_only(&index, Source::WorktreeThenIdMapping)?;
    let mut found = stack.selected_attribute_matches(ATTRIBUTES);
    let mode = Some(gix::index::entry::Mode::FILE);
    let mut aside = Vec::new();
    for file in files {
        let Ok(relative) = file.strip_prefix(&workdir) else {
            continue;
        };
        // a nested repository's file has attributes of its own
        let Ok(platform) = stack.at_path(relative, mode) else {
            continue;
        };
        found.reset();
        platform.matching_attributes(&mut found);
        let set = |state: gix::attrs::StateRef<'_>| match state {
            gix::attrs::StateRef::Set => true,
            gix::attrs::StateRef::Value(value) => value.as_bstr() != "false",
            _ => false,
        };
        if found.iter_selected().any(|one| set(one.assignment.state)) {
            aside.push(file.clone());
        }
    }
    Ok(aside)
}
