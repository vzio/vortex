# Lives

`lives.scm` marks what the code does with types and values: where one is made, what keeps it, what
sets a field. [Codex](../../guide/codex/README.md) tells the [life of a type and of a
field](../../guide/codex/bibliography.md#the-life-of-a-type) from it. In a language that has no
`lives.scm`, a type or a field has the plain sections instead.

A language server says where a name is used. What each of these places does is read here: Codex looks
at the marks around the place, the innermost first.

```scheme
(field_declaration
  name: (_) @name
  type: (_) @type) @field

(assignment_expression
  left: (_) @to
  right: (_) @value) @assign
```

A pattern captures the whole of what it marks, and its parts in the same match. A capture whose name
begins with `_` is for predicates only. A pattern that is wrong for some code is worse than one that
is missing: what has no mark is told as a place that names or reads the thing.

## Captures for types

| Capture | What it is | Its parts |
| --- | --- | --- |
| `@field` | The declaration of a field, or of a form of an enum. Without `@name`, as for an embedded type, the field has the name of its type | `@name`, `@type`, `@value` |
| `@variable` | A variable or a constant. It keeps a type when it is outside of every function | `@name`, `@type`, `@value` |
| `@signature` | A type that names other types and keeps none, such as that of a function | |
| `@make` | One is made: a literal, `new Type()`, `Type()` | `@type` |
| `@make.through` | A function of a type is called on the type: `Type::new()`. It is a birth when that function gives one back | `@type`, `@name` |
| `@make.self` | One is made in the words that a type has for itself: `Self { }`, `cls()` | |
| `@own` | A block, or a method, that belongs to a type and stands outside of its declaration | `@type`; `@as`, the interface it is written for |
| `@kind` | A type is declared to be one of another: `extends`, `implements` | `@type`, that other |
| `@parameter` | A parameter with its type | `@name`, `@type` |
| `@result` | The type that a function gives back | `@type` |
| `@result.self` | A function that gives back one of its own type, in the language's words for that | |
| `@constructor` | The function that fills a new one. What it sets is no change | |
| `@end` | What the language runs when one goes: a destructor, `Drop` | `@name` |
| `@uses-up` | How a method takes the thing it is called on, when the call uses it up | |
| `@copied` | What says, over a type, that its values are copied, so that no call uses one up | |

## Captures for values

| Capture | What it is | Its parts |
| --- | --- | --- |
| `@entry` | A field gets its value where the whole is made: `name: value` in a literal | `@name`, `@value` |
| `@assign` | `to = value` | `@to`, `@value` |
| `@update` | `to += value`, `to++`, and calls that change a collection of the language itself | `@to`, `@value` |
| `@let` | A local variable gets a value | `@to`, `@value` |
| `@lend` | The place of a value is handed on, so that it can be changed there: `&mut value`, `&value` in Go | `@value` |
| `@index` | What a collection is asked with: `list[index]` | |
| `@call` | A call | `@function`, `@arguments` |
| `@looks` | A call that only looks at what it is called on, such as `len()`. Its span is that of the `@call` | |
| `@statement` | A call that nobody takes the result of: it is made for what it does | |
| `@condition` | What a branch or a loop decides by | |
| `@return` | What a function gives back | |
| `@closure` | The body of a function in a function | |

## Other captures

| Capture | What it is | Its parts |
| --- | --- | --- |
| `@import` | An import. A name in it does nothing | |
| `@comment` | A comment | |
| `@text` | A text. Codex looks there for the outside name of a field | |
| `@outside` | What gives a field a name outside of the code: a tag, an attribute, an annotation | `@value`, the text with the name |
| `@module` | The name of the package that the file says it is a part of. It tells types with the same name apart. Without it, the name of the file does | |
