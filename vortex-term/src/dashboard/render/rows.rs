//! The rows of the project panel: its labels and values, and how many lines they take.

use std::time::Instant;

use vortex_vcs::summary::Upstream;
use vortex_view::graphics::Style;

use crate::dashboard::stats::{Slot, Stats};
use crate::dashboard::wrap::{self, Breaks, Span};

use super::Styles;

/// A row of a section: a label and a value, which shimmers while it loads and types itself in
/// when it arrives.
pub(super) struct Row {
    pub(super) label: String,
    pub(super) label_style: Option<Style>,
    pub(super) value: Value,
    /// Where the value may break onto a second row.
    pub(super) breaks: Breaks,
}

pub(super) enum Value {
    Loading,
    Ready(Vec<Span>, Instant),
}

impl Row {
    pub(super) fn new(label: impl Into<String>, value: Value) -> Self {
        Self {
            label: label.into(),
            label_style: None,
            value,
            breaks: Breaks::Words,
        }
    }

    pub(super) fn url(self) -> Self {
        Self {
            breaks: Breaks::Url,
            ..self
        }
    }

    /// The rows of the value in `width` columns: two at most when `wrap`, else one.
    pub(super) fn lines(&self, width: u16, wrap: bool) -> Vec<Vec<Span>> {
        match &self.value {
            Value::Loading => vec![Vec::new()],
            Value::Ready(spans, _) => {
                wrap::wrap(spans, width as usize, if wrap { 2 } else { 1 }, self.breaks)
            }
        }
    }
}

/// How many languages the legend lists in a row in `width` columns.
pub(super) fn legend_columns(width: u16) -> u16 {
    match width {
        66.. => 3,
        40.. => 2,
        _ => 1,
    }
}

/// The rows of the legend: enough for the most segments there can be, at most `max`. Fixed
/// rather than by the languages counted so far, so the layout doesn't move while counting.
pub(super) fn legend_rows(width: u16, max: u16) -> u16 {
    let segments = LANGUAGES as u16 + 1;
    segments.div_ceil(legend_columns(width)).min(max)
}

/// The languages with a segment of their own in the bar, at most.
pub(super) const LANGUAGES: usize = 5;

/// The width of the labels of the project section.
pub(super) const LABEL: u16 = 10;
/// How many worktrees are listed at most, before "and N more".
pub(super) const WORKTREES: usize = 3;

/// The rows of the project section, from the stats read so far.
pub(super) fn project_rows(stats: &Stats, s: &Styles, worktrees_max: usize) -> Vec<Row> {
    pub(super) fn value<T: Clone>(
        slot: &Slot<T>,
        s: &Styles,
        f: impl FnOnce(&T) -> Vec<Span>,
    ) -> Value {
        match slot.get() {
            None => Value::Loading,
            Some((Ok(value), at)) => Value::Ready(f(&value), at),
            Some((Err(err), at)) => Value::Ready(vec![(err, s.label)], at),
        }
    }
    let mut rows = Vec::new();
    let head = stats.head.get();
    rows.push(Row::new(
        "branch",
        value(&stats.head, s, |head| match (&head.branch, &head.commit) {
            (Some(branch), _) => vec![(branch.clone(), s.value)],
            (None, Some(commit)) => vec![
                ("detached at ".into(), s.label),
                (commit.short_id.clone(), s.value),
            ],
            (None, None) => vec![("detached".into(), s.label)],
        }),
    ));
    rows.push(Row::new(
        "commit",
        value(&stats.head, s, |head| match &head.commit {
            Some(commit) => vec![
                (commit.short_id.clone(), s.detail),
                ("  ".into(), s.value),
                (commit.summary.clone(), s.value),
            ],
            None => vec![("no commits yet".into(), s.label)],
        }),
    ));
    let detached = matches!(&head, Some((Ok(head), _)) if head.branch.is_none());
    rows.push(Row::new(
        "upstream",
        value(&stats.upstream, s, |upstream| match upstream {
            Some(Upstream {
                name: Some(name),
                ahead,
            }) => {
                let mut spans = vec![(name.clone(), s.value), ("  ".into(), s.value)];
                match ahead {
                    0 => spans.push(("all pushed".into(), s.good)),
                    n => spans.push((format!("{n} unpushed"), s.warning)),
                }
                spans
            }
            // nothing is pushed: the branch's own commits (not on the base branch) are counted
            Some(Upstream { name: None, ahead }) => {
                let mut spans = vec![("no upstream".into(), s.label)];
                if *ahead > 0 {
                    spans.push(("  ".into(), s.value));
                    spans.push((format!("{ahead} unpushed"), s.warning));
                }
                spans
            }
            None if detached => vec![("none while detached".into(), s.label)],
            None => vec![("no upstream".into(), s.label)],
        }),
    ));
    rows.push(
        Row::new(
            "remote",
            value(&stats.remote, s, |remote| match remote {
                Some(remote) => vec![
                    (remote.name.clone(), s.value),
                    ("  ".into(), s.value),
                    (remote.url.clone(), s.detail),
                ],
                None => vec![("no remote".into(), s.label)],
            }),
        )
        .url(),
    );
    rows.push(Row::new(
        "changes",
        value(&stats.changes, s, |changes| {
            if changes.is_clean() {
                return vec![("clean".into(), s.good)];
            }
            let mut spans = Vec::new();
            for (n, what) in [
                (changes.staged, "staged"),
                (changes.unstaged, "unstaged"),
                (changes.untracked, "untracked"),
            ] {
                if n == 0 {
                    continue;
                }
                if !spans.is_empty() {
                    spans.push((" · ".into(), s.label));
                }
                spans.push((format!("{n} {what}"), s.value));
            }
            spans
        }),
    ));
    if let Some((Ok(Some(in_progress)), at)) = stats.in_progress.get() {
        let mut spans = vec![];
        if in_progress.operation != vortex_vcs::summary::Operation::Conflicts {
            spans.push(("in progress".to_string(), s.warning));
        }
        if in_progress.conflicted > 0 {
            if !spans.is_empty() {
                spans.push((" · ".into(), s.label));
            }
            let files = if in_progress.conflicted == 1 {
                "file"
            } else {
                "files"
            };
            spans.push((
                format!("{} conflicted {files}", in_progress.conflicted),
                s.warning,
            ));
        }
        rows.push(Row {
            label: in_progress.operation.name().to_string(),
            label_style: Some(s.warning),
            value: Value::Ready(spans, at),
            breaks: Breaks::Words,
        });
    }
    if let Some((Ok(worktrees), at)) = stats.worktrees.get() {
        let shown = if worktrees.len() > worktrees_max {
            worktrees_max.saturating_sub(1)
        } else {
            worktrees.len()
        };
        let now = std::time::SystemTime::now();
        for (i, dated) in worktrees.iter().take(shown).enumerate() {
            let worktree = &dated.worktree;
            let path = vortex_stdx::path::fold_home_dir(&worktree.path);
            let mut spans = vec![
                (path.display().to_string(), s.value),
                ("  ".into(), s.value),
            ];
            if worktree.missing {
                spans.push(("missing".into(), s.label));
            } else {
                match (&worktree.branch, &worktree.short_id) {
                    (Some(branch), _) => spans.push((branch.clone(), s.detail)),
                    (None, Some(id)) => spans.push((format!("detached at {id}"), s.label)),
                    (None, None) => {}
                }
                if let Some(modified) = dated.modified {
                    spans.push(("  ".into(), s.value));
                    spans.push((vortex_stdx::time::format_ago(modified, now), s.label));
                }
            }
            let label = if i == 0 { "worktrees" } else { "" };
            rows.push(Row::new(label, Value::Ready(spans, at)));
        }
        if shown < worktrees.len() {
            let more = worktrees.len() - shown;
            let label = if shown == 0 { "worktrees" } else { "" };
            let text = if shown == 0 {
                format!("{more} more")
            } else {
                format!("and {more} more")
            };
            rows.push(Row::new(label, Value::Ready(vec![(text, s.label)], at)));
        }
    }
    rows
}

/// How many rows the project section takes in `width` columns, its heading included.
pub(super) fn project_height(rows: &[Row], width: u16, wrap: bool) -> u16 {
    let value_width = width.saturating_sub(LABEL);
    1 + rows
        .iter()
        .map(|row| row.lines(value_width, wrap).len() as u16)
        .sum::<u16>()
}
