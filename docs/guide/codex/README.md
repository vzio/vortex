# Codex

Language servers and syntax trees know an enormous amount about a codebase, and editors show almost
nothing of it. Codex mines that information and presents it in a terminal, in a way that is
comfortable to use and good to look at: what a repository consists of, what each part says it is for,
its code, who calls a function and what it calls.

A page says what is known and no more. What a language server confirms and what is only found by name
are told apart, and a page says so while a server is still at work. Use Codex to find your way in
code that you do not know, and to see what a change touches.

Press `V` in a source file, then `u` on a function to see who calls it:

```text
src/session.rs > Session > greet
 greeter         Callers  1                     7  fn main() {
  src/           main       .../src/main.rs 1   8      let args = args::parse();
   session.rs    +1 by name, unconfirmed    1   9      let mut session = session::Session::new(args.
    Session                                              name);
    greet        Callees  3                    10      for _ in 0..args.times {
                 message .../src/session.rs 1  11▌         session.greet();
                 style  .../render/style.rs 2  12      }
                 write  .../render/plain.rs 3  13      #[cfg(feature = "loud")]
                                               14      session.greet();
                 References  1                 15  }
                 main  .../main.rs, line 11 1

main  src/main.rs > main  9 loc  2 callees  fn()
 NOR  codex greeter                                                                 index, function
```

On the left is the path to `greet`. In the middle is what calls it, what it calls and what refers to
it. Beside the list is the caller, at the call. The second line under Callers is a call that the
language server does not account for, [found by its name](bibliography.md#calls-by-name).

`j` and `k` move, `l` goes into the item under the cursor, `h` goes back, and `ret` on a file or a
function opens it in the editor.

## The parts of Codex

| Part | What it is for | Page |
| --- | --- | --- |
| Index | The first view: a list of what is where, the heaviest first, with the thing under the cursor beside it | [The Index](the-index.md) |
| Bibliography | The sections of a file or a symbol: imports, callers, references, dependencies | [The Bibliography](bibliography.md) |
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
| `:codex-browse PACKAGE` | At a package outside the repository. The name is completed from those that Codex knows. When no import leads to it, Codex says so |
| `c` on the [dashboard](../dashboard.md) | At the repository |
| `vx --codex`, `vx -C`, with or without a path | The same, at startup |

The commands for key bindings are `codex_view` and `codex_folder`.

Codex covers the focused window, and the window comes back as it was when Codex closes. It is a
[screen](../windows-and-screens.md): window keys, pickers and `:` work in it.

The repository is the nearest folder, from the file upwards, that contains `.git`, `.svn`, `.jj` or
`.vortex`.

## The first time

The first time in a session that Codex opens on a repository, it has to read it. What it shows
meanwhile depends on where you come from. Afterwards Codex keeps what it has read, and opening it
again shows the Index at once.

The Index appears as soon as its first map can be drawn: the folders, the files, their lines of
code, and their [order](the-index.md#order-and-numbers) by the weights known so far. Symbols and
imports go on being read, and the first line of Codex says how far they are.

A repository that cannot be read shows `couldn't read ROOT: ERROR` in the middle of the window.

### The book

`c` on the [dashboard](../dashboard.md) and `vx --codex` open Codex with a book:

1. The text of the dashboard dissolves, and its vortex draws itself together into the emblem on the
   cover of a closed book, which carries the name of the repository. With `vx --codex` the vortex
   first grows from the middle. With `dashboard-background = "off"` there is no vortex, and the
   emblem fades in on the cover.
2. The cover opens, and pages turn while files are read. A page lists files that have been read,
   with their lines of code. Once all of them are read, it lists files whose symbols have been
   counted, with their number. A page turns only when something has been read since the one before
   it.
3. The last page that turns is the Index.

Below the book are the numbers of files, symbols and resolved imports. The book lasts at least about
1.5 seconds. When the repository takes longer to read, the last page turns as soon as the Index can
be drawn.

Any key, click, scroll or paste ends the book and also does what it does in Codex: `j` moves the
cursor of the Index at once, if the Index is there. See
[Keys before the Index](#keys-before-the-index) otherwise.

In the ASCII character set (`dashboard-charset = "ascii"` in the theme's
[effects](../../reference/themes.md#effects)), and in a theme whose colours are not all true
colours, the pages and the cover are drawn by their outlines.

### The plain screen

Everywhere else Codex shows what it reads in numbers and bars, in the middle of the window:

```text
files      ━━━━━━━━━━━━━━━━━━━━  1,204
symbols    ━━━━━━━━━━━━────────  8,310
imports    ━━━━────────────────  2,114 of 9,870
           rust-analyzer is loading the workspace
```

This is the case:

- from a buffer (`V`, `space V`, `:codex`);
- over SSH and on the Linux console, unless `editor.codex.animations.opening = true`;
- with `vx --plain`;
- with `editor.codex.animations.opening = false`;
- in a terminal smaller than 56 columns by 16 rows.

Nothing is shown during the first 200 milliseconds, so a small repository goes straight to the
Index. A bar appears only where the end is known; otherwise there is only a count. The last line
names a language server that is not ready yet. The screen gives way to the Index as soon as that can
be drawn.

### Keys before the Index

A key that acts on the Index, typed before there is one, is kept. The kept keys are pressed in order
once the Index is there. `esc` leaves Codex, or takes back a level or a number typed before it. `V`
leaves Codex, and `?` and `s` open at once.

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
| `/` | The same as `s` |

The [Index](the-index.md#keys) and the [Atlas](atlas.md#keys) have keys of their own.

`s` finds folders, files, packages, and the symbols of every code file, also of those that you have
not looked at. A name is enough: `http` finds `http.rs`. When several have the same name, the
completion shows their paths. A path, or the end of one, is found too: `net/http.rs`,
`src/net/http.rs > get`. When nothing has the name, the prompt says so, and how much is
read if Codex is not done. A package is known once an import of it is resolved, and is found by the
name that the import has, too.

The line above the statusline describes the item under the cursor: its name and path, its lines of
code, when it last changed, its imports, or its callers and callees, and its signature. It says
`possibly incomplete (N sites)` when some calls or imports in the text were not resolved by the
language server. The first line, after the path, says what is still being read, and nothing once all
of it is in.

## Settings

[`[editor.codex]`](../../reference/configuration.md#editorcodex) decides whether Codex starts
language servers and how much history it reads, and
[`[editor.codex.animations]`](../../reference/configuration.md#editorcodexanimations) whether Codex
opens with [the book](#the-book), the Atlas moves smoothly and the
[Archive](archive.md#playing-the-history) plays. The colours are the `ui.codex.*`
[scopes](../../reference/themes.md#scopes).

## Limitations

- Codex shows one repository at a time.
- [The book](#the-book) needs a terminal of at least 56 columns by 16 rows.
- The symbols counted while Codex reads a repository are those that the
  [tags queries](../../reference/queries/tags.md) name. A language without one counts none, and `s`
  finds the symbols of its files only once you have looked at them.
- A file inside a [submodule](facts.md#submodules) belongs to the repository of the submodule:
  opening Codex on it opens that repository.
- `:codex-browse` without a name works from a buffer, not from Codex itself.
