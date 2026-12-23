# Render mode

Render mode shows a Markdown buffer as a formatted, read-only page, like a README on a code hosting
site. The source is one key away.

```text
 Trail notes

 Notes on routes and huts, old gpx files. See the setup (docs/setup.md#install) or
 https://example.com and the list.[1]

 Gear

 - boots
   * spare laces
 [ ] stove
 [x] map

 ▎ Note
 ▎ Check the weather first.

 ┌──────────┬────┬────────────┐
 │ Route    │ km │ Difficulty │
 ├──────────┼────┼────────────┤
 │ Ridge    │ 12 │    hard    │
 │ Lakeside │  5 │    easy    │
 └──────────┴────┴────────────┘

  fn main() {
      println!("a very long line of code that does not fit into a narrow window at all, >
  }

  ┌──────┐       /─────────────\  yes  ┌────┐
  │ Plan │──────>│ Weather ok? │──────>│ Go │
  └──────┘       \─────────────/       └────┘

 RENDER  README.md                                                      Trail notes  1/39
```

The last row is the page's statusline: the file, `[+]` if it has unsaved changes, the heading you
are under, and the line of the page out of the total.

The page covers the window you open it from. It is a [screen](../windows-and-screens.md), and other
windows on the same buffer stay as they are.

## Opening and closing

| Key | Command | What it does |
| --- | --- | --- |
| `V` | `:markdown-view` | Shows the page, or goes back to the source |
| `C-w V`, `space w V` | `markdown_view_vsplit` | Shows the page in a vertical split beside the source |
| `V`, `esc` | | On the page, goes back to the source |

`V` acts on the focused window only. On a buffer that is not Markdown it opens
[Codex](../codex/README.md) instead, while `:markdown-view` and `C-w V` say `Not a Markdown buffer`.

With `C-w V` you can edit on the left and read on the right.

Going back with `V` or `esc` puts the cursor on the source line of the reading line, and starts the
view at the source line of the page's first visible line. Opening the page does the reverse. If a
search, the outline or the key help is open, `esc` closes that first.

## When a file opens rendered

The setting `editor.markdown-view` decides:

| Value | A Markdown file shows its page |
| --- | --- |
| `"browse"` (default) | When you open it from the [file tree](../file-tree.md) or name it on the command line. When you name several files, this applies to the one in the focused window. |
| `"always"` | Whenever the focus comes to its buffer in normal mode: when you open it, switch to it or focus its split |
| `"never"` | Never by itself |

With `"browse"`, a file opened any other way, such as with the file picker, `:open` or a search
result, shows as text.

`V`, `C-w V` and `:markdown-view` work with every value. A Markdown file opened by following a link
on a page always opens as a page.

```toml
[editor]
markdown-view = "never"
```

## Keys on the page

The page has a reading line, highlighted and marked `│` in the margin. Moving, headings, search and
links move it. It is the line that editing keys and `ret` act on. `?` lists the keys.

| Key | What it does |
| --- | --- |
| `j`, `k` | Moves the reading line down or up |
| `C-d`, `C-u` | Half a page down or up |
| `C-f`, `C-b` | A page down or up |
| `gg`, `ge` | The top or the end |
| `]`, `[` | The next or previous heading, at the top of the screen |
| `t` | The outline: a picker of the headings |
| `/`, `n`, `N` | Searches the page, next match, previous match |
| `tab`, `S-tab` | Selects the next or previous link |
| `ret` | Follows the selected link, or else the reading line's first |
| `h`, `l` | Scrolls the reading line's code block sideways |
| `H`, `L` | The same, by half the block's width |
| `gh`, `gl` | To the block's start or end |
| `?` | Shows the keys |
| `V`, `esc` | Back to the source |
| `ga` | Back to what the window showed before; `ga` again returns to the page |

A count repeats `j`, `k`, `]`, `[`, `h`, `l`, `H` and `L`. `gg` with a count goes to that line of
the page.

Search takes a regular expression. It ignores case unless the pattern has a capital letter. It
matches within one line of the page, and a table is searched as drawn, borders included.

The mouse wheel scrolls the page, or a code block sideways when turned sideways over one. A click
moves the reading line there and selects the link under the pointer.

### Editing from the page

Any other key acts on the source. The cursor goes to the source line of the reading line, on its
first character that is not a blank, and the key does there what it does in normal mode.

- `i` inserts there, `o` opens a line below, `c` changes, `x` then `d` delete the line.
- The page closes as soon as the key edits the text or leaves normal mode.
- A key that does neither, such as a motion, leaves the page up.
- `:`, `space` menus and window keys work as usual, with the page staying. `:w` writes the source.

### Following links

| Link | What `ret` does |
| --- | --- |
| Another Markdown file | Opens its page, at the `#heading` if the link has one |
| Any other file | Opens it in the editor, at the line of `#L12` |
| `#heading` of this page | Jumps to the heading |
| A footnote's `[1]` | Jumps to the footnote; the footnote's own `[1]` jumps back |
| A web address | Yanks it to the system clipboard and says `yanked ...` |
| A folder | Shows the error `docs is a folder` |

Vortex never opens a web address. A link to a heading that does not exist in another file opens that
file at its top. [Links](links.md#how-a-link-is-resolved) says how file names are resolved.

In the [history](../history-and-bookmarks.md), `ga` on a page reached by a link goes back to the
page you left, and `ga` again returns.

### Folio documents

On the page of a [Folio document](../codex/folio-documents.md), `ret` also opens the code that a
snippet or a reference names, `T` switches a snippet between its recorded text and today's, and `r`
runs the shell block on the reading line.

## What the page shows

The page reads CommonMark with GitHub's extensions.

| Source | On the page |
| --- | --- |
| Headings | The theme's style for their level, without the `#`. A style with a background covers the heading's text, not the whole row. |
| Emphasis, strong, strikethrough, inline code | Styled, without their markers |
| Paragraphs | Wrapped to the reading width |
| Lists | Bullets `-`, `*`, `+` by depth, or right-aligned numbers, with hanging indents |
| Task lists | `[ ]` and `[x]` |
| Block quotes | A bar `▎` at the left |
| Alerts such as `> [!NOTE]` | A quote with the alert's name on its first line |
| Rules | A line across the page |
| Code blocks | On their own background, highlighted by their language, never wrapped. The shell blocks of a [Folio document](../codex/running-commands.md) do wrap: a line that goes on starts with `↪` |
| Tables | Box-drawing borders, columns aligned as `:---`, `:---:` and `---:` say, a bold header |
| Links | Styled text with the address after it in parentheses. None for an autolink, a wiki link or a link to a heading of the page. |
| Footnotes | `[1]` where referenced, numbered in the order of the references, listed at the end |
| Images | `[image: ALT]`, dimmed |
| HTML, math, front matter | Dimmed or as code: HTML as written, math as code, front matter as a YAML block |

A loose list keeps a blank line between its items. Text of the document passes through as written,
emoji included. Shortcodes such as `:sob:` stay as written.

### Reading width

Paragraphs, lists, quotes and headings take the window less a cell on each side, up to
`editor.markdown-width` columns (100 by default), and are centred in wider windows. With
`markdown-width = 0` they fill the window.

Tables and code blocks may be wider than the prose. They then extend to the left and right as far as
they need, up to the whole window.

### Wide tables and code

A table that is wider than the window wraps each cell inside its own column, with a line between
rows. Each column first gets the width of its longest word, or of all its text if that is shorter.
The remaining width goes to the columns in proportion to what they lack. If even the longest words
do not fit, words are cut.

```text
 ┌────────┬─────────────────────────────────┐
 │ Hut    │ Notes                           │
 ├────────┼─────────────────────────────────┤
 │ Lake   │ Open from June to September,    │
 │        │ book ahead by telephone.        │
 ├────────┼─────────────────────────────────┤
 │ Summit │ Winter room only, bring your    │
 │        │ own stove and a sleeping bag.   │
 └────────┴─────────────────────────────────┘
```

A code block with lines too long for the window scrolls sideways on its own. A cut line ends in `>`,
and starts with `<` once the block is scrolled. Each block keeps its own position while the page is
open.

## Diagrams

A code block of the language `mermaid` is drawn as text: flowcharts, sequence, state, class, entity
relationship and Gantt diagrams, pie charts and more. It needs no browser or external program.

````text
```mermaid
flowchart LR
  A[Plan] --> B{Weather ok?}
  B -->|yes| C[Go]
```
````

```text
  ┌──────┐       /─────────────\  yes  ┌────┐
  │ Plan │──────>│ Weather ok? │──────>│ Go │
  └──────┘       \─────────────/       └────┘
```

A diagram is a code block: it is never wrapped, and one wider than the window scrolls with `h` and
`l`. Labels are shown as written. A block that cannot be drawn shows its source, dimmed. The source
view always shows the source.

### Drawing with a command

`editor.markdown-diagrams` maps the language of a code block to a command, for other languages or to
replace the built-in Mermaid drawing:

```toml
[editor.markdown-diagrams]
mermaid = "mermaid-ascii"
dot = "graph-easy --as=boxart"
```

You must install the commands yourself. The command:

- receives the block on its standard input and the width in `COLUMNS`;
- prints text; terminal escape sequences are removed, and some symbols are replaced by simpler ones;
- is split into words as a shell would, but runs without a shell;
- runs in the background, and the page shows the source, dimmed, until its drawing arrives;
- is stopped after 3 seconds.

If it fails, the source stays, dimmed. The table is empty by default. A repository's own
configuration applies only in a [trusted workspace](../workspace-trust.md).

## Settings

The settings are in [`[editor]`](../../reference/configuration.md#editor): `markdown-view` (when a
file opens rendered) and `markdown-width` (the width of the prose). The diagram commands are in
[`[editor.markdown-diagrams]`](../../reference/configuration.md#editormarkdown-diagrams). The page's
colours are the `ui.markdown.*` scopes and the `markup.*` scopes, described in
[Themes](../../reference/themes.md#scopes).

## Limitations

- Images are not shown, HTML is not laid out and math is not typeset.
- A bare address in the text, without `<` and `>` or a link's brackets, is not a link.
- `ret` on a line with several links follows the first unless you selected another with `tab`.
- Search does not find a match that runs across two lines of the page.
- A very long document takes a moment to lay out again after a change of the text, the window's
  width or the theme.
