# Registers

A register is a named place that holds text. Yanking, deleting and pasting go through one, and so do
searches, commands and macros. Each register is named by a single character.

```text
"ay     yank into register a
"ap     paste from register a
"_d     delete without keeping the text
```

## Choosing a register

Type `"` and the register's name before a command. A list of registers and the start of their
contents appears while Vortex waits for the name. The choice applies to the next command.

| Key | Command | What it does |
| --- | --- | --- |
| `"` then a name | `select_register` | Chooses the register for the next command |
| `C-r` then a name, in insert mode | `insert_register` | Inserts its contents |
| `C-r` then a name, in a prompt | | Inserts its first value into the prompt |

Without `"`, `y`, `d`, `c`, `p`, `P` and `R` use the register `"`, or the one set by
[`default-yank-register`](../reference/configuration.md#editor).

A register holds one value for each selection that was yanked into it. See [Yank and
paste](editing.md#yank-and-paste) for how they are shared out when you paste.

## The registers

| Register | Holds |
| --- | --- |
| `a` to `z` and other characters | Whatever you put there |
| `"` | The last yanked, deleted or changed text |
| `/` | The last search pattern, also that of `s`, `S`, `K` and `A-K` |
| `:` | Command line history |
| `\|` | Shell command history |
| `@` | The last recorded macro |
| `=` | An ordinary register, except while recording a macro: see [the literal register](macros.md#the-literal-register) |

Registers are kept until you quit.

### Special registers

| Register | Reading it gives | Writing to it |
| --- | --- | --- |
| `_` | Nothing | Discards the text |
| `#` | The number of each selection: 1, 2, 3 | Refused |
| `.` | The text of each selection | Refused |
| `%` | The path of the current file, or `[scratch]` | Refused |
| `+` | The system clipboard | Sets the system clipboard |
| `*` | The primary clipboard | Sets the primary clipboard |

`"#p` numbers several cursors, and `"%p` pastes the file's name.

## The clipboard

| Key | Command | Typed command |
| --- | --- | --- |
| `space y` | `yank_to_clipboard` | |
| `space Y` | `yank_main_selection_to_clipboard` | `:clipboard-yank` |
| `space p` | `paste_clipboard_after` | `:clipboard-paste-after` |
| `space P` | `paste_clipboard_before` | `:clipboard-paste-before` |
| `space R` | `replace_selections_with_clipboard` | `:clipboard-paste-replace` |

These are shorthands for the register `+`: `"+y` and `space y` do the same. `:clipboard-yank-join`
puts all selections on the clipboard as one text, with a line break or the separator that you give
between them. The primary clipboard has `:primary-clipboard-yank`, `:primary-clipboard-yank-join`,
`:primary-clipboard-paste-after`, `:primary-clipboard-paste-before` and
`:primary-clipboard-paste-replace`.

Several selections are put on the clipboard one per line. Pasting gives them back to several
selections if the clipboard still holds what Vortex put there. Text from elsewhere is one value.

### Which clipboard Vortex uses

Vortex picks a way to reach the clipboard when it starts. `:show-clipboard-provider` names it.

| Order | On Linux | When |
| --- | --- | --- |
| 1 | `tmux` | Inside tmux |
| 2 | `termcode` | In WezTerm |
| 3 | `wayland` | `WAYLAND_DISPLAY` is set and `wl-copy` and `wl-paste` exist |
| 4 | `x-clip`, `x-sel` | `DISPLAY` is set and the program works |
| 5 | `termcode` | Otherwise |

On macOS the order is `tmux` inside tmux, then `pasteboard` (`pbcopy` and `pbpaste`), then
`termcode`.

`termcode` asks your terminal to set the clipboard with an OSC 52 sequence, which also works over
SSH if the terminal allows it. It cannot read the clipboard: pasting from `+` gives what Vortex last
put there. Use your terminal's own paste key for text from elsewhere.

[`clipboard-provider`](../reference/configuration.md#editorclipboard-provider) chooses one of these,
`none`, or your own commands:

```toml
[editor.clipboard-provider.custom]
yank = { command = "cat", args = ["/tmp/clipboard"] }
paste = { command = "tee", args = ["/tmp/clipboard"] }
```

`yank` is the command that prints the clipboard, and `paste` the one that receives the new text on
its input. The optional `paste-primary` receives what you yank to `*`.

## Commands

| Command | What it does |
| --- | --- |
| `:set-register NAME TEXT` | Sets a register |
| `:clear-register NAME` | Empties a register, or all of them without a name |
| `:yank-join` | Yanks all selections as one value, joined by line breaks or by the separator given |
| `copy_between_registers` | Copies one register into another; it has no default key |

## Settings

In [`[editor]`](../reference/configuration.md#editor): `default-yank-register`,
`mouse-yank-register` and
[`clipboard-provider`](../reference/configuration.md#editorclipboard-provider).

## Limitations

- With `tmux`, `pasteboard` and custom commands without `paste-primary`, there is no separate
  primary clipboard. Text yanked to `*` is not readable from there: `"*p` pastes nothing with `tmux`
  and `pasteboard`, and neither does a middle click.
- With custom commands, `"*p` reads with `yank`, so it pastes the system clipboard even when
  `yank-primary` is set.
