# Highlights

`highlights.scm` gives text its colours. A capture is the name of a theme
[scope](../themes.md#scopes):

```scheme
(line_comment) @comment

(function_item
  name: (identifier) @function)

[
  "if"
  "else"
] @keyword.control.conditional
```

## Which colour wins

- A capture takes the style of the longest scope of the theme that begins its name. A theme that
  styles `function` but not `function.method` colours a `@function.method` as a function.
- When two patterns capture the same node, the later one in the file wins. Put general patterns
  first and particular ones after them.
- When captured nodes are nested, the innermost capture colours its part.

A capture that no scope of the theme matches leaves the text as it is.

## Predicates

A pattern can be limited by the standard predicates of tree-sitter:

| Predicate | True when |
| --- | --- |
| `(#eq? @a "text")` | The capture is the text, or equals another capture |
| `(#match? @a "^[A-Z]")` | The capture matches the regular expression |
| `(#any-of? @a "one" "two")` | The capture is one of the strings |

Each has a `not-` form, such as `#not-eq?`.

```scheme
((identifier) @constant
  (#match? @constant "^[A-Z][A-Z0-9_]+$"))
```

## Testing

Put the cursor on a character and run `:tree-sitter-highlight-name` to see which capture coloured
it. `cargo xtask highlight-check` checks queries against files with the expected captures written in
comments: see [Testing](../../development/testing.md#the-checks-of-cargo-xtask).
