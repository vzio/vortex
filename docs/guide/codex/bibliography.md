# The Bibliography

The Bibliography is what a file or a symbol uses and is used by, as sections of numbered entries in
the [Index](the-index.md). Every entry is one `ret` away from being the item you look at.

With the cursor on `args.rs`, its sections are:

```text
Symbols (2)
┌ 1 parse ─────────────────────────────┐
│ 6 loc, fn() -> Args                  │
├ 2 Args ──────────────────────────────┤
│ 2 fields, 5 loc                      │
└──────────────────────────────────────┘
Imports
  none
Imported by (1)
┌ 1 main.rs ───────────────────────────┐
│ .../src/                             │
└──────────────────────────────────────┘
Dependencies (1)
┌ 1 std ───────────────────────────────┐
│ 1 site                               │
└──────────────────────────────────────┘
Changes with (1)
┌ 1 session.rs ────────────────────────┐
│ .../src/, 4 of 4 commits             │
└──────────────────────────────────────┘
```

## Sections

| Item | Its sections, in order |
| --- | --- |
| Code file | Symbols, Imports, Imported by, Dependencies, Changes with |
| Other file, such as Markdown or JSON | Changes with |
| Type | Members, Callers, Callees, Implementations (of an interface), Definition, Type definition, References |
| Function or method | Callers, Callees, Implementations (of a method of an interface), Definition, Type definition, References |
| Field or constant | Definition, Type definition, References |
| Package outside the repository | Imported by, Used |

A trait counts as an interface. Folders have no sections: they show their children. When a [Folio
document](folio-documents.md) mentions the item, a section `Folios` lists it.

| Section | What it lists |
| --- | --- |
| Symbols, Members | The types and functions of the file; the methods and fields of the type |
| Imports, Imported by | Files of the repository |
| Dependencies | [Packages outside the repository](#dependencies) that the file imports, with the number of places in the file |
| Changes with | [Files that change in the same commits](#files-that-change-together) |
| Callers, Callees | The functions that call it, and those that it calls |
| Implementations | What implements the interface or the method |
| Definition, Type definition | Where it is defined, only when that is elsewhere, as with a type alias |
| References | The functions, types or files that refer to it |

Entries are ordered by weight, as in the rest of the Index, except for Dependencies, Used and the
files that import a package (most places first), Changes with (most shared commits first) and
References (the files with the most references first, and by line within a file).

Imports and Imported by mark an entry `(cycle dependency)` when that file and this one import each
other, directly or through others.

An entry of References is the innermost function or type around the reference, listed once:
`line 42`, or `3 times, from line 42`. The heading counts the references, and says `loading...`
while more arrive.

## Going to an entry

| Entry | What `ret` does |
| --- | --- |
| An import, caller, callee, implementation or definition, or a file that changes with this one | Goes to it in Codex, among its neighbours |
| A reference | Opens the editor at the first reference in that entry |
| A dependency | Goes into the package, as `l` does |
| A used part of a package | Shows its documentation in a popup |
| A document in `Folios` | Opens it at its first mention of the item |
| A symbol of this file, or a member of this type | Opens the editor at its line |

`ga` goes back to where you were.

## Dependencies

A package is code outside the repository that a file imports, named after the folder that holds its
`Cargo.toml`, `package.json` or other root file. Go into one to see:

- **Imported by**: the files of the repository that import it;
- **Used**: the parts of it that the repository uses, with the number of places.

`ret` on a used part asks the language server for its documentation. No network is used.
`:codex-browse PACKAGE` opens a package directly. If Codex does not know it yet, you see the
dependencies of the current file until an answer names the package.

## Files that change together

Changes with lists the files that were committed together with this one: `.../src/, 7 of 12 commits`
means that 7 of the 12 commits that changed this file also changed the other.

- The newest 5000 commits reachable from HEAD count, without merges. The setting `history-commits`
  changes the number, and `0` turns the section off.
- Commits that change more than 100 files do not count.
- A file is listed when it shares at least 3 commits with this one, and at least 30% of this one's.
  So a file can list another that does not list it back.
- A renamed file starts a new history.

The history is read in the background the first time you look at a file, with its progress in the
section, and again when HEAD has moved.

## Empty sections

An empty section says why:

| Text | Meaning |
| --- | --- |
| `none` | The language server answered, and there is nothing |
| `loading...` | The answer has not come yet |
| `starting NAME...` | The language server is starting |
| `no rust server running`, `open a .rs file, or`, `see vx --health rust` | No language server for the language runs. The second line is left out when opening a file would not help |
| `no rust server configured` | [`languages.toml`](../../reference/languages.md) has none for the language |
| `NAME doesn't answer calls` | The server runs, but does not offer this |
| `the workspace isn't trusted` | Language servers do not start in an [untrusted workspace](../workspace-trust.md) |
| `language servers are off` | `editor.lsp.enable` is `false` |
| `no answer` | The request failed |
| `no git history`, `off (history-commits = 0)` | Changes with has no history to read |

Implementations and References are left out altogether when no running server answers them.

## Limitations

- The sections are as complete as the answers of the language server. See [Where the facts come
  from](facts.md#what-the-language-server-does-not-know).
- References can take long in a large repository. They are asked for one symbol at a time, and only
  while you look at it.
- Moves and renames of files are not followed in the history.
