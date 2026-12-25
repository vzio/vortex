# Pickers

A picker is a list that you narrow by typing, to find a file, a buffer, a symbol, a commit or a
command and go to it. The command line and the other prompts at the bottom of the screen share much
of the same editing.

For example, `space f` lists the files of the workspace, with a preview of the selected one:

```text
┌───────────────────────────────────────────┐┌───────────────────────────────────────────┐
│                                       3/3 ││ fn main() {                               │
│───────────────────────────────────────────││     let total = 1;                        │
│ > a.rs                                    ││     println!("{}", total);                │
│   notes.md                                ││ }                                         │
│   src/lib.rs                              ││ // changed                                │
└───────────────────────────────────────────┘└───────────────────────────────────────────┘
```

Type part of a name, move with `tab` and `S-tab`, and press `ret`.

## Which pickers there are

| Key | Command | What it lists |
| --- | --- | --- |
| `space f` | `file_picker` | Files of the workspace |
| `space F` | `file_picker_in_current_directory` | Files of the working directory |
| | `file_picker_in_current_buffer_directory` | Files of the folder of the current file |
| `space .` | `file_explorer_in_current_buffer_directory` | One folder at a time, from the folder of the current file |
| `space b` | `buffer_picker` | Open buffers and screens |
| `space '` | `last_picker` | Opens the picker that you closed last |
| `space /` | `global_search` | Lines of the files of the working directory that match a regex |
| `space s`, `space S` | | Symbols of the file, of the workspace |
| `space d`, `space D` | | Diagnostics of the file, of the workspace |
| `space j` | `bookmark_picker` | [Bookmarks](history-and-bookmarks.md) |
| `gA` | `history_picker` | [The places you jumped from](history-and-bookmarks.md) |
| `space m` | `backlinks_picker` | [Files that link to this one](markdown/links.md) |
| `space g` | `changed_file_picker` | Files that git reports as changed |
| `space l`, `space L` | | [Commits](git/commit-log.md), and [the commits that changed the selected lines](git/line-and-file-history.md) |
| | `:worktrees` | [Worktrees of the repository](git/worktrees.md) |
| `c` in watch mode | `:watch-changes` | [Changes of the watch session](watch-mode.md) |
| | `:folio-open` | [Folio documents](codex/folio-documents.md) |
| `space ?` | `command_palette` | [Every command](#the-command-palette) |

A command that finds several places, such as `gd` or `gr` with a language server, also opens a
picker of them.

## Keys in a picker

| Key | What it does |
| --- | --- |
| `tab`, `down`, `C-n` | Next entry |
| `S-tab`, `up`, `C-p` | Previous entry |
| `pagedown`, `C-d` | Page down |
| `pageup`, `C-u` | Page up |
| `home`, `end` | First, last entry |
| `ret` | Open the entry and close the picker |
| `A-ret` | Open the entry and keep the picker open |
| `C-s` | Open in a split below |
| `C-v` | Open in a split to the side |
| `C-t` | Show or hide the preview |
| `esc`, `C-c` | Close |

In the changed file picker, `C-g` opens the [diff](git/diff-view.md) of the file. In the history and
bookmark pickers, `C-y` yanks `file:line`, and in the bookmark picker `C-x` removes the bookmark.

Every other key edits what you have typed, as in a [prompt](#the-command-line-and-other-prompts).
The mouse does nothing in a picker.

## Normal mode in pickers

The lists that you mostly read open in a normal mode, where letters are commands: the history,
bookmark, backlinks and worktree pickers, the commit log, the line history, the lists of changes and
the file list of a link.

| Key | What it does |
| --- | --- |
| `j`, `k` | Next, previous entry |
| `gg`, `ge` or `G` | First, last entry |
| `s` | Type a filter. `esc` returns to normal mode |
| `?` | List the keys of the picker |
| `w`, `b` | Next, previous section, in lists with sections |
| `esc` | Clear the filter, or close when it is empty |
| `q` | Close |

While you type a filter, `?` is part of the filter. Some of these pickers have keys of their own,
which `?` lists.

## The query

What you type is matched fuzzily: the letters have to appear in order, not next to each other. Words
separated by spaces must all match. The match ignores case unless you type a capital letter.

| Pattern | Matches |
| --- | --- |
| `foo` | The letters `f`, `o`, `o` in order |
| `'foo` | The text `foo` itself |
| `^foo` | Entries that start with `foo` |
| `foo$` | Entries that end with `foo` |
| `!foo` | Entries that do not contain `foo` |

A picker with several columns filters on its main column. `%` followed by the start of a column name
filters another one: in the diagnostics picker, `%code E04 %path src` filters on the code and on the
path. When two column names start with the letters you type, the shorter name is meant. Write `\%`
for a literal `%`.

| Picker | Columns |
| --- | --- |
| Global search | `path`, `contents` (main) |
| Symbols of the file | `kind`, `name`, and `container` with a language server |
| Symbols of the workspace | `kind`, `name`, `path`, and `container` with a language server |
| Diagnostics | `severity`, `source`, `code`, `message` (main), and `path` for the workspace |
| Buffers | `id`, `flags`, `path` |
| Changed files | `change`, `path` |
| Command palette | `name`, `bindings`, `doc` |

In `space /`, what you type in the main column is a regular expression instead. See [Searching the
workspace](search.md#searching-the-workspace).

### Symbols

`space s` and `space S` ask the language server, and use the [syntax tree](syntax-tree.md) when no
server provides symbols. With a language server, `space S` sends what you type for the name to the
server, which decides what matches.

## Reading in the background

The files of a file picker and the directory of `space .` are read in the background. The picker
opens at once, rows appear as they are read, and you can type meanwhile.

## The preview

The preview shows the selected entry, at the line it refers to. It is shown when the picker is more
than 72 columns wide, and `C-t` hides it. An open buffer is previewed with its unsaved changes, a
folder as its list of entries, and a binary file as a hex dump of its start. Files over 10 MiB are
not previewed. A preview is read in the background, and shows `<Reading>` until it is there.

## Which files the file picker lists

The file picker and global search skip hidden files and whatever is listed in `.ignore` files,
`.gitignore` files, your global git ignore file and `.git/info/exclude`. Two more ignore files
apply, with the syntax of `.gitignore`:

- `~/.config/vortex/ignore`, for all workspaces;
- `.vortex/ignore`, in a folder of the workspace.

The folders of version control, such as `.git`, are always skipped, and so are symbolic links that
point inside the folder being listed. The file picker also leaves out compressed files and archives,
such as `.zip`, `.gz` and `.7z`.

The settings in [`[editor.file-picker]`](../reference/configuration.md#editorfile-picker) change
these rules. `space .` has settings of its own. The [file tree](file-tree.md) on `space e` is not a
picker.

## The buffer picker

`space b` lists the open buffers, the most recently focused first, with `+` in the `flags` column
for unsaved changes and `*` for the current one. The open [screens](windows-and-screens.md) follow,
with their kind in the `id` column.

## The command palette

`space ?` lists every command: the typed commands, shown with their `:`, and the commands that keys
run, each with its keys in the current mode and a description. `ret` runs the selected one.

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ move_char                                                              2/535 │
│──────────────────────────────────────────────────────────────────────────────│
│   name                         bindings  doc                                 │
│ > move_char_left               h <left>  Move left                           │
│   move_char_right              l <right> Move right                          │
└──────────────────────────────────────────────────────────────────────────────┘
```

The commands that you ran in this session, from the palette or from the command line, are listed
first, the most recent first. Commands run by keys do not count. While you filter, a recent command
comes before others that match equally well. The order is kept in memory only, for at most 50
commands. A count or a register typed before `space ?` applies to the command you choose.

## The command line and other prompts

`:` opens the command line, where typed commands such as `:write` and `:open` run. Searches and
other commands that ask for text use the same kind of prompt. While you type a command, its
description, short names and options are shown above the line. `tab` completes command names,
options, file names and more. The directory of a path is read in the background, and its names
appear when they are there.

```text
:write --no-format notes.txt
```

A number alone goes to that line. All commands are listed in
[Commands](../reference/commands.md#typed-commands).

### Keys in a prompt

| Key | What it does |
| --- | --- |
| `ret` | Run. On an empty line, run the previous entry again |
| `esc`, `C-c` | Close |
| `tab`, `S-tab` | Next, previous completion |
| `C-q` | Leave the completion list |
| `up` or `C-p`, `down` or `C-n` | Previous, next entry of the history |
| `C-b` or `left`, `C-f` or `right` | One character back, forward |
| `A-b` or `C-left`, `A-f` or `C-right` | One word back, forward |
| `C-a` or `home`, `C-e` or `end` | Start, end of the line |
| `C-h` or `backspace`, `C-d` or `del` | Delete the character before, after the cursor |
| `C-w`, `A-backspace` or `C-backspace` | Delete the word before the cursor |
| `A-d`, `A-del` or `C-del` | Delete the word after the cursor |
| `C-u`, `C-k` | Delete to the start, to the end |
| `C-s` | Insert the word under the cursor of the document |
| `C-r` then a register | Insert the contents of the [register](registers.md) |

When the selected completion is a folder, `ret` lists its contents.

### Quoting and options

Arguments are separated by spaces. Quote an argument that contains a space:

```text
:open 'my notes.txt'
:open my\ notes.txt
```

Single quotes and backticks take their content literally. Double quotes also [expand](#expansions)
it. A backslash escapes a space, a tab, a quote, or a `%` at the start of an argument, and is
literal elsewhere.

Some commands take options, such as `--no-format` of `:write`. Type `-` to see them. After `--`,
everything is an argument: `:open -- -a.txt`.

### Expansions

An expansion starts with `%` and is replaced when you press `ret`:

```text
:echo "%{buffer_name}:%{cursor_line} %u{25CF}"
```

| Expansion | Replaced by |
| --- | --- |
| `%{name}` | A variable, from the table below |
| `%sh{command}` | The output of a shell command, without the final line break |
| `%reg{a}` | The contents of a register |
| `%u{25CF}` | The character with that Unicode code point |

The braces may also be `()`, `[]` or `<>`, or a pair of `'`, `"` or `\|`. Write `%%` for a literal
`%`, as in `:echo %sh{date +%%Y}`. Variables inside `%sh{}` are expanded before the command runs.
When the command of a `%sh{}` fails, the typed command does not run. The message is what the shell
command wrote to its standard error, or its exit status.
The shell is set by the `shell` setting.

| Variable | Value |
| --- | --- |
| `buffer_name` | The relative path of the file, or `[scratch]` |
| `file_path_absolute` | The full path of the file, or the working directory for a scratch buffer |
| `cursor_line`, `cursor_column` | The position of the primary cursor, from 1 |
| `selection` | The text of the primary selection |
| `selection_line_start`, `selection_line_end` | The first and last line of the primary selection |
| `language` | The language of the file, or `text` |
| `line_ending` | The line ending of the file |
| `current_working_directory` | The working directory |
| `workspace_directory` | The nearest folder, from the working directory upward, that holds `.git`, `.svn`, `.jj` or `.vortex` |

`:run-shell-command`, `:pipe`, `:pipe-to`, `:insert-output` and `:append-output` expand expansions
and pass the rest to the shell as you typed it, quotes included.

`:set-option` and `:toggle-option` read the value according to the type of the setting: see
[Changing settings while Vortex
runs](../reference/configuration.md#changing-settings-while-vortex-runs). `:lsp-workspace-command`
reads the arguments after the command name as JSON values.

## Settings

| Setting | What it is for |
| --- | --- |
| [`[editor.file-picker]`](../reference/configuration.md#editorfile-picker) | Which files the file picker and global search list |
| [`[editor.file-explorer]`](../reference/configuration.md#editorfile-explorer) | The same for `space .` |
| [`[editor.buffer-picker]`](../reference/configuration.md#editorbuffer-picker) | Which buffer is selected when the buffer picker opens |
| [`[editor.search]`](../reference/configuration.md#editorsearch) | Smart case for global search |
| [`shell`](../reference/configuration.md#editor) | The shell of `%sh{}` |

## Limitations

- The preview cannot be scrolled.
- A picker that you close while its files are still being listed has only the entries that it had by
  then when you reopen it with `space '`.
