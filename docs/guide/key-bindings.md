# Changing keys

You can bind any key in normal, select and insert mode to a command, a typed command, a sequence of
commands or keys to replay, and add menus of your own.

Add a `[keys]` table to `~/.config/vortex/config.toml`:

```toml
[keys.normal]
C-s = ":write"

[keys.insert]
j = { k = "normal_mode" }
```

`:config-open` opens the file, and `:config-reload` applies your change.

## The tables

| Table | Keys of |
| --- | --- |
| `[keys.normal]` | Normal mode |
| `[keys.select]` | Select mode |
| `[keys.insert]` | Insert mode |
| `[keys.watch]` | [Watch mode](watch-mode.md) |
| `[keys.debug]` | [Debug mode](debugging/debug-mode.md) |
| `[keys.hex]` | The [hex view](hex-view.md) |

Your bindings are added to the default ones; every key that you do not name keeps its binding. The
defaults are listed in [Keymap](../reference/keymap.md).

Each mode has its own table. Select mode starts from the default keys of normal mode, but not from
your changes: to change a key in both, bind it in `[keys.normal]` and in `[keys.select]`.

Any other table name is an error. `[keys.terminal]` and `[keys.terminal-view]` are accepted and
ignored.

## Key names

A character stands for itself, such as `a`, `A` or `?`. Quote a key in TOML unless it is only
letters, digits, `-` and `_`.

| Name | Key |
| --- | --- |
| `space`, `ret`, `esc`, `tab` | Space, Enter, Escape, Tab |
| `backspace`, `del`, `ins`, `null` | Backspace, Delete, Insert, Null |
| `left`, `right`, `up`, `down` | Arrow keys |
| `home`, `end`, `pageup`, `pagedown` | Home, End, Page Up, Page Down |
| `F1` to `F24` | Function keys |
| `minus`, `lt`, `gt` | `-`, `<`, `>` |
| `capslock`, `scrolllock`, `numlock`, `printscreen`, `pause`, `menu`, `keypadbegin` | Lock and system keys |
| `play`, `pausemedia`, `playpause`, `stop`, `reverse`, `fastforward`, `rewind`, `tracknext`, `trackprevious`, `record`, `lowervolume`, `raisevolume`, `mutevolume` | Media keys |
| `leftshift`, `leftcontrol`, `leftalt`, `leftsuper`, `lefthyper`, `leftmeta` | Left modifier keys |
| `rightshift`, `rightcontrol`, `rightalt`, `rightsuper`, `righthyper`, `rightmeta` | Right modifier keys |
| `isolevel3shift`, `isolevel5shift` | Level shift keys |

Modifiers come before the key, each once:

| Prefix | Modifier |
| --- | --- |
| `C-` | Control |
| `A-` | Alt |
| `S-` | Shift |
| `Meta-`, `Cmd-`, `Win-` | Super (the Command or Windows key) |

```toml
[keys.normal]
C-y = ":write"
"C-S-esc" = "extend_line"
A-minus = "no_op"
```

A `-` with a modifier must be written `minus`: `A-minus`, not `A--`. `S-` with a letter is the upper
case letter, so `S-a` and `A` are the same key.

### Keys a terminal may not send

Vortex gets only what your terminal sends. Unless the terminal supports the Kitty keyboard protocol
(see `editor.kitty-keyboard-protocol`):

- `tab` and `C-i` are the same key, and so are `ret` and `C-m`, and `esc` and `C-[`.
- `C-` with a shifted letter arrives as `C-` with the letter.
- Many combinations of modifiers with `ret`, punctuation or digits, and the `Meta-` keys, do not
  arrive at all.

Lock, media and modifier keys are reported only with that protocol.

## What a key can do

| Value | Meaning |
| --- | --- |
| `"move_line_up"` | A command, named as in [Commands](../reference/commands.md) |
| `":write"` | A typed command, with its arguments |
| `"@miw"` | Keys to replay |
| `["open_below", "normal_mode"]` | Commands, run one after the other |
| `{ a = "code_action" }` | A menu |
| `"no_op"` | Nothing: this removes a default binding |

```toml
[keys.normal]
C-o = ":open ~/.config/vortex/config.toml"
ret = ["open_below", "normal_mode"]
A-x = "@xd"
```

A list may hold commands and typed commands, not replayed keys.

### Macros

A value that starts with `@` replays keys as if you pressed them. Characters stand for themselves
and named keys and chords are wrapped in `<` and `>`, as in `"@miw<A-o>"`. They play at once; see
[Macros](macros.md) for recorded and saved macros.

## Menus

A table binds a menu: the first key opens it and shows its entries, and the next one runs one.

```toml
# add an entry to the Goto menu
[keys.normal.g]
a = "code_action"

# a menu of your own on +
[keys.normal."+"]
m = ":run-shell-command make"
t = ":run-shell-command cargo test"
```

- A table for a key that already has a menu adds to it; you only name the entries you change.
- Binding a command to a key that opens a menu replaces the whole menu.
- The default menus that stay open (`Z`, `M`) keep doing so when you add to them. A menu of your own
  closes after one key.
- A menu waits for the next key with no time limit. `esc` cancels it.

In insert mode a menu makes a key sequence such as `j k`. When the next key is not in the menu, the
keys are typed as text.

## Keys of watch mode and debug mode

`[keys.watch]` and `[keys.debug]` change the keys of those two modes. Each of their keys is a single
key: a menu there is ignored. They are looked up before the keys of normal and select mode while the
mode is on.

```toml
[keys.watch]
q = "watch_leave"

[keys.debug]
s = "dap_next"
```

## Keys of the hex view

`[keys.hex]` changes the keys of the [hex view](hex-view.md) and of the memory view. They are looked
up before the keys of normal mode while the view has the focus, and `?` lists them as they are
bound. As in normal mode, they take counts and can open menus.

```toml
[keys.hex]
x = "hex_next_byte"
l = "no_op"

[keys.hex.g]
t = "hex_first_byte"
```

- The commands that act on bytes start with `hex_`. A key may also run a typed command, or a command
  about windows and the editor; commands that act on text do not run in the view.
- `"no_op"` removes a default binding. A character that is left without one is refused with
  `read-only`, except `:`, `space` and `"`, which the keys of normal mode take.
- Overwrite mode does not use this table: what you type there is data.
- While watch mode or debug mode is on, its keys come first, unless the view is overwriting or
  selecting. `esc` belongs to the view.

## Keys for one workspace

A `.vortex/config.toml` in a workspace can hold `[keys]` too. It is applied after yours, and only in
a [trusted workspace](workspace-trust.md). See [Workspace
configuration](../reference/configuration.md#workspace-configuration).

## Keys that cannot be bound

- `.` in normal and select mode always repeats the last insertion, whatever you bind to it. `.` can
  still be the second key of a menu, and `[keys.hex]` can bind it in the hex view.
- A digit from `1` to `9` that you bind no longer starts a count.
- The keys of pickers, prompts, completion and other popups, and of full-window views such as the
  file tree, are fixed. In the window of such a view, the commands of your keymap that concern
  windows and the editor still work. The hex view is the exception: its keys are in `[keys.hex]`,
  apart from those of its overwrite mode.
- Mouse actions cannot be bound.

The key bound to `toggle_terminal` in normal mode is also the key that leaves a terminal's insert
mode: rebinding it moves both. See [Terminals](terminals.md).

## When the configuration has an error

An unknown command or a key name that does not parse makes the whole file invalid. At start, Vortex
prints the error and waits for `ret`, then uses the default configuration. On `:config-reload`, the
error is shown and the configuration in use stays.

## Settings

`[keys]` is described in [Configuration](../reference/configuration.md#keys), and
`kitty-keyboard-protocol` in [`[editor]`](../reference/configuration.md#editor).
