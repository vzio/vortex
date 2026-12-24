# Command line

This page lists the arguments of `vx` and the environment variables that Vortex reads and sets.

```text
vx [FLAGS] [FILES]...
```

## Files and folders

| Argument | What it does |
| --- | --- |
| none | Opens the [dashboard](../guide/dashboard.md) or an empty buffer |
| `FILE` | Opens the file. A file that does not exist is opened empty and created when you save |
| `FILE:LINE` | Opens the file with the cursor on that line |
| `FILE:LINE:COLUMN` | Opens the file with the cursor at that line and column |
| `+LINE` | Puts the cursor of the first file on that line |
| `+` | Puts the cursor of the first file on its last line |
| `FOLDER` | As the first argument: makes it the working folder, and opens the dashboard or the file picker |

Lines and columns count from 1. An argument that names an existing file is taken as that name, even
if it ends in `:3`. Naming one file twice with different positions gives it a cursor at each.

With several files, the first is shown and the others are opened as buffers. A folder may only come
first.

When nothing is named and the standard input is not a terminal, Vortex reads it into a new buffer:

```sh
git log --oneline | vx
```

Whether the dashboard appears depends on [`editor.dashboard`](configuration.md#editor). It never
does when you name a file, or give `--plain`, `--tutor`, `--debug` or `--codex`.

## Flags

| Flag | What it does |
| --- | --- |
| `-h`, `--help` | Prints the help and quits |
| `-V`, `--version` | Prints the version, with the commit it was built from, and quits |
| `-c FILE`, `--config FILE` | Reads this file instead of your [`config.toml`](configuration.md) |
| `--log FILE` | Writes the log to this file instead of `~/.cache/vortex/vortex.log` |
| `-v` | Logs more: once for information, twice for debugging, three times for tracing. Without it, warnings and errors |
| `-w FOLDER`, `--working-dir FOLDER` | Sets the working folder, which must exist |
| `--vsplit` | Opens each file in a window of its own, side by side |
| `--hsplit` | Opens each file in a window of its own, one above the other |
| `-p`, `--plain` | Starts without the dashboard. [Codex](../guide/codex/README.md#the-first-time) opens without its book |
| `--tutor` | Opens the tutor, see [First steps](../getting-started/first-steps.md). Files named with it are not opened |
| `--watch [FOLDER]` | Starts in [watch mode](../guide/watch-mode.md), in the folder if one is given |
| `-C [PATH]`, `--codex [PATH]` | Starts in [Codex](../guide/codex/README.md), at the path if one is given |
| `--debug [PROGRAM] [-- ARGS]` | Starts in [debug mode](../guide/debugging/debug-mode.md) and launches the program. Everything after `--` is its arguments |
| `--health [CATEGORY]` | Reports on the setup and quits |
| `-g fetch`, `--grammar fetch` | Downloads the sources of the tree-sitter grammars and quits |
| `-g build`, `--grammar build` | Compiles the grammars and quits |
| `--wait` | In a Vortex terminal, returns when the files are closed |
| `--strict` | With `--grammar`: ends with an error if a grammar fails |
| `--` | Ends the flags; every later argument is a file |

Short flags that take no value can be joined: `-vvp`. `--vsplit` and `--hsplit` cannot both be
given, nor either one twice. `--watch` and `--codex` take the next argument only if it exists (for
`--watch`, only if it is a folder); otherwise it is a file to open.

## Checking the setup

`vx --health` reports on your installation. The category chooses what it reports:

| Category | Report |
| --- | --- |
| none | The configuration, language and log files, the runtime folders, the clipboard, and a table of the languages whose grammars you use |
| `all` | The same, with every language |
| `languages` | The table of the languages whose grammars you use |
| `all-languages` | The table of every language |
| `clipboard` | The [clipboard provider](configuration.md#editorclipboard-provider) |
| a language's name | That language's servers, debugger, formatter, grammar and queries |

```text
$ vx --health toml
Configured language servers:
  ✘ taplo: 'taplo' not found in $PATH
  ✘ tombi: 'tombi' not found in $PATH
Configured debug adapter: None
Configured formatter: None
Tree-sitter parser: ✓
Highlight queries: ✓
...
```

The "grammars you use" are chosen by `use-grammars` in `languages.toml`: see
[Languages](languages.md).

## Grammars

`vx --grammar fetch` needs `git`, and `vx --grammar build` needs a C and C++ compiler. They write to
`runtime/grammars/` in the first [runtime folder](files.md#runtime-folders), which is normally in
your configuration folder. A workspace's `.vortex/languages.toml` counts only if you have
[trusted](../guide/workspace-trust.md) the workspace. See
[Installation](../getting-started/installation.md).

## Inside a Vortex terminal

In a [terminal](../guide/terminals.md) of Vortex, `vx FILE` opens the file in the Vortex that runs
the terminal instead of starting another one. `vx --wait FILE` waits until you close the buffer.
`vx` with no file moves the focus to your files. Other flags are ignored, except `--help`,
`--version`, `--health` and `--grammar`, which run as usual.

## Signals

On `USR1`, Vortex reads the configuration again, as `:config-reload` does.

## Environment variables

### Where Vortex looks

| Variable | What it does |
| --- | --- |
| `XDG_CONFIG_HOME` | The parent of the configuration folder `vortex/`. Unset, `~/.config` |
| `XDG_CACHE_HOME` | The parent of the cache folder `vortex/`. Unset, `~/.cache` |
| `XDG_DATA_HOME` | The parent of the data folder `vortex/`. Unset, `~/.local/share` |
| `HOME` | Your home folder |
| `VORTEX_RUNTIME` | A [runtime folder](files.md#runtime-folders) with themes, queries, grammars, the tutor and the exercises |
| `PATH` | Where language servers, formatters, debuggers, `git` and clipboard programs are found |
| `PWD` | When it names the working folder through a symbolic link, the path is kept as you wrote it |

`XDG_` variables count only when they hold an absolute path. The folders are the same on Linux and
macOS.

`VORTEX_DEFAULT_RUNTIME` is read when Vortex is built, not when it runs: it compiles in one more
runtime folder, for packagers.

### What the terminal can do

| Variable | What it does |
| --- | --- |
| `COLORTERM` | `truecolor` or `24bit` turns on true colour |
| `TERM` | Names the terminal's capabilities (colours, underlines). `linux` also turns off the animations set to `"auto"` |
| `TERMINFO` | Where the terminal descriptions are |
| `TERM_PROGRAM`, `VTE_VERSION` | Help to detect curly underlines |
| `SSH_CONNECTION`, `SSH_TTY`, `SSH_CLIENT` | When one is set, the dashboard and animations set to `"auto"` are off |
| `TMUX` | Under tmux, the clipboard uses tmux, the debugger can open a tmux split, and the terminal's background colour is left alone |
| `WEZTERM_UNIX_SOCKET` | Under WezTerm, the debugger can open a WezTerm pane, and the clipboard uses the escape sequence on Linux |
| `WAYLAND_DISPLAY`, `DISPLAY` | Decide which [clipboard provider](configuration.md#editorclipboard-provider) is chosen |

### Terminals

| Variable | What it does |
| --- | --- |
| `SHELL` | The shell of a Vortex terminal when `editor.terminal.shell` is empty |
| `ZDOTDIR` | Where your zsh startup files are read from, in a terminal with shell integration |

### What Vortex sets for programs

Programs that Vortex starts inherit its environment. In addition, the shell of a terminal gets:

| Variable | Value |
| --- | --- |
| `TERM` | `xterm-256color` |
| `COLORTERM` | `truecolor` |
| `EDITOR`, `VISUAL`, `GIT_EDITOR` | A command that opens a file in this Vortex and waits for you to close it |
| `VORTEX_TERMINAL_SOCKET` | How `vx` run in the terminal reaches this Vortex |
| `PATH` | With a folder that holds that `vx` put first |
| `ZDOTDIR`, `VORTEX_ZDOTDIR`, `VORTEX_USER_ZDOTDIR` | Set for zsh to load the shell integration and then your own files |

A command that draws a diagram (see
[`[editor.markdown-diagrams]`](configuration.md#editormarkdown-diagrams)) gets `COLUMNS`, the width
it can use. The `git` commands that Vortex runs to stage and to fetch grammars have
`GIT_TERMINAL_PROMPT=0`, so that they never ask for a password.

Language servers get the variables that their `environment` sets in
[`languages.toml`](languages.md).
