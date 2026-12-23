# Line and file history

Line history lists the commits that changed the cursor's line or the selected lines, like
`git log -L`. File history lists the commits that changed the whole file, like
`git log --follow`.

With the cursor on a line, press `space L`:

```text
                                   src/main.rs:8 · lines · 3 commits
── greeting (unpushed) ──────────────────────────────────────────────
 > 8108bb3 2026-12-01 Ana    Welcome the user
── greeting ─────────────────────────────────────────────────────────
   3aa4169 2026-11-12 Ana    Punctuate the greeting
── origin/main ──────────────────────────────────────────────────────
   0cc02b2 2026-09-14 Ana    Add the greeter (added)
```

A preview beside the list shows the hunk of the selected commit that changed the line:

```text
 src/main.rs:7 · +1 -1

       // Read the arguments.
       let args: Vec<String> = env::args().collect();
       let name = args.get(1).map_or("world", String::as_str);
 -     println!("Hello, {name}!");
 +     println!("Hello, {name}. Welcome!");
   }
```

`ret` opens the commit's [diff](diff-view.md).

## Opening

| Keys or command | What it opens |
| --- | --- |
| `space L`, `:line-history` | The history of the cursor's line, or of the selected lines |
| `space L` with every line selected (`%`) | The file history |
| `:file-history` | The file history, whatever is selected |
| `%` in either history | The other one |

With several selections, the lines of all of them are followed. The command for a key binding is
`line_history`.

No list opens, and the message area says why, for a buffer without a file, a file outside a git
repository, a file that git does not track, and a file that has no commit yet.

## The list

It works as the [commit log](commit-log.md) does: the same columns, sections and dividers, normal
and filter modes, and range selection. The rows are commits, newest first in each section.

- The commit that added the lines is marked `(added)`.
- The first row is **Uncommitted changes** when any followed line has changes that are not
  committed, staged or not, saved or not.
- When none of the lines is committed, the row above the list says
  `these lines aren't committed yet` and the uncommitted changes are the only row.

The row above the list says what is followed, such as `src/main.rs:12-14 · lines · 7 commits`, or
`src/main.rs:3,12-14` for several ranges, or `src/main.rs · file · 23 commits`.

The list opens at once and fills as commits are found, with the progress on that row
(`searching… 1,240 commits` is the number looked at). Closing the list stops the search.

## Keys

| Keys | What it does |
| --- | --- |
| `ret` | Opens the commit's diff of the file, at the hunk that changed the lines |
| `ret` on a range | Opens the change of the file over the range |
| `ret` on the uncommitted changes | Opens the diff of the buffer against HEAD, at the lines |
| `o` | Lists all the changes of the commit, the range or the uncommitted changes |
| `<`, `>` | Opens the file [as it was](past-versions.md) before or after |
| `%` | Switches between line history and file history |
| `C-y` | Yanks `file:lines`; in the file history, the path |
| `v`, `A-v`, `w`, `e`, `b`, `S-down`, `S-up`, `A-s` | [Selects a range](commit-log.md#selecting-a-range) |
| `s`, `j`, `k`, `esc`, `q` | As in the [commit log](commit-log.md#keys-and-commands) |
| `?` | Lists the keys |

`n` and `N` in a diff opened from here go through that commit's hunks of this file only. `q` and
`esc` close the diff and return to the list. `ret` in the diff closes the list and opens the file as
it is now.

The hunk that a diff opens at is the first that touches the lines, when there are several. For a
range, the lines are those of the newest commit of the range.

## Which commits the line history lists

The lines are taken from the buffer and mapped to HEAD through the same comparison that marks the
[gutter](README.md#the-gutter-and-moving-between-changes). A line that you edited is followed as the
line it replaced. Lines that exist only in the buffer have no history.

From HEAD, each commit's changes to the file map the lines back to its parent:

- A line that the commit does not touch keeps its place, shifted by what was added or removed above
  it.
- Lines that the commit rewrote, split or joined are followed into the lines they replaced.
- Lines that the commit added stop there: it is where they come from, and it is marked `(added)`
  when a whole range ends there.
- A commit is listed when it replaces or adds some of the lines, or removes lines between two of
  them. Removing the lines just above or below them does not count.
- Ranges that meet are merged.

The search ends when every line has reached the commit that added it.

**Renames** are followed: a file that is at least 50% similar to its earlier version is taken to be
the same file, under its old path. A commit whose rename did not change the lines is not listed.

**Merges** are treated as `git log -L` treats them. When the lines are the same in one of the
parents, the merge is not listed and only the first such parent is followed. When every parent
differs, the merge is listed and each parent is followed. A listed merge is previewed and compared
with its first parent.

## File history

The file history lists every commit that changed the file, whether or not the change is still there.
The line history of all the lines misses a line that was added and later removed.

- Renames are followed, and the commit that renamed the file is listed even when the text did not
  change.
- The commit that created the file is marked `(added)`.
- A file that was deleted and added again has its whole history: the deletion is listed, marked
  `(deleted)`, followed by the file's earlier life.
- A merge is listed only when its version of the file differs from every parent's. Apart from
  renames, the list is what `git log -- PATH` prints.
- The **Uncommitted changes** row appears when the file differs from HEAD anywhere.

`ret` opens the commit's diff at its first hunk, and the preview shows all the commit's hunks of the
file.

### Switching between the two

`%` keeps the query and puts the cursor on the same commit if the other list has it, else at the
top. A selected range stays when both of its ends are in the other list; otherwise it becomes the
commit under the cursor. If the other list is still being searched, the cursor moves to the commit
when it arrives, unless you pressed a key first.

Each list keeps its rows. The search of the list that is hidden pauses until you return to it.

## Settings

The lists have no settings of their own.
[`[editor.diff]`](../../reference/configuration.md#editordiff) controls the diff's layout, and the
colours are [theme scopes](../../reference/themes.md#scopes).

## Limitations

- The lines are those of the buffer when the list opens. Later edits do not change the list.
- A commit with an earlier date than one of its parents can be examined too early, and its lines are
  then not followed further.
- When two sides of a merge renamed the file differently, the lines are followed under the path of
  the side that reaches the common ancestor first.
- In a shallow clone, the oldest commit available is marked `(added)`.
- A listed merge is compared with its first parent, which may not show a change that came from
  another side.
- Resuming the list with `space '` after closing it shows what had been found. The search does not
  continue.
- `ret` in a diff opens the file at the path it had in that commit. If it has been renamed since,
  that path no longer exists.
