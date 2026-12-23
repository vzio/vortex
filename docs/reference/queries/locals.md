# Locals

`locals.scm` tracks the names that are defined in a file, so that each use of a local name has the
colour of its definition. A parameter then looks the same where it is used as where it is declared.

```scheme
[
  (function_item)
  (block)
] @local.scope

(parameter
  pattern: (identifier) @local.definition.variable.parameter)

(identifier) @local.reference
```

## Captures

| Capture | What it is |
| --- | --- |
| `local.scope` | A node that holds definitions of its own |
| `local.definition.SCOPE` | A name that is defined. `SCOPE` is the [highlight](highlights.md) that its uses take |
| `local.reference` | A use of a name |

A reference takes the highlight of the nearest definition of the same text, looking in its own scope
and then in the ones around it. Only a definition that comes before the reference counts. If the
theme styles no scope for the definition's highlight, the reference keeps its own colour.

Add `(#set! local.scope-inherits false)` to a `local.scope` pattern to make it a scope that does not
see the definitions around it.

## Cancelling a reference

A pattern of `locals.scm` that captures a node with any other name than these three cancels a
reference on the same node, if it is below the `@local.reference` pattern. The node keeps the colour
that `highlights.scm` gave it. Use it for identifiers that look like a use of a name but are not
one:

```scheme
(field_expression
  field: (field_identifier) @_not_a_reference)
```

As in [highlights](highlights.md), a pattern that is further down takes precedence.
