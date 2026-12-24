# Commit log

The commit log lists the commits of the current branch, or of another branch, tag or commit, and
shows what each one, or a range of them, changed.

Press `space l`:

```text
                                                                                              6/6
 >                           Uncommitted changes (2 files)
── greeting (unpushed) ───────────────────────────────────────────────────────────────────────────
   8108bb3 2026-12-01 Ana    Welcome the user
── greeting ──────────────────────────────────────────────────────────────────────────────────────
   381c86c 2026-11-20 Ana    Comment the arguments
   3aa4169 2026-11-12 Ana    Punctuate the greeting
── origin/main ───────────────────────────────────────────────────────────────────────────────────
   33b0491 2026-10-02 Bruno  Greet the world by default
   0cc02b2 2026-09-14 Ana    Add the greeter
```

Move to a commit and press `ret` to list its changes, then `ret` on a change to see its
[diff](diff-view.md).

## Keys and commands

`space l` and `:git-log` open the log, in normal mode, with the cursor on the first row, the
[uncommitted changes](uncommitted-changes.md). `:git-log NAME` opens the
[log of another revision](#the-log-of-a-branch-tag-or-commit). The command for a key binding is `commit_picker`.
Press `?` to list the keys. Outside a git repository the log does not open, and the message reads
`Not in a git repository`.

| Keys | What it does |
| --- | --- |
| `ret` | Lists the changes of the commit or the selected range, or the uncommitted changes |
| `m` | Shows the [commit's message](#a-commits-message) |
| `v`, `A-v` | Turns extend mode on or off |
| `w`, `e` | Extends the selection down, to the oldest commit of the section |
| `b` | Extends the selection up, to the newest commit of the section |
| `S-down`, `S-up` | Extends the selection by one commit |
| `A-s` | Selects the whole section |
| `j`, `k`, `down`, `up`, `C-n`, `C-p`, `tab`, `S-tab` | Moves |
| `C-d`, `C-u`, `pagedown`, `pageup` | Moves a page |
| `gg`, `ge`, `G`, `home`, `end` | Goes to the first or last row |
| `s` | Starts filter mode |
| `esc` | Collapses the selection, then clears the filter, then closes the log |
| `q`, `C-c` | Closes the log |

In normal mode the letters are keys, and other letters and pasting do nothing. In filter mode you
type a query; `esc` goes back to normal mode and keeps it. `A-v` and the keys that are not letters
work in both modes.

## Sections

The commits reachable from HEAD are listed in sections, newest first in each. `B` is the current
branch.

| Section | Commits | Divider |
| --- | --- | --- |
| Unpushed | Not on the upstream of `B` nor on the base branch | `B (unpushed)` |
| Pushed | On the upstream of `B`, not on the base branch | `B` |
| Base | On the base branch | Its name as git shows it, such as `origin/main` |

- The **upstream** is the remote-tracking branch that `B` is configured to follow, if it exists.
  Without one, nothing counts as pushed: the first section is headed `B (unpushed · no upstream)`
  and there is no second one.
- A detached HEAD is headed `HEAD (detached)` in place of `B (unpushed)`, since its commits may well
  be on a remote.
- The **base branch** is the first of these that exists: the branch that `origin/HEAD` points to
  (the upstream's remote, if that is not `origin`), that remote's `main`, its `master`, the local
  `main`, the local `master`. A local branch is never its own base.
- A section without commits has no divider. Without a base branch, there is no third section, and
  the commits that are not unpushed are all in the second.
- A commit's section depends on what it is reachable from, not on where it was made. After you merge
  `main` into your branch, the merge commit is in your branch's section and the commits it brought
  in are in the base section. Each commit is listed once.

The dividers of unpushed commits stand out in the theme's warning colour. The cursor skips dividers,
they are not counted in the number above the list, and a query hides them.

The hash is abbreviated as git abbreviates it, according to `core.abbrev`.

## The log of a branch, tag or commit

`:git-log NAME` lists the commits of `NAME`: a local branch, a remote branch, a tag, or any other
revision that git takes, such as a hash or `HEAD~3`. A name is looked up in that order, and a tag
with the name of a local branch is `tags/NAME`. The command line completes local branches, remote
branches and tags.

The log has no row for the uncommitted changes, and says nothing of what is pushed. It has two
sections: the commits that are not on the base branch, headed `NAME`, and the base branch. The base
branch is found as for the log of HEAD, on the remote of `NAME` or of its upstream, else on
`origin`. The row above the list reads `log of NAME`, and the log follows the name when it comes to
stand for another commit. A name that stands for nothing gives
`No branch, tag or commit is called NAME`.

## A commit's message

`m` shows the whole message of a commit in a box on the right of the screen, with its full hash,
author, date, committer when that differs, and parents. It works in the log and the
[line and file history](line-and-file-history.md), for the commit under the cursor; in the list of a
commit's changes; and in the [diff](diff-view.md) of a commit.

| Keys | What it does |
| --- | --- |
| `C-d`, `C-u`, `pagedown`, `pageup` | Scrolls the box, as the mouse wheel over it does |
| `tab`, `S-tab` | Selects the next or previous web link, parent or commit hash |
| `y` | Yanks the selected link or hash, else the commit's hash, to the clipboard |
| `m`, `q`, `esc` | Closes the box |
| `?` | Lists the keys |

The keys that move in the view under the box keep working there, and in the log and the history the
box follows the cursor; on the uncommitted changes it reads `Not committed yet`. Any other key
closes the box and does what it does in that view.

A range of commits has no one message, and the message area says so.

## Filtering

In filter mode, what you type is matched against the summaries. A query of four or more hexadecimal
digits also lists the commits whose hash starts with it, before the commits whose summary matches.

Start the query with `%commit`, `%date` or `%author` to search another column, for example
`%author ana` ([Pickers](../pickers.md)).

## Selecting a range

Several commits can be selected, to see their combined change. The selected rows are highlighted,
and the row above the list shows the range, oldest to newest, with `[extend]` in front in extend
mode:

```text
[extend] 381c86c..8108bb3 (2 commits)
```

- In **extend mode** (`v`), every movement extends the selection from the commit where it started to
  the one under the cursor. Outside it, a movement that does not extend goes back to selecting one
  commit.
- `w`, `e` and `b` do not turn extend mode on or off. Without a selection they start one at the
  commit under the cursor; with one, or in extend mode, the range keeps its starting commit. They
  stop at the end of the section.
- `S-down` and `S-up` work in and out of extend mode, and do not wrap around the ends of the log.
- After `A-s`, extending continues from the oldest commit of the section.
- A selection is contiguous in the log. A range may cross sections.
- With a query, the cursor moves among the matching commits, but the selection includes every commit
  between its two ends, and the count includes them.
- The uncommitted changes are never part of a range.

The change of a range is the difference between the first parent of its oldest commit and its newest
commit. A file that was added and deleted within the range is not listed, and a file changed twice
is listed once. When the oldest commit is the first of the repository, the range is compared with
nothing. A single commit is compared with its first parent in the same way.

## Lists of changes

`ret` lists the changes on top of the log: one row for each hunk, under a divider for each file. The
[uncommitted changes](uncommitted-changes.md) are listed in the same form. A preview of the hunk,
with a few lines around it, is beside the list.

```text
── .gitignore (new)  1 hunk  +1 ────────────────
 > ++   .gitignore:1
── src/main.rs  2 hunks  +2 -1 ─────────────────
   +    src/main.rs:4
   -+   src/main.rs:7
```

The row above the list shows the commit or the range with its totals, such as
`a1b2c3d: 12 changes in 4 files, +80 -31 · Fix the parser`.

The changes are read in the background and the log stays usable. If reading takes a noticeable time,
the log shows `Loading changes of a1b2c3d…`; choosing another commit or closing the log drops it. A
commit that changes no files says so in the message area.

The mark before a row says what the hunk does:

| Mark | The hunk |
| --- | --- |
| `+` | Only adds lines |
| `-` | Only removes lines |
| `-+` | Removes and adds lines |
| `++` | Is in a new file |
| `--` | Is in a deleted file |

A row names the lines, such as `src/main.rs:12-14`; for removed lines, the line before them. A
file's divider counts its hunks and its added and removed lines, and says `(new)`, `(deleted)` or
`(untracked)`. A renamed file reads `old → new`.

Files are sorted by path, with **lockfiles** last. A lockfile is a divider alone, with its line
counts. Binary files (`(binary)`) and files without changed lines, such as a new empty file
(`(new, empty)`) or a change of mode (`(no lines changed)`), are dividers alone too. The cursor
stops on these dividers, and `ret` opens their diff.

| Keys | What it does |
| --- | --- |
| `j`, `k` and the other movements | Moves from hunk to hunk |
| `w` | Goes to the first hunk of the next file |
| `b` | Goes to the first hunk of this file, or of the previous file when already there |
| `ret`, `C-g` | Opens the [diff](diff-view.md) at the hunk |
| `m` | Shows the [commit's message](#a-commits-message) |
| `p` | In the list of a merge commit, compares it with its other parent |
| `<`, `>` | Opens the file [as it was](past-versions.md) before or after |
| `C-s`, `C-v` | Opens the file as it is now in a split and closes the lists |
| `C-y` | Yanks `file:lines`, or the path on a divider |
| `s` | Filters the rows |
| `esc` | Goes back to the log |
| `?` | Lists the keys |

`w` and `b` do not wrap around. A hunk matches a query by its row, so a path lists every hunk of
that file, under its divider. `%edit ++` filters by the mark.

## Merge commits

The list of a merge commit's changes compares it with its first parent, or with the next one when no
file differs from the first, and the row above the list
says which parent that is:

```text
a1b2c3d vs parent 1/2 d4e5f6a: 12 changes in 4 files, +80 -31 · Merge main into feature
```

`p` compares it with the next parent, and after the last one with the first again. A parent that no
file differs from is passed over. The diffs opened from the list, and `<` in them, use the same
parent, named as `a1b2c3d^2`.

## Settings

[`[editor.changes]`](../../reference/configuration.md#editorchanges) has `lockfiles`, the file names
that are listed as lockfiles. [`[editor.diff]`](../../reference/configuration.md#editordiff)
controls the diff's layout. The colours are [theme scopes](../../reference/themes.md#scopes).

## Limitations

- The log draws no graph; the [Archive](../codex/archive.md) does.
- A range is compared with the first parent of its oldest commit.
- The base branch is guessed by its name, not from where the current branch was created.
- In a workspace that is [not trusted](../workspace-trust.md), the upstream is found only if its
  remote uses the default refspec.
- A query with a negation (`!word`) also matches dividers. The cursor still skips them.
- In a shallow clone, the changes of the oldest commit cannot be shown, because its parent is not in
  the repository.
- A diff of a commit compares versions from history, but `ret` opens the file as it is now: a deleted
  file cannot be opened.
