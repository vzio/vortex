# Configuration

This page lists every setting of `config.toml`, with its type, its default and what it does.

## The configuration file

Vortex reads `~/.config/vortex/config.toml` (`$XDG_CONFIG_HOME/vortex/config.toml` when that
variable is set), on Linux and on macOS. Without the file, every setting has its default.
`vx --config FILE` (or `-c FILE`) reads another file instead.

```toml
theme = "vortex_phosphor"

[editor]
line-number = "relative"
rulers = [100]

[editor.cursor-shape]
insert = "bar"

[keys.normal]
"C-s" = ":write"
```

The file has three parts: [`theme`](#theme), the settings under [`[editor]`](#editor), and the key
bindings under [`[keys]`](#keys). Any other top-level name is an error, and so is an unknown key in
most tables.

An error in the file is shown when Vortex starts, which then waits for `ret` and runs with the
default configuration. When the error is found while reloading, it is shown in the message area and
the configuration in use stays.

| Command | What it does |
| --- | --- |
| `:config-open` | Opens the configuration file |
| `:config-open-workspace` | Opens the workspace's `.vortex/config.toml` |
| `:config-reload` | Reads the configuration, the languages and the themes again |
| `:set KEY VALUE` | Changes a setting of `[editor]` until the next reload |
| `:toggle KEY [VALUES]` | Switches a setting of `[editor]`, or steps through the values given |
| `:get KEY` | Shows the value of a setting of `[editor]` |

Sending the `USR1` signal to Vortex reloads the configuration too: `pkill -USR1 vx`.

## Changing settings while Vortex runs

`:set`, `:toggle` and `:get` name a setting by its path under `[editor]`, with dots:

```text
:set scrolloff 10
:set search.smart-case false
:set rulers [80, 120]
:toggle soft-wrap.enable
:toggle line-number absolute relative
:get statusline.left
```

`:set` takes the value as JSON; a word that is not JSON is taken as text, so quotes are not needed
around a string. `:toggle` with no values switches a `true` or `false` setting. For a string, a
number, a list or a table, give the values to step through: the setting takes the one after its
current value, or the first one.

A change lasts until the configuration is read again (`:config-reload`, `:workspace-trust`) or
Vortex quits. `theme` and `[keys]` cannot be set this way; use `:theme` for the theme.

## Workspace configuration

A workspace can have its own `.vortex/config.toml`. The workspace is the first folder, from the
working folder upwards, that holds `.git`, `.svn`, `.jj` or `.vortex`. Its file is read only when
the workspace is trusted for local configuration, because a repository could otherwise change what
Vortex runs: see [Workspace trust](../guide/workspace-trust.md).

The workspace's file is applied over yours:

- A single value in the workspace's file replaces yours.
- Tables are combined key by key.
- A list in the workspace's file replaces yours. With `rulers = [100]` in your file and
  `rulers = [80]` in the workspace's, the rulers are `[80]`. This also applies to lists such as
  `shell` and `statusline.left`. The lists of `languages.toml` are merged instead: see
  [Languages](languages.md).
- `theme` in the workspace's file replaces yours, and its `[keys]` are bound after yours.
- `[editor.workspace-trust]` in a workspace's file is ignored.

An error in either file leaves both unused. The workspace's file applies also when you have no
configuration file of your own.

## Settings that languages override

Some settings are defaults that `languages.toml` can set differently for a language: `text-width`,
`rulers`, `[editor.soft-wrap]`, `auto-pairs`, `path-completion`, `[editor.word-completion]` and
`rainbow-brackets`. `auto-format` must be on both here and for the language. See
[Languages](languages.md).

An [EditorConfig](https://editorconfig.org) file overrides both for the text width, the final
newline and trailing whitespace, as well as for indentation, line endings and the encoding (see
`editor-config` below).

## `theme`

`theme` is a top-level key, not part of `[editor]`. It is the name of a theme, or a table that names
one for a light terminal and one for a dark terminal. See [Themes](themes.md).

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `theme` | string or table | `unset` | The theme's name, or the table below. Unset, it is `vortex`, or `base16_default` in a terminal without true colour |
| `light` | string | `unset` | In the table: the theme for a terminal that reports a light background |
| `dark` | string | `unset` | In the table: the theme for a terminal that reports a dark background |
| `fallback` | string | `unset` | In the table, optional: the theme for a terminal that reports neither. Without it, `dark` is used |

```toml
theme = { light = "vortex_mono", dark = "vortex", fallback = "vortex" }
```

The table needs both `light` and `dark`, and follows the terminal when its background changes. A
theme that needs true colour is not loaded in a terminal without it; `true-color` overrides the
detection.

## `[keys]`

Key bindings are added over the default ones. [Changing keys](../guide/key-bindings.md) explains how
to write them, and [Keymap](keymap.md) lists the defaults.

| Table | Keys of |
| --- | --- |
| `[keys.normal]` | Normal mode |
| `[keys.insert]` | Insert mode |
| `[keys.select]` | Select mode |
| `[keys.watch]` | [Watch mode](../guide/watch-mode.md) |
| `[keys.debug]` | [Debug mode](../guide/debugging/debug-mode.md) |
| `[keys.hex]` | The [hex view](../guide/hex-view.md) |

`[keys.terminal]` and `[keys.terminal-view]` are accepted and ignored: in a terminal's normal mode,
the keys of `[keys.normal]` apply.

## `[editor]`

### Display

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `line-number` | string | `"absolute"` | `"absolute"` numbers lines from the start of the file. `"relative"` numbers them by their distance from the cursor's line, in the focused window in normal and select mode |
| `cursorline` | boolean | `false` | Highlights the lines that have a cursor, in the focused window |
| `cursorcolumn` | boolean | `false` | Highlights the columns that have a cursor, in the focused window |
| `gutters` | list or table | `see below` | What the gutter shows left of the text: see [`[editor.gutters]`](#editorgutters) |
| `rulers` | list of integers | `[]` | Columns at which a vertical line is drawn, such as `[80, 120]` |
| `text-width` | integer | `80` | The width of lines for reflowing and for `soft-wrap.wrap-at-text-width` |
| `bufferline` | string | `"never"` | The line of open buffers at the top: `"never"`, `"always"`, or `"multiple"` for only when more than one buffer is open |
| `color-modes` | boolean | `false` | Colours the mode name in the statusline differently in each mode |
| `popup-border` | string | `"none"` | Which floating boxes have a border: `"none"`, `"all"`, `"popup"` or `"menu"` |
| `auto-info` | boolean | `true` | Shows the box that lists the keys that can follow a pending key |
| `rainbow-brackets` | boolean | `false` | Colours brackets by their depth, in languages that support it |
| `true-color` | boolean | `false` | Uses true colour even when the terminal is not detected as supporting it |
| `undercurl` | boolean | `false` | Draws curly underlines even when the terminal is not detected as supporting them |
| `statusline` | table | `see below` | The line under each window: see [`[editor.statusline]`](#editorstatusline) |
| `cursor-shape` | table | `see below` | The cursor in each mode: see [`[editor.cursor-shape]`](#editorcursor-shape) |
| `whitespace` | table | `see below` | Drawing of spaces, tabs and line breaks: see [`[editor.whitespace]`](#editorwhitespace) |
| `indent-guides` | table | `see below` | Vertical lines at indentation levels: see [`[editor.indent-guides]`](#editorindent-guides) |
| `soft-wrap` | table | `see below` | Wrapping of long lines on the screen: see [`[editor.soft-wrap]`](#editorsoft-wrap) |
| `inline-diagnostics` | table | `see below` | Diagnostics under the lines: see [`[editor.inline-diagnostics]`](#editorinline-diagnostics) |
| `end-of-line-diagnostics` | string | `"hint"` | The least severe diagnostic shown at the end of its line: `"hint"`, `"info"`, `"warning"`, `"error"`, `"conflict"`, or `"disable"` for none |

### Moving and input

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `scrolloff` | integer | `5` | Lines kept between the cursor and the edge of the window when scrolling |
| `scroll-lines` | integer | `3` | Lines scrolled by one step of the mouse wheel |
| `mouse` | boolean | `true` | Lets the terminal send mouse events to Vortex |
| `middle-click-paste` | boolean | `true` | Pastes on a middle click, and yanks a selection made with the mouse to `mouse-yank-register` |
| `mouse-yank-register` | character | `"*"` | The register used by mouse selection and middle click. `*` is the system's primary selection |
| `default-yank-register` | character | `'"'` | The register that yank and paste use when none is named. `"+"` makes them use the system clipboard |
| `clipboard-provider` | string or table | `depends` | How Vortex reaches the system clipboard: see [`[editor.clipboard-provider]`](#editorclipboard-provider) |
| `kitty-keyboard-protocol` | string | `"auto"` | The extended keyboard protocol, which lets the terminal report more key combinations: `"auto"` asks the terminal, `"enabled"` uses it, `"disabled"` does not |
| `jump-label-alphabet` | string | `"abcdefghijklmnopqrstuvwxyz"` | The characters of jump labels, the first ones used first. No character may repeat. See [Moving around](../guide/moving.md) |
| `idle-timeout` | integer | `250` | Milliseconds without input after which inlay hints are brought up to date |

### Editing

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `shell` | list of strings | `["sh", "-c"]` | The program and arguments that run shell commands, such as those of `\|` and `%sh{}`. The command is added as the last argument |
| `auto-pairs` | boolean or table | `true` | Inserts the closing bracket or quote with the opening one: see below |
| `continue-comments` | boolean | `true` | Starts the new line with a comment marker when you press `ret` or open a line inside a comment, and continues lists in Markdown |
| `smart-tab` | table | `see below` | What `tab` does after text: see [`[editor.smart-tab]`](#editorsmart-tab) |
| `indent-heuristic` | string | `"hybrid"` | How the indentation of a new line is chosen: `"simple"` copies the current line's, `"tree-sitter"` computes it from the syntax tree, `"hybrid"` computes the difference from the previous line from the syntax tree |
| `editor-config` | boolean | `true` | Applies `.editorconfig` files: indentation, tab width, line endings, encoding, final newline, trailing whitespace and line length |
| `default-line-ending` | string | `"native"` | The line ending of new files: `"native"` (a line feed), `"lf"` or `"crlf"`. A build with the `unicode-lines` feature also takes `"ff"`, `"cr"` and `"nel"` |

`auto-pairs = true` pairs `()`, `{}`, `[]`, `''`, `""` and ``` `` ```. `false` turns pairing off in
every language. A table names the pairs, each opening character with its closing one:

```toml
[editor.auto-pairs]
'(' = ')'
'{' = '}'
'"' = '"'
'<' = '>'
```

### Completion

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `auto-completion` | boolean | `true` | Opens the completion menu as you type. When off, only the completion key opens it |
| `completion-trigger-len` | integer | `2` | Word characters you must type before the menu opens by itself |
| `completion-timeout` | integer | `250` | Milliseconds after a word character before the menu opens by itself |
| `preview-completion-insert` | boolean | `true` | Inserts the highlighted item into the text while you move through the menu |
| `completion-replace` | boolean | `false` | Replaces the whole word when a completion is accepted, not only the text before the cursor |
| `path-completion` | boolean | `true` | Completes file and folder names when the text before the cursor is a path |
| `word-completion` | table | `see below` | Completion of words from open buffers: see [`[editor.word-completion]`](#editorword-completion) |
| `lsp` | table | `see below` | Language server features: see [`[editor.lsp]`](#editorlsp) |
| `workspace-lsp-roots` | list of strings | `[]` | Folders, relative to the workspace, that are roots of their own for language servers, such as `["tools/fuzz"]` |

### Saving

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `auto-format` | boolean | `true` | Formats on save, in languages that have `auto-format` on |
| `auto-save` | boolean or table | `see below` | Saves by itself. `true` or `false` sets `focus-lost`. See [`[editor.auto-save]`](#editorauto-save) |
| `atomic-save` | boolean | `true` | Keeps a copy of the file while writing it, and restores it if the write fails. Turn it off if a program that watches files misses your saves. See [Files](files.md) |
| `insert-final-newline` | boolean | `true` | Adds a line ending at the end of the file on save if it is missing |
| `trim-final-newlines` | boolean | `false` | Removes empty lines at the end of the file on save |
| `trim-trailing-whitespace` | boolean | `false` | Removes whitespace at the ends of lines on save |
| `whitespace-fixes` | string | `"changed-lines"` | Where the three fixes above apply: `"changed-lines"`, to the lines that differ from git's `HEAD` (to the whole of a file that is not in it), or `"whole-file"`. See [Whitespace](../guide/whitespace.md) |

### Finding and browsing

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `search` | table | `see below` | Searching: see [`[editor.search]`](#editorsearch) |
| `file-picker` | table | `see below` | The files that pickers and searches list: see [`[editor.file-picker]`](#editorfile-picker) |
| `file-explorer` | table | `see below` | The folder-by-folder picker: see [`[editor.file-explorer]`](#editorfile-explorer) |
| `explorer` | table | `see below` | The file tree: see [`[editor.explorer]`](#editorexplorer) |
| `buffer-picker` | table | `see below` | The buffer picker: see [`[editor.buffer-picker]`](#editorbuffer-picker) |

### Views and modes

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `dashboard` | boolean or string | `"auto"` | Whether `vx` and `vx FOLDER` open on the [dashboard](../guide/dashboard.md): `true`, `false`, or `"auto"`, which is on except under SSH and on the Linux console |
| `dashboard-background` | string | `"grow-on"` | The animation behind the dashboard: `"grow-on"`, `"grow"`, `"drain"`, `"settle"`, `"on"`, `"static"` or `"off"` (`"load"` means `"settle"`). See [Dashboard](../guide/dashboard.md) |
| `dashboard-title` | boolean | `true` | Shows the dashboard's title and credit line |
| `markdown-view` | string | `"browse"` | When a Markdown file opens formatted and read-only: `"browse"` (from the file tree, the command line and links in the formatted view), `"always"` or `"never"`. See [Render mode](../guide/markdown/render-mode.md) |
| `markdown-width` | integer | `100` | The widest the formatted Markdown page gets, centred in wider windows. `0` uses the window's width |
| `markdown-diagrams` | table | `see below` | Programs that draw diagrams: see [`[editor.markdown-diagrams]`](#editormarkdown-diagrams) |
| `inline-blame` | table | `see below` | Who last changed a line: see [`[editor.inline-blame]`](#editorinline-blame) |
| `changes` | table | `see below` | The lists of changes: see [`[editor.changes]`](#editorchanges) |
| `hex` | table | `see below` | The hex view: see [`[editor.hex]`](#editorhex) |
| `diff` | table | `see below` | The diff view: see [`[editor.diff]`](#editordiff) |
| `codex` | table | `see below` | Codex: see [`[editor.codex]`](#editorcodex) |
| `animations` | table | `see below` | Movements on the screen: see [`[editor.animations]`](#editoranimations) |
| `terminal` | table | `see below` | Terminals: see [`[editor.terminal]`](#editorterminal) |
| `debugger` | table | `see below` | The debugger: see [`[editor.debugger]`](#editordebugger) |
| `watch-catch-up` | number | `1.0` | Seconds spent on each change when you return to [watch mode](../guide/watch-mode.md) and it replays the changes made meanwhile, from `0` to `3600`. `0` goes straight to the newest |
| `macros` | string | `"user"` | Where `:save-macro` keeps macros: `"user"` (your configuration folder) or `"repo"` (the workspace's `.vortex/macros/`). See [Macros](../guide/macros.md) |
| `macro-speed` | integer | `20` | Steps of a macro played per second; a step is a key or an inserted literal. `0` plays it at once |
| `workspace-trust` | table | `see below` | What is trusted without asking: see [`[editor.workspace-trust]`](#editorworkspace-trust) |

## `[editor.statusline]`

Each window has a statusline, except [terminals](../guide/terminals.md#the-line-under-a-terminal).
The three lists say which elements go on its left, in its centre and
on its right.

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `left` | list of strings | `["mode", "spinner", "file-name", "read-only-indicator", "file-modification-indicator"]` | Elements on the left |
| `center` | list of strings | `[]` | Elements in the centre |
| `right` | list of strings | `["diagnostics", "watch", "debug", "shell", "selections", "register", "position", "file-encoding"]` | Elements on the right |
| `separator` | string | `"│"` | The text of the `separator` element |
| `mode` | table | `see below` | The mode names: see [`[editor.statusline.mode]`](#editorstatuslinemode) |
| `diagnostics` | list of strings | `["warning", "error", "conflict"]` | The severities the `diagnostics` element counts: `"hint"`, `"info"`, `"warning"`, `"error"`, `"conflict"` |
| `workspace-diagnostics` | list of strings | `["warning", "error", "conflict"]` | The severities the `workspace-diagnostics` element counts |

| Element | What it shows |
| --- | --- |
| `mode` | The mode of the focused window |
| `spinner` | That a language server is working |
| `file-name` | The path of the file, relative to the working directory |
| `file-absolute-path` | The full path of the file |
| `file-base-name` | The name of the file without its folders |
| `file-modification-indicator` | `[+]` when the buffer has unsaved changes |
| `read-only-indicator` | `[readonly]` when the file cannot be written |
| `file-encoding` | The encoding, when it is not UTF-8 |
| `file-line-ending` | The line ending: `LF` or `CRLF` |
| `file-indent-style` | `tabs`, or the number of spaces |
| `file-type` | The language of the file |
| `diagnostics` | The number of diagnostics of each severity in the file, and of conflicts (`◆`) |
| `workspace-diagnostics` | The same counts for the workspace, after `W` |
| `selections` | The number of selections, as `1 sel` or `2/3 sels` |
| `primary-selection-length` | The number of characters in the primary selection |
| `position` | The line and column of the cursor |
| `position-percentage` | How far down the file the cursor is |
| `total-line-numbers` | The number of lines |
| `register` | The register selected for the next command |
| `version-control` | The current branch or commit |
| `current-working-directory` | The name of the working directory |
| `code-action-hint` | `⋮` when a code action is available |
| `shell` | `SH` while a shell runs, coloured by its state. See [Terminals](../guide/terminals.md#the-shell-indicator) |
| `debug` | The state of the debugger, such as `DBG running` or `DBG stopped` |
| `watch` | `●` and the number of new changes of a watch session that you left with `esc` |
| `separator` | The separator string |
| `spacer` | One space |

```toml
[editor.statusline]
left = ["mode", "spinner", "file-name", "file-modification-indicator"]
right = ["diagnostics", "version-control", "separator", "position"]
```

## `[editor.statusline.mode]`

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `normal` | string | `"NOR"` | The name shown in normal mode |
| `insert` | string | `"INS"` | The name shown in insert mode |
| `select` | string | `"SEL"` | The name shown in select mode |

## `[editor.lsp]`

See [Language servers](../guide/language-servers.md).

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `enable` | boolean | `true` | Uses language servers |
| `display-messages` | boolean | `true` | Shows the messages that servers ask to show, in the message area |
| `display-progress-messages` | boolean | `false` | Shows the servers' progress reports in the message area |
| `auto-signature-help` | boolean | `true` | Opens the signature of the function you are typing the arguments of |
| `display-signature-help-docs` | boolean | `true` | Includes the documentation in the signature box |
| `display-inlay-hints` | boolean | `false` | Shows inlay hints, such as types and parameter names, in the text |
| `inlay-hints-length-limit` | integer | `unset` | Cuts inlay hints to this many characters, from `1` to `255`, followed by `…`. Unset, they are whole |
| `display-color-swatches` | boolean | `true` | Shows a colour sample beside colour values |
| `auto-document-highlight` | boolean | `false` | Highlights the other uses of the symbol under the cursor |
| `snippets` | boolean | `true` | Accepts snippets in completions |
| `goto-reference-include-declaration` | boolean | `true` | Includes the declaration in the results of going to references |

## `[editor.cursor-shape]`

The shape of the primary cursor in each mode: `"block"`, `"bar"`, `"underline"` or `"hidden"`.
Secondary cursors are drawn by the theme. A mode that you leave out has a block.

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `normal` | string | `"block"` | The cursor in normal mode |
| `insert` | string | `"block"` | The cursor in insert mode |
| `select` | string | `"block"` | The cursor in select mode |

```toml
[editor.cursor-shape]
insert = "bar"
select = "underline"
```

## `[editor.gutters]`

The gutter is the column left of the text. `gutters` is either a list of what to show, or a table
with that list as `layout`:

```toml
[editor]
gutters = ["diagnostics", "line-numbers", "spacer", "diff"]
```

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `layout` | list of strings | `["diagnostics", "spacer", "line-numbers", "spacer", "diff"]` | What the gutter shows, from left to right. An empty list removes the gutter |
| `line-numbers` | table | `see below` | The line numbers: see [`[editor.gutters.line-numbers]`](#editorguttersline-numbers) |

| Gutter | What it shows |
| --- | --- |
| `diagnostics` | A mark on lines with diagnostics, and on breakpoints |
| `line-numbers` | Line numbers |
| `spacer` | One blank column |
| `diff` | Lines that differ from git's version of the file |
| `code-action-hint` | A mark on the cursor's line when code actions are available |

## `[editor.gutters.line-numbers]`

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `min-width` | integer | `3` | The fewest columns the line numbers take; more are used when the file needs them |

## `[editor.file-picker]`

These settings choose the files that the file picker, workspace search and workspace symbol search
list. Version control folders (`.git`, `.hg`, `.jj`, `.pijul`, `.svn`) are never listed, and neither
are compressed archives in the file picker. The patterns of `~/.config/vortex/ignore` and of
`.vortex/ignore` files, written as in `.gitignore`, always apply. See
[Pickers](../guide/pickers.md).

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `hidden` | boolean | `true` | Leaves out hidden files, those whose names start with a dot |
| `follow-symlinks` | boolean | `true` | Follows symbolic links |
| `deduplicate-links` | boolean | `true` | Leaves out symbolic links that point into the listed folder |
| `parents` | boolean | `true` | Applies ignore files of parent folders |
| `ignore` | boolean | `true` | Applies `.ignore` files |
| `git-ignore` | boolean | `true` | Applies `.gitignore` files |
| `git-global` | boolean | `true` | Applies git's global ignore file (`core.excludesFile`) |
| `git-exclude` | boolean | `true` | Applies `.git/info/exclude` |
| `max-depth` | integer | `unset` | How many folder levels are listed. Unset, all of them |

## `[editor.file-explorer]`

The file explorer is a picker that lists one folder at a time (`space .`). The ignore files of
`[editor.file-picker]` apply here too, but by default nothing from git or `.ignore` files is left
out.

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `hidden` | boolean | `false` | Leaves out hidden files |
| `follow-symlinks` | boolean | `false` | Follows symbolic links |
| `parents` | boolean | `false` | Applies ignore files of parent folders |
| `ignore` | boolean | `false` | Applies `.ignore` files |
| `git-ignore` | boolean | `false` | Applies `.gitignore` files |
| `git-global` | boolean | `false` | Applies git's global ignore file |
| `git-exclude` | boolean | `false` | Applies `.git/info/exclude` |
| `flatten-dirs` | boolean | `true` | Shows a folder whose only content is one folder as a single entry |

## `[editor.explorer]`

See [The file tree](../guide/file-tree.md). The keys `width`, `icons` and `auto-reveal` are accepted
here and ignored.

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `hide-gitignored` | boolean | `false` | Leaves out the files that git ignores instead of showing them dimmed |
| `git-status` | boolean | `true` | Marks the files that differ in git, and the folders that hold them |

## `[editor.buffer-picker]`

A `[editor.buffer-picker]` table must set `start-position`.

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `start-position` | string | `"current"` | The entry selected when the picker opens: `"current"`, the buffer you are in, or `"previous"`, the one you were in before |

## `[editor.search]`

See [Searching](../guide/search.md). `smart-case` and `wrap-around` also apply to the search in the
[diff view](../guide/git/diff-view.md#searching).

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `smart-case` | boolean | `true` | Ignores case unless the pattern has an upper case letter |
| `wrap-around` | boolean | `true` | Continues from the other end of the file when no match is left |

## `[editor.whitespace]`

Draws whitespace with visible characters. See [Whitespace](../guide/whitespace.md).

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `render` | string or table | `"none"` | `"all"` draws every kind, `"none"` draws none. A table sets each kind: see [`[editor.whitespace.render]`](#editorwhitespacerender) |
| `characters` | table | `see below` | The characters drawn: see [`[editor.whitespace.characters]`](#editorwhitespacecharacters) |

## `[editor.whitespace.render]`

Each value is `"all"` or `"none"`. A kind that you leave out takes `default`, and without `default`
it is not drawn.

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `default` | string | `unset` | The value of the kinds that are not set |
| `space` | string | `unset` | Spaces |
| `nbsp` | string | `unset` | No-break spaces |
| `nnbsp` | string | `unset` | Narrow no-break spaces |
| `tab` | string | `unset` | Tabs |
| `newline` | string | `unset` | Line breaks |

```toml
[editor.whitespace.render]
default = "all"
space = "none"
```

## `[editor.whitespace.characters]`

Each value is a string that is not empty and at most four cells wide; `tabpad` is exactly one cell
wide.

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `space` | string | `"·"` | A space |
| `nbsp` | string | `"⍽"` | A no-break space |
| `nnbsp` | string | `"␣"` | A narrow no-break space |
| `tab` | string | `'\t'` | The start of a tab. A tab one cell wide that cannot hold it shows `→` |
| `tabpad` | string | `" "` | Fills the rest of the tab's width |
| `newline` | string | `'\n'` | A line break |
| `crlf` | string | `'\r\n'` | A line break of a file with Windows line endings |
| `cr` | string | `'\r'` | A carriage return that is not part of a line break |

## `[editor.indent-guides]`

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `render` | boolean | `false` | Draws a line at each level of indentation |
| `character` | character | `"│"` | The character of the line |
| `skip-levels` | integer | `0` | The number of outermost levels that have no line, from `0` to `255` |

## `[editor.soft-wrap]`

Wraps lines that are wider than the window, on the screen only. A language can set its own values.
See [Soft wrap](../guide/soft-wrap.md).

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `enable` | boolean | `false` | Wraps long lines |
| `max-wrap` | integer | `unset` | The most columns left empty at the end of a line to break between words; a longer word is split. Unset, `20`. Never more than a quarter of the window |
| `max-indent-retain` | integer | `unset` | The most indentation a continuation line keeps from its line; a deeper line continues at the left. Unset, `40`. Never more than two fifths of the window |
| `wrap-indicator` | string | `unset` | The text at the start of a continuation line. Unset, `↪ ` |
| `wrap-at-text-width` | boolean | `unset` | Wraps at `text-width` when that is narrower than the window. Unset, off |
| `except` | list of strings | `unset` | Kinds of syntax tree node whose lines are not wrapped, such as tables; they scroll sideways. Unset, none |

## `[editor.word-completion]`

Completes words found in the open buffers.

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `enable` | boolean | `true` | Offers words from open buffers |
| `trigger-length` | integer | `7` | The characters of a word you type before words are offered, from `1` to `255` |

## `[editor.auto-save]`

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `focus-lost` | boolean | `false` | Saves when the terminal loses focus |
| `after-delay` | table | `see below` | Saves after a pause: see [`[editor.auto-save.after-delay]`](#editorauto-saveafter-delay) |

`auto-save = true` under `[editor]` is short for `focus-lost = true`. A save by auto-save neither
formats the file nor applies the whitespace fixes.

## `[editor.auto-save.after-delay]`

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `enable` | boolean | `false` | Saves a while after the last change |
| `timeout` | integer | `3000` | Milliseconds after the last change before the save |

## `[editor.smart-tab]`

With smart tab on, `tab` in insert mode indents only when every cursor has nothing but whitespace
before it on its line. Otherwise it moves to the next tab stop of a snippet, or to the end of the
surrounding syntax node.

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `enable` | boolean | `true` | Turns smart tab on |
| `supersede-menu` | boolean | `false` | Lets `tab` and `S-tab` do this while the completion menu is open, instead of moving through the menu |

## `[editor.inline-diagnostics]`

Shows diagnostics in lines of their own under the line they are about. Each severity value is
`"hint"`, `"info"`, `"warning"`, `"error"`, `"conflict"` or `"disable"`, and means that severity and
the more severe ones. When both this table's line settings and `end-of-line-diagnostics` are
`"disable"`, the diagnostic under the cursor is shown in the window's top right corner.

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `cursor-line` | string | `"warning"` | The diagnostics shown under the cursor's line |
| `other-lines` | string | `"disable"` | The diagnostics shown under other lines |
| `min-diagnostic-width` | integer | `40` | The narrowest a diagnostic is laid out; in a window narrower than this and the prefix, none are shown |
| `prefix-len` | integer | `1` | The length of the line drawn from the marker to the message |
| `max-wrap` | integer | `20` | The most columns left empty at the end of a diagnostic's line to break between words |
| `max-diagnostics` | integer | `10` | The most diagnostics shown under one line |

## `[editor.clipboard-provider]`

`clipboard-provider` names the programs that reach the system clipboard. When you do not set it,
Vortex chooses one that is available.

| Value | Uses |
| --- | --- |
| `"pasteboard"` | `pbcopy` and `pbpaste` (macOS) |
| `"wayland"` | `wl-copy` and `wl-paste` |
| `"x-clip"` | `xclip` |
| `"x-sel"` | `xsel` |
| `"tmux"` | The tmux buffer |
| `"termcode"` | An escape sequence that the terminal turns into a copy (OSC 52). It can only write |
| `"none"` | Nothing: the clipboard registers do not reach the system |

The default is chosen in this order. On Linux: tmux when in tmux, the escape sequence under WezTerm,
Wayland, `xclip`, `xsel`, and last the escape sequence. On macOS: tmux when in tmux, `pbcopy` and
`pbpaste`, and last the escape sequence. `vx --health clipboard` shows the one in use.

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `custom` | table | `see below` | Commands of your own, in place of a name: see [`[editor.clipboard-provider.custom]`](#editorclipboard-providercustom) |

## `[editor.clipboard-provider.custom]`

In these names, `yank` is the command that reads the clipboard (its output is pasted) and `paste` is
the command that writes to it (it gets the text on its input). `yank` and `paste` are required. Each
is a table with `command`, the program, and optionally `args`, its list of arguments.

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `yank` | table | `unset` | The command that reads the clipboard |
| `paste` | table | `unset` | The command that writes the clipboard |
| `yank-primary` | table | `unset` | The command that reads the primary selection (register `*`). Unset, `*` holds what was yanked to it in Vortex |
| `paste-primary` | table | `unset` | The command that writes the primary selection. Unset, writing it does nothing |

```toml
[editor.clipboard-provider.custom]
yank = { command = "cat", args = ["/tmp/clipboard"] }
paste = { command = "tee", args = ["/tmp/clipboard"] }
```

## `[editor.animations]`

Each value is `true`, `false` or `"auto"`, which is on except under SSH and on the Linux console.
Codex has [animations of its own](#editorcodexanimations).

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `scroll` | boolean or string | `"auto"` | Page and half-page scrolls glide. See [Moving](../guide/moving.md#scrolling) |

## `[editor.terminal]`

The terminals inside Vortex, and the external terminal of the debugger. See
[Terminals](../guide/terminals.md).

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `position` | string | `"bottom"` | The edge the scratch terminal opens along: `"bottom"`, `"top"`, `"left"` or `"right"` |
| `size` | integer | `33` | The scratch terminal's size in percent of the editor, kept between 10 and 90 |
| `height` | integer | `unset` | Another name of `size`; `size` wins when both are set |
| `shell` | list of strings | `[]` | The shell and its arguments. Empty: `$SHELL`, or else `/bin/sh` |
| `shell-integration` | boolean | `true` | Lets bash and zsh report when a command starts and how it ends, without changing your startup files. Not used when `shell` has arguments |
| `scrollback` | integer | `10000` | Lines kept above the screen |
| `rerun-size` | integer | `4` | Lines of the strip that shows a hidden scratch terminal while `C-T` reruns its last command, at the top or bottom edge |
| `command` | string | `depends` | The external terminal in which the debugger runs programs. In tmux or WezTerm, a split of it; otherwise none |
| `args` | list of strings | `depends` | The arguments of `command`, before the program to run |

## `[editor.hex]`

See [Hex view](../guide/hex-view.md).

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `bytes-per-row` | string or integer | `"auto"` | Bytes in a row of the hex view, at most: `"auto"`, `8`, `16`, `32` or `64`. `"auto"` shows as many as fit, up to 32. A row of bits holds at most half as many |

## `[editor.diff]`

See [Diff view](../guide/git/diff-view.md).

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `stack-below` | integer | `120` | A diff in a window narrower than this many columns shows the old lines above the new ones instead of side by side. `0` never does |

## `[editor.changes]`

See [Uncommitted changes](../guide/git/uncommitted-changes.md).

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `lockfiles` | list of strings | `["Cargo.lock", "package-lock.json", "pnpm-lock.yaml", "yarn.lock", "bun.lock", "bun.lockb", "poetry.lock", "uv.lock", "go.sum", "Gemfile.lock", "composer.lock", "flake.lock"]` | Names of files that the lists of changes show last and collapsed, with their line counts |

## `[editor.inline-blame]`

See [Inline blame](../guide/git/blame.md).

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `enable` | boolean | `false` | Shows who last changed a line, at its end |
| `show` | string | `"cursor-line"` | `"cursor-line"` for the primary cursor's line, or `"all-lines"` |
| `format` | string | `"{commit} {author}, {time-ago} • {title}"` | The text shown; the variables are listed in [Inline blame](../guide/git/blame.md#the-text) |
| `delay` | integer | `300` | Milliseconds the cursor rests on a line before its blame shows, with `"cursor-line"`. `0` shows it at once |

## `[editor.markdown-diagrams]`

Maps the language of a Markdown code block to a command that draws it as text, for the formatted
view. The command receives the block on its standard input and the width in `COLUMNS`. Mermaid
diagrams are drawn without any command. See [Render mode](../guide/markdown/render-mode.md).

The table is empty by default. Each key is a language's name, and its value is the command, as one
string.

```toml
[editor.markdown-diagrams]
dot = "graph-easy"
```

## `[editor.codex]`

See [Codex](../guide/codex/README.md).

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `history-commits` | integer | `5000` | The newest commits that Codex reads, for the Bibliography's "Changes with" and for [what changes often](../guide/codex/the-index.md#what-changes-often). `0` turns both off |
| `start-servers` | boolean | `true` | Starts the language servers of the repository's code languages when Codex opens |
| `tests` | list of strings | `["tests/", "test/", "__tests__/", "__snapshots__/", "testdata/", "tests.rs", "*_test.rs", "*_tests.rs", "*_test.go", "test_*.py", "*_test.py", "tests.py", "conftest.py", "*.test.[jt]s", "*.test.[jt]sx", "*.test.[cm][jt]s", "*.spec.[jt]s", "*.spec.[jt]sx", "*.spec.[cm][jt]s", "*Test.java", "*Tests.java", "*Test.kt", "*_test.c", "*_test.cc", "*_test.cpp", "*_unittest.cc", "*_test.lua", "*_spec.lua", "*_spec.rb", "*_test.rb", "*_test.exs", "*_test.dart", "*Tests.cs", "*Tests.swift", "*Test.php"]` | Files and folders that are tests, as patterns of `.gitignore`: they [weigh nothing](../guide/codex/the-index.md#tests) in the Index |
| `animations` | table | `see below` | The opening book, camera movements and the play of the Archive: see [`[editor.codex.animations]`](#editorcodexanimations) |
| `generated` | list of strings | `["vendor/", "node_modules/", "third_party/", "Pods/", "*.pb.go", "*.pb.gw.go", "*.pb.cc", "*.pb.h", "*_pb2.py", "*_pb2.pyi", "*_pb2_grpc.py", "*_pb.js", "*_pb.ts", "*_pb.d.ts", "zz_generated.*", "*_generated.go", "*.gen.go", "*.gen.ts", "*.generated.*", "*.g.cs", "*.g.dart", "*.freezed.dart", "*.designer.cs", "*.min.js", "*.min.css", "*.map"]` | Files and folders that are generated or vendored, as patterns of `.gitignore`: they [weigh nothing](../guide/codex/the-index.md#generated-and-vendored-code) in the Index. The lockfiles of [`[editor.changes]`](#editorchanges) count too |

## `[editor.codex.animations]`

Each value is `true`, `false` or `"auto"`, which is on except under SSH and on the Linux console.

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `opening` | boolean or string | `"auto"` | [The book](../guide/codex/README.md#the-book) that opens while Codex first reads a repository; `false` shows [the plain screen](../guide/codex/README.md#the-plain-screen) |
| `minimap` | boolean or string | `"auto"` | Glides and cross-fades of the minimap |
| `atlas` | boolean or string | `"auto"` | Glides of the Atlas |
| `archive` | boolean or string | `"auto"` | The play of the history when the [Archive](../guide/codex/archive.md) opens |

## `[editor.debugger]`

See [Playback](../guide/debugging/playback.md) and [The debug panel](../guide/debugging/panel.md).
These are the values a session starts with.

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `speed` | number | `2.0` | Lines per second of playback; the nearest of 0.5, 1, 2, 3, 5, 8, 12, 18 and 25 is used |
| `follow` | string | `"own"` | The code playback enters: `"own"` (yours), `"lib"` (libraries too) or `"std"` (the runtime too). `"lib"` and `"std"` are unfinished and very slow |
| `capture-depth` | integer or string | `3` | Levels of variables recorded below each scope at each stop, or `"unlimited"` |
| `capture-collection` | integer or string | `100` | The most children of one variable recorded, or `"unlimited"` |
| `history` | integer or string | `2000` | Stops kept for rewinding. `0` records nothing; or `"unlimited"` |
| `capture-memory` | integer or string | `4096` | Bytes of each open memory view recorded at each stop. `0` records none; or `"unlimited"` |
| `time-labels` | boolean | `true` | Shows the [time per line](../guide/debugging/playback.md#time-per-line) at the end of the lines that ran |
| `time-threshold` | number | `1.0` | Lines that took less than this many milliseconds, without the debugger's own cost, get no label |
| `thread-cursors` | boolean | `true` | Draws every thread as a [cursor](../guide/debugging/debug-mode.md#thread-cursors) on its line, in debug mode |
| `engine` | string | `"breakpoints"` | How playback advances: `"breakpoints"` (a hidden breakpoint on each line) or `"stepping"` |
| `line-record` | integer or string | `1000000` | Line hits of all threads kept for the timeline, or `"unlimited"` |
| `panel` | table | `see below` | The debug panel's window: see [`[editor.debugger.panel]`](#editordebuggerpanel) |

## `[editor.debugger.panel]`

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `position` | string | `"bottom"` | The edge the panel opens along: `"bottom"`, `"top"`, `"left"` or `"right"` |
| `size` | integer | `33` | Its size in percent of the editor, kept between 10 and 90 |

## `[editor.workspace-trust]`

These settings are read from your configuration file only. See [Workspace
trust](../guide/workspace-trust.md).

| Setting | Type | Default | What it does |
| --- | --- | --- | --- |
| `level` | string | `"servers"` | What a workspace may do before you trust it: `"none"`, nothing; `"servers"`, start the language servers and debuggers that your configuration names; `"insecure"`, everything |
| `prompt` | boolean | `true` | Asks about an untrusted workspace when you open a file in it. When off, only the `[⚠]` mark shows it |
| `trusted` | list of strings | `[]` | Glob patterns of folders that are trusted entirely. Prefer `:workspace-trust`, which notices when the workspace's configuration changes |
