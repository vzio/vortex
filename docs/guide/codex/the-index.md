# The Index

The Index is the view that Codex opens on. It is one list of what is in a folder, a file or a type,
numbered by weight, and beside the list it shows what the cursor is on, as itself: the code of a
function, the words of a folder, the page of a document.

At the top of a repository, with the cursor on `src/`:

```text
greeter
 greeter is a small program that greets the people named on its command line.
 Starts in  src/main.rs

 greeter         src/                74 loc 1  render/     Turning a greeting into what the terminal
                 docs/               1 file 2              shows.
                 Cargo.toml           144 B 3  main.rs     Reads who to greet and greets them.
                 README.md            127 B 4  session.rs  One run of the program.
                 Cargo.lock           151 B 5  args.rs     The command line.

src/  74 loc  imports 0 in, 1 out
 NOR  codex greeter                                                               index, repository
```

`l` goes into `src/`, and `l` again into `session.rs`. The list then has the types and functions of
the file, followed by its [other sections](bibliography.md):

```text
src/session.rs
 greeter         Symbols  2                    11  impl Session {
  src/           message              7 loc 1  12      /// A session that has greeted nobody yet.
   session.rs    Session              5 loc 2  13      pub fn new(name: String) -> Self {
                                               14          Self { name, greeted: 0 }
                 Imports  2                    15      }
                 style.rs   .../src/render/ 1  16
                 plain.rs   .../src/render/ 2  17      /// Writes one greeting and counts it.
                                               18      pub fn greet(&mut self) {
                 Imported by  1                19          self.greeted += 1;
                 main.rs           .../src/ 1  20          let text = message(&self.name, self.
                                                             greeted);
                 Changes with  1               21          plain::write(&text, style(Style::Plain));
                 args.rs           .../src/ 1  22      }
                                               23  }

Session  src/session.rs > Session  5 loc  2 fields
 NOR  codex greeter                                                                     index, file
```

## Keys

| Key | What it does |
| --- | --- |
| `j`, `k` | Moves down or up the list, from one section into the next |
| `tab` | Goes to the first item of the next section, and from the last section to the first |
| `l` | Goes into the item under the cursor. On a row of [a function](bibliography.md#what-a-function-does), opens it in place |
| `u` | Shows who calls the item, imports it or refers to it |
| `d` | Shows what the item does, calls, imports or holds |
| `z` | On the page of a function, opens all of its branches and loops; again, folds everything |
| `h` | Folds what is open on the row, else goes back to where you came from, else up a level |
| `ret` | On a file or a symbol, opens it in the editor at its line. On a folder, goes into it. On an entry of a section, see [The Bibliography](bibliography.md#going-to-an-entry) |
| `gg`, `ge` | The first item, the last |
| `C-d`, `C-u` | Moves what is beside the list, half a page down or up. Without room for it, moves in the list |
| `C-f`, `C-b`, `pagedown`, `pageup` | A page down or up the list |
| `0` to `9` | Goes to the item with that number in the section of the cursor |
| `space E` | Shows the item under the cursor in the [file tree](../file-tree.md), where `V` opens Codex on an entry |
| `space L` | Lists the commits that changed the file under the cursor, its [file history](../git/line-and-file-history.md). `esc` returns to Codex |
| `esc` | Drops the digits typed so far and goes back to where the cursor was. Else goes back as `h` does, without folding anything, and at the top leaves Codex |

The mouse wheel moves what it is over: what is beside, or the cursor in the list.

The [keys of all of Codex](README.md#keys-everywhere-in-codex) work here too.

## The screen

| Part | What it holds |
| --- | --- |
| The path | On the left, from the repository to the item whose contents the list shows, one line each |
| The list | The folders and files of a folder, or the sections of a file, a type, a function or a field |
| Beside the list | What the cursor is on |

The path is shown on a screen at least 100 columns wide, and on the page of a function
[with steps](bibliography.md#what-a-function-does) at least 136, so that the steps have room. A
narrower screen has the list and what is beside it, and one narrower than 60 columns has only the
list.

The first line names the item whose contents the list shows. While Codex is still reading, it says
what, such as `rust-analyzer is still loading`, `reading the code, 1204 of 3170 files` or
`reading who imports what, 246 of 507 files`. When X

At the top of the repository, a band above the list has the first sentence of the README, or of the
manifest's description, and `Starts in` with the files where the program starts. It is shown on a
screen more than 14 rows high.

A list that does not fit scrolls. Its last row says how much is above and below, as `^ N more` and
`v N more`, and where the cursor is in its section, such as `1 / 49`.

## Rows

A row has the name, then one fact at the right, then the number of the item at the edge.

| Item | The fact |
| --- | --- |
| Folder | Its lines of code; without any, the number of its files; `not scanned` for a [submodule](facts.md#submodules) that has not been read |
| File | Its lines of code; without any, its size |
| Function or type | Its lines of code |
| A field, constant or module of one line | What it holds, such as `module`, or nothing |
| Entry of a [section](bibliography.md) | Where it lives |

`loc` is lines of code: the lines that are not blank. Only files in a language with functions or
methods have lines of code.

A file with changes that are not committed has a letter in the cell before its name, and a folder
that holds one a dot, in the letters and the colours of [the file
tree](../file-tree.md#what-the-tree-shows). They are read in the background when Codex opens, when a
buffer is saved and when the terminal gets the focus again. `editor.explorer.git-status` turns them
off here too.

## Beside the list

| Under the cursor | What is shown |
| --- | --- |
| Function, field or constant | The comment over it and its code, highlighted, with line numbers |
| Type | The same, and the first lines of its methods that are written elsewhere in the file, as in an `impl` block of Rust. In a type of more than 60 lines, the bodies of methods are left out |
| File of code | What the file says it is for; the files and packages that use it, that it uses and that change with it; then what it defines, by first lines, each with the first sentence of its comment |
| Folder | What the folder says it is for, then its folders and files with what each says it is for |
| Markdown file, or [Folio document](folio-documents.md) | The page. A Folio document has its first diagram drawn |
| Other text file | Its text |
| Image or other binary file | What it is and its size, never its bytes |
| Package outside the repository, or a part of one | What Codex knows of it |
| A row of the [life](bibliography.md#the-life-of-a-type) of a type or a field | The code at the place that the row is about, with its line marked |
| A closed row of a life | What is in it, with the places. Beside Has, the declaration of the type |
| A step of [a function](bibliography.md#what-a-function-does) | The code at its line |

Constants and other definitions of one line are not shown beside a file, which says how many there
are: `and 3 more of one line`. A file without definitions is shown as its text.

Long lines wrap: code breaks after a word where it can, and the rows that continue a line are
indented. When there is more below than fits, the last row says `N more: C-d`.

When the cursor is on a [caller, a reference or an importer](bibliography.md), the code is shown at
the call or the import, and the marked lines have a bar `▌` beside their numbers. The first line of a
long function stays in sight.

### Where the words come from

Codex does not write descriptions. It shows what the repository says:

| Of | The words |
| --- | --- |
| A function or type | The comment right over it, or the documentation string inside it |
| A file | The comment at its head that is about the file |
| A folder | Its README, the description in its manifest (`Cargo.toml`, `package.json`, `pyproject.toml`, `composer.json`), or the comment at the head of the file that stands for it, such as `mod.rs` or `index.js` |

Licences, tool directives, badges and sponsors are left out. Where there are no words, nothing is
shown in their place.

## Going in and back

`l` goes into a folder, a file, a type or a function. On a function, the list has its callers and
[what it does](bibliography.md#what-a-function-does), and on a type its
[life](bibliography.md#the-life-of-a-type).

`u` and `d` go into the item under the cursor at one of its sections:

| Item | `u` | `d` |
| --- | --- | --- |
| Function or method | [Callers](bibliography.md#its-callers), listed | [What it does](bibliography.md#its-steps); Callees in a language [without steps](bibliography.md#languages-with-steps) |
| File | Imported by | Imports |
| Type | [Kept in](bibliography.md#who-keeps-it) | Has |
| Field or variable | [Set](bibliography.md#the-life-of-a-field) | Type definition |
| Package outside the repository | Imported by | Used, else Available |

Where the item does not have that section, the key does nothing. On a type or a field with a life,
where the part is missing, the cursor goes to the first part after its place. In a language [without
lives](bibliography.md#languages), `u` on a type goes to References and `d` to Members, else to
Callees, and `u` on a field goes to References.

On a row of a life, `u` and `d` act on what the row names; on a closed row, on the page itself. On a
[step of a function](bibliography.md#keys-on-the-page-of-a-function), they act on what it calls.

`h` first closes a part of a life that you opened, or folds a step of a function. Otherwise it goes
back from where `l`, `u`, `d` or `ret` on an entry led you, to the same place with the cursor where
it was, and from what a search led to. Where Codex opened, there is nowhere to go back to, and `h`
goes up a level.

## Order and numbers

Folders come first, then files, then symbols, and each kind starts with the heaviest. The weight of
an item is the number of its lines of code, its imports, and the files that import it. Items of the
same weight are ordered by size on disk, then by name. Fields, constants and other items of one line
that are not functions come last in a file.

Where the program starts weighs five times as much: a file or a function that is a `main`, a script
with a `#!` line, or an exported handler of requests. An entry point with logic in it comes out on
top, and one that only calls the rest stays where its size puts it. The languages are those whose
[query](../../reference/queries/tags.md) has the capture `@entry`.

Each section numbers its own items, so `1` is always the heaviest of its section. Type a number to
move the cursor to that item. There is no key to confirm: the cursor moves at every digit, `1` to
item 1 and then `12` to item 12, so the next key acts on the item that you see. While a longer number
is possible, the statusline shows the digits typed so far as `#1_`. Digits are never counts.

While Codex is still reading the repository, the order of a section can change. It is fixed as soon
as you move in the list, or once everything that weighs is known.

## What changes often

What changes often weighs more. Each commit of the last 90 days that changed a file adds to its
weight, up to twice its own weight at 30 commits. The days are counted back from the newest commit,
so a repository in which nobody works keeps its order. A commit that changed a large part of the
repository counts for nothing: more than 100 files, or more than 20 files and a quarter of them all.

The line above the statusline says so for an item that comes before another because of its commits,
from five on: `hot: 41 commits in 90 days`. Those of a folder are the commits that changed something
in it.

The history is that of [Changes with](bibliography.md#files-that-change-together), read once, in the
background. With `history-commits = 0` nothing of it counts.

## Tests

Tests weigh nothing. They come last in their section, the longest first, with their names in the
colour `ui.codex.aside`, and keep their numbers. Everything else about them works as for any other
item.

- **Files and folders** are tests by their paths: `editor.codex.tests` lists patterns in the syntax
  of `.gitignore`, such as `tests/`, `*_test.go` and `*.spec.ts`. A list of your own replaces the
  default one.
- **Functions, classes and modules** are tests by the syntax of their language, such as `#[test]` and
  `#[cfg(test)]` in Rust. A file with code and tests in it weighs what its code weighs, and the line
  above the statusline says how many of its lines are tests: `380 loc of tests`. The languages are
  those whose [query](../../reference/queries/tags.md) has the capture `@test`.

What is in a test is a test too, and so is a folder with nothing else in it.

## Colours

The item under the cursor has the background `ui.codex.cursor`. Items on the [Folio](folios.md) are
bold in the colour `ui.codex.folio`. Kinds have no colours. See
[Themes](../../reference/themes.md#scopes).

The line above the statusline of a file whose sections are empty because no language server runs for
it says what to run: `no rust server: vx --health rust`.

## Folio documents

At the top level, after the folders and files, a section `Folios` lists the [Folio
documents](folio-documents.md) of the repository with what they hold (`2 diagrams · 3 snippets`)
and, once their shell blocks have run, the results (`4 ok · 1 failed`). `ret` opens one. Beside the
list is its page. A file or a symbol that a document mentions says so: `in 2 folios`.

## Generated and vendored code

Code that was not written in the repository weighs nothing either. It comes last and is drawn as
tests are, in the colour `ui.codex.aside`. It is:

- what the patterns of `editor.codex.generated` match, such as `vendor/`, `*.pb.go` and `*.min.js`, in
  the syntax of `.gitignore`. A list of your own replaces the default one;
- the lockfiles of `editor.changes.lockfiles`;
- the files of which git's attributes set `linguist-generated` or `linguist-vendored`. An attribute
  that is unset or `false` does not bring back what a pattern matches.

Files that git ignores are not in Codex at all.

## Settings

[`[editor.codex]`](../../reference/configuration.md#editorcodex) has `tests`, `generated`,
`history-commits` and `start-servers`.

## Limitations

- A number typed while the order still changes can land on another item than the one that had it.
- There are no counts: digits are the numbers of the items.
- A file is read for what is beside the list up to 8 MiB, and no more than 5000 lines of a
  definition or a text are shown.
