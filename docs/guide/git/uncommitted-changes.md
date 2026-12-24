# Uncommitted changes

The list of uncommitted changes shows everything that differs from the last commit, one row per
hunk: staged or not, saved or not, whoever made the change. Use it to review your work before you
commit it.

Press `space l` to open the [commit log](commit-log.md), then `ret` on its first row,
`Uncommitted changes`:

```text
── src/lib.rs  1 hunk  +1 -1 ──────────────────────────────
 M    -+   src/lib.rs:2
── src/main.rs  3 hunks  +3 -2  1 staged  1 unsaved ───────
S     -+   src/main.rs:12
  •   +    src/main.rs:20
 M    -+   src/main.rs:41
── src/new_idea.rs (untracked)  1 hunk  +2 ────────────────
 M    ++   src/new_idea.rs:1-2
── Cargo.lock  +2 -1 ──────────────────────────────────────
```

The first row of the commit log counts the changed files and the buffers with unsaved edits, such as
`Uncommitted changes (3 files, 1 unsaved)`.

## Keys

The list is a [picker](../pickers.md) with the keys of the other [lists of
changes](commit-log.md#lists-of-changes). Press `?` in it to see them.

| Keys | What it does |
| --- | --- |
| `j`, `k` | Moves to the next or previous row |
| `w`, `b` | Jumps to the next or previous file |
| `s` | Filters the rows by location; `%marks S` filters by the marks |
| `ret`, `C-g` | Opens the diff of the file at the hunk |
| `C-s`, `C-v` | Opens the file in a split at the change, and closes the list and the log |
| `>`, `<` | Opens the file as it is, or its version in HEAD ([Past versions](past-versions.md)) |
| `C-y` | Yanks `file:lines` of the row to the clipboard |
| `esc`, `q` | Closes the list; `esc` clears a filter first |

## Reading the list

Each file has a divider row with its path, the number of hunks, the lines added and removed, and how
many of its hunks are staged or unsaved. Each hunk has its own row, with where it is.

The first column says where the change of a hunk is. A hunk can have any combination of the marks:
`SM•` is staged, changed again on disk since, and edited again in its buffer.

| Mark | The change is |
| --- | --- |
| `S` | In the index (staged) |
| `M` | In the file on disk and not in the index (unstaged) |
| `•` | In the buffer and not on disk (unsaved) |

The second column says what the hunk does.

| Sign | The hunk |
| --- | --- |
| `+` | Adds lines |
| `-` | Removes lines |
| `-+` | Changes lines |
| `++` | Is in a new file |
| `--` | Is in a deleted file |

A divider names what is special about its file: `(untracked)`, `(new)`, `(deleted)`, `(conflict)`,
`(binary)`, `(empty)` or `(no lines changed)`. A renamed file reads `old.rs → new.rs`. A file
without hunk rows, such as a binary file or a change that is staged and then undone on disk, is a
divider alone, and you can put the cursor on it. The cursor does not stop on the divider of a file
that has hunk rows.

Files are sorted by path, with lockfiles last. The preview shows the hunk with a few lines of
context. The prompt row has the totals:

```text
Uncommitted changes: 6 changes in 4 files, +8 -4, 1 unsaved
```

A file without hunk rows counts as one change.

The list opens at once and is filled file by file as the changes are read, and the cursor stays on
its row. Until all are read, the prompt row says `Reading the uncommitted changes`, followed by the
totals of the files that are there:

```text
Reading the uncommitted changes: 2 changes in 1 file, +3 -2
```

## Which changes are listed

The hunks are those of the [diff view](diff-view.md): from HEAD to the buffer of the file when it is
open, including unsaved edits, and otherwise to the file on disk. Line numbers are those of the
buffer when the file is open. Untracked files are listed. Files that git ignores are not, unless you
have unsaved edits to one in a buffer.

A buffer with unsaved edits whose file has no other change, is ignored or is not on disk yet lists
its unsaved edits against the file on disk. A buffer that has no file is not listed.

## Lockfiles

A lockfile is never hidden, but it is collapsed: a divider alone, after the other files, with the
lines it adds and removes. A binary lockfile shows `(binary)` instead. `ret` opens its diff as for
any file.

Lockfiles are recognised by their file name. To set your own list:

```toml
[editor.changes]
lockfiles = ["Cargo.lock", "package-lock.json", "yarn.lock"]
```

The list replaces the default one, which is in the [configuration
reference](../../reference/configuration.md#editorchanges).

## Opening a change

`ret` opens the [diff](diff-view.md) of the file at the hunk, where you can [stage, unstage and
revert it](staging.md). On a divider without hunk rows, it opens the diff of the file. `n` and `N`
in the diff go through the hunks of every file of the list, and the list moves with them. `q` brings
you back to the list.

A change that is only in the buffer (marked `•` alone) has nothing to stage: `ret` opens the buffer
at its first line instead, and closes the list and the log.

## Live updating

While the commit log, or anything opened from it, is open, Vortex watches the working tree and the
screen follows changes made elsewhere, for example by another program or by `git add` in a shell:

| What | How it follows |
| --- | --- |
| The count in the first row of the log | Updates |
| This list and its totals | Update, also as you edit buffers |
| The diff of an uncommitted file | Keeps the line at the top and the horizontal scroll. A diff with nothing left stays open and says `no changes` |
| The log | Updates when HEAD moves (a commit, checkout or reset) and keeps the cursor on its commit |
| Open buffers of changed files | Follow the rules for [files that change on disk](../files.md) |

The cursor of the list stays on the same hunk, or on the first change of the same file, or at the
same position when the file is gone.

Changes apply 200 milliseconds after the last one, and at most a second after the first when they do
not stop. The watch covers the files that git does not ignore, and HEAD, the index and the HEAD log
in the git directory. It stops when the last of these views closes.

## The changed files picker

`space g` lists every file that differs from HEAD, staged or not, as `git status` does, without
going through the log. `ret` opens the file and `C-g` opens its [diff](diff-view.md).

| Change | The file |
| --- | --- |
| `+ untracked` | Is new and not staged |
| `+ added` | Is new and staged |
| `~ modified` | Is changed |
| `- deleted` | Is deleted |
| `> renamed` | Is renamed, shown as `old -> new` |
| `x conflict` | Has a merge [conflict](conflicts.md) |

A file that is staged and changed again is listed once. A file that was added and then deleted from
disk is not listed, since it matches HEAD again.

## Settings

[`[editor.changes]`](../../reference/configuration.md#editorchanges) has `lockfiles`, the names of
the files to collapse.

## Limitations

- A row is one hunk, but a hunk is staged as a whole, from its [diff](staging.md).
- Only the views of the commit log update live. The changed files picker (`space g`) and `space =`
  opened from a buffer do not.
- A change inside a submodule or another repository within the working tree is not seen live. A
  submodule as a whole can show as changed, at the next refresh that another change causes or when
  you open the log again.
- Symbolic links to directories are not followed.
- On Linux, a directory that you stop ignoring in `.gitignore` is not watched until it is created
  again, and neither is a nested repository whose `.git` you remove until you reopen the log.
