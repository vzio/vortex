# Steps

`steps.scm` marks what a function does: where it decides, what it calls and changes, and where it
leaves. [Codex](../../guide/codex/README.md) tells [what a function
does](../../guide/codex/bibliography.md#what-a-function-does) from it. In a language that has no
`steps.scm`, a function has the plain list of what it calls instead.

A pattern captures the whole of what it marks, and its parts in the same match. A mark that is in
another is a step in it: a call in the body of an `if` runs when the `if` says so.

```scheme
(if_expression
  consequence: (_) @body) @if
(else_clause
  (_) @body) @else

(call_expression
  function: (_) @called) @call
```

What the code says is quoted, and never put into other words: a branch begins with the text that
stands before its `@body`. A capture whose name begins with `_` is for predicates only.

**Nothing may be missing.** A test reads the fixture of each language and fails when an `if`, a
`for`, a `return`, an assignment or a call has no step. When a query misses one of the language's
words in somebody's function, the page says so under its steps.

## Captures

| Capture | What it is | Its parts |
| --- | --- | --- |
| `@function` | A function. With a `@name`, it has a page of its own; in another function, it runs when somebody calls it | `@body`; `@name`, its own or that of what it is given to |
| `@call` | A call, also of a macro or a constructor | `@called`, what stands before the arguments |
| `@exit` | What leaves the function, a loop or a case: `return`, `throw`, `break` | |
| `@fail` | An expression that ends the function when it fails, and whose last sign says so: `call()?` | |
| `@set` | Something that is there already gets a value. The whole statement | |
| `@new` | A name of the function's own gets its first value. The whole statement | |
| `@result` | The last expression of a block, or a branch that is an expression: what it is worth | |
| `@statement` | A statement that is one expression: its row says all of it, `await` and `?` too | |
| `@if` | A branch | `@body`; `@condition`, only where the text doesn't begin with a word such as `if` |
| `@else` | Another branch of the `@if`, the `@try` or the `@compiled` that it stands in: `else`, `elif`, `catch`, `finally` | `@body`; without it, all of the mark is the branch |
| `@cases` | A choice between cases. `@cases.whole` when one of them always holds | |
| `@case` | One case of the `@cases` that it stands in. `@case.falls` when it goes on into the next one unless it leaves | `@pattern`, `@body` |
| `@loop` | A loop | `@body`; `@condition`, only where it stands after the body |
| `@try` | What is tried | `@body` |
| `@maybe` | A part of an expression that runs only when what stands before it says so: the right side of `&&` | |
| `@block` | What runs here with something held or changed meanwhile: a block, `with`, `unsafe` | `@body` |
| `@compiled` | What is there only in some builds: `#[cfg(unix)]`, `#ifdef` | `@body` |
| `@now` | A function that is called where it is written. Its `@call` and `@function` may be marked too | `@body` |
| `@beside` | What runs beside the function from here on: `go` | `@body` |
| `@at-end` | What runs when the function ends: `defer` | `@body` |
| `@definition` | What is defined in a function and does nothing where it stands, such as a type | |
| `@type` | The type that a new name is given. It isn't quoted | |
| `@comment`, `@text` | A comment, and a text in quotes. Neither has steps in it | |

Two marks of the same kind on the same text are one. An `else` whose body is nothing but another
`@if` is told as `else if`.
