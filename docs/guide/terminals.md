# Terminals

Vortex runs shells in windows of their own, so that you can build, test and use git without leaving
the editor. One of them, the scratch terminal, is a key away from anywhere: press it to run a
command, press it to put the terminal out of sight, and the shell goes on.

Press `C-space`, type `cargo test` and press `ret`. Then press `C-space` twice: the first press
enters the terminal's normal mode, the second hides the terminal.

## The scratch terminal

`C-space` is called the mod. What it does depends on where you press it:

| Where | What `C-space` does |
| --- | --- |
| Editor, in normal mode, or in insert mode unless `[keys.insert]` binds it | Shows the scratch terminal and focuses it, in insert mode |
| Terminal in insert mode | Enters normal mode |
| Terminal in normal mode | Hides the scratch terminal. Another terminal gives the focus back to the last text window |

The scratch terminal opens along an edge of the editor, at the bottom and a third of the height by
default. The mod brings it back to the same place, with the same shell and what was on its screen.
If there is no text window, a scratch buffer is opened beside it.

| Key | Command | What it does |
| --- | --- | --- |
| `C-space` | `toggle_terminal` | Show, leave or hide, as above |
| | `:run-shell-command`, `:sh` | Show the scratch terminal and run a command in it. Without a command, show and focus it |
| `C-T` | `rerun_last_command` | [Run its last command again](#rerunning-the-last-command) |
| | `:shell-popup`, `:!` | Run a command and show its output in a [popup](interface.md#popups), outside any terminal |

```text
:sh cargo build
:!git describe
```

`C-T` is `Ctrl-Shift-t`. `:q` and `C-w q` hide the scratch terminal and keep its shell, unless it is
the last window. `exit` or `C-d` in the shell ends it and closes the window; the next `C-space` or
`:sh` starts a new shell.

## More terminals

| Key | Command | What it does |
| --- | --- | --- |
| `C-w T s` | `:terminal`, `:term` | A new terminal in a split below |
| `C-w T v` | `:vterminal`, `:vterm` | A new terminal in a split to the side |

In a terminal, `C-w s`, `C-w v`, `:hsplit` and `:vsplit` also open a new terminal. The mod does not
hide these terminals. `:q` and `C-w q` close them and end their shells.

[Window keys](windows-and-screens.md) and clicks move to and from terminals as between other
windows. Entering a terminal window always starts in insert mode.

## The modes

A terminal has its own modes, shown in [the line under it](#the-line-under-a-terminal).

### Insert mode

Insert mode (`INS`) is the default. Every key goes to the program in the terminal, including `esc`,
`C-w`, `C-T` and `C-c`, and pasted text goes to the program. The only key that stays with Vortex is
the mod.

### Normal mode

The mod enters normal mode (`NOR`), where the terminal's lines become read-only text: the scrollback
and the screen as they were at that moment, in their colours, with the cursor where the program had
it. You move, search, select (`v`, `SEL`) and yank there with the keys of the editor, and the mouse
acts as in a document.

| Key | What it does |
| --- | --- |
| `i`, `a`, `I`, `A` | Return to insert mode, at the bottom of the output |
| `esc` | Cancel a pending key, count or register, or else return to insert mode |
| `y` | Yank the selection |
| `mo` | Select the output of a command |
| `]$`, `[$` | Go to the next, previous prompt |

A key that changes text reports `a terminal has no text to edit`. A file that you open from here,
with a picker or `gf`, opens in a document window. `:vsplit file` and `:vnew` split the terminal
window. `:w` reports `a terminal's lines aren't a file: they can't be written`. `:bc` and `:q` close
the terminal, or hide the scratch terminal.

The lines do not change while you are in normal mode. Returning to insert mode discards them and
shows the terminal as it is.

## Prompts and command output

These commands rely on the shell marking its prompts, which bash and zsh do under Vortex's [shell
integration](#shell-integration).

| Key | Command | What it does |
| --- | --- | --- |
| `]$` | `:terminal-next-prompt [count]` | Go to the next prompt |
| `[$` | `:terminal-prev-prompt [count]` | Go to the previous prompt |
| `mo` | `:terminal-select-output` | Select the output of the command under the cursor |
| | `:terminal-edit-command` | Edit the command line being typed, in a buffer |

The first three work in normal mode, where `]$` and `[$` extend the selection in select mode. `mo`
selects the whole output of a command: the lines after the command up to the next prompt, without
trailing blank lines. On the last prompt it selects the output of the command before. In a buffer
these commands report `not a terminal`.

### Editing the command line

`:terminal-edit-command` opens the command that you are typing at the prompt in a buffer below the
terminal, highlighted as a shell script, in normal mode with the cursor at the end.

| Command | What it does |
| --- | --- |
| `:w` | Sends the text to the shell's line, without running it |
| `:wq`, `:x` | Sends it and closes the buffer |
| `:q`, `:q!` | Closes the buffer and leaves the line as it was |

Closing returns to the terminal in insert mode. While a program runs, the command reports
`a program runs: there is no command line to edit`.

## Rerunning the last command

`C-T` runs the last command of the scratch terminal again, from any window except a terminal in
insert mode. The focus and the mode stay where they are, so you can edit, press `C-T` and watch the
result. A line that was typed at the prompt and not run is cleared first.

If the scratch terminal is hidden, a strip of it appears: a few lines and the line under them at the
top or bottom, or the usual width on the left or right. A terminal that is already shown keeps its size.
When the command ends, the message area shows the result, such as `cargo check ✓ 3.2s` or
`cargo check ✗ exit 101`. When the shell reports no exit status, it shows the command and the time.

The strip stays until `:q`, `C-w q` or two presses of the mod. One press of the mod grows it to the
full size and focuses it.

`C-T` does nothing and says why in these cases:

| Message | Cause |
| --- | --- |
| `no scratch terminal is running` | There is no scratch terminal |
| `no command has run in the scratch terminal yet` | It has run nothing |
| `a program is still running in the scratch terminal` | The last command has not ended |
| `the shell sends no OSC 133 markers: its last command is unknown` | No shell integration |
| `the last command spans several lines: it isn't rerun` | The command has several lines |

## `vx` in a terminal

In a Vortex terminal, `vx` opens files in the editor that runs the terminal, instead of starting a
second one.

| Command | What it does |
| --- | --- |
| `vx` | Focuses the document window |
| `vx file`, `vx file:line:column` | Opens the files in the document window and focuses it |
| `vx --help`, `--version`, `--health`, `--grammar` | Run as usual |

The shell has this `vx` first on its `PATH`, and `EDITOR`, `VISUAL` and `GIT_EDITOR` are set to
`vx --wait`. A program that asks for an editor, such as `git commit`, opens the file in the document
window and waits until you close the buffer. `:wq`, `:q` and `:q!` there close the buffer, not the
window or Vortex, and return to the terminal in insert mode. `:q!` leaves the file unsaved, so git
aborts a commit whose message is still empty.

The path of that command has no spaces, for programs that split `$EDITOR` at them, unless the
folders of `$TMPDIR` and `$XDG_RUNTIME_DIR` have some and `/tmp` cannot be written to. The path is
in quotes then, which only a shell reads.

The connection is a private socket, named in `VORTEX_TERMINAL_SOCKET`. A `vx` started over SSH or in
a container does not reach it.

## The line under a terminal

A terminal has a thin line where other windows have a statusline. Its label says which program runs
(at a prompt, the shell), the working directory, and the mode:

```text
$ cargo test
   Compiling vortex-core v0.1.0
───────────────────────────────────────────────────────────────── cargo · ~/vortex · INS ─
```

The label takes the colour of the [state of the shell](#the-shell-indicator), and is dimmer when the
terminal does not have the focus. A long path loses its start, as in `…src/vortex/docs`. In a narrow
window the path goes first, then the program; the mode stays. With a theme that draws in ASCII, the
line is made of `-`.

A shell that does not report its commands or its directory shows its own name while a program runs,
and the directory it started in; see [Shell integration](#shell-integration).

## The shell indicator

In the windows that have a statusline, its element `shell` shows `SH` while the shell of the scratch
terminal runs, also while that terminal is hidden.

| State | Colour, unless the theme sets one |
| --- | --- |
| At a prompt | None of its own |
| A command is running | Yellow |
| The last command succeeded | Green |
| The last command failed | Red |

Success and failure stay until you focus that terminal. The label of a terminal's line has the same
colours, for its own shell. The scopes are listed in
[themes](../reference/themes.md#scopes).

## Shell integration

Vortex starts the shell in `$SHELL`, or `/bin/sh`. For bash and zsh it adds shell integration
without changing your startup files: the shell reports its prompts, when a command starts and ends
with its exit status (OSC 133), and its working directory (OSC 7).

Another shell that sends these sequences works as well. Without them, Vortex can tell that a program
runs but not how it ended.

## Watch mode and debug mode

In a terminal's normal mode, the keys of [watch mode](watch-mode.md) and of [debug
mode](debugging/debug-mode.md) come before those of the editor. `esc` still belongs to the terminal:
leave a mode from a text window, or with a command such as `:watch-stop`. Watch mode and the
debugger move through your files in a document window and never take the focus from the terminal.

## Other behaviour

- The buffer picker lists terminals after the buffers, with `terminal` in the `id` column, named by
  shell and working directory.
- `gn` and `gp` skip terminals.
- A file opened from a terminal goes to the document window focused last, or to a new split.
- Vortex checks the open files for changes on disk when the focus leaves a terminal.
- Moving to or from a terminal closes the popups of the window you leave. Pickers and prompts stay.
- `:sh` on a shell that is starting waits for its first prompt, for up to 3 seconds.
- A program that asks for the mouse receives it. Otherwise the wheel scrolls the scrollback.
- Quitting Vortex ends all shells.

## Settings

```toml
[editor.terminal]
position = "right"
size = 40
```

| Setting | What it is for |
| --- | --- |
| [`position`, `size`](../reference/configuration.md#editorterminal) | Where the scratch terminal opens and how large it is |
| [`shell`, `shell-integration`](../reference/configuration.md#editorterminal) | Which shell runs, and whether Vortex integrates with it |
| [`scrollback`](../reference/configuration.md#editorterminal) | How many lines are kept |
| [`rerun-size`](../reference/configuration.md#editorterminal) | The height of the strip of `C-T` |
| [`[editor.statusline]`](../reference/configuration.md#editorstatusline) | Where the `shell` element is |

A theme can colour the terminal with `ui.terminal` and tint everything in it with the
`terminal-phosphor` effect: see [themes](../reference/themes.md).

### Choosing the mod

The mod is the key that runs `toggle_terminal` in normal mode. Binding it to another key moves all
three of its uses:

```toml
[keys.normal]
"C-o" = "toggle_terminal"
```

When no single key is bound to `toggle_terminal`, `C-space` stays the mod, so that you can always
leave insert mode in a terminal.

A program in a terminal never receives the mod. If your terminal emulator cannot send `C-space`,
bind another key. To check, run `cat -v` and press `C-space`: it should print `^@`.

The tables `[keys.terminal]` and `[keys.terminal-view]` are ignored: normal mode in a terminal uses
`[keys.normal]`.

## Limitations

- Normal mode shows the lines as they were when you entered it.
- A terminal is shown in only one window at a time.
- A long line that the terminal wrapped is yanked as several lines.
- `]$`, `[$` and `mo` need a shell that sends OSC 133; without it they report
  `no prompts: the shell sends no OSC 133 markers`.
- Editing the command line needs bash or zsh with Vortex's integration.
- `:sh` while a full-screen program runs in the scratch terminal types into that program.
- `C-T` needs a terminal emulator with the kitty keyboard protocol. Others send `C-t`, which has no
  key binding by default.
- A command of several lines is not rerun.
- In debug mode, `i` is a debugger key, so it does not return to insert mode: use `a`.
- The `runInTerminal` request of a debug adapter opens an external terminal, not one of these.
