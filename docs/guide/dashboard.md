# Dashboard

The dashboard is the menu that `vx` and `vx DIR` open on. It shows the state of the project and
offers a key for each way to start.

```text
                               ╻ ╻┏━┓┏━┓╺┳╸┏━╸╻ ╻
                               ┃┏┛┃ ┃┣┳┛ ┃ ┣╸ ┏╋┛
                               ┗┛ ┗━┛╹┗╸ ╹ ┗━╸╹ ╹

                      fork of helix-editor/helix, by vzio


    PROJECT                                                           ~/demo
    branch    master
    commit    3324f5c  Add the demo
    upstream  no upstream  1 unpushed
    remote    no remote
    changes   2 untracked

    LANGUAGES                                                       11 lines
    ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
    ■ Rust               6   ■ Markdown           4   ■ Gitignore          1


 i  type    f  files    e  tree    l  history    w  watch    c  codex    q  quit
```

This is a window of 80 by 24 with `dashboard-background = "off"`. By default a vortex of characters
moves behind the panels.

## When it opens

- `vx` and `vx DIR` open on it. `vx DIR` makes `DIR` the working directory first.
- `vx FILE`, several files, `vx` reading from a pipe, `--debug`, `--codex` and `--tutor` do not.
- With `editor.dashboard = "auto"`, the default, it does not open over SSH (any of `SSH_CONNECTION`,
  `SSH_TTY` or `SSH_CLIENT` set) or on the Linux console (`TERM=linux`). `true` and `false` always
  win.
- `vx --plain` (`-p`) starts without it once.
- `:dashboard` shows it at any time, over what the editor shows.

A tmux or screen server started over SSH keeps those variables, so `vx` in it counts as remote even
when you have attached locally. A shell opened in a local tmux server before you attached over SSH
has none, so the dashboard opens there.

## Keys and commands

| Key | What it does |
| --- | --- |
| `esc` | Closes it. Nothing underneath has changed |
| `i` | Closes it and starts insert mode |
| `f` | The file picker (`space f`) |
| `e` | The [file tree](file-tree.md) (`space e`) |
| `l` | The [commit log](git/commit-log.md) (`space l`), in a git repository |
| `t` | The [worktrees](git/worktrees.md) (`:worktrees`), when the repository has others |
| `w` | [Watch mode](watch-mode.md) (`:watch`), in a git repository |
| `c` | [Codex](codex/README.md) (`:codex`); the first time, it opens with [a book](codex/README.md#the-book) |
| `q` | Quits (`:q`) |
| `:` | The command line; what the command opens closes the dashboard |

Every other key does nothing, and so does the mouse, including pasting. A picker opened with `f`,
`e`, `l` or `t` sits over the dashboard: `esc` in it returns, and opening something from it closes
the dashboard. The keys shown next to the actions are those your keymap has for the same commands.

| Command | What it does |
| --- | --- |
| `:dashboard` | Shows the dashboard again, also when `editor.dashboard` is `false` |
| `:vortex` | Shows only the vortex and the title, with no text or actions, until `esc` |

## What it shows

Outside a git repository it shows the title and the actions, without `l` and `w`. In a repository:

| Row | What it says |
| --- | --- |
| branch, commit | The branch, or `detached at` a commit, and the latest commit; `no commits yet` before the first |
| upstream | The upstream branch and `3 unpushed` or `all pushed`. Without one, `no upstream` and the commits of `HEAD` that are not on the base branch. `none while detached` |
| remote | The upstream's remote, else `origin`, else the first, with its URL, or `no remote` |
| changes | Staged, unstaged and untracked files, or `clean` |
| merge, rebase, cherry-pick, revert, bisect | An operation in progress and its conflicted files; unmerged files without an operation show as `conflicts` |
| worktrees | Up to three other worktrees, most recently changed first, with their branch and when they were last modified, such as `2h ago`; one whose folder is gone says `missing` |
| languages | A bar of each language's share of the lines, the five largest named, and the total |

Lines are counted in the files that git tracks, without binary files and without lockfiles (the
setting `editor.changes.lockfiles`). Languages are recognised by file name. Files of no known
language and languages with a small share are grouped as `other`. An error stays in its place, such
as `couldn't read`, or `3 unreadable` beside the total. A repository that cannot be opened shows no
details.

A long value takes a second row and then ends in `…`. The layout follows the window: the project and
languages are side by side from 108 columns, and stacked below that. In a small window it drops
space, then rows, then the details.

## The title

While the details are being read the title says `VX`; it opens to `VORTEX` once they are all in, and
never sooner than a second after the dashboard appears. In a small window it is drawn smaller.
`dashboard-title = false` leaves it out. A theme can use block letters instead with
`dashboard-logo = "classic"`; see [Themes](../reference/themes.md).

## The vortex

`editor.dashboard-background` sets what happens behind the panels:

| Value | The vortex |
| --- | --- |
| `grow-on` (default) | Empty at first; grows from the centre once loading ends, then keeps spinning |
| `grow` | Grows to the corners, then stops |
| `drain` | Full and spinning; once loading ends, falls into its centre and ends empty |
| `settle` | Spins while loading, then slows to a stop |
| `on` | Spins all the time |
| `static` | One still frame |
| `off` | None; the text sits on the plain background |

`load` is accepted as another name for `settle`. A window smaller than 48 by 16 has no vortex. Every
key works from the first frame, without waiting for the animation.

Over a slow connection, prefer `grow`, `settle`, `static` or `off`: `on` and `grow-on` keep
redrawing the screen while the dashboard is up, also under a picker.

## What it reads

Everything is read in the background from the folder and its repository. Nothing uses the network,
and nothing is written: there is no cache and no list of recent files. In a workspace that is not
[trusted](workspace-trust.md), the remote and upstream names are read from `.git/config` as text.

After `:cd`, or choosing a worktree, the dashboard reads the new folder.

## Settings

The settings are under [`[editor]`](../reference/configuration.md#editor): `dashboard`,
`dashboard-background` and `dashboard-title`. Lockfiles are listed in
[`[editor.changes]`](../reference/configuration.md#editorchanges). The colours are the scopes
`ui.dashboard.*`, described in [Themes](../reference/themes.md#scopes).

## Limitations

- In a very large repository, counting languages takes a while, keeps a few threads busy until it is
  done or the dashboard closes, and the title stays `VX` until then.
- The details are not refreshed while the dashboard is up. `:dashboard` reads them again.
- The actions are keys only.
- The centre of the vortex is under the panels, except in very large windows.
