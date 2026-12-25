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
| [A line of a file](blame.md#opening-the-commit-of-a-line) | `space O` | The parent and the commit that last changed the line |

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
| `s`, `u`, `r` | Stages, unstages or reverts the hunk ([Staging hunks and lines](staging.md)) |
| `v` | [Selects lines](staging.md#staging-some-lines) to stage, unstage or revert; `o` then swaps the ends |
| `/` | [Searches](#searching) both sides |
| `m` | Shows the [commit's message](commit-log.md#a-commits-message), in a diff of a commit |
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
| `q`, `C-c` | Closes the diff |
| `esc` | Drops a selection, else ends a search, else closes the diff |
| `ga` | Closes the diff and goes back to what the window showed before |

A count before `j`, `k`, `down` or `up` scrolls that many lines. Before `n` or `N`, it goes that
many hunks, stopping at the last or first one of the file.

`C-w`, `space` and `:` work as they do in a buffer.

Past the last hunk, `n` goes to the first hunk of the next file when the diff was opened from the
uncommitted changes or from the list of a commit or range. Lockfiles are skipped. Otherwise it goes
around to the first hunk of the same file. `N` does the same backwards.

`y` yanks the lines of the new side, or those of the old side for a hunk that only removes lines.
With a selection, it yanks the place of the selected lines in the same way.

`ret` and `ga` also close the lists that the diff was opened from. `q` and `esc` bring them back. A
diff that you close stays in the [history](../history-and-bookmarks.md) of its window, with its
scroll position and hunk: `ga` shows it again, and reads both sides anew.

`ret` from a diff of a commit opens the file as it is now: at the path it has been renamed to since,
and at the line where the hunk's line is now. If the file no longer exists, the message area says so
and the diff stays.

## Searching

`/` asks for a regular expression and searches both sides. It goes to matches as you type; `esc` in
the prompt goes back to where you were, and `ret` on an empty prompt changes nothing. The search has
the history and the [settings](../../reference/configuration.md#editorsearch) of the search in a
buffer: `smart-case` and `wrap-around`. Text in unchanged lines, which both sides have, is one
match.

While a search is active:

| Keys | What it does |
| --- | --- |
| `n`, `N` | Goes to the next or previous match; with a count, that many matches on |
| `]c`, `[c` | Goes to the next or previous hunk |
| `esc` | Ends the search, and gives `n` and `N` back to the hunks |

In a diff opened from the uncommitted changes or from the list of a commit or range, `n` past the
last match goes on to the next file of the list that has one, and says so (`Search goes on in ...`).
Lockfiles are skipped, as they are for hunks. With `wrap-around`, the search goes around the ends of
the list, or of the diff where there is no other file to go to. Without a further match, the message
reads `No more matches`.

With a [selection](staging.md#staging-some-lines), `n` and `N` move its end from match to match, and
stay in the file.

## The status row

The row at the bottom of the diff shows the current hunk (`hunk 2/5`), whether it is `staged` or
`partly staged`, the number of selected lines (`selected +2 -1`), the position in a search
(`match 2/7`), the file's number in a list of files (`file 1/3`), and `stacked` in the stacked
layout. The line numbers of the current hunk are bold. In a diff of your own changes, the line
between the two sides is drawn `┃` beside a staged hunk and `╏` beside the staged lines of a partly
staged one.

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
otherwise that of its language or of `[editor.soft-wrap]` ([Soft wrap](../soft-wrap.md)). They break
between words and keep their indentation, as in a buffer, with the same `max-wrap`,
`max-indent-retain` and `wrap-indicator`. A continuation line has no line number, and scrolling
moves one screen line at a time. `w` switches for this diff.

## Line endings and encodings

Files in other encodings than UTF-8 are shown, as a buffer reads them.

When the line endings of a file change, a line under the titles says so:

```text
line endings changed: LF -> CRLF
```

`LF`, `CRLF` or `mixed` names each side. When each side has endings of one kind, they are not marked
as changes: the hunks are the other differences. A file in which nothing else changed has no hunks.
[Staging](staging.md#line-endings-encodings-and-modes) says what the actions do with the endings.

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

- Binary files cannot be shown.
- On a side of ten columns or fewer, wrapped lines break at any character.
- The tinted backgrounds need a theme with true colours. With other themes, only the changed words
  are marked, in reverse video.
