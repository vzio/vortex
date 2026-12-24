# Soft wrap

Soft wrap shows a line that is wider than the window on several rows. It changes only the screen:
the file keeps one long line.

To turn it on for every file:

```toml
[editor.soft-wrap]
enable = true
```

```text
    1  # Title
    2
    3  This is a long paragraph of prose that goes on and
       ↪ on. This is a long paragraph of prose that goes on
       ↪ and on.
    4
    5  | name | description of the thing that is being descr
    6  | ---- | ---- | ---- |
    7  | alpha | a very long description that will not wrap
```

The paragraph wraps, and the table does not.

## Keys and commands

| Key | Command | What it does |
| --- | --- | --- |
| `j`, `k` | `move_visual_line_down`, `move_visual_line_up` | Move by rows on the screen |
| `gj`, `gk` | `move_line_down`, `move_line_up` | Move by lines of the file |
|  | `:toggle soft-wrap.enable` | Turns soft wrap on or off until the configuration is read again |
|  | `:reflow` | Breaks the selected text into lines of a given width, in the file |

## Which files wrap

Soft wrap is off by default. A language can set its own value in `languages.toml`, and the
language's value wins over `[editor.soft-wrap]`.

| Files | Soft wrap |
| --- | --- |
| Markdown | On, except tables, code blocks and a few other blocks |
| Ink | On |
| QMV | Off |
| Everything else | As `[editor.soft-wrap]` says |

Because the language wins, `enable = false` in your configuration, and
`:set soft-wrap.enable false`, do not unwrap a Markdown file. Change it in your own
`languages.toml`:

```toml
[[language]]
name = "markdown"
soft-wrap = { enable = false }
```

Soft wrap has no effect in a window 10 columns wide or narrower, or in the lines of a terminal.

## Lines that stay whole

Prose reads well wrapped. Tables and code do not: their lines must stay one above the other. So a
language can list kinds of syntax tree node whose lines are never wrapped, in `soft-wrap.except`.

- Each such line stays on one row and runs past the right edge, as without soft wrap.
- These lines scroll sideways together. Moving the cursor far to the right along one shifts every
  unwrapped line on the screen by the same amount, so the rows of a table stay aligned. Wrapped
  lines stay at the left edge.
- When the cursor goes to a wrapped line, the offset returns to zero. It comes back as soon as the
  cursor needs it in an unwrapped line.

With soft wrap off, all lines scroll sideways together.

Markdown keeps tables, fenced and indented code blocks, HTML blocks and the YAML or TOML front
matter whole:

```toml
[[language]]
name = "markdown"
soft-wrap = { enable = true, except = ["pipe_table", "fenced_code_block", "indented_code_block", "html_block", "minus_metadata", "plus_metadata"] }
```

Any language can list its own nodes, such as long string literals:

```toml
[[language]]
name = "rust"
soft-wrap = { enable = true, except = ["raw_string_literal"] }
```

`except = []` wraps everything. A language that does not set `except` takes the one of
`[editor.soft-wrap]`. A name that the grammar does not have matches nothing. To find the names of
nodes, run `:tree-sitter-subtree` with the cursor on the text.

## Wrapping at the text width

With `wrap-at-text-width = true`, lines wrap at the text width instead of at the window's edge, when
the window is wider than that. The text width is the first of these that is set:

1. `max_line_length` in [`.editorconfig`](whitespace.md#editorconfig).
2. The language's `text-width`, such as 72 for git commit messages.
3. `editor.text-width`, 80 by default.

## Reflowing text

`:reflow` changes the file: it joins the selected text and breaks it again at spaces, to lines no
longer than the text width. `:reflow 60` uses another width. Select whole paragraphs or comment
blocks first, for example with `x` or `mip`.

A block that already has two or more lines keeps their common prefix, such as `//`, `#` or `>`, on
every new line.

## Settings

[`[editor.soft-wrap]`](../reference/configuration.md#editorsoft-wrap) has `enable`, `max-wrap`,
`max-indent-retain`, `wrap-indicator`, `wrap-at-text-width` and `except`. `text-width` is in
[`[editor]`](../reference/configuration.md#editor). The mark at the start of a continuation row is
drawn with the scope `ui.virtual.wrap`; see [Themes](../reference/themes.md#scopes).

## Limitations

- Wrapping is decided line by line. A listed node that starts or ends in the middle of a line keeps
  the whole line from wrapping.
- Only nodes of the file's own language count. In Markdown, `except` of a language inside a code
  block has no effect.
- A line over 256 KiB does not wrap. It stays on one row, and the view scrolls sideways with the
  cursor.
- A [large text](files.md#highlighting-large-texts) may have no syntax tree, and then every line
  wraps.
- You cannot scroll the unwrapped lines sideways without moving the cursor, and the mouse wheel
  scrolls only up and down.
- `:reflow` on a single comment line puts the comment marker on the first new line only.
