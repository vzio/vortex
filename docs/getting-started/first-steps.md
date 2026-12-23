# First steps

This page takes you through a first session: opening a file, changing it, saving it, and finding out
the rest from Vortex itself. It assumes that you have [installed](installation.md) Vortex.

## Opening a file

```sh
vx notes.txt
```

`vx` alone, or with a folder, opens on the [dashboard](../guide/dashboard.md), which shows the
project and lists a few ways to start. `esc` closes it.

## Two modes

Vortex starts in normal mode, where keys are commands: `w` does not write a `w`, it selects the next
word. The left end of the statusline says which mode you are in.

| Mode | Shown as | What keys do | Entered with |
| --- | --- | --- | --- |
| Normal | `NOR` | Move, select and change text | `esc` |
| Insert | `INS` | Type text | `i` and others |
| Select | `SEL` | Extend the selection | `v` |

Press `i`, type something, and press `esc` to return to normal mode. When you are lost, press `esc`.

## Select, then act

Every change has two steps: you select text, see what you selected, and then say what to do with it.
A motion selects what it passes over.

| Keys | What happens |
| --- | --- |
| `w` | Selects up to the next word |
| `w` `d` | Selects it, then deletes it |
| `x` | Selects the line; again, adds the next one |
| `x` `d` | Deletes the line |
| `x` `y` `p` | Copies the line below itself |
| `w` `c` | Replaces a word: deletes it and starts insert mode |
| `u`, `U` | Undoes, redoes |

With `vx notes.txt` on these two lines:

```text
    1  the quick brown fox
    2  jumps over the lazy dog
```

`w` `w` `d` gives `the brown fox`: the first `w` selects `the`, the second `quick`, and `d` deletes
it. Then `u` brings it back.

You can have several selections at once, and every action applies to all of them. `%` selects the
whole file, `s` followed by `fox` and `ret` keeps only the places that say `fox`, and `c` changes
them all as you type. `esc` and `,` return to one cursor. See [Selecting](../guide/selecting.md).

## Moving

| Keys | Where to |
| --- | --- |
| `h`, `j`, `k`, `l` or the arrow keys | Left, down, up, right |
| `w`, `b`, `e` | The next word, the one before, the end of the word |
| `gg`, `ge` | The start, the end of the file |
| `C-d`, `C-u` | Half a window down, up |
| `/` | [Searches](../guide/search.md); `n` goes to the next match |

`g` waits for a second key, and a box lists what can follow. `space`, `m`, `z`, `[`, `]` and `C-w`
do the same. You do not need to remember these keys: press the first and read.

## Saving and leaving

Commands that have a name start with `:`.

| Command | What it does |
| --- | --- |
| `:w` | Saves the file |
| `:q` | Closes the window, and Vortex with the last one |
| `:wq` | Both |
| `:q!` | Leaves without saving |

`tab` completes the names, and the description of a command is shown while you type.

## Finding files and commands

| Keys | What it opens |
| --- | --- |
| `space f` | A list of the project's files. Type a part of the name, and press `ret` |
| `space b` | The open files |
| `space /` | A search in all files |
| `space e` | The [file tree](../guide/file-tree.md) |
| `space ?` | Every command with its keys. Type what you want to do |

These lists are [pickers](../guide/pickers.md). In screens and in lists that have keys of their own,
`?` shows them.

## Learning the keys

Two things are built in:

- [`:practice`](../guide/practice.md) teaches the editing keys with short exercises, from moving to
  macros, and counts your keystrokes.
- `:tutor`, or `vx --tutor`, explains what an exercise cannot: files, windows, git, language
  servers, terminals and the debugger.

## Language servers

For completion, errors and going to definitions, install the language server of your language.
Vortex starts it when you open a file. `vx --health` followed by the name of a language says what is
found:

```sh
vx --health rust
```

See [Language servers](../guide/language-servers.md).

## Settings

Vortex works without a configuration. To change something, run `:config-open`, which opens
`~/.config/vortex/config.toml`, and write what you want to be different:

```toml
theme = "vortex_mono"

[editor]
line-number = "relative"

[keys.normal]
"C-s" = ":write"
```

`:config-reload` applies it. [Configuration](../reference/configuration.md) lists all settings, and
`:theme` followed by a space and `tab` goes through the [themes](../reference/themes.md).

## Where to go next

- [Moving around](../guide/moving.md) and [Editing text](../guide/editing.md) cover the keys that
  you use most.
- [Git](../guide/git/README.md) shows how to look at changes and stage them.
- [Windows and screens](../guide/windows-and-screens.md) explains splits and what else can be in
  them.
- [The index of the documentation](../README.md) lists every page.
