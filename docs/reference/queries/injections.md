# Injections

`injections.scm` marks parts of a file that are in another language, such as a code block in
Markdown or a regular expression in a string. Each part is highlighted by its own grammar. Its
indent query, [text objects](text-objects.md), comment markers and auto pairs apply inside it.

```scheme
(fenced_code_block
  (info_string
    (language) @injection.language)
  (code_fence_content) @injection.content
  (#set! injection.include-unnamed-children))
```

## Captures

| Capture | What it is |
| --- | --- |
| `injection.content` | The text in the other language. A match with several of these is one injection |
| `injection.language` | The text names the language |
| `injection.filename` | The text is a file name, and the [file types](../languages.md#file-types) give the language |
| `injection.shebang` | The first two lines of the node are searched for a `#!` line that gives the language |

A language named by `injection.language` is matched by its `name`. If no language has that name, the
`injection-regex` of the languages is tried, and the longest match wins.

## Settings

| Property | What it does |
| --- | --- |
| `(#set! injection.language "rust")` | The language, for content that does not name one |
| `(#set! injection.combined)` | Parses all matches of the pattern as one document |
| `(#set! injection.include-children)` | Includes the text of the children of the node |
| `(#set! injection.include-unnamed-children)` | Includes the text of the unnamed children only |

Without either `include` property, the text of the child nodes is left out of the injected part.
Other `#set!` properties are errors.

```scheme
((html_block) @injection.content
  (#set! injection.language "html")
  (#set! injection.include-unnamed-children)
  (#set! injection.combined))
```

`:tree-sitter-layers` shows the languages of the layers at the cursor. The standard predicates of
tree-sitter work here as in [highlights](highlights.md#predicates).
