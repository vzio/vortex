# Diff view

The diff view shows two versions of a file side by side. Use it to read what you changed before you
commit, or what a commit changed.

Press `space =` in a changed file:

```text
 HEAD: src/main.rs                               Buffer: src/main.rs
1   use std::env;                              │1   use std::env;
2                                              │2
3   fn main() {                                │3   fn main() {
4 -     // Read the arguments.                 │╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱
5       let args: Vec<String> = env::args().col│4       let args: Vec<String> = env::args().coll
6 -     let name = args.get(1).map_or("world", │5 +     let name = args
╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱│6 +         .get(1)
╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱╱│7 +         .map_or("world", String::as_str);
7       println!("Hello, {name}. Welcome!");   │8       println!("Hello, {name}. Welcome!");
8   }                                          │9   }
 DIFF  hunk 1/2
```

The old version is on the left and the new one on the right. Press `n` to go to the next change and
`q` to close.

## Opening a diff

| From | Keys | What is compared |
| --- | --- | --- |
| A file | `space =` | HEAD and the file, in the current window |
| A file | `C-w =` or `space w =` | The same, in a vertical split beside the file |
| The changed files picker (`space g`) | `C-g` | HEAD and the selected file; `ret` opens the file instead |
| [Uncommitted changes](uncommitted-changes.md) | `ret`, `C-g` | HEAD and the file, at the chosen change |
| [A commit's list of changes](commit-log.md#lists-of-changes) | `ret`, `C-g` | The commit's parent and the commit |
| [Line or file history](line-and-file-history.md) | `ret` | The commit's parent and the commit, at the lines |

In the command palette and in key bindings, the first two are `git_diff_view` and
`git_diff_view_vsplit`.

The view is read-only. The right side of a diff of your own changes is the buffer when the file is
open, including unsaved edits; its title then ends in `[modified]`. Otherwise it is the file on
disk.

A new file, untracked or staged, has only a right side, and a deleted file only a left side. A
renamed file is compared with its old path. A file without changes opens no diff, and the message
area says so.

Changed lines are aligned, with `╱` where one side has no line. Both sides are highlighted as their
language, and within a changed line, the words that changed are marked.

The diff covers the window that holds documents: the file's own window, or the one behind the list
you opened it from. The list waits, and comes back when the diff closes.

## Keys

Press `?` in a diff to list them.

| Keys | What it does |
| --- | --- |
| `n`, `N`, `]c`, `[c` | Next or previous hunk; past the end, the next or previous file or around |
| `s`, `u`, `r` | Stages, unstages or reverts the hunk ([Staging hunks](staging.md)) |
| `S`, `U`, `R` | The same for the whole file |
| `ret` | Closes the diff and opens the file at the current hunk |
| `<`, `>` | Opens the file [as it was](past-versions.md) before or after the change |
| `y` | Yanks the hunk's `file:lines` to the clipboard |
| `j`, `k`, `down`, `up`, mouse wheel | Scrolls |
| `C-d`, `C-u` | Scrolls half a page |
| `C-f`, `C-b`, `pagedown`, `pageup` | Scrolls a page |
| `gg`, `ge`, `G`, `home`, `end` | Goes to the top or bottom |
| `h`, `l`, `0` | Scrolls sideways, back to the start of the line |
| `gh`, `gl` | Scrolls to the start, or to the end of the longest line |
| `w` | Wraps long lines, or scrolls them sideways again |
| `t` | Switches between side by side and stacked |
| `q`, `esc`, `C-c` | Closes the diff |
| `ga` | Closes the diff and goes back to what the window showed before |

`C-w`, `space` and `:` work as they do in a buffer.

Past the last hunk, `n` goes to the first hunk of the next file when the diff was opened from the
uncommitted changes or from the list of a commit or range. Lockfiles are skipped. Otherwise it goes
around to the first hunk of the same file. `N` does the same backwards.

`y` yanks the lines of the new side, or those of the old side for a hunk that only removes lines.

`ret` and `ga` also close the lists that the diff was opened from. `q` and `esc` bring them back. A
diff that you close stays in the [history](../history-and-bookmarks.md) of its window, with its
scroll position and hunk: `ga` shows it again, and reads both sides anew.

`ret` from a diff of a commit opens the file as it is now: at the path it has been renamed to since,
and at the line where the hunk's line is now. If the file no longer exists, the message area says so
and the diff stays.

## The status row

The row at the bottom of the diff shows the current hunk (`hunk 2/5`), whether it is `staged` or
`partly staged`, the file's number in a list of files (`file 1/3`), and `stacked` in the stacked
layout. The line numbers of the current hunk are bold. In a diff of your own changes, the line
between the two sides is drawn `┃` beside a staged hunk and `╏` beside a partly staged one.

## The stacked layout

In a window narrower than 120 columns, the two sides are stacked in one column: the old lines of a
hunk above the new ones, each with its own line number, and the two titles joined in the header.

```text
 HEAD: src/main.rs → Buffer: src/main.rs
 1   use std::env;
 2
 3   fn main() {
 4 -     // Read the arguments.
 4       let args: Vec<String> = env::args().collect();
 6 -     let name = args.get(1).map_or("world", String::as_str);
 5 +     let name = args
 6 +         .get(1)
 7 +         .map_or("world", String::as_str);
 8       println!("Hello, {name}. Welcome!");
 9   }
 DIFF  hunk 1/2 · stacked
```

The layout follows the width as you resize the terminal or a split. `t` forces the other layout, and
that diff keeps it however you resize. All other keys work the same in both.

The width is a [setting](#settings); `0` never stacks by itself.

## Long lines

Long lines wrap when soft wrap is on for the file: the setting of its buffer when it is open,
otherwise that of its language or of `[editor.soft-wrap]` ([Soft wrap](../soft-wrap.md)). A
continuation line has no line number, and scrolling moves one screen line at a time. `w` switches
for this diff.

## A buffer without a file

A buffer that has no file but has something to compare with, such as some [practice](../practice.md)
exercises, shows its starting text on the left and the buffer on the right. It can revert hunks, not
stage them.

## Settings

[`[editor.diff]`](../../reference/configuration.md#editordiff) has `stack-below`, the width in
columns below which the sides are stacked.

```toml
[editor.diff]
stack-below = 100
```

The colours are [theme scopes](../../reference/themes.md#scopes).

## Limitations

- Binary files, and files that are not UTF-8, cannot be shown.
- Wrapped lines break at the last column, not between words, and have no wrap indicator.
- Changing the line endings of a file (between LF and CRLF) marks every line as changed.
- The tinted backgrounds need a theme with true colours. With other themes, only the changed words
  are marked, in reverse video.
- There is no search inside the diff, and part of a hunk cannot be staged.
