# History and bookmarks

History records the places you jumped away from, so that you can go back. Bookmarks are lines that
you mark yourself, to return to again and again.

For example, search for a word with `/`, then press `ga` to return to where you were, and `ga` again
to go back to the match. Press `C-s` on a line to bookmark it, and `tab` to go round your bookmarks.

## Keys and commands

| Key | Command | What it does |
| --- | --- | --- |
| `ga` | `history_toggle` | Goes to the last place, and back |
| `C-o` | `history_back` | Goes one place back |
| | `history_forward` | Goes one place forward, after `C-o` |
| `gA` | `history_picker` | Lists the places |
| `C-s` | `toggle_bookmark` | Sets or removes a bookmark on the cursor's line |
| `tab` | `next_bookmark` | Goes to the next bookmark |
| `S-tab` | `prev_bookmark` | Goes to the previous bookmark |
| `space j` | `bookmark_picker` | Lists the bookmarks |

`history_forward` has no default key: run it from the [command
palette](pickers.md#the-command-palette) or [bind it](key-bindings.md). The unbound command
`goto_last_accessed_file` switches to the buffer that the window showed before. `g.` goes to the
last change.

## History

A place is a line in a buffer, or a screen that covered a window, such as a diff. Each window has
its own history of 30 places; the oldest are dropped. A new split starts with a copy. Closing a
buffer drops its places.

### Going back

`ga` works like switching between two applications. It goes to the newest place and records where
you were in its stead, so the two most recent places swap, and `ga` again comes back. A count goes
deeper: `3ga` goes to the third most recent place, and the place left becomes the newest. With
places 20, 10 and 4, newest first, and the cursor on line 30, `2ga` goes to 10 and the list becomes
30, 20, 4. A count past the oldest goes to the oldest.

`C-o` walks further back. Each press goes one place back, and a count goes further (`2C-o`). The
walk remembers where it started, so that `history_forward` can walk back to it. The newest place,
where the walk began, ends the walk.

Any other history operation ends a walk, and puts the places back in the order of `ga`, the most
recently left first. So after `C-o`, `ga` returns to the place that the last `C-o` came from, which
corrects an overshoot, and a new jump during a walk drops nothing.

With no place to go to, `ga` and `C-o` say `No jumps to go back to`, and `history_forward` outside a
walk says `No jumps to go forward to`.

### The history picker

`gA` lists the places of the current window. The first row, marked `●`, is where you are; then come
the places, newest first. A screen is listed by name, such as `README.md, rendered`.

```text
│                                                 2/2 ││ fn main() {
│─────────────────────────────────────────────────────││     println!("hello");
│   ● src/lib.rs:2  a + b                             ││ }
│ >   src/main.rs:2 println!("hello");                ││
```

The picker opens in [normal mode](pickers.md#normal-mode-in-pickers): `j` and `k` move, `s` filters,
`?` lists the keys. `ret` goes to the place, `C-y` yanks it as `file:line`, and `esc` closes the
picker. Going to a place from the list works like `ga` with a count. `ret` on the first row does
nothing. With no places, `gA` says `No jumps yet`.

### What records a place

Only a jump records the place you leave:

- going to a definition, declaration, type, references or implementation, and every location a
  language server gives, including symbol and diagnostic pickers;
- `gf`;
- a search: `/` and `?` once confirmed, `n` and `N`;
- `gg`, `ge` and a line by number (`12G`, `:12`);
- `g.`, `[d`, `]d`, `[D`, `]D`, `[g` and `]g`;
- the result chosen in any picker, and the file tree; not the command palette, whose commands record
  their own jumps;
- switching to another buffer by any means, such as `gn`, `gp`, `gm`, `:open`, `:buffer` or `:new`;
- leaving a screen that covered a window: the diff view, the rendered Markdown page, the hex view,
  Codex;
- going to a bookmark.

Motions through the text around the cursor record nothing: `h` `j` `k` `l`, `w` `b` `e`, `f` `t`,
`{` `}`, `%`, `gh` `gl` `gs`, `gt` `gc` `gb`, `g|`, the syntax tree motions such as `]f` and `A-o`,
and the labels of `gw`. Nor do scrolling, a mouse click in the same buffer, selection commands such
as `s` or `K`, edits, terminals, history's own steps, debugger stops, [watch mode](watch-mode.md)
and moving between windows. `*` only sets the search, so the `n` after it records.

A jump that lands on the line it left records nothing. A place on the same buffer and line as the
last one replaces it.

### Screens as places

A diff or a page shown over a window is a place in that window. Closing it, with `esc` or `ga`, puts
it in the history as it was; a diff is read again in case the file changed. `ga` then shows it
again, and `ga` once more closes it.

A screen reached by another route, such as a page opened by following a link from a page, or a
screen that `ga` brought back from another buffer, swaps with the place it came from instead. `ga`
from a file that you opened from a diff with `ret` returns to the diff. A screen in a window of its
own, such as a terminal or the debug panel, has no history, and `ga` says so. Pickers and the
[dashboard](dashboard.md) are not places.

The [hex view](hex-view.md) takes `ga` and `gA` as the editor does.

## Bookmarks

A bookmark is a line. They form a list across files, in the order you set them.

| Key | What it does |
| --- | --- |
| `C-s` | Sets a bookmark on the line, or removes it; with several cursors, on each line. Works in normal and select mode; in insert mode it adds an undo checkpoint |
| `tab` (`C-i`) | The next bookmark, in the order they were set; after the last, the first |
| `S-tab` | The previous bookmark; before the first, the last |
| `space j` | The bookmark picker |

`tab` and `S-tab` continue from the bookmark on the cursor's line, or else from the last one you
went to or set, even if it has since been removed. Going to a bookmark puts the cursor on the first
non-blank character of the line, and records a place in history, so `ga` returns. On a Markdown page
the page goes to the line.

A terminal sends the same code for `tab` and `C-i`, unless it uses the Kitty keyboard protocol, so
both keys are bound to the same command.

### Numbers in the gutter

A bookmarked line shows its number in the column of diagnostics:

```text
    1  pub fn add(a: i32, b: i32) -> i32 {
3   2      a + b
    3  }
```

The numbers are the order in which bookmarks were set, so removing one closes the gap. From the
tenth, the mark is `◆`. On a line with a diagnostic, the number takes the diagnostic's colour. In
[debug mode](debugging/debug-mode.md) the column shows breakpoints, and bookmarks are hidden.

### The bookmark picker

```text
│ > 1 src/main.rs:1 fn main() {
│   2 src/main.rs:2 println!("hello");
│   3 src/lib.rs:2  a + b
```

It opens in normal mode. `ret` goes to a bookmark, `C-s` and `C-v` open it in a split, `C-x` removes
it, `C-y` yanks its `file:line`, `s` filters and `?` lists the keys.

### How bookmarks move

A bookmark stays on its line when lines are added or removed above it, and moves with its line in
[move mode](editing.md#moving-lines). It goes away when its line is deleted. Undoing the deletion
brings the bookmark back with the line, and redoing it removes both again. A line opened above it with `O` leaves it on its own line. Of two bookmarks joined into
one line, the older stays. A file reloaded from disk applies the change to its bookmarks too.

Closing a file keeps its bookmarks, by path and line, and opening it again restores them. `tab`
opens the file for you. A scratch buffer loses its bookmarks when it closes.

Every window shows the same bookmarks. They are kept in memory only, and are gone when you quit.

## In watch mode

In [watch mode](watch-mode.md), `ga`, `gA`, `C-o`, `tab`, `S-tab` and `space j` do nothing until you
leave the mode with `esc`, and `C-s` changes nothing.

## Settings

There are no settings. The bookmark number uses the theme scope `ui.gutter.bookmark`; see
[Themes](../reference/themes.md#scopes).

## Limitations

- A bookmark set after a line was moved, on one of the lines that it passed, goes away when the move
  is undone.
- A hex view is remembered as a whole, not by offset: `ga` returns to it where its cursor is.
