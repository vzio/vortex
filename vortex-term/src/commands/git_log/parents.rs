//! The changes of a merge, compared with one or another of its parents: `p` in their list.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use vortex_vcs::{CommitInfo, DiffProviderRegistry};
use vortex_view::editor::ChangesConfig;

use super::{changes, commit_list, read_commit_rows, trust_full, CommitRange, Request, Requests};
use crate::compositor;
use crate::job;
use crate::ui::{overlay::Overlay, Picker};

type List = Overlay<Picker<changes::ChangeRow, changes::RowData>>;

/// The parents of the merge that `range` is, from the first one; none for any other commit and
/// for a range of them. Not for the main thread.
pub(super) fn read(
    providers: &DiffProviderRegistry,
    cwd: &Path,
    trust_full: bool,
    range: &CommitRange,
) -> Vec<CommitInfo> {
    if range.count != 1 {
        return Vec::new();
    }
    let parents = providers
        .commit_parents(cwd, trust_full, &range.newest.id)
        .unwrap_or_else(|err| {
            log::debug!("parents of {}: {err}", range.newest.short_id);
            Vec::new()
        });
    match parents.len() {
        0 | 1 => Vec::new(),
        _ => parents,
    }
}

/// Which parent the merge is compared with: `vs parent 2/2 d4e5f6a`.
pub(super) fn describe(range: &CommitRange, parents: &[CommitInfo]) -> Option<String> {
    let number = range.oldest.parent_number();
    let parent = parents.get(number - 1)?;
    let of = parents.len();
    Some(format!("vs parent {number}/{of} {}", parent.short_id))
}

/// The changes of the merge `commit` against the first of its `numbers` of parents that a file
/// differs from; `None` when there is none. The outer `None`: something else was asked for.
#[allow(clippy::type_complexity)]
pub(super) fn read_rows(
    providers: &DiffProviderRegistry,
    cwd: &Path,
    trust_full: bool,
    commit: &CommitInfo,
    numbers: impl Iterator<Item = usize>,
    config: &ChangesConfig,
    request: &Request,
) -> anyhow::Result<Option<Option<(CommitRange, Vec<changes::ChangeRow>)>>> {
    for number in numbers {
        let range = CommitRange {
            oldest: commit.against_parent(number),
            ..CommitRange::single(commit)
        };
        match read_commit_rows(providers, cwd, trust_full, &range, config, request)? {
            Some(rows) if rows.is_empty() => (),
            Some(rows) => return Ok(Some(Some((range, rows)))),
            None => return Ok(None),
        }
    }
    Ok(Some(None))
}

/// `p`: puts the changes against the next parent in the place of the list, which stays until they
/// are read. A parent that no file differs from is passed over.
pub(super) fn switch(
    cx: &mut compositor::Context,
    cwd: PathBuf,
    range: &CommitRange,
    parents: Vec<CommitInfo>,
    requests: Requests,
) {
    let request = requests.start();
    let trust_full = trust_full(cx.editor, &cwd);
    let providers = cx.editor.diff_providers.clone();
    let config = cx.editor.config().changes.clone();
    let commit = range.newest.clone();
    let shown = range.oldest.parent_number();
    tokio::task::spawn_blocking(move || {
        let others = (1..parents.len()).map(|step| (shown - 1 + step) % parents.len() + 1);
        let found = read_rows(
            &providers, &cwd, trust_full, &commit, others, &config, &request,
        );
        job::dispatch_blocking(move |editor, compositor| {
            if !request.is_latest() {
                return;
            }
            // closed meanwhile, or under a diff
            let Some(list) = compositor.find::<List>() else {
                return;
            };
            match found {
                Ok(Some(Some((range, rows)))) => {
                    let mode = list.content.mode();
                    let query = list.content.query_line().to_string();
                    let range = Arc::new(range);
                    list.content = commit_list(editor, cwd, range, rows, parents, requests);
                    list.content.set_mode(mode);
                    if !query.is_empty() {
                        list.content.set_query_line(query, editor);
                    }
                }
                Ok(None) => (),
                Ok(Some(None)) => editor.set_status(format!(
                    "{} changes no files against its other parents",
                    commit.short_id
                )),
                Err(err) => editor.set_error(format!("{err}")),
            }
        });
    });
}
