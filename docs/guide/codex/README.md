# Codex

Codex is a map of a repository: its folders, its files, their types and functions, and what connects
them. Use it to find your way in code that you do not know, and to see what a change touches.

Press `V` in a source file:

```text
src
■ greeter      ┌ 1 render/ ───────────────────────────┐ Symbols (2)
■ src/         │ 3 files, 21 loc                      │ 1 ■ Session - 2 methods
               ├ 2 session.rs ────────────────────────┤ 2 ■ message - 0 callers
               │ 30 loc, 3 functions, 1 type          │ Imports (3)
               ├ 3 args.rs ───────────────────────────┤ 1 ■ mod.rs - .../src/render/
               │ 15 loc, 1 function, 1 type           │ 2 ■ plain.rs - .../src/render/
               ├ 4 main.rs ───────────────────────────┤ 3 ■ style.rs - .../src/render/
               │ 11 loc, 1 function                   │ Imported by (1)
               └──────────────────────────────────────┘ 1 ■ main.rs - .../src/
                                                        Dependencies
                                                          none
                                                        Changes with (1)
                                                        1 ■ args.rs - src/, 4 of 4 commits


session.rs  src/session.rs  30 loc  imports 1 in, 3 out
 NOR  codex greeter                                                                   index, folder
```

`j` and `k` move, `l` goes into the item under the cursor, `h` goes back out, and `ret` on a file or
a function opens it in the editor.

## The parts of Codex

| Part | What it is for | Page |
| --- | --- | --- |
| Index | The first view: three columns of what is where, the heaviest first | [The Index](the-index.md) |
| Bibliography | The sections of a file or a symbol: imports, callers, references, dependencies | [The Bibliography](bibliography.md) |
| Minimap | The picture beside the columns that follows the cursor | [The minimap](minimap.md) |
| Atlas | The whole repository as one picture, on `e` | [The Atlas](atlas.md) |
| Archive | The history of the repository, on `a` or `:archive` | [The Archive](archive.md) |
| Folio | A page with only the files and symbols you choose, and the relations among them | [Folios](folios.md) |
| Folio documents | Folios kept in Markdown files, with your own text and live code | [Folio documents](folio-documents.md) |
| Shell blocks | Commands in a Folio document, run where they stand | [Running commands](running-commands.md) |

[Where the facts come from](facts.md) says what Codex asks language servers for, what it does
without one, and what it costs.

## Opening it

| Key or command | Where it opens |
| --- | --- |
| `V` | At the file of the buffer, on the function under the cursor. In a Markdown buffer, `V` shows the [page](../markdown/render-mode.md) instead |
| `space V` | At the folder of the file: the closest one with at least two entries |
| `:codex` | At the repository of the buffer, or of the working directory |
| `:codex PATH` | At a file or a folder |
| `:archive`, or `a` in Codex | The [Archive](archive.md), the history of the repository |
| `:codex-browse` | At the file of the buffer, in its [dependencies](bibliography.md#dependencies) |
| `:codex-browse PACKAGE` | At a package outside the repository. The name is completed from those that Codex knows |
| `c` on the [dashboard](../dashboard.md) | At the repository |
| `vx --codex`, `vx -C`, with or without a path | The same, at startup |

The commands for key bindings are `codex_view` and `codex_folder`.

Codex covers the focused window, and the window comes back as it was when Codex closes. It is a
[screen](../windows-and-screens.md): window keys, pickers and `:` work in it.

The repository is the nearest folder, from the file upwards, that contains `.git`, `.svn`, `.jj` or
`.vortex`.

## Keys everywhere in Codex

| Key | What it does |
| --- | --- |
| `e` | Switches between the Index and the Atlas |
| `a` | Opens the [Archive](archive.md), with its map on the item under the cursor |
| `s` | Finds a file or a symbol by name, with completion |
| `ga` | Goes back to the last place in Codex |
| `f`, `b`, `U`, `C`, `O`, `I`, `F` | Send to the [Folio](folios.md#sending-items) and show it |
| `V` | Leaves Codex |
| `?` | Lists the keys |

The [Index](the-index.md#keys) and the [Atlas](atlas.md#keys) have keys of their own.

The line above the statusline describes the item under the cursor: its name and path, its lines of
code, its imports, or its callers and callees, and its signature. It says
`possibly incomplete (N sites)` when some calls or imports in the text were not resolved by the
language server. The first line, after the path of the item in the centre, says what is still
loading.

## Settings

[`[editor.codex]`](../../reference/configuration.md#editorcodex) decides whether Codex starts
language servers and how much history it reads, and
[`[editor.codex.animations]`](../../reference/configuration.md#editorcodexanimations) whether the
minimap and the Atlas move smoothly and the [Archive](archive.md#playing-the-history) plays. The
colours are the `ui.codex.*` [scopes](../../reference/themes.md#scopes).

## Limitations

- Codex shows one repository at a time.
- A file inside a [submodule](facts.md#submodules) belongs to the repository of the submodule:
  opening Codex on it opens that repository.
- `:codex-browse` without a name works from a buffer, not from Codex itself.
