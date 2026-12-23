# Macros

A macro is a recording of your keys that you can play again. You can keep a macro under a name and
run it from the actions menu, and watch it as it plays.

Press `Q`, type the keys, and press `Q` again. `q` plays them. For example, to add `- ` before each
of a few lines, put the cursor at the start of the first one and type:

```text
Q i - space esc j gh Q
3q
```

The spaces above separate the keys; do not type them.

## Keys and commands

| Key | Command | What it does |
| --- | --- | --- |
| `Q` | `record_macro` | Starts or stops recording |
| `q` | `replay_macro` | Plays the macro; a count plays it that many times |
| `"a Q`, `"a q` |  | Records into register `a`, or plays it |
| `esc` |  | Stops a macro that is playing |
| `space a` |  | Lists the actions, including your saved macros |
|  | `:save-macro NAME` | Saves the macro for the file's language |
|  | `:save-macro --all NAME` | Saves it for every language |
|  | `:delete-macro NAME` | Deletes a saved macro |
|  | `:macro-watch [COUNT]` | Plays the macro at a speed you can follow |

## Recording

`Q` records into the register `@`, or into the register you name first. While you record, the
register's name shows in the bottom right corner, as `[@]`. Press `Q` again to stop; that key is not
part of the macro.

A macro is text in a [register](registers.md): keys written as in the configuration file, such as
`i- <esc>`. You can paste it with `"@p`, change it, yank it back with `"@y` and play it. A register
must hold a single value to be played, so yank it with one selection.

Playing an empty register is an error. A macro cannot play its own register; it can play another.

## Playing

A macro plays one step at a time, at `macro-speed` steps a second (20 by default), and each step is
drawn. A step is one key, or one text inserted from the [literal register](#the-literal-register).
With `macro-speed = 0` it plays all at once. A count, as in `3q`, repeats the macro.

While it plays step by step, the [mode bar](interface.md) shows the macro, with the register or the
saved macro's name:

```text
 ▶ MACRO [@]                      step 2 of 10                        Esc  stop
```

- `esc` stops the macro. The steps left are dropped, and what it did so far stays. If it left
  something half done, such as insert mode, a prompt, a menu or a count, that is closed.
- Other keys, mouse clicks and pastes are ignored until the macro ends. They are not queued.
- A macro played from inside a macro plays at that point, before the rest of the outer one.
- One `u` undoes the whole macro, with all its repeats, whether it finished or was stopped.

`:macro-watch` plays at `macro-speed`, or at 20 steps a second when `macro-speed` is `0`.
`"a:macro-watch` plays register `a`.

Macros bound to keys with `@` in [your configuration](key-bindings.md#macros) play at once.

## The literal register

A macro records keys, not text. When you press `d`, `c` or `y` inside a macro, the default register
changes, so a text that you yanked before recording is gone by the time you paste it. The register
`=` solves this: while you record, a paste from it is recorded as the text it pasted.

```text
"=y      yank the text before recording
Q        record
"=P      paste it inside the macro
Q
```

The macro then inserts that text on every play, whatever any register holds by then.

- This works with `p`, `P`, `R` and, in insert mode, `C-r =`.
- A count and the register prefix are part of what is recorded.
- With several cursors, each value is recorded, and on replay each cursor gets its own. Extra
  cursors get the last value.
- The replayed text is inserted as a paste: no automatic pairs, indentation or completion.
- When you are not recording, `=` is an ordinary register.

In the macro's text such a paste looks like `<paste_after "text">`, with `\\`, `\"`, `\n`, `\t` and
`\r` escaped. The other forms are `<paste_before "text">`, `<replace_with_yanked "text">` and
`<insert_register "text">`.

## Saved macros

`:save-macro NAME` saves the macro of the register `@` for the language of the current file, or
under `text` for a file without a language. The name is the rest of the line, spaces included.
`"a:save-macro NAME` saves register `a`, and `--all` saves for every language.

Saving a name that already exists in that file replaces it. `:delete-macro NAME` removes the macro
of the current language if there is one, and otherwise the one for every language. `tab` completes
the names.

`space a` lists the saved macros of the file's language and those for every language, each twice:

```text
 macro - bullet         macro
 macro - bullet (watch) macro
```

The first plays at `macro-speed`, the second at the speed of `:macro-watch`.

### The files

Each language has its own file, `LANGUAGE.toml`, and `all.toml` holds the macros for every language.
The [setting](../reference/configuration.md#editor) `macros` chooses the folder:

| `macros` | Folder |
| --- | --- |
| `"user"` (the default) | `~/.config/vortex/macros/` |
| `"repo"` | `.vortex/macros/` at the root of the repository that holds the file |

```toml
[[macro]]
name = 'wrap in Some'
description = 'Wraps the selection in Some(...)'
keys = 'cSome(<C-r>")<esc>'
```

`description` is optional; you write it by hand, and saving the macro again keeps it. The files are
meant to be edited. `:save-macro` and `:delete-macro` change only the table of that macro, with any
comments right above it, and leave the rest as you wrote it. The files are read when you use them,
so an edit takes effect at once. An error in a file is reported with its line. `space a` then shows
no saved macros, and the file is never written over.

With `macros = "repo"`:

- The first save creates `.vortex/` and adds `.vortex/` to the repository's `.git/info/exclude`, not
  to `.gitignore`. Commit the folder if you want to share the macros.
- A macro can run shell commands, so the macros of a repository are read and written only in a
  [trusted workspace](workspace-trust.md). Elsewhere `space a` shows none, and saving and deleting
  fail.
- Saving or deleting in a workspace that you trusted keeps it trusted.

## Settings

[`[editor]`](../reference/configuration.md#editor) has `macro-speed`, the speed of playing, and
`macros`, the folder for saved macros.

## Limitations

- `C-r =` in a prompt, such as the command line or a search, is recorded as keys, not as text.
- While a macro plays step by step, you can only stop it.
