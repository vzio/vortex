# The Index

The Index is the view that Codex opens on: a file tree laid on its side, in three columns, with
everything numbered by weight.

With the cursor on a type, the columns are the path to it, the sections of its file, and its own
sections:

```text
src/session.rs
■ greeter      Symbols (2)                              Members (2)
■ src/         1 ■ Session - 2 methods                  ┌ 1 new ───────────────────────────┐
■ session.rs   2 ■ message - 1 caller                   │ 7 loc, fn(name: String) -> Self  │
               Imports (3)                              ├ 2 greet ─────────────────────────┤
               1 ■ mod.rs - .../src/render/             │ 5 loc, fn(&mut self)             │
               2 ■ plain.rs - .../src/render/           └──────────────────────────────────┘
               3 ■ style.rs - .../src/render/           Callers
               Imported by (1)                            none
               1 ■ main.rs - .../src/                   Callees (1)
               Dependencies                             ┌ 1 message ───────────────────────┐
                 none                                   │ .../src/session.rs               │
               Changes with (1)                         └──────────────────────────────────┘
               1 ■ args.rs - .../src/, 4 of 4 commits   References (4)
                                                        ┌ 1 main.rs ───────────────────────┐
                                                        │ .../src/, line 5                 │
                                                        ├ 2 main ──────────────────────────┤
                                                        │ .../src/main.rs, line 9          │
                                                        ├ 3 new ───────────────────────────┤
                                                        │ session.~, 2 times, from line 11 │
                                                        └──────────────────────────────────┘
Session  src/session.rs > Session  6 loc  0 callers, 1 callee  3 fields
 NOR  codex greeter                                                               index, file
```

## Keys

| Key | What it does |
| --- | --- |
| `j`, `k` | Moves down or up the middle column, from one section into the next |
| `l` | Goes into the item under the cursor: the right column becomes the middle one |
| `gg`, `ge` | The first item, the last |
| `C-d`, `C-u`, `pagedown`, `pageup` | Half a page down or up, a page down or up |
| `h` | Goes up a level |
| `ret` | On a file or a symbol, opens it in the editor at its line. On a folder, goes into it. On an entry of a section, see [The Bibliography](bibliography.md#going-to-an-entry) |
| `0` to `9` | Goes to the item with that number in the section of the cursor |
| `m` | Shows or hides the [minimap](minimap.md) |
| `space E` | Shows the item under the cursor in the [file tree](../file-tree.md), where `V` opens Codex on an entry |
| `space L` | Lists the commits that changed the file under the cursor, its [file history](../git/line-and-file-history.md). `esc` returns to Codex |
| `esc` | Drops the digits typed so far and goes back to where the cursor was, else goes up a level, and at the top leaves Codex |

The [keys of all of Codex](README.md#keys-everywhere-in-codex) work here too.

## The columns

| Column | What it holds |
| --- | --- |
| Left | The path from the repository to the item whose contents you are looking at, one line each |
| Middle | The contents of that item: the folders and files of a folder, or the sections of a file or a symbol |
| Right | The same for the item under the cursor |

The cursor is in the middle column. The columns are 14 to 32, 26 to 40 and 22 to 36 cells wide. When
there is room, the middle column continues beside itself. When there is not, a column scrolls, with
`^ N more` and `v N more` at its edges and the position of the cursor, such as `12 / 214`.

The children of a folder have no heading. Every other section has one, with the number of its
entries: `Imports (3)`. An empty section says why it is empty; see [The
Bibliography](bibliography.md#empty-sections).

## Order and numbers

Folders come first, then files, then symbols, and each kind starts with the heaviest. The weight of
an item is the number of its lines of code, its imports, and the files that import it. Items of the
same weight are ordered by size on disk, then by name.

Where the program starts weighs five times as much, and its card says `entry point`: a file or a
function that is a `main`, a script with a `#!` line, or an exported handler of requests. An entry
point with logic in it comes out on top, and one that only calls the rest stays where its size puts
it. The languages are those whose [query](../../reference/queries/tags.md) has the capture `@entry`.

Each section numbers its own items, so `1` is always the heaviest of its section. The numbers have
leading zeros when the section needs them: `01` to `45`. Type a number to move the cursor to that
item. There is no key to confirm: the cursor moves at every digit, `1` to item 1 and then `12` to item
12, so the next key acts on the item that you see. The leading zeros can be left out. While a longer
number is possible, the statusline shows the digits typed so far as `#1_`. Digits are never counts.

While Codex is still reading the repository, the order of a section can change. It is fixed as soon
as you move in the column, or once everything that weighs is known.

## What changes often

What changes often weighs more. Each commit of the last 90 days that changed a file adds to its
weight, up to twice its own weight at 30 commits. The days are counted back from the newest commit,
so a repository in which nobody works keeps its order. A commit that changed a large part of the
repository counts for nothing: more than 100 files, or more than 20 files and a quarter of them all.

Two things say so:

- The card of a file says when it last changed: `120 loc, 2 days ago`.
- The info line of an item that comes before another because of its commits says how many there are,
  from five on: `hot: 41 commits in 90 days`. Those of a folder are the commits that changed something
  in it.

The history is that of [Changes with](bibliography.md#files-that-change-together), read once, in the background.
With `history-commits = 0` nothing of it counts. A file that did not change in the commits read says
`not in the last 5000 commits`.

## How much an item shows

All items of a column have the same form, the richest one that fits the whole column:

| Form | What it shows |
| --- | --- |
| Full card | A folder: its files, lines and heaviest children. A file: its lines, symbols, imports and importers. A symbol: its kind, signature and lines |
| Compact card | The name and one line |
| Row | `1 ■ auth.rs - 124 loc` |

`loc` is lines of code: the lines that are not blank. Only files in a language with functions or
methods have lines of code. Other files, such as Markdown or JSON, and binary files show their size.

The card of a function says how long it is and how many ways there are through it, its branches and
one more: `120 loc, 34 branches`. A branch is a condition, a loop, a case, a `catch` or a boolean
operator. Those of a function inside the function are not counted. It does not weigh. The languages
are those whose [query](../../reference/queries/tags.md) has the capture `@branch`.

A file that says `6 import sites` has not had its imports resolved yet. Once they are, it says
`3 imports, 1 importer`, counted in files.

## Tests

Tests weigh nothing. They come last in their column, the longest first, with their names in the
colour `ui.codex.aside`, and keep their numbers. Everything else about them works as for any other
item.

- **Files and folders** are tests by their paths: `editor.codex.tests` lists patterns in the syntax
  of `.gitignore`, such as `tests/`, `*_test.go` and `*.spec.ts`. A list of your own replaces the
  default one.
- **Functions, classes and modules** are tests by the syntax of their language, such as `#[test]` and
  `#[cfg(test)]` in Rust. A file with code and tests in it weighs what its code weighs, and its info
  line says how many of its lines are tests: `380 loc of tests`. The languages are those whose
  [query](../../reference/queries/tags.md) has the capture `@test`.

What is in a test is a test too, and so is a folder with nothing else in it.

## Colours

The item under the cursor has the background `ui.codex.cursor`. Items on the [Folio](folios.md) are
bold in the colour `ui.codex.folio`. Kinds have no colours. See
[Themes](../../reference/themes.md#scopes).

## Marks

A file with changes that are not committed has a letter at the end of its first line, and a folder
that holds one a dot, in the letters and the colours of [the file tree](../file-tree.md#what-the-tree-shows):

```text
1 ■ src/ - 3 files, 420 loc                 ●
2 ■ main.rs - 120 loc, 2 days ago           M
```

They are read in the background when Codex opens, when a buffer is saved and when the terminal gets
the focus again. `editor.explorer.git-status` turns them off here too.

The info line of a file whose sections are empty because no language server runs for it says what to
run: `no rust server: vx --health rust`.

## Folio documents

At the top level, after the folders and files, a section `Folios` lists the [Folio
documents](folio-documents.md) of the repository with what they hold (`2 diagrams · 3 snippets`)
and, once their shell blocks have run, the results (`4 ok · 1 failed`). `ret` opens one. The right
column shows its headings, diagrams, snippets and tasks, and the minimap its first diagram. A file
or a symbol that a document mentions says so: `in 2 folios`.

## Generated and vendored code

Code that was not written in the repository weighs nothing either. It comes last and is drawn as
tests are, in the colour `ui.codex.aside`. It is:

- what the patterns of `editor.codex.generated` match, such as `vendor/`, `*.pb.go` and `*.min.js`, in
  the syntax of `.gitignore`. A list of your own replaces the default one;
- the lockfiles of `editor.changes.lockfiles`;
- the files of which git's attributes set `linguist-generated` or `linguist-vendored`. An attribute
  that is unset or `false` does not bring back what a pattern matches.

Files that git ignores are not in Codex at all.

## Limitations

- A number typed while the order still changes can land on another item than the one that had it.
- There are no counts: digits are the numbers of the items.
