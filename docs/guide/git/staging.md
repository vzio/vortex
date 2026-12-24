# Staging hunks and lines

You can stage, unstage and revert a hunk, some of its lines or a whole file without leaving Vortex.
These actions work in the [diff view](diff-view.md) of your uncommitted changes.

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
| `v` | Selects lines, for `s`, `u` and `r` to act on |

`?` in the diff lists them with the other keys. `n` and `N` go to the next or previous hunk, and on
into the next file of the list you came from. Lockfiles and files that cannot be shown are skipped,
and past the last file they go around to the first.

The diff marks what is staged. The row at the bottom says `staged` or `partly staged` for the
current hunk. On the line between the two sides, `┃` marks a staged hunk and `╏` the staged lines of
a partly staged one, and staged lines have a quieter background.

## Staging some lines

Press `v` to select lines, move to choose them, and press `s`, `u` or `r`. The selection starts at
the first changed line of the current hunk, or of the part of it that is on the screen.

| Keys | What it does |
| --- | --- |
| `j`, `k`, `down`, `up` | Moves the end of the selection by a line, or by a count of lines |
| `C-d`, `C-u`, `C-f`, `C-b`, `pagedown`, `pageup` | Moves it by half a page or a page |
| `gg`, `ge`, `G`, `home`, `end` | Moves it to the top or bottom |
| `n`, `N`, `]c`, `[c` | Moves it to the next or previous hunk |
| `o` | Swaps the ends, to move the other one |
| `s`, `u`, `r` | Stages, unstages or reverts the selected lines |
| `y` | Yanks their `file:lines` |
| `v`, `esc` | Drops the selection |

A selection can cross hunks, and the unchanged lines in it do not matter. During a
[search](diff-view.md#searching), `n` and `N` move its end to matches. The row at the bottom counts
the added and removed lines in it, such as `selected +2 -1`. `S`, `U` and `R` still act on the whole
file.

The lines act as the patch that you would edit for `git add -p`:

| Action | A selected added line | A selected removed line | A line that is not selected |
| --- | --- | --- | --- |
| `s` | Is added to the index | Is removed from the index | Stays as it is |
| `u` | Is removed from the index | Is put back into the index | Stays as it is |
| `r` | Is removed from the file, unless it is staged | Is put back into the file, unless its removal is staged | Stays as it is |

A changed line that is side by side with its old version is one row, and selecting the row takes
both. In the [stacked layout](diff-view.md#the-stacked-layout), the old line and the new one are
selected each alone.

The selection is dropped after an action that changes something, when a side of the diff changes,
and when the layout changes. After an action that has nothing to do, it stays.

## Staging and unstaging

Staging changes the index and no text, so it is not part of undo: `u` in the diff undoes `s`. The
hunk is applied to the version in the index, so it cannot fail because the surrounding lines differ.
A partly staged hunk is one whose change is only partly in the index; `s` stages the rest.

Staging converts the text as git would, for example line endings (`core.autocrlf`). Vortex never
runs a hook of the repository's `core.fsmonitor`, and in a workspace that you have not
[trusted](../workspace-trust.md), it runs no program that the repository configures.

## New, deleted and moved files

- Lines of an untracked file can be staged as they are; `git add -N` is not needed. Unstaging all of
  a new file's lines leaves it untracked.
- Staging some lines of a deleted file keeps the others in the index. Staging all of them stages the
  deletion.
- For a file that was moved without `git mv`, staging lines stages them under the new path and
  removes the old path from the index.

## Line endings, encodings and modes

- When HEAD, the index and the file each have line endings of one kind and these differ, staging,
  unstaging or reverting lines or a hunk keeps the endings of the text that it writes. When nothing
  but the endings changed, `s`, `u` and `r` say so: use `S`, `U` or `R`. Mixed endings are part of
  the changed lines.
- A last line without a line ending gets one when another line follows it.
- A file in another encoding than UTF-8, or with a byte order mark, keeps it. If the encoding cannot
  store the lines, the action is refused.
- Staging lines or a hunk keeps the mode that the index has for the file. `S` stages the mode of the
  file on disk too, unless `core.fileMode` is off.

## Reverting

Reverting is an edit: Vortex changes the file's buffer, opening it if needed, and writes the file.
`u` in that buffer undoes it. Each revert, of some lines, a hunk or a whole file, is one undo step.

A revert goes back to the index, as `git restore` does, so what you have staged is kept. A hunk that
is wholly staged has nothing to revert, and the message says `The hunk is staged: unstage it first`.

An untracked file has no version to go back to. Reverting selected lines of it removes them from the
file, without a question. Reverting a hunk or the file deletes it, after a question:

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
| `The lines are staged: unstage them first` | A revert of lines that are staged |
| `The hunk is already staged`, `Nothing of the hunk is staged` | There is nothing to do |
| `The lines are already staged`, `The lines aren't staged`, `No changed line is selected` | The same, for selected lines |
| `Only uncommitted changes can be staged by lines` | `v` in a diff of commits |

In a file with an unresolved merge [conflict](conflicts.md), `s`, `u` and `U` are refused, with
or without a selection, because git takes a file with a version in the index as resolved. Resolve
the conflict, then stage the whole file with `S`: that marks it as resolved. `S` is refused while a
line of the file starts with `<<<<<<<`, `|||||||` or `>>>>>>>`. `r` and `R` go back to the version of
your branch. They are refused, with or without a selection, when your branch has none, because it
deleted the file or only the other branch added it: stage the file to keep it, or delete it and
stage that.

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
exercises, can revert its hunks and selected lines, without a write. It cannot stage.

## Limitations

- [Watch mode](../watch-mode.md#accepting-a-change)'s `a` accepts whole hunks, not selected lines.
- The diff is HEAD against the working tree, so a change that is staged and then undone on disk has
  no hunk. `U` unstages it.
- Reverting a renamed file reverts its new path only.
- Symbolic links and submodules cannot be staged.
