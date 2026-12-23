# Rainbow brackets

`rainbows.scm` marks the brackets that are coloured by depth. The feature is off until you set
`editor.rainbow-brackets` (see [`[editor]`](../configuration.md#editor)) or `rainbow-brackets` of a
[language](../languages.md#a-language). The colours come from the
[theme](../themes.md#rainbow-brackets).

```scheme
[
  (block)
  (arguments)
  (parameters)
] @rainbow.scope

[
  "(" ")"
  "{" "}"
] @rainbow.bracket
```

## Captures

| Capture | What it is |
| --- | --- |
| `@rainbow.scope` | A node that adds one level of depth |
| `@rainbow.bracket` | A bracket. It takes the colour of the depth of the scope around it |

A bracket must be a direct child of the nearest scope node. Add `(#set! rainbow.include-children)`
to a scope pattern to colour brackets that are deeper inside it:

```scheme
((type_arguments) @rainbow.scope
  (#set! rainbow.include-children))
```

The property takes no value, and it is the only one.
