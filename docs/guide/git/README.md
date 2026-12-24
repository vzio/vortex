# Git

Vortex shows what changed, who changed it and when, and lets you stage and revert changes, without
leaving the editor.

## Which feature answers which question

| What you want to know or do | Feature | Key |
| --- | --- | --- |
| Which lines of this file did I change? | [The gutter](#the-gutter-and-moving-between-changes) | `]g`, `[g` |
| What exactly changed in this file? | [Diff view](diff-view.md) | `space =` |
| Which files changed? | The changed files [picker](../pickers.md) | `space g` |
| What have I not committed? | [Uncommitted changes](uncommitted-changes.md) | `space l`, then `ret` |
| Stage, unstage or revert a change | [Staging hunks and lines](staging.md) | `s`, `u`, `r` in a diff |
| Stage only some lines of a change | [Staging some lines](staging.md#staging-some-lines) | `v` in a diff |
| What was committed, and what did a commit change? | [Commit log](commit-log.md) | `space l` |
| What is on another branch or tag? | [The log of a revision](commit-log.md#the-log-of-a-branch-tag-or-commit) | `:git-log NAME` |
| What does a commit's message say? | [A commit's message](commit-log.md#a-commits-message) | `m` in a log, list or diff |
| Which commits changed these lines? | [Line history](line-and-file-history.md) | `space L` |
| Which commits changed this file? | [File history](line-and-file-history.md#file-history) | `:file-history` |
| What did the file look like at a commit? | [Past versions](past-versions.md) | `<`, `>` in a diff or a list |
| Who last changed this line? | [Inline blame](blame.md) | `space B` |
| What did the commit that last changed this line do? | [Opening the commit of a line](blame.md#opening-the-commit-of-a-line) | `space O` |
| Where are the merge conflicts? | [Conflicts](conflicts.md) | `]d` |
| Work in another checkout of the repository | [Worktrees](worktrees.md) | `:worktrees` |
| Follow what another program is changing | [Watch mode](../watch-mode.md) | `:watch` |

## The gutter and moving between changes

In a file of a repository, the gutter marks the lines that differ from the last commit (HEAD),
including edits that are not saved.

| Mark | The line |
| --- | --- |
| `▍` | Is added or changed; the colour says which |
| `▔` | Has removed lines above it |

| Key | Command | What it does |
| --- | --- | --- |
| `]g` | `goto_next_change` | Goes to the next change and selects it |
| `[g` | `goto_prev_change` | Goes to the previous change |
| `]G` | `goto_last_change` | Goes to the last change |
| `[G` | `goto_first_change` | Goes to the first change |

`]g` and `[g` take a count, extend the selection in select mode, and can be repeated with `A-.`. To
select the change around the cursor, type `mig` or `mag` ([text objects](../text-objects.md)).
`:reset-diff-change` reverts the change under the cursor ([Staging hunks and lines](staging.md)).

The gutter column is `diff` in [`[editor.gutters]`](../../reference/configuration.md#editorgutters).
Its colours are [theme scopes](../../reference/themes.md#scopes).

## What Vortex needs

A git repository. A file outside one, or one that git does not track, has no gutter marks and no
history.

Vortex reads repositories itself. Staging and unstaging run the `git` program, so it has to be
installed for them.

The git features work in a workspace that you have not trusted. There, Vortex does not rely on the
repository's own `.git/config`, so programs that it names, such as filters, are not run. See
[Workspace trust](../workspace-trust.md).

## What Vortex never does

Vortex never commits, pushes, pulls or fetches. Do these in a shell, for example in a
[terminal](../terminals.md). What Vortex knows about a remote is what your last fetch left in the
repository.
