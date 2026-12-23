# Editing text

This page covers changing text: typing, deleting, copying, undoing, and working on whole lines. Most
actions apply to the [selections](selecting.md), each of them in turn.

```text
w d          delete a word
x y p        copy a line below itself
3> u         indent three levels, then undo
| sort ret   sort the selected lines with the shell
```

## Insert mode

| Key | Command | Starts typing |
| --- | --- | --- |
| `i` | `insert_mode` | Before the selection |
| `a` | `append_mode` | After the selection |
| `I` | `insert_at_line_start` | At the first non-blank character of the line |
| `A` | `insert_at_line_end` | At the end of the line |
| `o` | `open_below` | On a new line below |
| `O` | `open_above` | On a new line above |
| `c` | `change_selection` | In place of the selection, which is yanked |
| `A-c` | `change_selection_noyank` | In place of the selection, which is not yanked |

On an empty line, `I` and `A` indent it first. `3o` opens three lines, with a cursor on each. `esc`
returns to normal mode. If you leave a new line with nothing but its indentation, the indentation is
removed.

A line break counts as a space at the end of its line, so that `a` on a selection that ends with one
types at the end of that line, not on the next. See [Whitespace and line breaks](whitespace.md) for
the exact rules.

### Keys in insert mode

| Key | Command | What it does |
| --- | --- | --- |
| `esc` | `normal_mode` | Returns to normal mode |
| `ret`, `C-j` | `insert_newline` | New line |
| `tab` | `smart_tab` | [Tab, or past the end of the syntax node](#the-tab-key) |
| `S-tab` | `insert_tab` | Tab |
| `backspace`, `C-h`, `S-backspace` | `delete_char_backward` | Deletes before the cursor |
| `del`, `C-d` | `delete_char_forward` | Deletes under the cursor |
| `C-w`, `A-backspace` | `delete_word_backward` | Deletes the word before |
| `A-d`, `A-del` | `delete_word_forward` | Deletes the word after |
| `C-u` | `kill_to_line_start` | Deletes to the start of the line |
| `C-k` | `kill_to_line_end` | Deletes to the end of the line |
| `C-r` then a name | `insert_register` | Inserts a [register](registers.md) |
| `C-x` | `completion` | Asks for [completion](language-servers.md) |
| `C-s` | `commit_undo_checkpoint` | Starts a new undo step |
| `up`, `down`, `left`, `right`, `home`, `end`, `pageup`, `pagedown` |  | Move the cursor |

`C-u` first deletes back to the first non-blank character, then to the start of the line, then the
line break. `C-k` at the end of a line deletes the line break. `backspace` in the indentation of a
line removes one level.

A paste from your terminal inserts the text as it is, at the cursor. In normal mode it goes before
the selection.

### New lines

A new line is indented according to the syntax of the file
([`indent-heuristic`](../reference/configuration.md#editor)). `ret` between a pair of brackets opens
an indented line between them.

If the line is a comment, `ret`, `o` and `O` begin the new one with the comment's marker.
[`continue-comments`](../reference/configuration.md#editor) turns this off. In Markdown they
continue lists and quotes: see [Writing](markdown/writing.md).

`] space` and `[ space` add an empty line below or above without entering insert mode. A count adds
several.

### Pairs

Typing `(`, `[`, `{`, `"`, `'` or a backtick adds the closing one, with the cursor between.

- Nothing is added when the next character is a letter or a digit. A quote is also not paired after
  one, so `don't` types as it is.
- Typing the closing character where it already is moves over it.
- `backspace` between the two deletes both.
- A space typed between a pair adds one on each side.

[`auto-pairs`](../reference/configuration.md#editing) turns this off or changes the pairs, also [per
language](../reference/languages.md).

### The tab key

When only blanks are to the left of every cursor, `tab` indents. Elsewhere it moves to the end of
the [syntax node](syntax-tree.md) around the cursor, which takes you out of brackets and strings.
While a snippet is being filled in, it goes to the next field instead. `S-tab` always indents.

[`[editor.smart-tab]`](../reference/configuration.md#editorsmart-tab) turns this off with
`enable = false`. With `supersede-menu = true`, `tab` does this even while a menu such as completion
is open; choose from the menu with `C-n` and `C-p` or the arrows then.

## Deleting

| Key | Command | What it does |
| --- | --- | --- |
| `d` | `delete_selection` | Deletes the selections and yanks them |
| `A-d` | `delete_selection_noyank` | Deletes without yanking |
| `c` | `change_selection` | Deletes, yanks, and starts insert mode |
| `A-c` | `change_selection_noyank` | The same without yanking |

`"_d` also discards the text. `c` on whole lines, such as after `x`, leaves an indented empty line
to type on.

## Yank and paste

| Key | Command | What it does |
| --- | --- | --- |
| `y` | `yank` | Copies the selections |
| `p` | `paste_after` | Pastes after each selection |
| `P` | `paste_before` | Pastes before each selection |
| `R` | `replace_with_yanked` | Replaces each selection with the yanked text |
| `space y`, `space Y` |  | Yanks to the clipboard: all selections, or the primary |
| `space p`, `space P` |  | Pastes the clipboard after or before |
| `space R` |  | Replaces the selections with the clipboard |

Text that ends with a line break, such as a yanked line, is pasted as lines: below or above the
cursor's line. A count pastes several copies, and the pasted text is selected afterwards.

With several selections, each yanks its own text, and pasting gives the first selection the first
text, the second the second, and so on. Selections past the last text get the last one.

Type `"` and a name before `y`, `p` or `d` to use another [register](registers.md), such as `"ay`
and `"ap`. The [clipboard](registers.md#the-clipboard) is described there too.

### Yanking a place

`space :` copies to the clipboard where the selections are, in a form that other tools understand:

```text
src/main.rs:42       a cursor
src/main.rs:12-14    a selection over several lines
```

The path is relative to the workspace root, the folder that holds `.git`, `.jj`, `.svn` or
`.vortex`. A file outside it gets its absolute path. `vx src/main.rs:42` opens a file at a line.

- Several selections give one place per line, in order, without repeats.
- A whole line selected with `x` is that one line.
- A buffer that has no file yields nothing. In a [past version](git/past-versions.md) the commit is
  added: `src/main.rs:12-14 @ a1b2c3d`.
- The message area says what was copied: `yanked src/main.rs:12-14`, or `yanked 3 places`.

The commands `yank_place_absolute` (the absolute path) and `yank_place_column` (`src/main.rs:42:7`,
the line and column of each cursor) have no default key. Run them from the [command
palette](pickers.md#the-command-palette). In the lists of places, such as the file tree, the
bookmarks and the line history, `C-y` copies the place of the row under the cursor.

## Changing characters

| Key | Command | What it does |
| --- | --- | --- |
| `r` then a character | `replace` | Replaces every character of the selections with it |
| `~` | `switch_case` | Swaps upper and lower case |
| `` ` `` | `switch_to_lowercase` | Lower case |
| ``A-` `` | `switch_to_uppercase` | Upper case |
| `C-a`, `C-x` | `increment`, `decrement` | Adds to or takes from a number or date |

`r` leaves line breaks alone. `r ret` replaces the characters with line breaks, and `r tab` with
tabs.

### Numbers and dates

`C-a` and `C-x` change a selection that is exactly a number or a date. Select the whole of it first:
with the cursor on one digit of `19`, only that digit changes.

- Numbers are decimal, or `0x`, `0o` or `0b`. Leading zeros are kept.
- A date such as `2024-03-31` moves by days.
- A time, or a date with a time, moves by minutes.

A count is the amount: `10 C-a`. With `"#` before the key, each selection gets one more than the one
before, which numbers a column: `"# C-a`.

## Lines

| Key | Command | What it does |
| --- | --- | --- |
| `>`, `<` | `indent`, `unindent` | Indents or outdents the lines; a count gives several levels |
| `J` | `join_selections` | Joins the selected lines, or a line with the next |
| `A-J` | `join_selections_space` | Joins and selects the spaces that it put in |
| `M` | | [Move mode](#moving-lines) |
| `=` | `format_selections` | Formats one selection with the [language server](language-servers.md) |

`>` skips empty lines. The indentation is that of the file, which Vortex detects, `.editorconfig`
may set and `:indent-style` changes (`:indent-style t`, `:indent-style 2`). `:format` formats the
whole file.

`J` removes the comment marker from a joined comment line.

### Comments

| Key | Command | What it does |
| --- | --- | --- |
| `C-c`, `space c` | `toggle_comments` | Comments or uncomments |
| `space C` | `toggle_block_comments` | Uses block comments |
| `space A-c` | `toggle_line_comments` | Uses line comments |

The markers are those of the language, including a language embedded in another file. Where a
language has only one kind of comment, it is used whichever key you press.

### Moving lines

`M` enters move mode, which moves the lines that the selections touch, or the selections themselves
[sideways](#moving-selections-sideways). The statusline shows `MOV`.

| Key | Command | What it does |
| --- | --- | --- |
| `j`, `down` | `move_lines_down` | Moves the lines down |
| `k`, `up` | `move_lines_up` | Moves the lines up |
| `h`, `left` | `move_selection_left` | Moves the selections left in their line |
| `l`, `right` | `move_selection_right` | Moves the selections right in their line |
| `esc` | | Leaves move mode, and select mode if you were in it |

A count moves further in one undo step: `3j`. `Mjjj` moves three times, as three steps. Other keys
do nothing while the mode is on. `:move-lines-down` and `:move-lines-up` take a count, and the
commands can be [bound to keys](key-bindings.md):

```toml
[keys.normal]
"C-j" = "move_lines_down"
"C-k" = "move_lines_up"
```

- A selection that ends at the start of a line does not touch that line.
- Each selection stays on its moved text, with its direction and column.
- Ranges of lines that overlap or are next to each other move as one block. With several blocks, all
  move by the same number of lines, and the lines between them stay between them.
- At the top or bottom of the file, all blocks move only as far as the nearest one can. If none can,
  nothing changes, and there is nothing to undo.
- The empty line that Vortex shows after a final line ending stays where it is.
- Registers and the clipboard are not used. Line endings, including `\r\n`, are kept, as is the
  absence of a final line ending.

### Moving selections sideways

In move mode, `h` and `l` swap each selection with the character next to it, so that a bracket, a
word or an argument is dragged along its line. With the cursor on the closing parenthesis, `M`, `l`
four times and `esc` turn the first line into the second:

```text
let sum = (a + b) * c;
let sum = (a + b * c);
```

A count does the same in one undo step, as in `M4l`.

- A cursor without a selection moves the character it is on. A character with its accents, or an
  emoji of several parts, moves as one.
- A selection never leaves its line. With a count, it goes as far as it can.
- A selection over several lines does not move, and a message says so. It also holds the other
  selections on its lines.
- Several selections on a line keep their order. If one of them has no room, none on that line
  moves.
- Registers and the clipboard are not used.

## Reordering

`A-(` and `A-)` move the text of the selections backward or forward among them, so that with two
selections they swap. A count moves several places.

`:sort` sorts the selections among themselves. Split lines first with `A-s`. `:sort --reverse`
(`-r`) sorts backwards, and `--insensitive` (`-i`) ignores case.

`:reflow` breaks the selected text into lines no longer than
[`text-width`](../reference/configuration.md#editor). `:reflow 72` gives the width.

## Undo and redo

| Key | Command | What it does |
| --- | --- | --- |
| `u` | `undo` | Undoes a change |
| `U` | `redo` | Redoes it |
| `A-u` | `earlier` | Goes to the previous state in time |
| `A-U` | `later` | Goes to the next state in time |

A change is everything from entering insert mode to leaving it, or one action in normal mode. `C-s`
in insert mode cuts it in two. All four take a count.

The history is a tree. After you undo and then type, `u` and `U` follow the new branch, while `A-u`
and `A-U` go through every state in the order it was made, including the abandoned ones. `:earlier`
and `:later` take a number of steps or a time:

```text
:earlier 3
:earlier 2m
:later 1h 30s
```

The history is kept while the file is open.

## Repeating

`.` repeats the last insertion: the key that started insert mode and what you typed. So `cfoo esc`,
then `w.`, changes the next word to `foo` too. A count repeats it several times. `A-.` repeats the
last [motion](moving.md#finding-a-character). To repeat longer sequences, record a
[macro](macros.md).

## Shell commands

The selections can be sent through shell commands.

| Key | Command | Typed command | What it does |
| --- | --- | --- | --- |
| `\|` | `shell_pipe` | `:pipe` | Replaces each selection with the output of the command run on it |
| `A-\|` | `shell_pipe_to` | `:pipe-to` | Runs the command on each selection and ignores the output |
| `!` | `shell_insert_output` | `:insert-output` | Inserts the output before each selection |
| `A-!` | `shell_append_output` | `:append-output` | Inserts the output after each selection |
| `$` | `shell_keep_pipe` | | Keeps the selections for which the command succeeds |

Each key opens a prompt, with completion on `tab` and a history of its own. `|`, `A-|` and `$` give
the selection to the command as its input. `!` and `A-!` run the command once and give every
selection the same output.

If the selection does not end with a line break, one at the end of the output is removed. A command
that fails and prints nothing to its error output stops `|`, `A-|`, `!` and `A-!` with a message.

A command line is [expanded](../reference/commands.md) before it runs: `%{buffer_name}` is the
file's name. Write `%%` for a percent sign, as in `date +%%F`.

The shell is set by [`shell`](../reference/configuration.md#editor), by default `sh -c`. To run a
command in a terminal instead, see [Terminals](terminals.md).

## Saving

Saving, formatting on save and the clean-up of whitespace are described in [Files and
buffers](files.md) and [Whitespace and line breaks](whitespace.md).

## Settings

In [`[editor]`](../reference/configuration.md#editor):

- `indent-heuristic`: how the indentation of a new line is found.
- `continue-comments`: whether a new line in a comment starts with its marker.
- `text-width`: the width for `:reflow`.
- `shell`: the shell that runs the commands above.
- `default-yank-register`: the register used when you name none.

The tables [`[editor.auto-pairs]`](../reference/configuration.md#editing) and
[`[editor.smart-tab]`](../reference/configuration.md#editorsmart-tab) set the pairs and the tab key.

## Limitations

- Moving lines does not change their indentation to suit the new place.
- If a file has no final line ending, a selection that ends on the line break of the line that
  becomes the last one is shortened by it.
- If a shell command writes anything to its error output, that text is used in place of its normal
  output, even when the command succeeds. When it fails with such a message, `|`, `!` and `A-!` put
  the message into your text, and `$` keeps the selection. Use `u` to undo.
- `=` works with one selection only, and needs a language server that formats ranges.
