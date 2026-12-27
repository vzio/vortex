# The Bibliography

The Bibliography is what a file or a symbol uses and is used by, as sections of numbered entries in
the list of the [Index](the-index.md). Every entry is one `ret` away from being the item you look at.

With the cursor on `write`, the only function of `plain.rs`, the list has these sections, and the
function is beside it:

```text
src/render/plain.rs
 greeter         Symbols  1                    3  /// Writes `text` on a line of its own, between `
  src/           write                5 loc 1       codes`.
   render/                                     4  pub fn write(text: &str, codes: (&str, &str)) {
    plain.rs     Imported by  2                5      let mut out = std::io::stdout().lock();
                 session.rs        .../src/ 1  6      let _ = writeln!(out, "{}{text}{}", codes.0,
                 mod.rs     .../src/render/ 2           codes.1);
                                               7  }
                 Dependencies  1
                 core                1 site 1

write  src/render/plain.rs > write  5 loc  fn(text: &str, codes: (&str, &str))
 NOR  codex greeter                                                                     index, file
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

A trait counts as an interface. Folders have no sections: they show their folders and files. When a
[Folio document](folio-documents.md) mentions the item, a section `Folios` lists it. A heading has the
number of its entries, such as `Imports  3`. `tab` goes to the next section, and [`u` and
`d`](the-index.md#going-in-and-back) go from an item to one of its sections.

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

## Calls by name

A language server does not say which calls it could not resolve: code behind a feature that is off, a
call on a value whose type it does not work out, a file it has not been told about. On the page of a
function, Codex therefore compares the server's callers with the places of the repository where
something of the function's name is called, which the syntax trees show. It asks the server about
each place that the answer does not account for:

- a place that leads to the function is one more caller;
- a place that leads elsewhere is the call of something else, and is left out;
- a place about which the server says nothing is shown as what it is: a name.

So there are two kinds of entry, and only one is confirmed:

| Where | What it means |
| --- | --- |
| Under `Callers` | The language server says that this calls the function |
| Under `+1 by name, unconfirmed` | Something of this name is called here. It may be this function, or another of the same name |

The second kind is one row until you open it:

```text
src/session.rs > Session > greet
 greeter         Callers  1                    Something called greet is called here too.
  src/           main       .../src/main.rs 1  rust-analyzer doesn't say what it is: it may be this
   session.rs    +1 by name, unconfirmed    1  one, or another with the same name.
    Session
    greet        Callees  3                    src/main.rs:14
                 message .../src/session.rs 1
                 style  .../render/style.rs 2
                 write  .../render/plain.rs 3

                 References  1
                 main  .../main.rs, line 11 1

 NOR  codex greeter                                                                 index, function
```

`l` or `ret` on the row lists the entries under it, and beside the list each is shown at its call:

```text
src/session.rs > Session > greet
 greeter         Callers  1                     7  fn main() {
  src/           main       .../src/main.rs 1   8      let args = args::parse();
   session.rs                                   9      let mut session = session::Session::new(args.
    Session      +1 by name, unconfirmed                 name);
    greet        main  .../main.rs, line 14 1  10      for _ in 0..args.times {
                                               11          session.greet();
                 Callees  3                    12      }
                 message .../src/session.rs 1  13      #[cfg(feature = "loud")]
                 style  .../render/style.rs 2  14▌     session.greet();
                 write  .../render/plain.rs 3  15  }

                 References  1
                 main  .../main.rs, line 11 1

main  src/main.rs > main  9 loc  2 callees  fn()
 NOR  codex greeter                                                                 index, function
```

While the server is loading, the row says `not checked yet`. Without a language server, nothing is
confirmed, and the places are listed at once under `By name`. They are left out where the server
tells of the function's references, which are the same places.

`Callers` without an entry says `none found`, or `none confirmed` when there are calls that may be of
this function:

- `none confirmed`: there are places by name.
- `none confirmed (2 call a namesake)`: the server says that the calls with this name are of another
  function so named, such as the method of a base class or a trait that this one overrides.
- `none confirmed (a common name)`: more than 40 places have the name.

What can still be missing:

- A call that is not written with the function's name, such as one through a variable that holds the
  function, or under another name that it was imported as.
- When more than 40 places are left unaccounted for, the name is too common to say anything about this
  function, and none of them is shown.
- Files larger than 2 MiB, and files of a language whose [tags
  query](../../reference/queries/tags.md) does not mark calls, are not searched.
- The comparison is made on the page of a function. The callers on the page of a type are the
  server's alone.

## Going to an entry

| Entry | What `ret` does |
| --- | --- |
| An import, caller, callee, implementation or definition, a file that changes with this one, or an entry found by name | Goes to it in Codex, among its neighbours |
| A reference | Opens the editor at the first reference in that entry |
| A dependency | Goes into the package, as `l` does |
| A used part of a package | Shows its documentation in a popup |
| An entry of Available, or a member of a type of a package | Opens its source in the editor |
| A document in `Folios` | Opens it at its first mention of the item |
| A symbol of this file, or a member of this type | Opens the editor at its line |

`h` goes back to where you were, and `ga` to the last place in Codex.

The code beside the list shows a caller, a reference or an importer at the call, the reference or the
import, so most entries need no `ret` to be read.

## Dependencies

A package is code outside the repository that a file imports, named after the folder that holds its
`Cargo.toml`, `package.json` or other root file. Packages installed in a folder of the repository
that git ignores or that is hidden, such as `node_modules` or `.venv`, count as outside. Go into one
to see:

- **Imported by**: the files of the repository that import it;
- **Used**: the parts of it that the repository uses, with the number of places;
- **Available**: what it offers from outside: modules, types, functions, macros and constants.

An entry of Available says after its name what it is, such as `macro_rules! join`, or the first line
of its documentation. One that the repository uses says `used`.

`ret` on a used part asks the language server for its documentation. No network is used.
`:codex-browse PACKAGE` opens a package directly, with the cursor in Available. The name may leave
out the version, or be the one that an import has: `golang-lru/v2` and
`github.com/hashicorp/golang-lru/v2` both find `golang-lru/v2@v2.0.7`. If Codex does not
know it yet, you see the dependencies of the current file until an answer names the package.

While Codex looks for the package, the first line says `looking for PACKAGE`.

### What a package offers

`l` on an entry of Available goes into the package: a module lists its own contents under Available,
and a type its public methods and fields under Members. Beside the list is what Codex knows of the entry,
such as its signature and the first line of its documentation. `ret` opens the source at the definition. An entry whose place Codex does not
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

The history is read in the background when the Index opens, with its progress in the
section, and again when HEAD has moved.

## Empty sections

A section without entries is left out, except when it has something to say: why it has nothing yet,
or nothing at all. `Callers`, `Imported by` and `References` also say when there is none.

| Text | Meaning |
| --- | --- |
| `none` | The language server answered, and there is nothing |
| `none found`, `none confirmed` | No call is known. With `none confirmed`, there are [calls by name](#calls-by-name) |
| `3 not resolved` | The server did not say where 3 of the file's imports lead |
| `loading...` | The answer has not come yet |
| `no functions in it` | A type without methods has no calls to ask for |
| `starting NAME...` | The language server is starting |
| `no rust server running`, `open a .rs file, or`, `see vx --health rust` | No language server for the language runs. The second line is left out when opening a file would not help |
| `no rust server configured` | [`languages.toml`](../../reference/languages.md) has none for the language |
| `not supported`, `NAME doesn't answer calls` | The server runs, but does not offer this |
| `the workspace isn't trusted` | Language servers do not start in an [untrusted workspace](../workspace-trust.md) |
| `language servers are off` | `editor.lsp.enable` is `false` |
| `no answer` | The request failed. Codex asks again when you go into the item, or come back to it |
| `not supported`, `NAME doesn't answer completions` | The server cannot list what a package offers |
| `only the imported` | Available lists the modules that the repository imports. The package may have others |
| `not imported here` | No import of the package leads the server to it, so it cannot be asked what the package offers |
| `its place in the package`, `isn't known` | The source of the type was not found, so its members are not listed |
| `no git history`, `off (history-commits = 0)` | Changes with has no history to read |

Implementations and References are left out altogether when no running server answers them.

## Limitations

- The sections are as complete as the answers of the language server, but for the [calls by
  name](#calls-by-name). See [Where the facts come
  from](facts.md#what-the-language-server-does-not-know).
- Available lists what the server completes after the package's name in a file that imports it. A
  package whose modules are imported by strings of their own, such as the standard library of Go,
  lists only the modules that the repository imports, and says `only the imported`.
- The members of a type of a package are those that the file of its definition gives it. Methods that
  come from an interface, or are written in another file, are not listed.
- References can take long in a large repository. They are asked for one symbol at a time, and only
  while its page is open.
- Moves and renames of files are not followed in the history.
