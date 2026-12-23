# Folio documents

A Folio document is a Markdown file that holds [Folios](folios.md) as diagrams, together with your
own text and with pieces of code that stay tied to the source. It records the commit that it
describes, and shows what has changed since.

This is `.vortex/folios/greeting.md` as a [page](../markdown/render-mode.md):

```text
 Greeting

 pinned at b80e846

 main makes one session and greets as often as src/args.rs > parse says.

 src/session.rs:18-22 @ b80e846


      pub fn greet(&mut self) {
          self.greeted += 1;
          let text = message(&self.name, self.greeted);
          println!("{}", Plain.line(&text, &self.style));

                                  ╭┄┄┄┄┄┄┄ by way of greet ┄┄┄┄┄┄┄╮                       >
                                  ┆                               ┆                       >
    ┌ main ────────────── fn ┐    ┆ ┌ Session ───────── type ┐    ┆ ┌ message ─────────── >
    │ src/main.rs            ├┄┄┄┄┴>│ src/session.rs         ├┄┄┄┄┴>│ src/session.rs      >
    └────────────────────────┘      └────────────────────────┘      └─────────────────────>
                                                                                          >
  ┄┄ uses  ╭╯ mine
```

Folio documents are the Markdown files in the folder `.vortex/folios` of the repository, and in the
folders below it. In other Markdown files, nothing described here applies. They are meant to be
committed, and any Markdown viewer can show them.

## Commands and keys

| Key | Command | What it does |
| --- | --- | --- |
| | `:folio-save NAME` | Saves the Folio window as `.vortex/folios/NAME.md`, opens it, and binds the window to its diagram. `:folio-save!` replaces an existing document |
| | `:folio-new NAME` | Opens a new document with an empty diagram. It is written when you save |
| | `:folio-open`, `:folio-open NAME` | Lists the documents of the repository, or opens one |
| `space o` | `:folio-load` | In the source, shows the diagram under the cursor in the Folio window |
| `x` in the Folio window | `:folio-unbind` | Lets go of the diagram: your own Folio comes back |
| | `:folio-repin` | [Brings the document up to date](#bringing-a-document-up-to-date) |
| | `:folio-export`, `:folio-export PATH` | [Exports it as plain Markdown](#exporting) |
| `space x` | `:folio-run`, `:folio-run-stop` | Runs a shell block, or stops it. See [Running commands](running-commands.md) |

On the page:

| Key | What it does |
| --- | --- |
| `ret` | On a piece of code or a reference, opens the file at those lines as they are today |
| `T` | On a piece of code, switches between its text at the recorded commit and today's |
| `r` | [Runs the shell block](running-commands.md) on the reading line |

## What a document holds

The source of the example:

````markdown
# Greeting

<!-- codex: commit b80e8461c046a48f94069426981ffb9ef04f70a9 -->

`main` makes one session and greets as often as src/args.rs > parse says.

src/session.rs:18-22

```codex
codex 1
fn 0,0 src/main.rs > main
type 1,0 src/session.rs > Session
fn 2,0 src/session.rs > message
rel uses src/main.rs > main -> src/session.rs > Session
rel uses src/session.rs > Session -> src/session.rs > message
mine uses src/main.rs > main -> src/session.rs > message
  label by way of greet
  note only through Session::greet
```
````

| Part | What it is |
| --- | --- |
| Title | The first heading, or else the file name |
| Pin | The comment `<!-- codex: commit ID -->`: the commit that the document describes, with its full ID |
| Reference | `src/session.rs:18-22`, `src/session.rs:18` or `src/session.rs > Session > greet`. In a sentence it is a link. The path is relative to the repository and has no spaces. It has a `/` or an extension: `Makefile:3` at the root is plain text |
| Snippet | A reference alone on its line. The page shows the code |
| Diagram | A block of the language `codex`. A document can have several |
| Your text | Everything else |

## The pin

The first save in a git repository pins the document to HEAD. Later saves keep the pin. A pin must
be a full commit ID.

**Snippets show the code at the pin**, because that is what your text describes. Vortex follows the
lines through the commits since then and says under the snippet what happened to them:

| Caption | Meaning |
| --- | --- |
| `src/auth.rs:12-30 @ a1b2c3d` | The lines are the same today |
| `changed since a1b2c3d` | Some of the lines were changed |
| `gone since a1b2c3d` | The lines no longer exist. `ret` opens the nearest line, or the file as it was at the pin when the file is gone |

While the pin is HEAD, and you save while a file that the document names has changes that are not
committed, the pin says `+ uncommitted`, because no commit has that text. The snippets of such a
file keep a copy of their code in a block marked `captured` below the line, and say `changed` when
the file no longer holds that text.

Outside a git repository there is no pin, and snippets show the files as they are.

**Diagrams show the relations of the day they were written.** When Codex has the facts of all items
of a diagram, the drawing also marks what is different today:

| Mark | Meaning |
| --- | --- |
| A dimmed line, `gone` | The language server no longer reports this relation |
| A line labelled `new` | A relation between two of the items that the diagram does not have |
| A dimmed card | The item is not in the code |

Until then, the line under the diagram says `not compared yet`. Loading the diagram in the Folio
window asks for the facts. Opening a document asks no language server anything.

### Bringing a document up to date

`:folio-repin` pins the document to HEAD and rewrites it as if you wrote it today: snippets and
references move to where their lines are, captured text is taken again, and the relations of a
diagram are replaced with those found today. What you added yourself is kept. It is one step for `u`,
and `:w` writes it.

The facts that Codex does not have yet are asked for first. Meanwhile the line of the pin says
`repinning, 3 to load`, and nothing is changed:

- You can go on editing. The document is rewritten from the text it has when the facts are in, and
  never while you are in insert mode in it.
- `:folio-repin` again stops it.
- When a language server cannot answer, nothing changes, and the message names the files:
  `Not repinned: no answer for src/session.rs`.

## Editing a diagram in the Folio window

`space o` on a diagram, in the source or on the page, shows it in the Folio window and binds the two. The header of
the window names it, such as `greeting.md · diagram 1`, and your own Folio is set aside.

What you do in the window, or send to it from Codex, changes the text of the block. It is an edit of
the document: `u` in the document undoes it, and `:w` writes it. Edits of the block by hand show in
the window.

The relations that touch an item are written with it when you add it. When the pin is HEAD, or there
is none, every relation that is found today is written; with an older pin, the others stay as they
were.

`x`, or closing the document, brings your own Folio back.

## Changing a diagram by hand

The first line of a block is `codex 1`, the version of the format. The other lines are:

| Line | What it is |
| --- | --- |
| `fn 0,1 src/main.rs > main` | An item: its kind, its place (column, row) and its path. Without a place, Vortex finds one |
| `rel uses A -> B` | A relation that was found in the code |
| `mine uses A -> B` | A relation that you add |
| `label TEXT`, indented under a relation | Text on its line |
| `note TEXT`, indented | Text shown when the cursor is on either end |
| `hidden`, indented | Leaves the relation out of the drawing. The legend counts it |
| `# TEXT` | A comment |

The kinds of items are `file`, `type`, `interface`, `fn`, `method`, `member`, `package` and `part`.
A package is written by its name, as in `package serde`, and a part of it as
`part serde > Serialize`. The relations are `imports`, `calls`, `implements`, `uses`, `type-of` and
`changes-with`.

Your own relations are drawn with rounded corners (`╭╮╰╯`) in the colour `ui.codex.mine`, are named
`mine` in the legend, and are never compared with the code. To correct a relation that was found,
mark it `hidden` and add your own, so that both stay in the file.

A line that Vortex cannot read is kept, and reported under the diagram:
`line 7: frobs x -> y (unknown relation)`. The header of the Folio window counts these lines.

When Vortex writes a block, it orders the items by their place, and the relations with yours last.

## Exporting

`:folio-export` writes the document as plain Markdown to `NAME.export.md` beside it, or to the path
that you give, starting at the root of the repository. `:folio-export!` replaces an existing file. A
file whose name ends in `.export.md` is never a Folio document.

- Diagrams become Mermaid flowcharts. Your relations are dotted and marked `(mine)`, hidden ones are
  left out, and notes are listed below the chart.
- Snippets become code blocks under their caption, with `(changed since)` or `(gone since)` where it
  applies.
- The pin becomes the sentence `Pinned at commit b80e846.`
- Results of shell blocks are not exported.

## In Codex

The [Index](the-index.md#folio-documents) lists the documents of the repository, and the files and
symbols that they mention say so.

## Limitations

- `:folio-repin` needs Codex to be closed when it is open on another repository.
- A snippet that names a symbol instead of lines needs Codex to know the symbol, and says so when it
  does not.
- Documents are matched to files by path. A renamed file does not match its old path in a document,
  and `:folio-repin` does not change it.
- Lines are followed through the first parent of each commit. A pin that is not on that line of
  history is compared with HEAD directly.
