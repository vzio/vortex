# Where the facts come from

Everything that Codex shows was found in your files, by a language server, by tree-sitter or in git.
Nothing is generated or guessed. This page says what comes from where, and what it costs.

## Sources

| Fact | Source | Without a language server |
| --- | --- | --- |
| Folders, files, sizes, lines of code | The disk. Files that git ignores are left out | The same |
| Types and functions of a file | The language server | The [tags query](../../reference/queries/tags.md) of the language |
| Imports, importers, dependencies | The query finds the imports, and the server resolves them | Only the number of imports |
| Callers, and the callees of a language without steps | The language server | None |
| [What a function does](bibliography.md#what-a-function-does) | Tree-sitter and the [steps query](../../reference/queries/steps.md), over the file of the function and, for when they call it, those of its callers | The same |
| Where a call of a step leads | The language server | By name |
| [Calls by name](bibliography.md#calls-by-name) | The tags query finds where the name is called, and the server is asked about the places that it did not report | The places by name alone |
| What is beside the list: code, comments and the words of folders and files | The disk, the open buffers and tree-sitter | The same |
| References, implementations, definitions | The language server | None |
| [The life of a type or a field](bibliography.md#the-life-of-a-type) | The language server says where it is named, and the [lives query](../../reference/queries/lives.md) what each place does | The places [by name](bibliography.md#places-found-by-name) |
| What a package offers | The language server's completion at a place that imports the package, its symbols and its hovers; the tags query says what is public | None |
| Files that change together | The git history | The same |

What a section can show depends on what the server offers and what the query captures, not on the
language. [Language support](../../reference/language-support.md) lists the queries of each
language. Imports are found in Rust, TypeScript, TSX, JavaScript, JSX, Go, C, C++ and Lua; another
language has them when its `tags.scm` captures `@import`.

Open buffers are read as they are, with unsaved changes.

## Starting the language servers

When Codex opens, it starts the language servers of the languages that it finds in the repository,
once per session, as opening a file of each language would. The usual conditions apply: the
workspace must be [trusted](../workspace-trust.md), and `editor.lsp.enable` must be on. Servers that
are not installed are skipped, and the sections that need them [say
so](bibliography.md#empty-sections).

A server that is still loading the workspace answers as if there were nothing. Codex waits until the
server has loaded it, for a minute at most, and shows `loading...` meanwhile. After a minute it asks
anyway and shows what the server finds. Where the server finds nothing, `loading...` stays. Once the
server says that it is ready, Codex asks for all of this again.

A server may load a project of the repository only when a file of it is opened, and answer meanwhile
with less than there is. While its progress says so, Codex waits and asks again.

To use only the servers that already run:

```toml
[editor.codex]
start-servers = false
```

## What it costs

Nothing runs while Codex is closed, and nothing is written to disk or sent over the network. What
Codex has found is kept in memory until you quit, so opening it again is immediate.

| Work | When |
| --- | --- |
| Reading the folders and files | When Codex first opens, and again for what has changed |
| Resolving imports | In the background, for the whole repository, the files nearest the cursor first |
| Symbols, callers, callees, references, lives | For the page that is open: the file, the type, the function or the field whose contents the list shows. Moving the cursor asks for nothing |
| What a function does | For the page that is open: who calls it, and where each of its calls leads. Opening a call asks for that call |
| What is beside the list | For the item under the cursor, in the background |
| What a package offers | When its section is on the screen, one level at a time |
| Reading the git history | When the Index first draws |

Requests that you make yourself, such as completion or going to a definition, go before those of
Codex. In a large repository, the imports can take minutes, and the language server itself can use
several gigabytes of memory.

When a file changes, in a buffer or on disk, only what Codex knew about that file is dropped and
asked for again. A repository that is cloned into the folder, and any other new file, appears when
the terminal gains the focus, or when you leave a terminal of Vortex.

## What the language server does not know

Tree-sitter sees the places in the text where something is called or imported. When the server does
not resolve all of them, the item has a ` ?` after its name, and the line at the bottom says
`possibly incomplete (3 sites)`. The entries that are shown are still true; some may be missing.

`Callers` says `none found` only when the language server has answered. Calls that it does not report
are looked for [by the function's name](bibliography.md#calls-by-name). In the Atlas, a card says
`0 callers` only when the server has answered that there are none. Before that, or when no server can
answer, the card leaves the number out. The same holds for callees and importers.

How much a server resolves differs widely. Dependencies that are not installed are not found at all.

## Submodules

A folder that holds a repository of its own, such as a git submodule, is shown as
`repository, not scanned`. Go into it to read it. Until then, no language server is asked about its
files.

## Limitations

- Without a language server there are no importers, callers or references, and the order of the
  Index uses lines of code and the number of imports. The life of a type or a field is found by
  names.
- What a function does is read from its text: a condition is quoted, not evaluated, and values are
  not followed. The [Bibliography](bibliography.md#limitations) lists what is read wrong or not at
  all.
- `typescript-language-server` finds only a part of the calls, and can take half a minute for a
  large file.
- A card in the Atlas lists the public functions of a file. In a language whose queries do not say
  what is public, it lists those at the top level.
- Public functions are not told apart from private ones in TSX, and the methods of a Java interface
  count as private.
