# Indents

`indents.scm` says how deep a new line is indented. It is used when you press `ret`, `o` or `O`, if
`editor.indent-heuristic` is `tree-sitter` or `hybrid` (see
[`[editor]`](../configuration.md#editor)).

With `hybrid`, the default, the query gives the difference between the new line and an existing
line, and Vortex adds it to the indentation that the existing line has. With `tree-sitter`, the
query gives the whole indentation. Use `tree-sitter` while you write a query, so that mistakes show:

```text
:set indent-heuristic tree-sitter
```

## How the level is counted

A line is indented one level for each `@indent` node that contains it, not counting a node that
starts on that line. Nodes that start on the same line count once together, so a chain of method
calls does not step further right with each call.

```scheme
(block) @indent

[
  "}"
  ")"
] @outdent
```

## Captures

| Capture | What it does |
| --- | --- |
| `@indent` | Indents the lines that the node contains |
| `@outdent` | Takes one level off the line on which the node begins, usually a closing bracket |
| `@indent.always` | Like `@indent`, but nodes that start on one line each count |
| `@outdent.always` | Like `@outdent`, but each counts |
| `@align` | Aligns the lines inside the node with the start of the `@anchor` of the same pattern |
| `@anchor` | The column for `@align`. A pattern with `@align` has exactly one |
| `@extend` | Also covers the following lines that are indented more than the line the node starts on |
| `@extend.prevent-once` | Stops the next `@extend` around the node, as after a `return` in Python |
| `@opaque` | Lines that begin inside the node keep their indentation, as in a multi-line string |

A node with both `@indent` and `@outdent` adds nothing.

`@extend` is for languages without closing brackets:

```scheme
(function_definition) @indent @extend
(return_statement) @extend.prevent-once
```

## A body without braces

`(#set! "scope" "header")` makes an `@indent` begin at the line of the node's parent, so that the
node's own first line is indented. Use it for a body that has no braces:

```scheme
(if_statement
  consequence: (_) @indent
  (#not-kind-eq? @indent "compound_statement")
  (#set! "scope" "header"))
```

`header` is the only scope.

## Predicates

Besides the standard [predicates](highlights.md#predicates), indent queries have these:

| Predicate | True when |
| --- | --- |
| `(#not-kind-eq? @a "kind")` | The node is not of that kind |
| `(#same-line? @a @b)` | Both start on the same line |
| `(#not-same-line? @a @b)` | They start on different lines |
| `(#one-line? @a)` | The node spans one line |
| `(#not-one-line? @a)` | The node spans more than one line |

## Injected languages

Inside an [injected](injections.md) part, the query of that language is used, on top of the
indentation at which the part begins.

## Testing

`cargo xtask indent-check LANGUAGE` checks the queries of a built-in language against an indented
file in `tests/indent/`: see [Testing](../../development/testing.md#the-checks-of-cargo-xtask).
