# Files and buffers

A buffer is the text of a file in memory, or a scratch text that has no file yet. You open, save and
close buffers, and Vortex watches for the files that other programs change under them.

```text
:open src/main.rs:12     open the file on line 12
:write                   save it
:buffer-close            close it
```

## Keys and commands

| Key | Command | What it does |
| --- | --- | --- |
| `space f` | | The [file picker](pickers.md), on the workspace |
| `space F` | | The file picker, on the working directory |
| `space e`, `space E` | | The [file tree](file-tree.md) |
| `space b` | | The [buffer picker](pickers.md#the-buffer-picker) |
| `gn`, `gp` | `:buffer-next`, `:buffer-previous` | The next or previous buffer; a count goes further |
| `gm` | | The buffer you changed most recently, other than this one |
| `gf` | | Open the file or URL under the cursor or in the selection |
| `space w f`, `space w F` | | The same, in a split below or to the right |
| | `:open PATH`, `:o` | Open one or more files |
| | `:new`, `:n` | A new scratch buffer |
| | `:write`, `:w` | Save the buffer |
| | `:write-all`, `:wa` | Save every modified buffer |
| | `:update`, `:u` | Save the buffer only if it is modified |
| | `:move PATH`, `:mv` | Rename or move the file of the buffer |
| | `:reload`, `:rl` | Discard the changes and read the file again |
| | `:reload-all`, `:rla` | The same for every buffer |
| | `:buffer-close`, `:bc` | Close the buffer |
| | `:quit`, `:q` | Close the window; the last one quits |

`ga`, which goes back to the previous place, also returns to the previous buffer. See [History and
bookmarks](history-and-bookmarks.md). Every command is listed in
[Commands](../reference/commands.md).

## Opening files

`:open` takes one or more paths. A path to a directory opens a file picker on that directory. A path
that does not exist opens an empty buffer, and the file is created when you save it. Only regular
files can be opened.

A position after the path puts the cursor there:

```text
:open src/main.rs:12        line 12
:open src/main.rs:12:5      line 12, column 5
```

The same form works on the command line, `vx src/main.rs:12:5`, and so does `vx +12 src/main.rs`.
[Command line](../reference/command-line.md) lists the arguments of `vx`.

A file that looks binary opens in the [hex view](hex-view.md).

### Large files

A text file over 4 MiB is read in the background when you open it with `:open`, a file picker, the
file explorer (`space .`), the [file tree](file-tree.md), [global
search](search.md#searching-the-workspace), or as the only file on the command line. A file that is
open already is shown at once.

While the file is read, `Reading NAME …` stands above the statusline at the right, and your keys go
to the window that is there. The file then opens as you asked. If the window that had the focus
shows something else by then, or another window has the focus, the file is only loaded: it is in the
[buffer picker](pickers.md#the-buffer-picker).

### Highlighting large texts

A text over 256 KiB is shown first, and highlighted once its [syntax tree](syntax-tree.md) is made
in the background. An edit that takes long to parse in such a text removes the highlighting until
the tree is made again.

A text over 32 MiB, or one whose tree takes more than 20 seconds to make, is not highlighted, and a
message says `NAME is too large to highlight`.

A text with a line over 256 KiB, such as a minified file, is not highlighted either, and a message
says `NAME has lines too long to highlight`. [Soft wrap](soft-wrap.md) leaves such a line on one
row; the other lines wrap as usual.

Without a syntax tree, the features that need one do not work in the text.

### The file or URL under the cursor

`gf` opens what the cursor is on: a path or a URL. With a longer selection, or several selections,
it opens the text of each. A relative path is resolved against the directory of the current buffer.
A directory opens a file picker on it.

A URL opens in the program that your system uses for it, such as a web browser. A `file:` URL to a
text file opens in Vortex. Where a language server marks a link under the cursor, `gf` follows that
link.

## Scratch buffers

`:new` opens an empty buffer with no file, shown as `[scratch]`. `C-w n s` and `C-w n v` open one in
a split. To give it a file, write it with a path: `:write notes.txt`.

## Moving between buffers

`gn` and `gp` go through the buffers in the order in which they were opened, and wrap around.
`space b` lists them, the most recently used first; see [the buffer
picker](pickers.md#the-buffer-picker).

To keep the open buffers in a line at the top of the screen, set `editor.bufferline`.

## Saving

`:write` saves the buffer. A modified buffer shows `[+]` in its statusline.

| Command | What it does |
| --- | --- |
| `:write` | Saves the buffer to its file |
| `:write PATH` | Saves it to `PATH`, which becomes the file of the buffer |
| `:write!` | Saves it even if the file changed on disk, creating missing directories |
| `:write! PATH` | Saves it to `PATH`, over a file that is already there |
| `:write-all` | Saves every modified buffer that has a file |
| `:write-all!` | The same, even over files that changed on disk, creating missing directories |
| `:update` | Saves only if the buffer is modified |
| `:write-buffer-close`, `:wbc` | Saves and closes the buffer |

Without `!`, writing to a directory that does not exist is refused, and so is writing to a `PATH`
where there is already a file, unless it is the buffer's own. The same holds for every command that
saves to a path, such as `:write-quit PATH` and `:write-buffer-close PATH`.

`:write-all` saves every buffer it can, and then says which it could not save and why: a file that
changed on disk, for example, or a modified scratch buffer.

A read-only file shows `[readonly]` in the statusline. Writing to it is refused, with `!` too.

### What happens on save

- The language's formatter runs, if auto-formatting is on for it. `:write --no-format` skips it. See
  [Language servers](language-servers.md) and [Languages](../reference/languages.md).
- The code actions that the language is configured to run on save are applied.
  `:write --no-code-actions` skips them.
- Trailing whitespace and final newlines are handled as configured. See [Whitespace and line
  breaks](whitespace.md).

With `editor.atomic-save` on, which is the default, Vortex keeps a backup of the old file while it
writes, so that a failed write does not lose its content. Symbolic links and hard links are written
through, and remain links.

### Auto-save

Auto-save is off until you turn it on. It can save when the terminal loses focus, and a set time
after your last change.

```toml
[editor.auto-save]
focus-lost = true
after-delay.enable = true
after-delay.timeout = 3000
```

Auto-save writes every modified buffer that has a file. It does not format and does not run code
actions. When the delay ends while you are in insert mode, the save happens when you leave insert
mode. It never overwrites a file that changed on disk: it saves the other buffers and reports that
one.

`auto-save = true` under `[editor]` is short for turning on `focus-lost`.

## Renaming and moving

`:move PATH` renames the file and the buffer. If `PATH` is a directory, the file moves into it.
Language servers are told of the move, so that they can update references.

`:move` is refused when there is already a file at `PATH`, or when its directory does not exist.
`:move!` replaces the file and creates missing directories. A scratch buffer cannot be moved; write
it instead.

The [file tree](file-tree.md) renames and moves too, and never replaces a file.

## Closing

| Command | What it closes |
| --- | --- |
| `:buffer-close`, `:bc` | The current buffer, or the buffers of the paths you give |
| `:buffer-close-others`, `:bco` | Every buffer but the current one |
| `:buffer-close-all`, `:bca` | Every buffer, without quitting |

A `!` after the command, as in `:bc!`, discards unsaved changes. Without it, a modified buffer is
not closed: an error names the buffers that are left, and the first of them is shown.

A window that showed the closed buffer goes back to the buffer it showed before. A window that has
shown nothing else closes; if it was the last one, a scratch buffer takes its place.
`:buffer-close-others --skip-visible` (`-s`) keeps the buffers that are shown in a window.

## Quitting

| Command | What it does |
| --- | --- |
| `:quit`, `:q` | Closes the window. The buffer stays open while other windows remain |
| `:write-quit`, `:wq` | Saves, then closes the window |
| `:exit`, `:x`, `:xit` | Saves only if the buffer is modified, then closes the window |
| `:quit-all`, `:qa` | Closes every window |
| `:write-quit-all`, `:wqa`, `:xa` | Saves every buffer, then closes every window |
| `:cquit`, `:cq` | Quits with exit code 1, or the code you give: `:cq 2` |

Closing the last window quits Vortex. It is refused while a buffer is modified, unless the command
ends in `!`.

## Encodings and line endings

Vortex detects the encoding of a file when it opens it: from a byte order mark, or else from the
content. An `.editorconfig` file can set it with `charset`. The statusline names an encoding other
than UTF-8. The file is saved in the same encoding, with its byte order mark if it had one.

| Command | What it does |
| --- | --- |
| `:encoding` | Shows the encoding |
| `:encoding LABEL` | Sets it, such as `:encoding windows-1252` |
| `:line-ending` | Shows the line ending |
| `:line-ending lf`, `:line-ending crlf` | Converts the buffer to that line ending |

To read a file again in another encoding, set it and then reload:

```text
:encoding windows-1252
:reload
```

The labels are those of the [Encoding Standard](https://encoding.spec.whatwg.org).

Saving in an encoding that lacks a character of the buffer is refused, and so is saving a character
that the file would give back as another one, such as `¥` in Shift_JIS, which is read as `\`. The
message names the first such character, its line and what `:write!` saves in its place: a numeric
reference such as `&#945;`, or the other character.

The line ending of an existing file is taken from its content, unless `.editorconfig` sets
`end_of_line`. New files use `editor.default-line-ending`.

## Files that change on disk

Vortex compares open buffers with their files at these moments, without watching them all the time:

- after you switch to another buffer (`ga`, the buffer picker, `gn`, a jump, a split that shows
  another buffer);
- when the terminal regains focus, and when you come back to the editor from a
  [terminal](terminals.md) inside it;
- before writing, with `:write`, `:wq`, `:x`, `:write-all` or auto-save;
- while [uncommitted changes](git/uncommitted-changes.md) or [watch mode](watch-mode.md) follow the
  files, on each change.

Every open buffer is checked when the focus returns. At the other moments the buffers concerned are
checked.

| The buffer | What happens |
| --- | --- |
| Has no unsaved changes | It is reloaded silently, as one undoable step: `u` brings the old text back. Cursors and selections stay on the same text where it is still there |
| Has unsaved changes | You are warned once, `FILE changed on disk`. Writing is refused until you use `:reload`, so that the file wins, or `:write!`, so that the buffer wins |

A change means a change of content. Touching a file, or a checkout that writes the same bytes again,
changes nothing. A deleted file is left alone, and writing the buffer creates it again.

A buffer whose file did not exist when you opened it follows the same rule once another program
creates the file: `FILE was created by another program`. A file created with the text of the buffer
is no change.

The [hex view](hex-view.md) follows the same rule, judging by the modification time and size.

The git marks in the gutter compare with the file in `HEAD`, which is read again at the same moments
and when `HEAD` moves while the files are being followed, so that a commit made by another program
is picked up.

## The working directory and the workspace root

The working directory is the directory Vortex was started in, or the directory given with `vx DIR`
or `vx -w DIR`. Relative paths in commands start from it.

| Command | What it does |
| --- | --- |
| `:show-directory`, `:pwd` | Shows the working directory |
| `:change-current-directory DIR`, `:cd DIR` | Changes it. `~` is your home directory |
| `:cd -` | Goes back to the previous working directory |
| `:push-directory DIR`, `:pushd DIR` | Remembers the current directory, then changes to `DIR` |
| `:pop-directory`, `:popd` | Returns to the directory last pushed |
| `:show-directory-stack` | Lists the pushed directories |

`:cd` needs a directory. The stack keeps the last ten directories.

The workspace root is the nearest directory, from the working directory upwards, that contains
`.git`, `.svn`, `.jj` or `.vortex`. If there is none, it is the working directory itself. The file
picker (`space f`), the file tree and the [workspace configuration](workspace-trust.md) use it.

## Settings

These settings are under [`[editor]`](../reference/configuration.md#editor):

| Setting | What it is for |
| --- | --- |
| `editor.auto-format` | Formatting on save |
| `editor.atomic-save` | Keeping a backup while writing |
| `editor.default-line-ending` | The line ending of new files |
| `editor.editor-config` | Reading `.editorconfig` files |
| `editor.bufferline` | The line of open buffers |

Auto-save is in [`[editor.auto-save]`](../reference/configuration.md#editorauto-save) and
[`[editor.auto-save.after-delay]`](../reference/configuration.md#editorauto-saveafter-delay).

## Limitations

- Nothing is checked while Vortex is focused and idle, unless uncommitted changes or watch mode are
  following the files.
- In a terminal that does not report focus, or in tmux without `focus-events on`, files are checked
  only when you switch buffers and when you write.
- The editor waits for a large file that is opened in another way, such as with `gf`, a jump to a
  definition or `:reload`, or as one of several files on the command line.
