# Conflicts

The conflict blocks that git writes into a file that it could not merge are diagnostics in Vortex,
with a severity of their own. You find and go through them as you do errors.

After a merge that stopped on a conflict, open the file:

```text
    1  fn main() {
◆   2 ▍<<<<<<< HEAD  Conflict: HEAD vs feature-x
    3      let a = 100;
    4 ▍=======
    5 ▍    let a = 10;
    6 ▍>>>>>>> feature-x
    7  }
```

Press `]d` to select the next block, edit it into what you want, and remove the markers. The
diagnostic goes as soon as the block is gone. Then save the file and `git add` it, or
[stage](staging.md) the whole file with `S`.

## Keys

| Key | What it does |
| --- | --- |
| `]d`, `[d` | Goes to the next or previous diagnostic, conflicts included, and selects the block |
| `]D`, `[D` | Goes to the last or first diagnostic |
| `space d` | Lists the diagnostics of the file, conflicts first |
| `space D` | Lists the diagnostics of the workspace, conflicts first |

There are no commands that take one side of a block. You resolve a block by editing it. The
[practice](../practice.md) exercises on multiple cursors include one on resolving conflicts.

## Which files are checked

Only the files that git reports as unmerged, which `git status` lists under "Unmerged paths". Text
with marker-like lines in other files is not flagged, and a file is no longer flagged once you
`git add` it.

Each complete block is one diagnostic, from its `<<<<<<<` line to its `>>>>>>>` line. The markers
must be at the start of a line and at least 7 characters long, longer when the repository sets the
`conflict-marker-size` attribute. The blocks of `merge.conflictStyle` `diff3` and `zdiff3`, with a
`|||||||` part, work the same.

The message carries the labels of the markers: `Conflict: HEAD vs feature-x` in a merge, or the
commit being applied in a rebase or cherry-pick. A marker without a label reads `ours` or `theirs`.

## Where they show

- The gutter shows `◆` on the first line of a block.
- `space d` and `space D` list conflicts first, with severity `CONFLICT` and source `git`. `space D`
  also lists the conflicts of unmerged files that are not open; `ret` opens the file with the block
  selected.
- The message shows inline, like other diagnostics. Conflicts pass every minimum severity set for
  inline diagnostics.
- The `diagnostics` and `workspace-diagnostics` statusline elements count conflicts (`◆ 1`); their
  default severity lists include them. The workspace count includes unmerged files that are not
  open.

## Live updating

The blocks of a file are found again on every edit, so deleting the markers of a block removes its
diagnostic at once, and `u` brings it back.

Which files are unmerged is read from git's index:

- when a file is opened, and when you switch buffers;
- when the terminal regains focus, or you return from a [terminal](../terminals.md) in Vortex;
- on every change of the repository while the [commit log](commit-log.md) or a diff from it is open,
  or while a [watch](../watch-mode.md) session runs, so a merge or rebase that starts or ends shows
  at once;
- when `space D` opens.

Vortex looks in the repository of the working directory and in those of the open files.

## Colours

Conflicts have their own [theme scopes](../../reference/themes.md#scopes): `conflict`,
`diagnostic.conflict` and `conflict.diagnostic.inline`. A theme that does not set them draws
conflicts like errors, with their own gutter symbol. The default theme underlines the text of a
block twice.

## Limitations

- Only complete blocks are reported. A block that is missing its `=======` or `>>>>>>>` line has no
  diagnostic.
- A conflict without markers, such as one in a binary file or a file changed on one side and deleted
  on the other, has no diagnostic. It shows as `x conflict` in the changed files picker.
- While Vortex is focused and idle, with neither the commit log open nor a watch session running, a
  merge started in another program shows only after you switch buffers or refocus the terminal.
- A repository inside the working directory, such as a submodule, is only checked for the files that
  are open in it.
- The hunks of a conflicted file cannot be staged one by one, only the whole file, once no conflict
  markers are left ([Staging hunks and lines](staging.md#when-an-action-is-refused)).
