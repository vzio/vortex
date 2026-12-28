# Queries

A query is a file of patterns over the syntax tree of a [grammar](../languages.md#grammars). Queries
are what turn a tree into colours, indentation, text objects and symbols. They are written in the
[tree-sitter query
language](https://tree-sitter.github.io/tree-sitter/using-parsers/queries/index.html).

## The kinds of queries

| File | What it gives | Page |
| --- | --- | --- |
| `highlights.scm` | Colours | [Highlights](highlights.md) |
| `injections.scm` | A language inside another, such as code in Markdown | [Injections](injections.md) |
| `locals.scm` | The same colour for a local name and its uses | [Locals](locals.md) |
| `indents.scm` | The indentation of new lines | [Indents](indents.md) |
| `textobjects.scm` | Functions, arguments and the like as text objects and motions | [Text objects](text-objects.md) |
| `tags.scm` | Symbols without a language server | [Tags](tags.md) |
| `lives.scm` | What is done with types and values, for Codex | [Lives](lives.md) |
| `steps.scm` | What a function does, for Codex | [Steps](steps.md) |
| `rainbows.scm` | A colour for each depth of brackets | [Rainbow brackets](rainbow-brackets.md) |

## Where they are

The queries of a language are in `queries/LANGUAGE/` in a [runtime folder](../files.md). `LANGUAGE`
is the `name` of the language, not of its grammar.

To change a query, copy it to `~/.config/vortex/runtime/queries/LANGUAGE/` and edit the copy. A file
there takes the place of the built-in file of the same name. The other files still come from the
built-in folder.

## Inheriting

A query can take in the query of another language:

```scheme
; inherits: c
```

The line is replaced by the same file of the named language. Several languages are separated by
commas, as in `; inherits: html,css`. A name here can have lowercase letters, `_`, `-`, `(` and `)`.
Digits are not accepted.

## Checking them

`vx --health LANGUAGE` says which query files a language has, apart from injections and locals. It
looks only for the language's own files.

```sh
vx --health rust
```

A query that does not compile is reported in the [log](../files.md), and what it gives is missing.
These commands show what Vortex sees:

| Command | What it shows |
| --- | --- |
| `:tree-sitter-subtree` (`:ts-subtree`) | The syntax tree of the smallest node around the selection |
| `:tree-sitter-highlight-name` | The highlight that the character under the cursor has |
| `:tree-sitter-scopes` | The kinds of the nodes around the cursor |
| `:tree-sitter-layers` | The languages of the layers at the cursor |

`:config-reload` reads the queries again.

If you work on Vortex, `cargo xtask query-check` compiles the queries of the built-in languages: see
[Testing](../../development/testing.md#the-checks-of-cargo-xtask).
