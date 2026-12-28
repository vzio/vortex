# Tags

`tags.scm` marks the definitions of a file. It gives symbols when no language server does:

- `space s` lists the symbols of the file, and `space S` those of the workspace: see [Language
  servers](../../guide/language-servers.md#symbols).
- [Codex](../../guide/codex/README.md) and its [facts](../../guide/codex/facts.md) are built on it.

```scheme
(function_item
  name: (identifier) @name) @definition.function

(struct_item
  name: (type_identifier) @name) @definition.struct
```

## Captures

| Capture | What it is |
| --- | --- |
| `@definition.KIND` | A definition |
| `@name` | Its name. Without it, the whole definition is shown as the name |

The symbol pickers know these kinds. A definition of any other kind is not listed by them:

`class`, `constant`, `enum`, `field`, `function`, `interface`, `macro`, `method`, `module`,
`section`, `struct`, `type`, `variable`

## Captures for Codex

| Capture | What it is |
| --- | --- |
| `@doc` | What documents a definition. Codex shows it as the words of the definition when the capture is a string, such as a documentation string. Comments are taken from the captures of [highlights](highlights.md) |
| `@import` | A name that the file imports. A language server is asked where it comes from |
| `@test` | A test, whole: a function, a class, a module or a call, with its attributes where the pattern captures them. `@name`, in the same match, is its name. The match has no `@definition.KIND` |
| `@reference.call` | A call, counted when a server does not resolve calls, and where Codex looks for [calls by name](../../guide/codex/bibliography.md#calls-by-name) |
| `@entry` | Where the program starts: the name of a function, such as `main`, which marks its symbol, or, where nothing has a name, what says it, which marks only the file. A match with it has no `@definition.KIND` and no `@name`, and code injected into the file does not count |
| `@public` | A name that can be seen outside its file or module. A query that has this capture says that every other name is private |
| `@public.package` | A `@public` name that is seen only inside its package, such as `pub(crate)` in Rust. The **Available** section leaves it out |
| `@branches` | A function or method with its body, together with `@name`. Its branches are counted |
| `@branch` | A decision: a condition, loop, case, `catch` or boolean operator. It counts for the innermost `@branches` around it |

Codex counts the lines of a language as code when its query has `@definition.function` or
`@definition.method`.

## Predicates

The standard [predicates](highlights.md#predicates) work. `#strip!` and `#select-adjacent!` are
accepted and have no effect.
