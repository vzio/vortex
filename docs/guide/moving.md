# Moving around

Motions move the cursor, and most of them select the text that they pass over. That selection is
what the next action works on: `w` then `d` deletes a word.

```text
w      select to the start of the next word
3w     do it three times
f(     select up to and including the next (
42gg   go to line 42
gw     label the words on the screen, then type a label to select one
```

In [select mode](selecting.md#select-mode), entered with `v`, a motion extends the selection instead
of starting a new one.

## Counts

Type a number before a key to repeat it: `5j` moves five lines down, `3w` three words on. The count
is shown at the right end of the bottom line while you type it. Where a count means something else,
such as a line number for `gg`, this page says so.

## Characters and lines

| Key | Command | What it does |
| --- | --- | --- |
| `h`, `left` | `move_char_left` | Left |
| `l`, `right` | `move_char_right` | Right |
| `j`, `down` | `move_visual_line_down` | Down one line of the screen |
| `k`, `up` | `move_visual_line_up` | Up one line of the screen |
| `gj` | `move_line_down` | Down one line of the file |
| `gk` | `move_line_up` | Up one line of the file |
| `home`, `gh` | `goto_line_start` | To the start of the line |
| `end`, `gl` | `goto_line_end` | To the last character of the line |
| `gs` | `goto_first_nonwhitespace` | To the first character of the line that is not blank |
| `g\|` | `goto_column` | To a column: `12g\|` is column 12, without a count the first |

A line of the screen and a line of the file differ only where [soft wrap](soft-wrap.md) is on.

## Words

| Key | Command | Selects |
| --- | --- | --- |
| `w` | `move_next_word_start` | To before the start of the next word, with the blanks between |
| `e` | `move_next_word_end` | To the end of the word |
| `b` | `move_prev_word_start` | Back to the start of the word |
| `W` | `move_next_long_word_start` | As `w`, for a WORD |
| `E` | `move_next_long_word_end` | As `e`, for a WORD |
| `B` | `move_prev_long_word_start` | As `b`, for a WORD |

A word is a run of letters, digits and underscores, or a run of other punctuation. A WORD is
everything up to whitespace, so `foo.bar()` is one WORD. Word motions cross line ends. With a count,
the selection is that of the last step.

Commands for the parts of a word such as `camelCase` or `snake_case` (`move_next_sub_word_start` and
its relatives) have no default key. [Bind them](key-bindings.md) to use them.

## Finding a character

| Key | Command | Selects |
| --- | --- | --- |
| `f` then a character | `find_next_char` | Forward, up to and including the character |
| `t` then a character | `find_till_char` | Forward, up to the character |
| `F` then a character | `find_prev_char` | Backward, up to and including the character |
| `T` then a character | `till_prev_char` | Backward, up to the character |
| `A-.` | `repeat_last_motion` | Repeats the last motion |

The search is not confined to the cursor's line. A count picks the occurrence: `3f,` selects up to
the third comma. `tab` finds a tab, and `ret` a line end. Where there is no such character, the
selection does not change.

`A-.` repeats more than `f` and `t`: it also repeats the jumps of `[` and `]` to changes,
paragraphs, the next or previous diagnostic and pieces of syntax, the [text
objects](text-objects.md), and the movements in the [syntax tree](syntax-tree.md).

## The goto menu

`g` opens a menu of places to go. It lists its keys on the screen.

| Key | Command | Goes to |
| --- | --- | --- |
| `gg` | `goto_file_start` | The start of the file, or with a count the line: `42gg` |
| `ge` | `goto_last_line` | The last line |
| `g\|` | `goto_column` | A column of the line |
| `gh`, `gl`, `gs` |  | The start, the end, the first character of the line |
| `gj`, `gk` |  | The line below or above in the file |
| `gw` | `goto_word` | A word on the screen, [by its label](#jumping-to-a-word) |
| `gt` | `goto_window_top` | The top of the window |
| `gc` | `goto_window_center` | The middle of the window |
| `gb` | `goto_window_bottom` | The bottom of the window |
| `gd`, `gD`, `gy`, `gr`, `gi` |  | Definition, declaration, type definition, references, implementation: see [Language servers](language-servers.md) |
| `gf` | `goto_file` | The files or URLs in the selections: see [Files and buffers](files.md) |
| `gm` | `goto_last_modified_file` | The buffer that you changed last, other than this one |
| `gn`, `gp` | `goto_next_buffer`, `goto_previous_buffer` | The next or previous buffer |
| `g.` | `goto_last_modification` | The place of the last change in this file |
| `ga`, `gA` |  | The history of places: see [History and bookmarks](history-and-bookmarks.md) |

With a count, `gt` and `gb` go that many lines in from the top or the bottom. The
[`scrolloff`](../reference/configuration.md#editor) margin applies to both.

`G` goes to the line given by the count (`42G`), and does nothing without one. So do `:42` and
`:goto 42`.

## Jumping to a word

`gw` puts a two-letter label on the words on the screen. Type a label to select its word. Labels go
to words of two or more letters, digits or underscores, the nearest to the cursor first; the word
that the cursor is in gets none. Any other key removes the labels.

The case of the label chooses what is selected:

| Label typed | Selects | Cursor |
| --- | --- | --- |
| `ab` | The word | At its end |
| `Ab` | The word | At its start |
| `aB` | The WORD around the word | At its end |
| `AB` | The WORD around the word | At its start |

The labels are drawn in lowercase. With the label on `bar` in `foo.bar`, `ab` selects `bar` and `aB`
selects `foo.bar`.

In select mode, `gw` extends the primary selection to the place that the cursor would take in the
word or WORD.

The letters of the labels are set by [`jump-label-alphabet`](../reference/configuration.md#editor).
If the alphabet contains uppercase letters, a label is taken exactly as typed, and the choices of
case are not available.

## Moving by brackets

`[` goes back and `]` goes forward. Each opens a menu. The keys are the same after both.

| After `[` or `]` | Goes to | Page |
| --- | --- | --- |
| `p` | Paragraph | |
| `d`, `D` | Diagnostic; `D` is the first (`[D`) or last (`]D`) | [Language servers](language-servers.md) |
| `g`, `G` | Change against git; `G` is the first or last | [Git](git/README.md) |
| `f` | Function | [Text objects](text-objects.md#moving-between-objects) |
| `t` | Type definition | |
| `a` | Argument or parameter | |
| `c` | Comment | |
| `e` | Entry of a list, map or other data structure | |
| `T` | Test | |
| `x` | (X)HTML element | |
| `$` | Prompt in a terminal | [Terminals](terminals.md) |
| `space` | Nothing: adds an empty line above or below | [Editing text](editing.md#new-lines) |

The motion selects what it moves to. A count goes that many further, except for diagnostics, which
move one at a time. `%` and the other commands that select are described in
[Selecting](selecting.md), and `mm`, which goes to the matching bracket, in [Text objects and
surround](text-objects.md#matching-brackets).

## Going back

`g.` returns to the last change, and jumps such as `gg`, `ge`, searches and definitions are recorded
so that you can return to where you were. See [History and bookmarks](history-and-bookmarks.md).

## Scrolling

| Key | Command | What it does |
| --- | --- | --- |
| `C-f`, `pagedown` | `page_down` | Scrolls a window's height down |
| `C-b`, `pageup` | `page_up` | Scrolls a window's height up |
| `C-d` | `page_cursor_half_down` | Moves the view and the cursors half a window down |
| `C-u` | `page_cursor_half_up` | Moves the view and the cursors half a window up |

`C-f` and `C-b` move the view. The cursor stays where it is until it would leave the window, and is
then carried along.

These keys glide: the text rolls to its new place in about 150 ms, slowing at the end, so that you
see where it went. The key itself does all its work at once, and the next key does not wait: the
cursor, the selection and the position are the new ones from the start. A held key scrolls on
without a pause, and the text on the screen is never more than a window behind. A click during a
glide goes to the text that you see under it.

`gg`, `ge`, searches and other jumps go there at once, as do the mouse wheel and single lines. The
rendered [Markdown page](markdown/render-mode.md) and the [diff view](git/diff-view.md) glide too.
By default nothing glides under SSH and on the Linux console. `scroll` in
[`[editor.animations]`](../reference/configuration.md#editoranimations) turns gliding on or off
everywhere.

### The view menu

`z` opens the view menu for one key. `Z` opens it and keeps it open until `esc`, so that you can
scroll several times. Neither changes the text.

| After `z` or `Z` | Command | What it does |
| --- | --- | --- |
| `z`, `c` | `align_view_center` | Puts the cursor's line in the middle of the window |
| `t` | `align_view_top` | Puts it at the top |
| `b` | `align_view_bottom` | Puts it at the bottom |
| `m` | `align_view_middle` | Centres the cursor horizontally |
| `j`, `down` | `scroll_down` | Scrolls down a line |
| `k`, `up` | `scroll_up` | Scrolls up a line |
| `C-f`, `pagedown` | `page_down` | Scrolls a window down |
| `C-b`, `pageup` | `page_up` | Scrolls a window up |
| `C-d`, `space` | `page_cursor_half_down` | Half a window down, with the cursors |
| `C-u`, `backspace` | `page_cursor_half_up` | Half a window up, with the cursors |
| `/`, `?`, `n`, `N` |  | [Searches](search.md) |

`zm` does nothing on a line that is wrapped.

The mouse wheel scrolls too. See [The interface](interface.md#the-mouse) for the rest.

## Settings

In [`[editor]`](../reference/configuration.md#editor):

- `scrolloff` is the number of lines kept between the cursor and the edge of the window.
- `scroll-lines` is how far one step of the mouse wheel scrolls.
- `scroll` in [`[editor.animations]`](../reference/configuration.md#editoranimations) says whether
  scrolls glide.
- `jump-label-alphabet` is the letters that `gw` uses, the first ones first.

## Limitations

- In select mode, `G` with a count moves to the line and drops the selection. Use `42gg`, which
  extends it.
