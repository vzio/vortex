# Text objects

`textobjects.scm` marks the functions, types, arguments and other units of a file. They are selected
with `ma` and `mi`, and moved between with `]` and `[`. For the keys and what they do, see [Text
objects](../../guide/text-objects.md).

```scheme
(function_item
  body: (_) @function.inside) @function.around

(parameters
  ((_) @parameter.inside . ","? @parameter.around) @parameter.around)
```

## Captures

| Object | Capture names | Selected with | Moved to with |
| --- | --- | --- | --- |
| Function | `function` | `f` | `]f`, `[f` |
| Type definition | `class` | `t` | `]t`, `[t` |
| Argument or parameter | `parameter` | `a` | `]a`, `[a` |
| Comment | `comment` | `c` | `]c`, `[c` |
| Test | `test` | `T` | `]T`, `[T` |
| Entry of a list or table | `entry` | `e` | `]e`, `[e` |
| XML or HTML element | `xml-element` | `x` | `]x`, `[x` |

Each name takes a suffix:

| Suffix | What it is |
| --- | --- |
| `.inside` | The part that `mi` selects |
| `.around` | The part that `ma` selects |
| `.movement` | What the motions go to. Without it they use `.around`, and without that `.inside` |

`ma` and `mi` select the smallest captured node that contains the cursor. The motions use one of the
three captures for the whole file: a `.movement` capture anywhere in the query is used for every
pattern of that object, so a query that has one must capture it in each pattern that the motions
should visit.

A capture on several nodes, such as a run of comment lines, is one object from the first to the
last:

```scheme
(line_comment)+ @comment.around
```

Inside an [injected](injections.md) part, the query of that language is used. The standard
[predicates](highlights.md#predicates) work here.
