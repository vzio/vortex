# Coming from Helix

Vortex is a fork of [Helix](https://github.com/helix-editor/helix), taken from its development
branch at commit
[`ba40e5474`](https://github.com/helix-editor/helix/commit/ba40e547426b0f9896c8bdc699a4ab11f2b37dbc)
(version 25.07.1). The editing model is the same, and most of your habits and all of your themes
carry over. This page lists what differs. Everything that is not here works as it does in Helix.

## Names and folders

| | Helix | Vortex |
| --- | --- | --- |
| Program | `hx` | `vx` |
| Configuration | `~/.config/helix/` | `~/.config/vortex/` |
| Log | `~/.cache/helix/helix.log` | `~/.cache/vortex/vortex.log` |
| Workspace configuration | `.helix/` | `.vortex/` |
| Runtime folder | `HELIX_RUNTIME` | `VORTEX_RUNTIME` |

Vortex runs on Linux and macOS, and not on Windows.

## Bringing your configuration

Vortex never reads the folders of Helix. When it starts without a configuration of its own and finds
one of Helix, it prints the command that copies it, once:

```sh
cp -r ~/.config/helix/. ~/.config/vortex
```

Then check three things:

- **The runtime.** If the copied folder has a `runtime` folder or link, remove it. It holds the
  grammars and queries of Helix, and would be used before those of Vortex. See
  [Installation](installation.md#the-runtime-folder).
- **The theme named `default`.** It loads `vortex`. The default theme of Helix is called `helix`.
- **Four commands that do not exist in Vortex.** A key that is bound to one of them makes the whole
  configuration invalid.

| Command in Helix | Closest in Vortex |
| --- | --- |
| `jump_backward` | `history_back` |
| `jump_forward` | `history_forward` |
| `save_selection` | `toggle_bookmark` |
| `jumplist_picker` | `history_picker`, or `bookmark_picker` |

`languages.toml` and theme files need no change. A theme of Helix styles the screens of Vortex
through the [fallbacks](../reference/themes.md#scopes) of their scopes.

## Keys that do something else

In normal and select mode:

| Key | In Helix | In Vortex |
| --- | --- | --- |
| `C-o` | Back in the jumplist | [Back in the history](../guide/history-and-bookmarks.md) |
| `C-i`, `tab` | Forward in the jumplist | The next bookmark |
| `C-s` | Saves the selection to the jumplist | Sets or removes a bookmark |
| `ga` | The last accessed file | The last place, in any file, and back again |
| `space j` | The jumplist | The bookmarks |
| `space e` | The file explorer, a picker | The [file tree](../guide/file-tree.md), at the root of the workspace |
| `space E` | The file explorer, in the folder of the buffer | The file tree, on the current file |
| `space G` | A menu of debugger commands | [Debug mode](../guide/debugging/debug-mode.md), with keys of its own |
| `x` on an empty line | Selects that line and the next | Selects [that line only](../guide/selecting.md#lines-and-the-whole-file) |
| `p`, `a` on a line break | Go to the next line | Stay on the line, [after a space](../guide/whitespace.md#line-breaks) |
| `r` over a line break | Replaces it | Keeps it |
| `ms` on whole lines | Puts the pair around the indentation and the line break | Puts it [around the text](../guide/text-objects.md#surround) |
| `q` | Plays the macro at once | Plays it [step by step](../guide/macros.md#playing), unless `macro-speed` is `0` |
| `space g` | Changes that are not staged | [All changes](../guide/git/uncommitted-changes.md) since `HEAD`, staged ones too |

In insert mode, `ret` in Markdown [continues lists and quotes](../guide/markdown/writing.md), as do
`o` and `O`.

## New keys

| Key | What it does |
| --- | --- |
| `V`, `space V` | [Codex](../guide/codex/README.md), a map of the repository. In Markdown, `V` shows the [page](../guide/markdown/render-mode.md) |
| `M` | [Move mode](../guide/editing.md#moving-lines): moves lines up and down, and selections sideways |
| `S-tab`, `gA` | The previous bookmark, the list of [history](../guide/history-and-bookmarks.md) |
| `gw` with an upper case letter | Chooses [what a label selects](../guide/moving.md#jumping-to-a-word) |
| `C-space`, `C-T` | The [scratch terminal](../guide/terminals.md), and running its last command again |
| `mo`, `]$`, `[$` | Select the output of a command and go between prompts, in a terminal |
| `C-g` | Focuses the [debug panel](../guide/debugging/panel.md) |
| `space =`, `C-w =` | The [diff](../guide/git/diff-view.md) of the file |
| `space l`, `space L` | The [commit log](../guide/git/commit-log.md), and the [history of the selected lines](../guide/git/line-and-file-history.md) |
| `space B` | [Inline blame](../guide/git/blame.md) |
| `space O` | The [diff of the commit](../guide/git/blame.md#opening-the-commit-of-a-line) that last changed the line |
| `space H` | [Inlay hints](../guide/language-servers.md#in-the-text) on and off |
| `space m` | The files that [link to this one](../guide/markdown/links.md) |
| `space i`, `space :` | Copy a diagnostic, and the [place of the cursor](../guide/editing.md#yanking-a-place) |
| `space o`, `space x` | Load a diagram of a [Folio document](../guide/codex/folio-documents.md), and [run a command](../guide/codex/running-commands.md) in one |
| `C-w T`, `C-w V` | Open a terminal, or the Markdown page, in a split |

## Commands

- `:sh` runs a command in the scratch terminal. The popup with the output, which it opens in Helix,
  is `:!`.
- `space ?` lists the commands that you ran in the session first.
- Lists that you read rather than filter, such as the commit log, open in a [normal
  mode](../guide/pickers.md#normal-mode-in-pickers), and `?` shows their keys.
- The box that lists pending keys is divided into groups.

These typed commands are new, apart from those of Codex and Folios: `:dashboard`, `:debug-memory`,
`:debug-mode`, `:delete-macro`, `:file-history`, `:git-log`, `:hex`, `:language-themes`,
`:line-history`, `:macro-watch`, `:markdown-view`, `:move-lines-down`, `:move-lines-up`,
`:practice`, `:save-macro`, `:terminal`, `:toggle-inline-blame`, `:vortex`, `:vterminal`, `:watch`,
`:worktrees` and the commands that start with `:terminal-` and `:watch-`.
[Commands](../reference/commands.md) describes them all.

## Defaults and behaviour

| What | In Helix | In Vortex |
| --- | --- | --- |
| `vx` without a file | An empty buffer | The [dashboard](../guide/dashboard.md). `--plain` or `dashboard = false` leaves it out |
| `vx FOLDER` | The file picker | The dashboard |
| Theme | Its own | `vortex` |
| Whitespace fixes on save | The whole file | [The lines that you changed](../guide/whitespace.md#only-the-lines-you-changed) |
| A file that changes on disk | Noticed when you save | [Reloaded](../guide/files.md) when you return to it, if you have not changed it |
| [Large files](../guide/files.md#large-files) | The editor waits while they are read | Read in the background |
| Binary files | Opened as text | Opened in the [hex view](../guide/hex-view.md) |
| Markdown | Opened as text | Opened as a page from the command line and the file tree, with soft wrap, and formatted when you save |
| Merge conflicts | Text | [Diagnostics](../guide/git/conflicts.md) with a severity of their own, `conflict` |
| Shown tabs and line breaks | `→` and `⏎` | `\t` and `\n` |
| `C-d`, `C-u`, `C-f`, `C-b` | Jump | [Glide](../guide/moving.md#scrolling), except under SSH |
| Statusline | | Also shows the state of the shell, the debugger and watch mode |
| Debugger | A popup of variables | A [panel](../guide/debugging/panel.md), [playback and rewind](../guide/debugging/playback.md). Breakpoints are set in debug mode |

The jumplist is split in two. [History](../guide/history-and-bookmarks.md) records by itself where
you jumped from, and bookmarks are the places that you mark.

## Settings

All settings of Helix exist, with the same names. These are new in `[editor]`: `animations`, `changes`,
`codex`, `dashboard`, `dashboard-background`, `dashboard-title`, `debugger`, `diff`, `explorer`,
`inline-blame`, `macro-speed`, `macros`, `markdown-diagrams`, `markdown-view`, `markdown-width`,
`watch-catch-up` and `whitespace-fixes`. In existing tables:

- `[editor.terminal]` also configures the terminals inside Vortex.
- `[editor.soft-wrap]` has `except`, and `[editor.whitespace.characters]` has `crlf` and `cr`. A
  whitespace character may be a string of up to four columns.
- `diagnostics` of the statusline takes the severity `conflict`, and the elements `shell`, `debug`
  and `watch` are new.
- `[keys.watch]` and `[keys.debug]` hold the keys of the two modes, and `[keys.hex]` those of the
  hex view.

In `languages.toml`, a language can have a `theme`, and a debugger `takes`, `std-paths`,
`lib-paths`, `own-paths` and `capabilities`. In a theme, the table `[effects]` is new. See
[Configuration](../reference/configuration.md), [Languages](../reference/languages.md) and
[Themes](../reference/themes.md).

## What Helix does not have

- [Git](../guide/git/README.md): diffs side by side, the log, staging, blame, past versions and
  worktrees
- [Terminals](../guide/terminals.md) in windows
- [Watch mode](../guide/watch-mode.md), which follows the changes that another program makes
- [Codex and Folios](../guide/codex/README.md)
- [Markdown pages](../guide/markdown/README.md), links between notes and backlinks
- [Saved macros](../guide/macros.md#saved-macros)
- [`:practice`](../guide/practice.md)

## Versions

Vortex has version numbers of its own. `vx --version` also names the version of Helix that it is
based on. Problems with Vortex belong in [its issues](https://github.com/vzio/vortex/issues), not in
those of Helix.
