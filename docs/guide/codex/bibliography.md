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
| Package outside the repository | Imported by, Used, Available |
| Module of a package | Available |
| Type of a package | Members |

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
| Used, Available | [The parts of a package](#dependencies) that the repository uses, and all that it offers |

Entries are ordered by weight, as in the rest of the Index, except for Dependencies, Used and the
files that import a package (most places first), Available (modules, then types, then the rest, each
by name), Changes with (most shared commits first) and References (the files with the most references
first, and by line within a file).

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
| An entry of Available, or a member of a type of a package | Opens its source in the editor |
| A document in `Folios` | Opens it at its first mention of the item |
| A symbol of this file, or a member of this type | Opens the editor at its line |

`ga` goes back to where you were.

## Dependencies

A package is code outside the repository that a file imports, named after the folder that holds its
`Cargo.toml`, `package.json` or other root file. Packages installed in a folder of the repository
that git ignores or that is hidden, such as `node_modules` or `.venv`, count as outside. Go into one
to see:

- **Imported by**: the files of the repository that import it;
- **Used**: the parts of it that the repository uses, with the number of places;
- **Available**: what it offers from outside: modules, types, functions, macros and constants.

```text
Imported by (1)
1 ■ main.rs - src/, 3 sites
Used (10)
01 ■ sleep - 2 places
02 ■ spawn - 2 places
03 ■ mpsc - 1 place
v 7 more
Available (16)
01 ■ fs - Asynchronous file utilities.
02 ■ io - Traits, helpers, and type definitions~
06 ■ sync - used, Synchronization primitives for~
09 ■ join() - macro_rules! join
13 ■ spawn - used, fn(F) -> JoinHandle<~
```

`ret` on a used part asks the language server for its documentation. No network is used.
`:codex-browse PACKAGE` opens a package directly, with the cursor in Available. The name may leave
out the version, or be the one that an import has: `golang-lru/v2` and
`github.com/hashicorp/golang-lru/v2` both find `golang-lru/v2@v2.0.7`. If Codex does not
know it yet, you see the dependencies of the current file until an answer names the package.

While Codex looks for the package, the first line says `looking for PACKAGE`.

### What a package offers

`l` on an entry of Available goes into the package: a module lists its own contents under Available,
and a type its public methods and fields under Members. A card shows the signature and the first line
of the documentation. `ret` opens the source at the definition. An entry whose place Codex does not
find stays listed, and `ret` says so.

An entry marked `used` is used by the repository, or holds something that is. The standard library of
a language is a package like any other.

The list is asked for when the section is on the screen, one level at a time, and kept until you
quit. The names arrive first, then what they say. It has no part in the weights and the numbers of
the other sections, the Atlas and the search leave out what is only offered, and a
[Folio](folios.md) does not take it.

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
| `none, 3 not resolved` | The server did not say where 3 of the file's imports lead |
| `loading...` | The answer has not come yet |
| `starting NAME...` | The language server is starting |
| `no rust server running`, `open a .rs file, or`, `see vx --health rust` | No language server for the language runs. The second line is left out when opening a file would not help |
| `no rust server configured` | [`languages.toml`](../../reference/languages.md) has none for the language |
| `NAME doesn't answer calls` | The server runs, but does not offer this |
| `the workspace isn't trusted` | Language servers do not start in an [untrusted workspace](../workspace-trust.md) |
| `language servers are off` | `editor.lsp.enable` is `false` |
| `no answer` | The request failed. Codex asks again when you go into the item, or come back to it |
| `NAME doesn't answer completions` | The server cannot list what a package offers |
| `only the imported` | Available lists the modules that the repository imports. The package may have others |
| `no place in the repository`, `to ask at` | No import of the package leads the server to it, so it cannot be asked what the package offers |
| `its place in the package`, `isn't known` | The source of the type was not found, so its members are not listed |
| `no git history`, `off (history-commits = 0)` | Changes with has no history to read |

Implementations and References are left out altogether when no running server answers them.

## Limitations

- The sections are as complete as the answers of the language server. See [Where the facts come
  from](facts.md#what-the-language-server-does-not-know).
- Available lists what the server completes after the package's name in a file that imports it. A
  package whose modules are imported by strings of their own, such as the standard library of Go,
  lists only the modules that the repository imports, and says `only the imported`.
- The members of a type of a package are those that the file of its definition gives it. Methods that
  come from an interface, or are written in another file, are not listed.
- References can take long in a large repository. They are asked for one symbol at a time, and only
  while you look at it.
- Moves and renames of files are not followed in the history.
