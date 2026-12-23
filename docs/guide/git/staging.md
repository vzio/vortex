# Staging hunks

You can stage, unstage and revert a single hunk or a whole file without leaving Vortex. These
actions work in the [diff view](diff-view.md) of your uncommitted changes.

For example, open a changed file, press `space =` to see its diff, move to a change with `n`, and
press `s` to stage it. The row at the bottom says so:

```text
 DIFF  hunk 1/2 staged · file 2/3 · stacked
```

Vortex does not commit. Commit from a shell, for example in a [terminal](../terminals.md).

## Where you can stage

| Where | How to get there |
| --- | --- |
| The diff of the current file | `space =`, or `C-w =` in a split |
| The diff of a changed file | `C-g` in the changed files picker (`space g`) |
| The diff of a change | `ret` in the list of [uncommitted changes](uncommitted-changes.md) |

The diff of a commit or of a range of commits is read-only: these keys do nothing there. In [watch
mode](../watch-mode.md#accepting-a-change), `a` stages the change that you are reviewing.

## Keys

| Key | What it does |
| --- | --- |
| `s` | Stages the hunk |
| `S` | Stages the file (`git add`; a deleted file is staged as deleted) |
| `u` | Unstages the hunk |
| `U` | Unstages the file, back to its version in HEAD; a new file becomes untracked |
| `r` | Reverts the hunk to its version in the index |
| `R` | Reverts the file to its version in the index |

`?` in the diff lists them with the other keys. `n` and `N` go to the next or previous hunk, and on
into the next file of the list you came from. Lockfiles and files that cannot be shown are skipped,
and past the last file they go around to the first.

The diff marks what is staged. The row at the bottom says `staged` or `partly staged` for the
current hunk. On the line between the two sides, `┃` marks a staged hunk and `╏` a partly staged
one, and a staged hunk has a quieter background.

## Staging and unstaging

Staging changes the index and no text, so it is not part of undo: `u` in the diff undoes `s`. The
hunk is applied to the version in the index, so it cannot fail because the surrounding lines differ.
A partly staged hunk is one whose change is only partly in the index; `s` stages the rest.

Staging converts the text as git would, for example line endings (`core.autocrlf`). Vortex never
runs a hook of the repository's `core.fsmonitor`, and in a workspace that you have not
[trusted](../workspace-trust.md), it runs no program that the repository configures.

## Reverting

Reverting is an edit: Vortex changes the file's buffer, opening it if needed, and writes the file.
`u` in that buffer undoes it, and reverting a whole file is one undo step.

A revert goes back to the index, as `git restore` does, so what you have staged is kept. A hunk that
is wholly staged has nothing to revert, and the message says `The hunk is staged: unstage it first`.

An untracked file has no version to go back to. Reverting it deletes it, after a question:

```text
Delete untracked src/new_idea.rs? (y/n)
```

`y` deletes the file. Any other key keeps it. Git cannot bring a deleted untracked file back.

## When an action is refused

| Message | Why |
| --- | --- |
| `src/main.rs has unsaved changes: write it first` | The diff shows the buffer, which is not what is on disk. Unstaging is allowed |
| `src/main.rs changed: try again` | The file changed since the diff was built |
| `the index changed: try again` | The index changed since the diff was built |
| `The hunk is staged: unstage it first` | A revert of a hunk that is staged; `R` says the same for a staged file |
| `src/main.rs has an unresolved merge conflict: ...` | See below |
| `src/main.rs still has a conflict marker at line 12: resolve it first` | See below |
| `The hunk is already staged`, `Nothing of the hunk is staged` | There is nothing to do |

In a file with an unresolved merge [conflict](conflicts.md), `s`, `u` and `U` are refused, because
git takes a file with a version in the index as resolved. Resolve the conflict, then stage the whole
file with `S`: that marks it as resolved. `S` is refused while a line of the file starts with
`<<<<<<<`, `|||||||` or `>>>>>>>`. `r` and `R` go back to the version of your branch.

The diff is built again after every action. In the commit log it also follows changes made from
elsewhere, such as `git add` in a shell.

## Reverting in a buffer

In a buffer, `:reset-diff-change` (or `:diffget`, `:diffg`) resets the changes that your selections
touch to their version in HEAD. It edits the buffer and does not write it, so `u` undoes it. Unlike
`r` in the diff, it also reverts what you have staged, though the index keeps it. If no change is
under a selection, it says so.

There is no command that stages from a buffer: open the diff with `space =`. To move between the
changes of a buffer, see [the gutter](README.md#the-gutter-and-moving-between-changes).

## Buffers without a file

A buffer without a file that has something to compare with, such as some [practice](../practice.md)
exercises, can revert its hunks, without a write. It cannot stage.

## Limitations

- A hunk is staged whole. You cannot stage part of one.
- The diff is HEAD against the working tree, so a change that is staged and then undone on disk has
  no hunk. `U` unstages it.
- Reverting a renamed file reverts its new path only.
- Symbolic links and submodules cannot be staged.
- `r` on a file that you removed with `git rm` asks whether to delete an untracked file, and fails.
  Unstage it with `U` first.
