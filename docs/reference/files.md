# Files

This page lists the files and folders that Vortex reads and writes, and when.

The configuration, cache and data folders are `~/.config/vortex/`, `~/.cache/vortex/` and
`~/.local/share/vortex/`, on Linux and on macOS. `XDG_CONFIG_HOME`, `XDG_CACHE_HOME` and
`XDG_DATA_HOME` move them: see [Command line](command-line.md#environment-variables).

## Configuration folder

| Path | Read or written | When | What it holds |
| --- | --- | --- | --- |
| `config.toml` | Read | At startup and on reload | Your [configuration](configuration.md). `--config` names another file |
| `languages.toml` | Read | At startup and on reload | Your [languages](languages.md), over the built-in ones |
| `ignore` | Read | When files are listed or searched | Patterns, as in `.gitignore`, that pickers and searches leave out |
| `themes/` | Read | When a theme is loaded or listed | Your [themes](themes.md) |
| `runtime/` | Read and written | Read when needed; written by `vx --grammar` | A [runtime folder](#runtime-folders) of your own |
| `macros/` | Read and written | `space a`, `:save-macro`, `:delete-macro` | Your [saved macros](../guide/macros.md), one file for each language and `all.toml` |

You write `config.toml`, `languages.toml`, `ignore` and the themes yourself. Vortex creates the
folder at startup if it does not exist.

## Cache folder

| Path | Read or written | When | What it holds |
| --- | --- | --- | --- |
| `vortex.log` | Written | While Vortex runs | The log, including errors of language servers. `:log-open` opens it |

The log is added to and never emptied, so you can delete it at any time. `--log` names another file.

## Data folder

| Path | Read or written | When | What it holds |
| --- | --- | --- | --- |
| `workspace_trust/` | Read and written | When a workspace is opened, and on `:workspace-trust`, `:workspace-untrust` and `:workspace-exclude` | One file for each workspace that you have trusted or excluded: its path and, for a trusted one, a checksum of its `.vortex/` folder without the Folio documents |
| `practice.toml` | Read and written | When you open the list of exercises and solve one | Your best number of keys for each [exercise](../guide/practice.md) |
| `helix-config-hint-given` | Written | Once | A marker that the message on how to copy a Helix configuration has been shown |

`practice.toml` is written through `practice.toml.tmp` beside it. That message is shown only when
your Vortex configuration folder is missing or empty and a Helix one exists. Vortex does not read
Helix's folders.

## Runtime folders

The runtime holds what Vortex uses that is not built into the program: compiled grammars and their
sources (`grammars/`), queries (`queries/`), themes (`themes/`), the tutor (`tutor`) and the
practice exercises (`practice/`). Vortex looks for each file in these folders, in order, and takes
the first that has it:

1. `runtime/` in the configuration folder.
2. The folder that `VORTEX_RUNTIME` names.
3. The folder compiled in with `VORTEX_DEFAULT_RUNTIME`, if the build has one.
4. `runtime/` beside the `vx` program.

When Vortex is run with `cargo run`, the repository's `runtime/` comes before all of them.
`vx --grammar fetch` and `vx --grammar build` write to `grammars/` in the first of these folders,
normally `~/.config/vortex/runtime/`. `vx --health` lists the folders.

## In a workspace

The workspace's own files are in `.vortex/` at its root.

| Path | Read or written | When | What it holds |
| --- | --- | --- | --- |
| `.vortex/config.toml` | Read | At startup and on reload, if trusted | The workspace's [configuration](configuration.md#workspace-configuration) |
| `.vortex/languages.toml` | Read | At startup and on reload, if trusted | The workspace's [languages](languages.md) |
| `.vortex/ignore` | Read | When files are listed or searched | Patterns that pickers and searches leave out. Read without trust |
| `.vortex/macros/` | Read and written | As your macros, with `editor.macros = "repo"`, if trusted | The workspace's saved macros |
| `.vortex/folios/` | Read and written | When you save, open or export a [Folio document](../guide/codex/folio-documents.md) | Folio documents and their exports |

Trusting a workspace records what `.vortex/` holds, except for `.vortex/folios/`. When any other file
in it changes, the workspace's configuration is no longer loaded until you run `:workspace-trust`
again. A macro that Vortex saves keeps the trust. See [Workspace
trust](../guide/workspace-trust.md).

The first macro saved to a repository creates `.vortex/` and adds `.vortex/` to `.git/info/exclude`,
so that git ignores the folder. `.gitignore` is never changed.

## In a repository

| Path | Read or written | When | What it holds |
| --- | --- | --- | --- |
| `.git/` | Read | For the gutter, blame, diffs, logs and lists of changes | The repository |
| `.git/index` and `.git/objects/` | Written | When you [stage or unstage](../guide/git/staging.md) | The staged version of a file. Written by running `git` |
| `.git/info/exclude` | Written | With the first repository macro, as above | What git ignores only on this machine |
| `.git-blame-ignore-revs` | Read | When blame is computed | Commits that [blame](../guide/git/blame.md#ignored-revisions) passes over |

## Files you edit

Vortex writes a file when you save it (`:write` and the commands like it, or auto-save). It does not
create missing folders unless you use `:write!`. The [hex view](../guide/hex-view.md) writes the
changed bytes into the file in place. Commands of the [file tree](../guide/file-tree.md) and of the
command line create, rename, move and delete files; a deleted file does not go to a trash.

With `editor.atomic-save`, on by default, saving an existing file keeps a backup beside it, named
after the file with random characters and ending in `.bck`. The backup is removed once the file is
written, and put back if the write fails. A `.bck` file that stays means that a save was
interrupted: it holds the earlier contents. A file that has hard links or is a symbolic link is
copied to the backup and then overwritten, so that the link stays.

Vortex reads the `.editorconfig` files of the file's folder and of the folders above it, up to one
that says `root = true`, when `editor.editor-config` is on.

## Temporary folders

Each [terminal](../guide/terminals.md) uses folders in the system's temporary folder (`TMPDIR`, or
`/tmp`), which are removed with it:

| Path | Read or written | When | What it holds |
| --- | --- | --- | --- |
| `vx-terminal-*/` | Written | While the terminal runs | A socket, and the `vx` command that the shell finds. Only you can open it |
| `vortex-shell-*/` | Written | While a bash or zsh terminal runs with shell integration | The startup files of the integration |

## What is remembered

Between runs, Vortex keeps what is in the folders above: your configuration and macros, which
workspaces you trust, and your practice results. Folio documents and repository macros stay with the
workspace.

It does not keep open buffers, windows, cursor positions, undo history, the history of places and
bookmarks, registers, or the history of the command line and of searches. These last until you quit.
The system clipboard belongs to the system.

## Removing everything

To remove all that Vortex has stored for you, delete the three folders:

```sh
rm -rf ~/.config/vortex ~/.cache/vortex ~/.local/share/vortex
```

This removes your configuration, themes, macros and grammars too. Then delete the `.vortex/` folders
of your workspaces, and the `.vortex/` line that Vortex added to their `.git/info/exclude`.
