# Past versions

A past version is a file as it was just after or just before a commit, opened in a read-only buffer
with the commit's changes marked. Use it to read the whole file around a change.

In a [diff of a commit](commit-log.md), press `>` for the file after the commit or `<` for the file
before it:

```text
    3  fn main() {
    4      // Read the arguments.
    5      let args: Vec<String> = env::args().collect();
    6      let name = args.get(1).map_or("world", String::as_str);
    7 ┃    println!("Hello, {name}. Welcome!");
    8  }

 NOR   src/main.rs @ 8108bb3                                                    1 sel  7:1
```

`q` closes it and brings the diff back.

## Where `<` and `>` work

| From | `>` opens | `<` opens |
| --- | --- | --- |
| A [list of changes](commit-log.md#lists-of-changes) of a commit or range | The newest commit's version, at the hunk | The version before the oldest commit, at the hunk |
| The [uncommitted changes](uncommitted-changes.md), and their row in a history | The file itself, at the hunk | The version in HEAD |
| A [diff](diff-view.md) of a commit or range | The version after, at the current hunk | The version before, at the current hunk |
| A diff of your own changes | The file itself | The version in HEAD |
| [Line history](line-and-file-history.md) | The file in that commit, at the followed lines | Its parent's version, at the lines there |
| [File history](line-and-file-history.md#file-history) | The file at the commit's first hunk | The parent's version at that hunk |

A range spans from the first parent of its oldest commit to its newest commit. The version before a
merge is that of its first parent. A file that the commit renamed opens under its old path with `<`.

In a list of changes, `<` and `>` also work on a file's divider.

`>` on your own uncommitted changes opens the file itself, which is not a past version: it can be
edited, and the lists or the diff it was opened from close.

## The buffer

The buffer is named `PATH @ HASH`, such as `src/main.rs @ a1b2c3d`, with the hash of the version
shown: for `<`, that is the parent. Opening the same version again focuses the same buffer.

The lines that the commit added or changed, or for `<` those it then removed or changed, are marked
in the gutter with `┃`, and removed lines with `▔`. `]g` and `[g` go from one mark to the next.
`n` and `N` remain the search keys.

The buffer is highlighted as the language of its path. It is not a file: it has no language server,
[Codex](../codex/README.md), watch mode or editorconfig, and nothing is written to disk.

### Read-only

You can move, search, select and yank. `space :` yanks `src/main.rs:12-14 @ a1b2c3d`
([Registers](../registers.md)).

Insert mode is refused (`i`, `a`, `I`, `A`, `o`, `O`, `c`, and `.` when it would repeat one of
them), and a macro that is playing stops there. Editing commands such as `d`, `p`, `r` and
formatting are refused, and so is `:write`, with or without a path.

## Closing it

The list or diff you came from is set aside, not closed.

| What you do | What happens |
| --- | --- |
| `q` in normal mode, `:q`, `:q!` or `:bc` on the version while you look at it | It closes, and the list or diff returns as it was |
| Show another buffer in its window (`ga`, `:bn`, the buffer picker, `:open`), or close the window | The list or diff is discarded |
| Close it any other way (`:bco` from another buffer, `:bca`) | The list or diff is discarded |

A second window that shows the version keeps the list waiting, and so does a diff covering its
window. A list or diff never comes back over other work. After you switch away, the buffer stays in
the buffer list, and closing it later brings nothing back.

Because `q` closes a past version, it does not replay a macro there.

## When a version cannot be opened

The message area says why, and nothing opens:

- the file is not in that version: `<` on a file the commit created, `>` on one it deleted, or `<`
  on the first commit of the repository;
- the file is binary or not UTF-8;
- the file is larger than 16 MiB;
- git cannot be read.

## Limitations

- A past version is not saved with anything: once closed, it is gone.
- `n` and `N` do not go through the marked changes; use `]g` and `[g`.
