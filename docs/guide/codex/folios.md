# Folios

A Folio is a page on which you put a few files and symbols, and only those. It draws the relations
among them. Use it to look at one question, such as "who uses this type, and what does it call?",
without the rest of the repository.

In [Codex](README.md), go to a type and press `U` for its users, `O` for what it calls, and `F` to
go to the Folio:

```text
Folio  4 cards, 3 relations


  ┌ main.rs ───────────────┐      ┌ Session ───────── type ┐      ┌ message ─────────── fn ┐
  │ src             11 loc ├┄┄┄┄┬>│ src/session.rs   6 loc ├┄┄┄┄┄>│ src/session.rs   6 loc │
  └────────────────────────┘    ┆ └────────────────────────┘      └────────────────────────┘
                                ┆
                                ┆
  ┌ main ────────────── fn ┐    ┆
  │ src/main.rs      7 loc ├┄┄┄┄┘
  └────────────────────────┘

┄┄ uses
src/session.rs > Session · type · 6 loc · uses 1, used by 2
 NOR  folio                                                                                4 cards
```

There is one Folio in a session, in memory. It stays until you clear it, open Codex on another
repository or quit. To keep one, save it as a [Folio document](folio-documents.md).

## Sending items

An item that is on the Folio already stays as it is.

| Key in Codex | Command | What it sends |
| --- | --- | --- |
| `f` | `:folio-add` | The item under the cursor: a file, a symbol, or a package or a part of one |
| | `:folio-add PATH` | A file, or a symbol of it: `:folio-add src/session.rs > Session > greet` |
| `b` | `:folio-both` | On an entry of the [Bibliography](bibliography.md), the entry and the item that it belongs to |
| `U` | `:folio-story users` | The symbol and what refers to it, as functions or files |
| `C` | `:folio-story callers` | The symbol and its callers |
| `O` | `:folio-story callees` | The symbol and what it calls |
| `I` | `:folio-story implementations` | The interface and its implementations |

`U`, `C`, `O` and `I` also work on the Folio, on the card under the cursor. The cards arrive as the
language server answers. When there are none, Codex says so.

Codex does not have to be open, or to have been opened, for these commands. What a card needs is
asked for its files only.

In a buffer, `:folio-add` and `:folio-story` take the symbol under the cursor, or for `:folio-add`
the file when the cursor is in no symbol. Folders cannot be sent.

## The window

`F` in Codex and `:folio` show the Folio beside Codex, or in a split when Codex is not open. It is a
[screen](../windows-and-screens.md).

| Key | Command | What it does |
| --- | --- | --- |
| `h`, `j`, `k`, `l` | | Moves to the nearest card in that direction |
| `ret` | | Opens the file of the card at its line. A Codex that covers the window closes, and `ga` shows it again |
| `i` | | Shows the card in Codex |
| `d` | `:folio-remove` | Takes the card off the Folio. The command also takes a path |
| `D` | `:folio-clear` | Clears the Folio |
| `u` | `:folio-restore` | Brings back the Folio that `D` cleared. `u` again returns to the other one |
| `U`, `C`, `O`, `I` | | Brings the users, callers, callees or implementations of the card |
| `x` | `:folio-unbind` | Lets go of a [document's diagram](folio-documents.md#editing-a-diagram-in-the-folio-window) |
| `?` | | Lists the keys |
| `esc` | | Closes the window. The Folio stays as it is |

## Reading it

A card shows the name and kind of the item, its file and its lines. With up to six cards, and room
for them, the cards also show the signature and more.

| Line | Relation |
| --- | --- |
| `╌╌` | A file imports a file or a package |
| `──` | A function calls a function |
| `══` | A type implements an interface |
| `┄┄` | Any other reference, such as a file or a type that uses a symbol |
| `━━` | The type of a field or a constant |
| `┈┈` | The files change in the same commits; this line has no arrow |

The arrow points to what is imported, called, implemented or used. The styles in use are named under
the drawing. Two cards are joined by one line at most, for the relation that says the most: a call
rather than a reference.

What imports or calls is on the left, and what it uses on the right. Cards keep their places when
you add others. A page that is larger than the window scrolls, with `> N more` and the like at the
edges.

Items that are on the Folio are bold in the Index and the Atlas.

A card says `not in the code now` when Codex does not find its symbol, for example after you deleted
it. It stays, dimmed, until the symbol is back or you remove it. A card says `loading...` while Codex
reads its file, and `not found so far` when no language server or query could say what the file holds.

## Limitations

- Relations need a language server that answers for them. See [Where the facts come from](facts.md).
- Cards cannot be moved, and relations cannot be edited, in the window. In a
  [document](folio-documents.md#changing-a-diagram-by-hand) both can, as text.
- For a type, at most 32 of its methods and 32 of its fields are asked about.
- What a package only [offers](bibliography.md#what-a-package-offers) cannot be sent, until the
  repository uses it.
