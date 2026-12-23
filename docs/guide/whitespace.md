# Whitespace and line breaks

Spaces, tabs and line breaks are part of your text. This page says how Vortex treats a line break
when you edit, how to see whitespace, and what saving a file changes.

To see every space, tab and line break, add to your configuration:

```toml
[editor.whitespace]
render = "all"
```

```text
    1  fn·main()·{\n
    2  \t  let·a·=·1;···\n
    3  ····let·b·=·2;⍽x\n
    4  }\n
```

## Keys and commands

| Key | Command | What it does |
| --- | --- | --- |
| `>`, `<` | `indent`, `unindent` | Indents or unindents the selected lines |
| `J` | `join_selections` | Joins the selected lines |
|  | `:indent-style` | Shows the buffer's indentation style, or sets it |
|  | `:line-ending` | Shows the buffer's line ending, or converts the buffer to another |
|  | `:write --no-format` | Saves the text exactly as it is, without formatting or whitespace fixes |
|  | `:set whitespace.render all` | Shows whitespace until the configuration is read again |

## Line breaks

A line break is a character at the end of its line, and it behaves like a space that you can see.
You can move the cursor onto it and select it. Editing next to it never puts text on the next line
by surprise: what you type or paste at a break stays on that line.

- Inserting or pasting before the break (`i`, `P`) works at the end of the line's text.
- Appending or pasting after it (`a`, `p`) works after a space. The space is added, then the text
  follows.

With the line `foo` and the cursor on its break, pasting `bar` with `p` gives `foo bar`, and with
`P` it gives `foobar`.

| Case | What happens with `a` or `p` |
| --- | --- |
| The selection ends in a break, such as a line selected with `x` | The text goes after a space at the end of the last selected line |
| Several cursors | Each applies the rule on its own line |
| The line is empty | No space is added; the text goes on the empty line |
| The line already ends in a space or tab | No second space is added |
| The pasted text ends in a line break, such as a yanked line | It goes on the next line, as a new line |
| The file has no final line break, and the cursor is on the last character | There is no break, so `a` appends as anywhere else |

`space p` and `space P` follow `p` and `P`, with the system clipboard. In insert mode entered with
`a`, `C-r` pastes after the space. To start a new line, use `o` or `O`.

Because `A` then `esc` leaves the cursor on the break, typing `Afoo`, `esc`, `abar` gives `foo bar`,
while `Afoo`, `esc`, `ibar` gives `foobar`.

### The added space

`a` adds the space as soon as it enters insert mode, so that you see where your text goes. It stays
only if text follows it. Leaving insert mode removes it when nothing was typed after it, or when you
deleted what you typed. After `a` then `esc` the line is unchanged, the buffer is not marked as
modified, and there is nothing to undo. Otherwise, one `u` removes the space together with the text.

### Other commands on a line break

| Command | On a line break |
| --- | --- |
| `d` | Deletes it, which joins the two lines |
| `r` | Does nothing. Over a selection that contains breaks, every other character is replaced and the breaks stay. `r ret` still turns characters into breaks |
| `c`, `R` | Change or replace it like any other character |
| `ms` | Leaves the leading indentation and the final break outside the pair |

With `ms`, selecting the line `    let a = 1;` with `x` and pressing `ms(` gives `    (let a = 1;)`.
Over several lines, the pair goes from the text of the first line to the text of the last. A break
inside the selection stays inside the pair. A selection of only whitespace is wrapped whole, without
its final break, and a selection of a single break gets an empty pair before it. See [Text objects
and surround](text-objects.md).

## Showing whitespace

Showing whitespace is off by default. `render = "all"` shows every kind; a table turns single kinds
on:

```toml
[editor.whitespace.render]
newline = "all"
tab = "all"
```

| Kind | Setting | Drawn as |
| --- | --- | --- |
| Space | `space` | `·` |
| No-break space | `nbsp` | `⍽` |
| Narrow no-break space | `nnbsp` | `␣` |
| Tab | `tab` | `\t`, filled with spaces to the tab's width; `→` for a tab one column wide |
| Line break | `newline` | `\n`, or `\r\n` in a file with Windows line endings |

A carriage return that is not part of a line break is drawn as `\r` when line breaks are shown.

The characters are set in `[editor.whitespace.characters]`. Each may be up to four columns wide, and
the layout makes room for them: text that follows a line break on screen, such as an inline
diagnostic or blame, starts after the glyph, a cursor on the break covers all of it, and soft wrap
never draws it past the edge.

Glyphs are drawn dim, with the theme scope `ui.virtual.whitespace`. See
[Themes](../reference/themes.md#scopes).

Whitespace is shown in text buffers, in the practice exercise and in the file previews of pickers.
It is not shown in terminals, Codex, the hex view, rendered Markdown, the dashboard, the practice
panel, popups, picker rows or the command line.

### Indent guides

A vertical line at each level of indentation, off by default:

```toml
[editor.indent-guides]
render = true
character = "╎"
skip-levels = 1
```

`skip-levels` leaves out the outermost levels. The colour is the scope `ui.virtual.indent-guide`.
Where [tabs are shown](#showing-whitespace), a tab's glyph marks its level and no guide is drawn on
it.

## Indentation

When you open a file, Vortex takes its indentation from `.editorconfig`, or else detects it from the
text, or else uses the language's. `:indent-style` shows it. `:indent-style t` sets tabs, and a
number from 1 to 16 sets that many spaces. It applies to what you type afterwards and to `>` and
`<`; it does not rewrite the existing indentation.

For what `tab` does in insert mode, see [Editing text](editing.md#the-tab-key).

## Line endings

A file keeps the line ending it has: `.editorconfig`'s `end_of_line` comes first, then what the file
uses. A new file gets `.editorconfig`'s, or else `default-line-ending`.

`:line-ending` shows the buffer's line ending. `:line-ending lf` or `:line-ending crlf` sets it and
converts every line break in the buffer; `u` undoes the conversion.

## What saving cleans up

A save can make three fixes, each only when your configuration or `.editorconfig` asks for it:

| Fix | Setting | `.editorconfig` key | On by default |
| --- | --- | --- | --- |
| Remove whitespace at the ends of lines | `trim-trailing-whitespace` | `trim_trailing_whitespace` | No |
| Remove extra empty lines at the end of the file | `trim-final-newlines` |  | No |
| Add a missing line break at the end of the file | `insert-final-newline` | `insert_final_newline` | Yes |

`.editorconfig` overrides the setting for the files it covers.

### Only the lines you changed

In a git repository, the fixes leave the lines you did not edit as they are:

- Trailing whitespace is removed only from lines that differ from `HEAD`.
- The two fixes at the end of the file apply only if the end of the file, its last line with text
  and the line endings after it, differs from `HEAD`.
- A file that is not in `HEAD`, such as a new one, and a file outside a repository get the fixes
  everywhere.
- A file that is too large to compare gets no fixes.

This works with the diff marks of the gutter turned off too. To fix the whole file on every save:

```toml
[editor]
whitespace-fixes = "whole-file"
```

`whitespace-fixes` decides where the fixes apply, not whether each one runs.

### Saving without the fixes

`:w --no-format` writes exactly what you see, and so does `--no-format` on `:wa`, `:x`, `:wq`,
`:wqa` and the other commands that save. It is the flag that does this: `auto-format = false` turns
off formatting, not the whitespace fixes. Auto-save never applies the fixes, so it does not trim the
line you are typing on. See [Files and buffers](files.md).

## EditorConfig

Vortex reads the [EditorConfig](https://editorconfig.org) files that apply to a file: every
`.editorconfig` from the file's folder upwards, up to one with `root = true`, the nearer ones
winning.

| Key | What it sets |
| --- | --- |
| `indent_style`, `indent_size`, `tab_width` | Indentation and the width of a tab |
| `end_of_line` | `lf` or `crlf` |
| `charset` | `utf-8`, `latin1`, `utf-16le` or `utf-16be` |
| `trim_trailing_whitespace`, `insert_final_newline` | The fixes above |
| `max_line_length` | The width for [reflowing](soft-wrap.md#reflowing-text) and wrapping at the text width |

Set `editor-config = false` to ignore these files.

## Settings

The table [`[editor]`](../reference/configuration.md#editor) has `insert-final-newline`,
`trim-final-newlines`, `trim-trailing-whitespace`, `whitespace-fixes`, `default-line-ending` and
`editor-config`.

[`[editor.whitespace]`](../reference/configuration.md#editorwhitespace) has
[`render`](../reference/configuration.md#editorwhitespacerender) and
[`characters`](../reference/configuration.md#editorwhitespacecharacters).
[`[editor.indent-guides]`](../reference/configuration.md#editorindent-guides) has `render`,
`character` and `skip-levels`.

## Limitations

