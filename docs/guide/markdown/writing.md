# Writing

In Markdown buffers, Vortex continues lists and quotes, toggles tasks, makes links and formats
tables when you save.

Press `o` on the line `- [x] buy milk`, and the new line is `- [ ] ` with the cursor after it, ready
for the next task.

## Keys

| Key | Command | What it does |
| --- | --- | --- |
| `ret` (insert mode) | | Continues the list item or quote |
| `o`, `O` | `open_below`, `open_above` | Opens a new item below or above |
| `space a` | `code_action` | Actions, among them Toggle task and Make a link |
| | `:write` | Formats the file, then saves it |
| | `:format` | Formats the file without saving |

## Lists and quotes

`ret` in insert mode, and `o` and `O` in normal mode, continue the item under the cursor.

| Line | Continues as |
| --- | --- |
| `- milk`, `* milk`, `+ milk` | The same bullet |
| `1. one`, `1) one` | The next number |
| `- [ ] milk`, `- [x] milk` | An unchecked task, `- [ ] ` |
| `> quoted`, `> > quoted` | The same quote |

The indentation, the nesting and the spaces after the marker are kept.

- `ret` on an item with nothing after its marker ends the list: it removes the marker and leaves a
  plain line. Only the innermost marker goes, so `> - ` becomes `> `, and `> ` then becomes an empty
  line. A nested `  - ` keeps its indentation.
- `ret` in the middle of an item's text splits it into two items. The spaces at the split are
  dropped.
- `ret` with the cursor before the text, for example at the start of the line, is a plain newline
  and moves the item down.
- `O` takes this item's number, and renumbers this item and the ones after it.
- `3o` opens three numbered items.
- With several cursors, each continues its own item. One `u` undoes the new item and the
  renumbering.

### Numbering

After a new ordered item, the items that follow it in the same list are renumbered. Nested items and
other lists keep their numbers. A list whose items all have the same number, such as `1.` `1.` `1.`,
keeps it: the new item gets that number and nothing is renumbered.

### Where nothing happens

In fenced and indented code blocks and in front matter, `ret`, `o` and `O` make plain lines.

List continuation follows `editor.continue-comments`, which is on by default. If you turn it off,
lists and quotes no longer continue.

## Actions

`space a` lists Vortex's own actions together with the code actions of the language servers, and
works without any language server. The second column names the source: `built-in`, or the server's
name. An action shows only where it applies.

| Action | What it does | Offered when |
| --- | --- | --- |
| Toggle task | Swaps `[ ]` and `[x]` on the task lines of the cursors and selections, each line on its own | One of those lines is a task, outside code blocks |
| Make a link | Turns each selection into `[text](url)`, leaving surrounding spaces outside | A selection has more than one character and the clipboard holds an address |

For Make a link, the address is taken from the default yank [register](../registers.md), or else the
system clipboard register `+`. It must be `scheme://...` or `mailto:...` with no spaces. Pasting
never makes a link by itself.

The same menu also offers your [saved macros](../macros.md).

## Formatting

Saving a Markdown file formats it with [prettier](https://prettier.io), if you have installed it. It
also realigns tables. The formatter and its `auto-format` switch are part of Markdown's [language
settings](../../reference/languages.md).

When prettier is not installed, or it fails, Vortex aligns the tables itself and still saves the
file. The message says why:

```text
'w.md' written, 12L 123B (prettier not found: tables aligned)
```

`:format` does the same, without saving.

If prettier is missing and a language server formats Markdown, the server formats the file instead.

### Table alignment

The built-in alignment changes pipe tables and nothing else:

- each column is padded to its widest cell, at least three wide, with wide characters measured as
  the terminal shows them;
- the colons of the second row are kept, and the cells are aligned as they say;
- missing outer pipes are added.

```text
|a|bbbb|                   | a           | bbbb |
|:-|-:|           becomes  | :---------- | ---: |
|longer cell|x|            | longer cell |    x |
```

A table is left as it is if a row has more cells than the header, or if its rows differ in their
quote or indentation prefix. Tables inside code blocks are not touched.

`:w --no-format` skips both prettier and the alignment, as well as the [whitespace
clean-up](../whitespace.md). Turning `auto-format` off, for the editor or for Markdown, also stops
formatting on save.

## Settings

[`[editor]`](../../reference/configuration.md#editor) has `continue-comments` (list continuation),
`auto-format` (formatting on save) and `default-yank-register` (where Make a link looks first).

## Limitations

- Only lines that start with a marker or `>` continue a list. A line of text that continues an item
  on the next line does not.
- An item's text continued on an unindented line ends the renumbering there.
- Ending a list with `ret` on an empty item does not renumber the items after it.
- Markdown inside other files, such as documentation comments, gets none of these helpers.
- Toggle task changes only existing task boxes. It does not turn a plain item into a task.
- The table alignment does not rewrap cells or repair rows with too many cells.
- `ret` between a pair of brackets on a list item, as in `- foo(|)`, continues the item and does not
  open the pair.
- `:practice` exercises get none of these helpers, so their keys count as plain editing.
