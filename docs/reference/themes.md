# Themes

A theme sets the colours and text styles of everything that Vortex draws, and can switch on a few
[effects](#effects). Vortex has five themes built in and ships many more as files.

## Choosing a theme

Type `:theme` and a name to switch for the rest of the session. The theme is previewed while you
type the name, and `esc` restores the one you had. `:theme` alone shows the name of the current
theme.

To keep a theme, name it in `config.toml`:

```toml
theme = "vortex_mono"
```

To have one theme for a light terminal and another for a dark one, use a table:

```toml
[theme]
dark = "catppuccin_mocha"
light = "catppuccin_latte"
fallback = "vortex"
```

`dark` and `light` are required. `fallback` is used when the terminal does not say which it is, and
is the `dark` theme when you leave it out. A terminal that reports a change between light and dark
changes the theme with it. See [`theme`](configuration.md#theme).

A theme with `#rrggbb` colours needs a terminal with true colour. Where Vortex does not detect it,
`:theme` refuses such a theme, and Vortex starts with `base16_default`. If your terminal does have
true colour, set `editor.true-color = true`; see [`[editor]`](configuration.md#editor). The themes
that need no true colour are `base16_default`, `base16_terminal`, `base16_transparent`, `peachpuff`,
`term16_dark`, `term16_light`, `ttox` and `ttox_soft`.

A theme named in the configuration that cannot be loaded is replaced by the default theme, and the
reason is written to the [log](files.md).

## Built-in themes

These five are part of the program and load without a runtime directory.

| Theme | What it looks like |
| --- | --- |
| `vortex` | The default: near-black greys with reds and purples |
| `vortex_phosphor` | Phosphor green on black, with effects |
| `vortex_mono` | Almost entirely grey, with red as its only hue |
| `helix` | The default theme of Helix |
| `base16_default` | The 16 colours of the terminal |

The name of a built-in theme cannot be taken by a file of your own. Two other names load a built-in
theme without being listed by `:theme`: `default` loads `vortex`, and `matrix` loads
`vortex_phosphor`.

The other themes are the files in the `themes` folder of the runtime directory. `:theme` lists them
together with the built-in ones and your own.

### `vortex`

Keywords and errors are red, strings are a faded red, and types, numbers and the modes are purple.
Markdown headings step through purples and reds by level, and levels 1 to 3 stand on a dark band. It
styles every screen of the editor and sets no effects.

### `vortex_phosphor`

One hue on pure black. Brightness and weight carry the meaning: functions and headings are bright
and bold, code is the middle green, comments are dim and italic, and punctuation recedes below them.
Strings and constants stand on a green shade. The one other colour is red, for errors.

It sets these [effects](#effects): the ASCII character set, the `classic` title on the dashboard,
glitches on the title, the dashboard's background and the text of error diagnostics, and a phosphor
filter on terminals.

### `vortex_mono`

The syntax is almost all one grey. Strings and constants stand on a faint shade, comments are
dimmer, punctuation and operators dimmer still, and code has no bold or italic. Reds mark what is
wrong or changed: errors, deletions, warnings, changes, conflicts, search matches, the modes and the
selections. Added lines in the diff previews stand on a grey band.

It inherits `vortex`, so it keeps its backgrounds and its greys, and it has no variants or settings
of its own.

## A theme per language

A language can have its own theme. The whole editor takes the theme of the focused buffer's
language. Set it in [`languages.toml`](languages.md):

```toml
[[language]]
name = "rust"
theme = "gruvbox"
```

- A language without a theme uses the main one, which is the theme of your configuration or of the
  last `:theme`.
- `:theme NAME` shows that theme everywhere, over the themes of the languages, until you run
  `:language-themes` or quit.
- `:language-themes` turns the languages' themes on again after a `:theme`, or off when they are on.
  It is not remembered for the next run.
- The dashboard and the diff view use the main theme.
- A theme's effects come with it.
- A language theme is read the first time it is shown, and again after `:config-reload`.
- A language theme that fails to load, or has no `ui.selection`, leaves the main theme in place and
  writes a warning to the log.

All splits show the theme of the focused one.

## Theme files

A theme is a TOML file, and its name is the file's name without `.toml`. Put your own in
`~/.config/vortex/themes/`. A file there takes the place of a shipped theme of the same name.

```toml
# ~/.config/vortex/themes/mine.toml
inherits = "vortex"

"comment" = { fg = "quiet", modifiers = ["italic"] }
"ui.selection" = { bg = "#3a2a5a" }
"diagnostic.error" = { underline = { color = "red", style = "curl" } }

[palette]
quiet = "#808080"
```

Each key is a [scope](#scopes). Quote a scope that has a dot in it. A theme must set `ui.selection`;
one without it is refused.

### Styles

A scope's value is a colour, which sets the foreground, or a table with any of these keys:

| Key | Value |
| --- | --- |
| `fg` | The foreground colour |
| `bg` | The background colour |
| `underline` | A table with `color`, a colour, and `style`, an underline style |
| `modifiers` | A list of modifiers |

The modifiers are `bold`, `dim`, `italic`, `slow_blink`, `rapid_blink`, `reversed`, `hidden` and
`crossed_out`. `underlined` is also accepted and means `underline = { style = "line" }`.

The underline styles are `line`, `curl`, `dotted`, `dashed` and `double_line`.

What a terminal shows of these depends on the terminal. See `editor.undercurl` in
[`[editor]`](configuration.md#editor) if yours draws curly underlines and Vortex does not detect it.

### Colours

A colour is written in one of three ways:

- `#rrggbb` or `#rgb`;
- a number from `0` to `255` in quotes, such as `"208"`, for a colour of the terminal's 256-colour
  palette;
- a name of the palette.

The palette has these names before you add any. They are colours that the terminal itself defines.

| Names | Colours |
| --- | --- |
| `default` | The terminal's own foreground or background |
| `black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan` | The normal colours |
| `light-red`, `light-green`, `light-yellow`, `light-blue`, `light-magenta`, `light-cyan` | The bright colours |
| `gray`, `light-gray`, `white` | Bright black, white and bright white |

The `[palette]` table adds names, or gives these other values. Each value is a hex colour or a
quoted number, not another name. One wrong value makes Vortex ignore the whole table. `[palette]`
takes every key that follows it, so put it at the end of the file.

### Inheriting

`inherits = "NAME"` starts from another theme, and your keys replace its keys.

- A scope that you set replaces the parent's whole style for it. It does not merge with it.
- `[palette]` is merged name by name, so changing one colour changes every style of the parent that
  uses it.
- `[effects]` is merged key by key.

A theme can inherit from a theme of its own name. Your `themes/onedark.toml` with
`inherits = "onedark"` starts from the shipped `onedark`.

### Rainbow brackets

`rainbow` is a list of styles for nested brackets, used when `editor.rainbow-brackets` is on (see
[`[editor]`](configuration.md#editor)):

```toml
rainbow = ["#e06c75", "#e5c07b", { fg = "#98c379", modifiers = ["bold"] }]
```

A theme without it uses `red`, `yellow`, `green`, `blue`, `cyan` and `magenta`, in that order.

### Mistakes

A theme with a wrong colour, modifier, key or effect still loads, and a warning is written to the
[log](files.md). A wrong value in a style can take the rest of that style with it. The scope still
counts as set, so it does not take the style of another scope.

## Effects

The `[effects]` table of a theme switches on effects of the dashboard, of error diagnostics and of
terminals. Each effect is off unless the theme sets it.

```toml
[effects]
dashboard-charset = "ascii"
dashboard-logo = "classic"
glitch-logo = 0.06
glitch-background = 0.004
glitch-diagnostics = 0.02
terminal-phosphor = "#33dd66"
```

| Key | Type | Default | What it does |
| --- | --- | --- | --- |
| `dashboard-charset` | `"blocks"` or `"ascii"` | `"blocks"` | The characters of the [dashboard](../guide/dashboard.md)'s picture, of the title as it appears, of [Codex's opening](../guide/codex/README.md#the-first-time), of the timeline in [debug mode](../guide/debugging/debug-mode.md), and of [Mermaid diagrams](../guide/markdown/render-mode.md#diagrams) |
| `dashboard-logo` | `"runes"` or `"classic"` | `"runes"` | The large title: a runic wordmark, or block letters with a shadow |
| `glitch-logo` | Number, 0 to 10 | `0` | How often the letters of the title glitch (not their shadow) |
| `glitch-background` | Number, 0 to 10 | `0` | How often the cells of the dashboard's picture glitch |
| `glitch-diagnostics` | Number, 0 to 10 | `0` | How often the characters of an error diagnostic's text glitch |
| `terminal-phosphor` | Colour | Off | Draws terminals in this one colour |

Rules:

- A wrong value, an unknown key, or a rate outside 0 to 10 is a warning, and that effect keeps its
  default.
- A theme that inherits takes its parent's effects and replaces the keys that it sets.
- With `"blocks"` the characters are `·░▒▓█`, and with `"ascii"` they are `.:=#&@`. The marks of the
  debug timeline are ASCII too, and so are the lines, boxes and marks of Mermaid diagrams.

### Glitches

A rate is a chance per character per second: with `glitch-diagnostics = 0.02`, each character has a
2% chance a second to glitch. A glitched character shows four random ASCII characters over 0.4
seconds, then returns. Glitches affect only the screen, never the text of a buffer.

`glitch-diagnostics` applies to the text that Vortex draws for diagnostics of severity error, at the
end of the line and below it. Warnings, hints and the connecting lines do not glitch.

### The phosphor filter

With `terminal-phosphor`, every colour in a terminal is drawn as the phosphor colour at the
brightness of the original. What was bright stays bright, and colours brighter than the phosphor go
on towards white. The terminal's default colours are those of `ui.terminal`, or of `ui.background`.

The colour is written as in a style, so a number goes in quotes. Black and `default` leave the
filter off.

## Scopes

A scope is the name of something that a theme styles.

A scope that the theme does not set takes the style of its name without the last part, then without
the last two, and so on: `ui.text.focus` falls back to `ui.text`, then `ui`. If none of these is
set, it has no style.

Where the **Falls back to** column lists other scopes, this rule does not apply: the theme's own
entry for the scope is used, or else the listed scopes, in order. A **†** means that the shorter
names are tried first and the listed scopes after them. `nothing` means that only the exact name
counts.

A theme can also style a narrower name than the ones here, such as `function.builtin.static`.

### Syntax highlighting

These are the names that the syntax queries of the languages give to the text. A name takes the
style of the longest scope of the theme that begins it. See [Queries](queries/README.md).

| Scope | What it styles | Falls back to |
| --- | --- | --- |
| `attribute` | Attributes of classes and of HTML tags | |
| `comment` | Comments | |
| `comment.line` | Line comments | |
| `comment.block` | Block comments | |
| `comment.line.documentation` | Line comments that document | |
| `comment.block.documentation` | Block comments that document | |
| `comment.unused` | Unused variables and patterns | |
| `constant` | Constants | |
| `constant.builtin` | Constants of the language, such as `null` | |
| `constant.builtin.boolean` | `true` and `false` | |
| `constant.character` | Characters | |
| `constant.character.escape` | Escape sequences | |
| `constant.macro` | Constants defined by macros | |
| `constant.numeric` | Numbers | |
| `constant.numeric.integer` | Integers, and the line numbers in pickers | |
| `constant.numeric.float` | Floating-point numbers | |
| `constructor` | Constructors | |
| `embedded` | Code embedded in a string | |
| `function` | Functions | |
| `function.builtin` | Built-in functions | |
| `function.method` | Methods | |
| `function.method.public` | Public methods | |
| `function.method.private` | Private methods | |
| `function.public` | Public functions | |
| `function.macro` | Macros | |
| `function.special` | Preprocessor functions and the like | |
| `keyword` | Keywords | |
| `keyword.control` | Control flow | |
| `keyword.control.conditional` | `if`, `else` | |
| `keyword.control.repeat` | Loops | |
| `keyword.control.import` | Imports | |
| `keyword.control.return` | `return` | |
| `keyword.control.exception` | Exceptions | |
| `keyword.operator` | Operators that are words | |
| `keyword.directive` | Preprocessor directives | |
| `keyword.function` | The keyword that declares a function | |
| `keyword.storage` | Keywords about how things are stored | |
| `keyword.storage.type` | The kind of a declaration, such as `class` or `let` | |
| `keyword.storage.modifier` | Modifiers, such as `static` | |
| `keyword.storage.modifier.mut` | `mut` | |
| `keyword.storage.modifier.ref` | `ref` | |
| `label` | Labels | |
| `namespace` | Modules and namespaces | |
| `operator` | Operators | |
| `punctuation` | Punctuation, and the colons in pickers' paths | |
| `punctuation.delimiter` | Commas and the like | |
| `punctuation.bracket` | Brackets | |
| `punctuation.special` | Interpolation brackets, and rules in documentation popups | |
| `special` | Special syntax, such as `derive` in Rust | |
| `string` | Strings | |
| `string.regexp` | Regular expressions | |
| `string.special` | Special strings | |
| `string.special.path` | Paths | |
| `string.special.url` | URLs | |
| `string.special.symbol` | Symbols and atoms | |
| `tag` | Tags | |
| `tag.builtin` | Built-in tags | |
| `type` | Types, and the kinds in a [Folio](../guide/codex/folios.md) | |
| `type.builtin` | Primitive types | |
| `type.parameter` | Generic type parameters | |
| `type.enum` | Enumerations | |
| `type.enum.variant` | Variants of enumerations | |
| `type.enum.variant.builtin` | Built-in variants | |
| `variable` | Variables, and authors in the commit log | |
| `variable.builtin` | Variables such as `self` | |
| `variable.parameter` | Parameters | |
| `variable.parameter.builtin` | Built-in parameters | |
| `variable.other.member` | Fields | |
| `variable.other.member.private` | Private fields | |

The comment, log and Git message grammars also use `error`, `warning`, `info`, `hint` and the `diff`
scopes.

Some grammars use further names, which take the style of the broader scope unless you set them:
`comment.block.documentation.__attribute__`, `function.name`, `keyword.builtin.boolean`,
`keyword.control.conditional.ternary`, `keyword.debug`, `keyword.directive.define`,
`keyword.exception`, `keyword.import`, `keyword.macro`, `keyword.modifier`, `keyword.other`,
`keyword.type`, `markup.label`, `markup.literal`, `markup.reference`, `markup.underline`,
`operator.control`, `operator.special`, `operator.type`, `punctuation.bracket.special`,
`punctuation.delimiter.special`, `string.code`, `string.documentation`, `string.escape`,
`string.special.escape`, `string.special.subscript`, `string.special.superscript`, `string.symbol`,
`tag.delimiter`, `type.definition`, `type.directive`, `variable.builtin.mutable`, `variable.member`,
`variable.mutable`, `variable.name`, `variable.other`, `variable.parameter.mutable` and
`variable.special`.

### Markdown and documentation

These style Markdown files, the popups that show documentation, and [render
mode](../guide/markdown/render-mode.md).

| Scope | What it styles | Falls back to |
| --- | --- | --- |
| `markup.heading` | Headings, and the focused card on the Archive's map | |
| `markup.heading.marker` | The `#` of a heading | |
| `markup.heading.1` | Headings of level 1 | |
| `markup.heading.2` | Headings of level 2 | |
| `markup.heading.3` | Headings of level 3 | |
| `markup.heading.4` | Headings of level 4 | |
| `markup.heading.5` | Headings of level 5 | |
| `markup.heading.6` | Headings of level 6 | |
| `markup.bold` | Bold text. In render mode, bold when unset | |
| `markup.italic` | Italic text. In render mode, italic when unset | |
| `markup.strikethrough` | Struck text. In render mode, crossed out when unset | |
| `markup.quote` | Quotations | |
| `markup.list` | Lists | |
| `markup.list.unnumbered` | Bullets | |
| `markup.list.numbered` | Numbers of lists | |
| `markup.list.checked` | Done tasks | |
| `markup.list.unchecked` | Open tasks | |
| `markup.link` | Links, and links that a language server marks | |
| `markup.link.url` | Addresses, and links that a language server marks | |
| `markup.link.text` | The text of a link | |
| `markup.link.label` | Reference labels | † `markup.link.text` in render mode |
| `markup.raw` | Code | |
| `markup.raw.inline` | Inline code, and code blocks in popups | |
| `markup.raw.block` | Code blocks | |
| `ui.markdown.border` | Table borders, quote bars and rules in render mode | † `ui.virtual` |
| `ui.markdown.dim` | Images, raw HTML and the source of a diagram that is not drawn, in render mode | † `ui.virtual` |
| `ui.markdown.reading` | The reading line | † `ui.cursorline.primary` |
| `ui.markdown.match` | Search matches in render mode | † `ui.selection` |
| `ui.markdown.link.selected` | The selected link | † `ui.selection.primary` |

A Mermaid diagram is a code block in `markup.raw.block`. Its lines and boxes add
`ui.markdown.border`, and its arrow tips and other line ends add `markup.list.unnumbered`.

### Diffs and changes

| Scope | What it styles | Falls back to |
| --- | --- | --- |
| `diff.plus` | Additions: in the [diff view](../guide/git/diff-view.md), lists of changes, the commit log and the file tree | |
| `diff.plus.gutter` | Added lines in the gutter | |
| `diff.plus.line` | The background of added lines in previews of hunks | nothing |
| `diff.minus` | Deletions | |
| `diff.minus.gutter` | Removed lines in the gutter | |
| `diff.delta` | Modifications, and unsaved overwritten bytes in the [hex view](../guide/hex-view.md) | |
| `diff.delta.gutter` | Changed lines in the gutter | |
| `diff.delta.moved` | Renamed files | |
| `diff.delta.conflict` | Files with conflicts | |
| `diff.watch.plus` | Added lines of a [watch session](../guide/watch-mode.md), and of a past version | † `diff.plus.gutter` |
| `diff.watch.minus` | Removed lines of the same | † `diff.minus.gutter` |
| `diff.watch.delta` | Changed lines of the same | † `diff.delta.gutter` |
| `diff.watch.accepted` | The mark of an accepted change | † `diff.plus.gutter` |
| `diff.watch.rejected` | The mark of a rejected change | † `diff.minus.gutter` |

The diff view takes only the foreground colour of `diff.plus`, `diff.minus` and `diff.delta`, and
mixes it into the background to shade lines and words. It also uses `ui.text`, `ui.linenr`,
`ui.virtual.whitespace` for filler, `ui.window`, the statusline scopes and `warning`. Selected lines
and search matches use `ui.selection`, with `ui.selection.primary` for the end that moves and the
current match; the mark of a wrapped line is `ui.virtual.wrap`, and the note about line endings
`diff.delta`.

The box with a [commit's message](../guide/git/commit-log.md#a-commits-message) uses `ui.popup.info`,
`ui.text.info`, `ui.text.inactive` for labels and `ui.markdown.link.selected` for the selected link
or hash.

The list of [uncommitted changes](../guide/git/uncommitted-changes.md) marks staged, unstaged and
unsaved changes with `diff.plus`, `diff.delta` and `warning`.

### Diagnostics and conflicts

| Scope | What it styles | Falls back to |
| --- | --- | --- |
| `error` | Error marks in the gutter, statusline and popups, and errors in the message area | |
| `warning` | Warning marks | |
| `info` | Information marks | |
| `hint` | Hint marks | |
| `conflict` | The mark and count of [merge conflicts](../guide/git/conflicts.md) | † `error` |
| `diagnostic` | The text that a diagnostic covers, when it has no severity | `ui.cursor`, `ui.selection` |
| `diagnostic.error` | Text under an error | `diagnostic`, `ui.cursor`, `ui.selection` |
| `diagnostic.warning` | Text under a warning | `diagnostic`, `ui.cursor`, `ui.selection` |
| `diagnostic.info` | Text under information | `diagnostic`, `ui.cursor`, `ui.selection` |
| `diagnostic.hint` | Text under a hint | `diagnostic`, `ui.cursor`, `ui.selection` |
| `diagnostic.conflict` | Conflicted text | `diagnostic.error`, then as it does |
| `diagnostic.unnecessary` | Unused code | nothing |
| `diagnostic.deprecated` | Deprecated code | nothing |
| `error.diagnostic.inline` | The text of an error shown in the buffer | |
| `warning.diagnostic.inline` | The same for a warning | |
| `info.diagnostic.inline` | The same for information | |
| `hint.diagnostic.inline` | The same for a hint | |
| `conflict.diagnostic.inline` | The same for a conflict | † `error.diagnostic.inline` |

### Text, cursors and lines

| Scope | What it styles | Falls back to |
| --- | --- | --- |
| `ui.background` | The background | |
| `ui.background.mode` | The background of the views in watch and debug mode (only `bg` is used) | `ui.popup` |
| `ui.background.separator` | The line below a picker's prompt | |
| `ui.text` | Text of the interface | |
| `ui.text.focus` | The selected row of a picker or of the file tree | |
| `ui.text.inactive` | Secondary text | |
| `ui.text.info` | Keys in key menus and key help | |
| `ui.text.directory` | Folder names | |
| `ui.text.symlink` | Symbolic links in completions of paths | |
| `ui.window` | The borders between splits, and the line under a terminal | |
| `ui.cursor` | Cursors | `ui.selection` |
| `ui.cursor.normal` | Cursors in normal mode | `ui.cursor` |
| `ui.cursor.insert` | Cursors in insert mode | `ui.cursor` |
| `ui.cursor.select` | Cursors in select mode | `ui.cursor` |
| `ui.cursor.primary` | The primary cursor | † `ui.cursor` as above |
| `ui.cursor.primary.normal` | The primary cursor in normal mode | `ui.cursor.primary` |
| `ui.cursor.primary.insert` | The same in insert mode | `ui.cursor.primary` |
| `ui.cursor.primary.select` | The same in select mode | `ui.cursor.primary` |
| `ui.cursor.match` | The matching bracket | nothing |
| `ui.selection` | Selections; required | |
| `ui.selection.primary` | The primary selection | |
| `ui.cursorline.primary` | The line of the primary cursor, with `editor.cursorline` | |
| `ui.cursorline.secondary` | The lines of other cursors | |
| `ui.cursorline` | The place in Codex's path, and both of the above by the general rule | |
| `ui.cursorcolumn.primary` | The column of the primary cursor, with `editor.cursorcolumn` | `ui.cursorcolumn`, `ui.cursorline.primary` |
| `ui.cursorcolumn.secondary` | The columns of other cursors | `ui.cursorcolumn`, `ui.cursorline.secondary` |
| `ui.cursorcolumn` | Both columns | |
| `ui.highlight` | The marked lines of a picker's preview | `ui.selection` |
| `tabstop` | The places of a snippet | nothing |

### Gutter and virtual text

| Scope | What it styles | Falls back to |
| --- | --- | --- |
| `ui.gutter` | The gutter | |
| `ui.gutter.selected` | The gutter of the cursor's line | |
| `ui.gutter.virtual` | The gutter of rows that are not lines of the file | |
| `ui.gutter.selected.virtual` | The same, on the cursor's line | |
| `ui.gutter.bookmark` | [Bookmarks](../guide/history-and-bookmarks.md) | † `ui.linenr.selected` |
| `ui.linenr` | Line numbers | |
| `ui.linenr.selected` | The number of the cursor's line | |
| `ui.virtual` | All text that Vortex adds, by the general rule | |
| `ui.virtual.ruler` | Rulers. With no such scope, a red background | |
| `ui.virtual.whitespace` | [Visible whitespace](../guide/whitespace.md) | |
| `ui.virtual.indent-guide` | Indent guides, and lines on the Archive's map | † `ui.virtual.whitespace` |
| `ui.virtual.wrap` | The mark of a [wrapped line](../guide/soft-wrap.md) | |
| `ui.virtual.jump-label` | [Jump labels](../guide/moving.md) | |
| `ui.virtual.inlay-hint` | Inlay hints | |
| `ui.virtual.inlay-hint.type` | Hints of types | |
| `ui.virtual.inlay-hint.parameter` | Hints of parameters | |
| `ui.virtual.inline-blame` | [Inline blame](../guide/git/blame.md) | `ui.virtual.inlay-hint` |
| `ui.virtual.inline-blame.hash` | The hash in it, on top of the blame's style | `ui.virtual.inline-blame` |

### Statusline and bufferline

The mode in the statusline is coloured in documents when `editor.color-modes` is on, and in other
views always.

| Scope | What it styles | Falls back to |
| --- | --- | --- |
| `ui.statusline` | The statusline of the focused window | |
| `ui.statusline.inactive` | The statuslines of other windows | |
| `ui.statusline.normal` | The mode, in normal mode | |
| `ui.statusline.insert` | The mode, in insert mode | |
| `ui.statusline.select` | The mode, in select mode | |
| `ui.statusline.separator` | The separator | |
| `ui.statusline.active` | The current buffer in the bufferline | |
| `ui.statusline.watch` | The recording mark of watch mode | nothing |
| `ui.statusline.watch.lit` | The same, as it blinks. Red and bold when unset | nothing |
| `ui.statusline.shell` | `SH` while the [scratch terminal](../guide/terminals.md#the-shell-indicator) waits at its prompt | nothing |
| `ui.statusline.shell.running` | While a command runs. Yellow when unset | nothing |
| `ui.statusline.shell.success` | After a command succeeded. Green when unset | nothing |
| `ui.statusline.shell.failure` | After a command failed. Red when unset | nothing |
| `ui.statusline.debug` | All states of the debugger | |
| `ui.statusline.debug.running` | The program runs. Yellow when unset | `ui.statusline.debug` |
| `ui.statusline.debug.stopped` | It is stopped. Red when unset | `ui.statusline.debug` |
| `ui.statusline.debug.exited` | It ended well. Green when unset | `ui.statusline.debug` |
| `ui.statusline.debug.failed` | It failed. Red when unset | `ui.statusline.debug` |
| `ui.statusline.debug.playing` | It is being played. Cyan when unset | `ui.statusline.debug` |
| `ui.bufferline` | Other buffers in the bufferline | † `ui.statusline.inactive` |
| `ui.bufferline.active` | The current buffer | † `ui.statusline.active` |
| `ui.bufferline.background` | The rest of the bufferline | † `ui.statusline` |

### Menus, popups and pickers

| Scope | What it styles | Falls back to |
| --- | --- | --- |
| `ui.menu` | Completion and other menus | † `ui.text` |
| `ui.menu.selected` | The selected entry | |
| `ui.menu.scroll` | The scrollbar: `fg` the thumb, `bg` the track | |
| `ui.popup` | Popups, such as documentation | |
| `ui.popup.info` | Key menus and key help | |
| `ui.infobox.separator` | Lines between groups in them | † `ui.text.inactive`, `ui.text.info` |
| `ui.help` | The description above the command line | |
| `ui.picker.header` | The header row of a picker with columns | |
| `ui.picker.header.column` | The column names | |
| `ui.picker.header.column.active` | The column that your filter applies to | |
| `ui.picker.info` | Totals and notes in the prompt row | † `ui.text.inactive`, `ui.text` |
| `ui.picker.match` | The characters that a filter matched; always bold | `special` |
| `ui.picker.divider` | Lines that divide a list, such as branches in the commit log | `ui.text.inactive`, `comment` |
| `ui.picker.divider.unpushed` | The divider over commits that are on no remote | `warning` |
| `ui.explorer.ignored` | Ignored entries in the [file tree](../guide/file-tree.md). Dim when nothing is set | † `ui.text.inactive` |

The [commit log](../guide/git/commit-log.md) shows hashes in `ui.text.inactive` (or `comment`),
dates in `comment`, authors in `variable`, and uncommitted changes in `diff.delta`.

### Mode bar

| Scope | What it styles | Falls back to |
| --- | --- | --- |
| `ui.modebar` | The bar's background | `ui.statusline` |
| `ui.modebar.state` | The state of the mode. Bold when nothing is set | `ui.statusline.normal` |
| `ui.modebar.info` | Information | `ui.statusline` |
| `ui.modebar.key` | The key of a badge. Bold on the selection when nothing is set | `ui.dashboard.key` |
| `ui.modebar.label` | The label of a badge | `ui.dashboard.action`, `ui.statusline` |
| `ui.modebar.state.following` | Watch mode follows changes | `ui.modebar.state` |
| `ui.modebar.state.looking` | Watch mode, while you look around | `ui.modebar.state` |
| `ui.modebar.state.idle` | Debug mode without a running session | `ui.modebar.state` |
| `ui.modebar.state.playing` | Debug mode, playing | `ui.modebar.state` |
| `ui.modebar.state.paused` | Debug mode, paused | `ui.modebar.state` |
| `ui.modebar.state.rewind` | Debug mode, looking back | `ui.debug.rewind`, `ui.modebar.state` |
| `ui.modebar.state.loading` | Debug mode, loading | `ui.modebar.state` |
| `ui.modebar.state.overwrite` | The `OVERWRITE` badge, shown when a change to a running program is possible | `error`, reversed and bold |

### Watch mode

Watch mode uses the mode bar, the `diff.watch.*` scopes and these.

| Scope | What it styles | Falls back to |
| --- | --- | --- |
| `ui.highlight.watch` | The flash on a change (only `bg` is used) | † `ui.selection` |

### Debugger

| Scope | What it styles | Falls back to |
| --- | --- | --- |
| `ui.highlight.frameline` | The line at which the program stopped | |
| `ui.debug.active` | `▶` in the gutter, and the current frame and thread | `ui.text.focus` in the panel |
| `ui.debug.breakpoint` | Breakpoints | `error` in the panel |
| `ui.debug.breakpoint.unverified` | Unconfirmed breakpoints, in the panel | `ui.text.inactive` |
| `ui.debug.breakpoint.disabled` | Disabled breakpoints | `ui.text.inactive` |
| `ui.debug.panel` | The [panel](../guide/debugging/panel.md) | `ui.terminal`, `ui.background` |
| `ui.debug.tab` | Its tab bar | `ui.statusline.inactive` |
| `ui.debug.tab.active` | The focused tab | `ui.menu.selected` |
| `ui.debug.name` | Names of variables | `variable` |
| `ui.debug.value` | Values | `ui.text` |
| `ui.debug.value.changed` | A value that changed since the last stop. Bold `warning` when unset | `warning` |
| `ui.debug.value.by-hand` | The mark beside a value changed by hand | `info` |
| `ui.debug.heading` | Headings, such as scopes; bold | `ui.text` |
| `ui.debug.console.input` | Expressions that you evaluated | `ui.text.focus` |
| `ui.debug.console.info` | Messages of the adapter | `ui.text.info` |
| `ui.debug.console.error` | Standard error and errors | `error` |
| `ui.debug.memory` | The mark of a value whose memory you can view | `info` |
| `ui.debug.frozen` | The mark of a frozen thread | `info` |
| `ui.debug.thread.main` | The [cursor](../guide/debugging/debug-mode.md#thread-cursors) of the main thread | `ui.cursor.normal`, `ui.cursor`, reversed |
| `ui.debug.thread.other` | The cursor of another thread | `ui.cursor.insert`, `ui.cursor` or reversed, underlined |
| `ui.debug.thread.followed` | Added over either for the followed thread | bold |
| `ui.debug.thread.frozen` | Added over them for a frozen thread | crossed out |
| `ui.debug.variable.declared` | Added over the code where the followed variable is declared | bold and italic, double underline |
| `ui.debug.variable.written` | Added over it where the variable is written | bold, underline |
| `ui.debug.variable.read` | Added over it where the variable is read | dotted underline |
| `ui.debug.variable.used` | Added over it where the variable is used and the language server does not say whether it is read or written | italic, dashed underline |
| `ui.debug.carried` | A frame carried over from an earlier stop | `ui.text.inactive`, in italics |
| `ui.debug.rewind` | The `REWIND` marker | `warning`, bold and reversed |
| `ui.debug.loading` | The loading spinner and its text | `ui.debug.active`, `ui.text.focus` |
| `ui.debug.loading.bar` | The filled part of the loading bar | the spinner's colour |
| `ui.debug.loading.glow` | The glow that runs along it | the spinner's colour, bold |
| `ui.debug.loading.track` | The empty part | `ui.text.inactive` |
| `ui.virtual.step-time` | The time that a line took | `ui.virtual.inline-blame`, `ui.virtual.inlay-hint`, `ui.text.inactive` |

In the statusline, the `REWIND` marker is black on yellow when `ui.debug.rewind` is unset.

The [timeline](../guide/debugging/playback.md) on the mode bar has these:

| Scope | What it styles | Falls back to |
| --- | --- | --- |
| `ui.modebar.lineline` | The timeline | `ui.modebar.info` |
| `ui.modebar.lineline.playhead` | The position in the record; bold | `ui.debug.active` |
| `ui.modebar.lineline.dead` | Where the thread did not exist | `error` |
| `ui.modebar.lineline.gap` | A stretch run at full speed | `ui.text.inactive` |
| `ui.modebar.lineline.now` | The end of the record | `ui.text.inactive` |
| `ui.modebar.lineline.breakpoint` | A breakpoint | `ui.debug.breakpoint`, `error` |
| `ui.modebar.lineline.exception` | An exception | `error` |
| `ui.modebar.lineline.pause` | A pause | `ui.debug.active`, `ui.text.focus` |
| `ui.modebar.lineline.switch` | A switch of thread | `info` |
| `ui.modebar.lineline.end` | The end of the program | `ui.text` |
| `ui.modebar.lineline.covered` | The point from which playback can stop in every file | `hint`, `ui.text.inactive` |
| `ui.modebar.lineline.read` | A stop on a line that reads the followed variable | `info` |
| `ui.modebar.lineline.write` | A stop where the value of the followed variable changed | `warning` |

### Codex and Folios

[Codex](../guide/codex/README.md) also uses `ui.text`, `ui.text.inactive`, `ui.text.directory`,
`ui.linenr`, `ui.linenr.selected`, `ui.window`, `ui.background`, `ui.cursorline`,
`ui.cursorline.primary`, `ui.virtual.indent-guide`, `markup.heading` and the scopes of syntax
highlighting. Of the `ui.codex.*` scopes only one colour is used: the background of the cursor,
the foreground of the others.

| Scope | What it styles | Falls back to |
| --- | --- | --- |
| `ui.codex.cursor` | The cursor, by its background | `ui.selection`; reversed where that has no background |
| `ui.codex.relation` | Lines of imports and calls | `keyword` |
| `ui.codex.tint.1` | The tint of a top folder on the [Archive](../guide/codex/archive.md#the-map)'s map; the six are used in turn | `type` |
| `ui.codex.tint.2` | The second tint | `string` |
| `ui.codex.tint.3` | The third | `function` |
| `ui.codex.tint.4` | The fourth | `constant` |
| `ui.codex.tint.5` | The fifth | `namespace` |
| `ui.codex.tint.6` | The sixth | `constant.numeric` |
| `ui.codex.aside` | Names of what stands aside in [the Index](../guide/codex/the-index.md) | `ui.text.inactive` |
| `ui.codex.folio` | Items that are on the Folio; bold | `info` |
| `ui.codex.mine` | Relations that you wrote in a [Folio document](../guide/codex/folio-documents.md) | `hint` |
| `ui.codex.new` | What is new since the document was pinned | `diff.plus` |
| `ui.codex.changed` | Snippets changed since then | `warning` |
| `ui.codex.gone` | What is gone | `error` |
| `ui.codex.archive.added` | Files that a commit added, in the [Archive](../guide/codex/archive.md) | `diff.plus` |
| `ui.codex.archive.changed` | Files that it changed | `diff.delta` |
| `ui.codex.archive.deleted` | Files that it deleted | `diff.minus` |
| `ui.folio.run.running` | A [command](../guide/codex/running-commands.md) that runs | † `warning` |
| `ui.folio.run.passed` | One that passed | † `diff.plus` |
| `ui.folio.run.failed` | One that failed or could not start | † `error` |
| `ui.folio.run.stopped` | One that was stopped | † `ui.text.inactive` |
| `ui.folio.run.char` | Marks for characters that may hide in a command | † `warning` |

### Hex view

The [hex view](../guide/hex-view.md) also uses `ui.selection`, `ui.cursor.primary` (or `ui.cursor`,
or reversed colours) and `diff.delta`.

| Scope | What it styles | Falls back to |
| --- | --- | --- |
| `ui.hex.null` | `00` bytes | `ui.text.inactive`, `comment` |
| `ui.hex.printable` | Printable ASCII | `function` |
| `ui.hex.whitespace` | Whitespace bytes | `string` |
| `ui.hex.control` | Other control bytes | `constant` |
| `ui.hex.other` | Bytes `80` to `ff` | `ui.text` |
| `ui.hex.prefix` | The `0x` of offsets | `ui.text.inactive`, `comment` |
| `ui.hex.offset` | The digits of offsets | `ui.linenr` |
| `ui.hex.match` | Search matches | `ui.highlight`, `ui.selection` |
| `ui.hex.changed` | Memory that the program changed; bold | `ui.debug.value.changed`, `warning` |
| `ui.hex.unreadable` | Memory that cannot be read | `ui.text.inactive`, `comment` |
| `ui.hex.unrecorded` | Memory not recorded at that stop | `ui.virtual.whitespace`, `ui.text.inactive` |

### Dashboard

The [dashboard](../guide/dashboard.md) also uses `ui.background`, `ui.text`, `ui.text.inactive`,
`diff.plus` and `warning`.

| Scope | What it styles | Falls back to |
| --- | --- | --- |
| `ui.dashboard.logo` | The title | `keyword`, `ui.text.focus` |
| `ui.dashboard.logo.shadow` | The shadow of its letters | `ui.text.inactive`, `comment` |
| `ui.dashboard.credit` | The line under the title | `ui.text.inactive`, `comment` |
| `ui.dashboard.heading` | The headings; bold | `ui.text.focus`, `ui.text` |
| `ui.dashboard.label` | The labels of rows | `ui.text.inactive`, `comment` |
| `ui.dashboard.value` | The values | `ui.text` |
| `ui.dashboard.key` | The keys of the actions. Bold on the selection, or reversed, when unset | `ui.selection` |
| `ui.dashboard.action` | The actions | `ui.text` |
| `ui.dashboard.hint` | Other keys beside the actions | `ui.text.inactive`, `comment` |
| `ui.dashboard.spinner` | The spinner of a part that is loading | the title's style |
| `ui.dashboard.panel` | The panels behind text | `ui.background` |
| `ui.dashboard.vortex` | The colour of the picture at its centre | the title's colour |

Two groups of scopes are numbered from 1, without gaps, and only their foreground is used:

- `ui.dashboard.vortex.1`, `ui.dashboard.vortex.2` and so on are the colours of the picture from the
  centre outwards. They replace `ui.dashboard.vortex`.
- [Codex's book](../guide/codex/README.md#the-book) uses `ui.dashboard.logo` and the colours of the
  picture too.
- `ui.dashboard.language.1`, `ui.dashboard.language.2` and so on are the colours of the languages.
  Without them, the colours of `function`, `string`, `keyword`, `type` and `constant` are used.

Without numbered stops, the picture fades from its centre colour into that of `ui.text`.

### Terminals

| Scope | What it styles | Falls back to |
| --- | --- | --- |
| `ui.terminal` | The background and default text of [terminals](../guide/terminals.md) | `ui.background` |
| `ui.terminal.label` | The label of the [line under a terminal](../guide/terminals.md#the-line-under-a-terminal), at a prompt and without the focus | † `ui.text.inactive`, `ui.text` |
| `ui.terminal.label.focused` | The same, with the focus | † `ui.text` |
| `ui.terminal.label.running` | While a command runs. Yellow when unset | nothing |
| `ui.terminal.label.success` | After a command succeeded. Green when unset | nothing |
| `ui.terminal.label.failure` | After a command failed. Red when unset | nothing |

The line itself is drawn with `ui.window`. Without the focus, the colours of the last three are dimmed.

Terminals draw their cursor and selections with the `ui.cursor` and `ui.selection` scopes.

### Practice

The panel of [`:practice`](../guide/practice.md):

| Scope | What it styles | Falls back to |
| --- | --- | --- |
| `ui.practice` | The panel | `ui.popup.info`, `ui.popup` |
| `ui.practice.lesson` | The lesson and, in bold, the title | `ui.text.info`, `ui.text` |
| `ui.practice.goal` | The goal | `markup.raw.block`, `markup.raw`, `ui.text` |
| `ui.practice.label` | Labels; bold | `markup.heading`, `ui.text.focus` |
| `ui.practice.key` | Keys. Bold when nothing is set | `markup.raw.inline`, `markup.raw` |
| `ui.practice.hint` | Hints | `hint`, `ui.text.info` |
| `ui.practice.status` | The status; bold | `ui.text.info` |
| `ui.practice.solved` | The solved state; bold | `diff.plus`, `info` |
| `ui.practice.dim` | Secondary text. Dim when nothing is set | `ui.text.inactive`, `comment` |

## Limitations

- One theme applies to the whole screen, so splits of different languages do not have themes of
  their own.
- Vortex does not support transparent colours of its own. `default` leaves a colour to the terminal.
