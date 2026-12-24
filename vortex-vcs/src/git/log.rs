//! The commit log of HEAD, in sections: the commits of the current branch that aren't pushed,
//! the ones that are, and the ones that are on the branch the current branch is based on. And the
//! log of a branch, a tag or a commit: what isn't on the base branch, then what is.

use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result};
use gix::refs::FullName;
use gix::revision::walk::Sorting;
use gix::traverse::commit::simple::CommitTimeOrder;
use gix::{ObjectId, Repository};

use super::{commit_info, open_repo};
use crate::{LogEntry, LogRev, Ref, RefKind};

/// Commits reachable from HEAD but not from any of the `hide` tips, with the label of their
/// divider.
pub(super) struct Section {
    pub(super) label: String,
    pub(super) hide: Vec<ObjectId>,
    /// Whether these commits are on no remote, see [`crate::Divider::unpushed`].
    pub(super) unpushed: bool,
}

/// The id of the commit `name` points to, if there is such a reference.
fn resolve(repo: &Repository, name: &str) -> Option<ObjectId> {
    let mut reference = repo.try_find_reference(name).ok()??;
    Some(reference.peel_to_id().ok()?.detach())
}

/// The branch the current branch is built on, as its full reference name and the label of its
/// section: the first that exists of the remote's default branch (`<remote>/HEAD`), `<remote>/main`,
/// `<remote>/master` and the local `main` and `master`. The current branch itself is never its
/// own base.
fn base_branch(
    repo: &Repository,
    remote: &str,
    current: Option<&str>,
) -> Option<(String, ObjectId)> {
    let remote_head = format!("refs/remotes/{remote}/HEAD");
    let default_branch = repo
        .try_find_reference(remote_head.as_str())
        .ok()
        .flatten()
        .and_then(|reference| match reference.target() {
            gix::refs::TargetRef::Symbolic(name) => Some(name.as_bstr().to_string()),
            gix::refs::TargetRef::Object(_) => None,
        });
    default_branch
        .into_iter()
        .chain(
            ["main", "master"]
                .into_iter()
                .map(|branch| format!("refs/remotes/{remote}/{branch}")),
        )
        .chain(
            ["main", "master"]
                .into_iter()
                .map(|branch| format!("refs/heads/{branch}")),
        )
        .filter(|name| Some(name.as_str()) != current)
        .find_map(|name| Some((short_name(&name), resolve(repo, &name)?)))
}

/// `refs/heads/main` as `main`, `refs/remotes/origin/main` as `origin/main`.
fn short_name(name: &str) -> String {
    let name = name.strip_prefix("refs/").unwrap_or(name);
    let name = name
        .strip_prefix("heads/")
        .or_else(|| name.strip_prefix("remotes/"))
        .unwrap_or(name);
    name.to_string()
}

/// The remote tracking branch of the branch `name` as a full reference name, and the name of its
/// remote, if the branch has an upstream.
///
/// gix ignores the configuration of the repository unless it is fully trusted, but the name of
/// the upstream is read from it anyway when that's the case: reading `branch.<name>.remote` and
/// `branch.<name>.merge` runs nothing.
fn upstream(repo: &Repository, name: &FullName) -> Option<(String, String)> {
    let branch = name.shorten();
    let remote = repo
        .branch_remote_name(branch, gix::remote::Direction::Fetch)
        .and_then(|remote| remote.as_symbol().map(str::to_string));
    let tracking = repo
        .branch_remote_tracking_ref_name(name.as_ref(), gix::remote::Direction::Fetch)
        .and_then(Result::ok)
        .map(|tracking| tracking.as_bstr().to_string());
    if let (Some(tracking), Some(remote)) = (tracking, remote) {
        return Some((tracking, remote));
    }

    let config = gix::config::File::from_path_no_includes(
        repo.common_dir().join("config"),
        gix::config::Source::Local,
    )
    .ok()?;
    let value = |key: &str| config.string_by("branch", Some(branch), key);
    let remote = value("remote")?.to_string();
    let merge = value("merge")?.to_string();
    // "." is this repository: the upstream is a local branch
    let branch = merge
        .strip_prefix("refs/heads/")
        .filter(|_| remote != ".")?;
    // (as git does by default, without looking at the refspecs of the remote)
    Some((format!("refs/remotes/{remote}/{branch}"), remote))
}

/// The commit the base branch of the branch `name` points to, found as the log's sections find
/// it (the remote of its upstream if one is configured, else `origin`).
pub(super) fn base_of(repo: &Repository, name: &FullName) -> Option<ObjectId> {
    let remote = upstream(repo, name).map_or_else(|| "origin".to_string(), |(_, remote)| remote);
    let current = name.as_bstr().to_string();
    base_branch(repo, &remote, Some(&current)).map(|(_, id)| id)
}

/// The sections of the log of HEAD, in the order they are listed.
pub(super) fn sections(repo: &Repository) -> Result<(ObjectId, Vec<Section>)> {
    let head_id = repo.head_id()?.detach();
    let head_name = repo.head_name()?;
    let current = head_name.as_ref().map(|name| name.as_bstr().to_string());
    let branch = head_name.as_ref().map(|name| name.shorten().to_string());

    // the remote tracking branch of the current branch, if it's configured and exists
    let (tracking, remote) = head_name
        .as_ref()
        .and_then(|name| upstream(repo, name))
        .unzip();
    let upstream = tracking.and_then(|name| resolve(repo, &name));
    let remote = remote.unwrap_or_else(|| "origin".to_string());
    let base = base_branch(repo, &remote, current.as_deref());

    let hide_base = || base.iter().map(|(_, id)| *id);
    // A branch without an upstream has pushed nothing: its own commits are all unpushed. A
    // detached HEAD's are only not on the base branch: they may well be on a remote (a tag, a
    // remote branch checked out).
    let (label, unpushed) = match (&branch, upstream) {
        (Some(branch), Some(_)) => (format!("{branch} (unpushed)"), true),
        (Some(branch), None) => (format!("{branch} (unpushed · no upstream)"), true),
        (None, _) => ("HEAD (detached)".to_string(), false),
    };
    let mut sections = vec![Section {
        label,
        hide: upstream.into_iter().chain(hide_base()).collect(),
        unpushed,
    }];
    if let (Some(branch), Some(_)) = (branch, upstream) {
        sections.push(Section {
            label: branch,
            hide: hide_base().collect(),
            unpushed: false,
        });
    }
    if let Some((label, _)) = base {
        sections.push(Section {
            label,
            hide: Vec::new(),
            unpushed: false,
        });
    }
    Ok((head_id, sections))
}

/// The commit `name` stands for, and the full name of the reference when it is one: a local
/// branch before a remote one before a tag (annotated tags lead to their commit), else whatever
/// git takes for a revision, a hash or `HEAD~3`.
fn find_rev(repo: &Repository, name: &str) -> Option<(ObjectId, Option<String>)> {
    let commit = |id: ObjectId| Some(repo.find_object(id).ok()?.peel_to_commit().ok()?.id);
    // (`refs/` last: for `tags/name`, `heads/name` and a full name)
    let prefixes = ["refs/heads/", "refs/remotes/", "refs/tags/", "refs/", ""];
    let found = prefixes.iter().find_map(|prefix| {
        let full = format!("{prefix}{name}");
        // the names alone are git's own refs, such as `HEAD`, which a revision covers
        if !full.starts_with("refs/") {
            return None;
        }
        Some((resolve(repo, &full)?, full))
    });
    match found {
        Some((id, full)) => Some((commit(id)?, Some(full))),
        None => Some((commit(repo.rev_parse_single(name).ok()?.detach())?, None)),
    }
}

/// The id, in hex, of the commit `name` stands for.
pub fn resolve_rev(cwd: &Path, trust_full: bool, name: &str) -> Result<String> {
    let repo = open_repo(cwd, trust_full)?.to_thread_local();
    let (id, _) = find_rev(&repo, name)
        .with_context(|| format!("No branch, tag or commit is called {name}"))?;
    Ok(id.to_string())
}

/// The local branches, the remote ones and the tags, in this order, by the names they are asked
/// for by.
pub fn refs(cwd: &Path, trust_full: bool) -> Result<Vec<Ref>> {
    let repo = open_repo(cwd, trust_full)?.to_thread_local();
    let platform = repo.references()?;
    let mut refs: Vec<Ref> = Vec::new();
    for (kind, prefix, iter) in [
        (RefKind::Branch, "refs/heads/", platform.local_branches()?),
        (
            RefKind::Remote,
            "refs/remotes/",
            platform.remote_branches()?,
        ),
        (RefKind::Tag, "refs/tags/", platform.tags()?),
    ] {
        let branches = refs.len();
        for reference in iter.filter_map(Result::ok) {
            let full = reference.name().as_bstr().to_string();
            let Some(name) = full.strip_prefix(prefix) else {
                continue;
            };
            // `origin/HEAD` is another name of a branch that is listed
            if kind == RefKind::Remote && name.ends_with("/HEAD") {
                continue;
            }
            // a tag named as a branch is asked for as `tags/name`
            let taken = kind == RefKind::Tag && refs[..branches].iter().any(|r| r.name == name);
            let name = match taken {
                true => format!("tags/{name}"),
                false => name.to_string(),
            };
            refs.push(Ref { name, kind });
        }
    }
    Ok(refs)
}

/// The sections of the log of the revision `name`: what isn't on the base branch, then what is.
/// Nothing is said of pushing.
fn rev_sections(repo: &Repository, name: &str) -> Vec<Section> {
    let full = find_rev(repo, name).and_then(|(_, full)| full);
    let remote = full
        .as_deref()
        .and_then(|full| match full.strip_prefix("refs/remotes/") {
            Some(branch) => branch.split_once('/').map(|(remote, _)| remote.to_string()),
            None => {
                let full = FullName::try_from(full).ok()?;
                upstream(repo, &full).map(|(_, remote)| remote)
            }
        })
        .unwrap_or_else(|| "origin".to_string());
    let base = base_branch(repo, &remote, full.as_deref());
    let mut sections = vec![Section {
        label: name.to_string(),
        hide: base.iter().map(|(_, id)| *id).collect(),
        unpushed: false,
    }];
    sections.extend(base.map(|(label, _)| Section {
        label,
        hide: Vec::new(),
        unpushed: false,
    }));
    sections
}

/// Calls `f` with the commits reachable from HEAD, newest first within each of the sections of
/// the log, each preceded by its divider. Empty sections have no divider. Stops when `f`
/// returns `false`.
pub fn for_each_log_entry(
    cwd: &Path,
    trust_full: bool,
    f: impl Fn(Result<LogEntry>) -> bool,
) -> Result<()> {
    let repo = open_repo(cwd, trust_full)?.to_thread_local();
    let (head, sections) = sections(&repo)?;
    walk(&repo, head, &sections, f)
}

/// [`for_each_log_entry`] for the log of a branch, a tag or a commit.
pub fn for_each_rev_entry(
    cwd: &Path,
    trust_full: bool,
    rev: &LogRev,
    f: impl Fn(Result<LogEntry>) -> bool,
) -> Result<()> {
    let repo = open_repo(cwd, trust_full)?.to_thread_local();
    let id = ObjectId::from_hex(rev.id.as_bytes())?;
    walk(&repo, id, &rev_sections(&repo, &rev.name), f)
}

/// The commits reachable from `head`, section by section.
fn walk(
    repo: &Repository,
    head: ObjectId,
    sections: &[Section],
    f: impl Fn(Result<LogEntry>) -> bool,
) -> Result<()> {
    // the commits of the sections listed so far, for the sections after them to skip. The first
    // sections hide what's on other branches so they are small, but the last one can be the
    // whole history: nothing is remembered after it.
    let mut listed = HashSet::new();
    let last = sections.len() - 1;
    for (i, section) in sections.iter().enumerate() {
        let walk = repo
            .rev_walk([head])
            .sorting(Sorting::ByCommitTime(CommitTimeOrder::NewestFirst))
            .with_hidden(section.hide.iter().copied())
            .all()?;
        let mut started = false;
        for info in walk {
            let info = match info {
                Ok(info) => info,
                Err(err) => {
                    if f(Err(err.into())) {
                        continue;
                    }
                    return Ok(());
                }
            };
            if listed.contains(&info.id) {
                continue;
            }
            if !started {
                started = true;
                let divider = crate::Divider {
                    label: section.label.clone(),
                    unpushed: section.unpushed,
                };
                if !f(Ok(LogEntry::Divider(divider))) {
                    return Ok(());
                }
            }
            let commit = info
                .object()
                .map_err(anyhow::Error::from)
                .and_then(|commit| commit_info(&commit));
            if !f(commit.map(LogEntry::Commit)) {
                return Ok(());
            }
            if i < last {
                listed.insert(info.id);
            }
        }
    }
    Ok(())
}
