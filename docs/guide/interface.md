# The interface

The screen shows your windows, a statusline under each of them, and one line at the bottom for
messages and prompts. Other parts appear only while you need them: the menu of the keys that can
follow, the mode bar, popups and help.

Here Vortex shows the line of open buffers, one window with its gutter, the statusline and the
message area:

```text
 notes.md  a.rs
    1  fn main() {
    2      let total = 1;
    3      println!("{}", total);
    4  }
    5 ▍// changed
    ~

 NOR   a.rs                                                         1 sel  5:11
'a.rs' written, 6L 71B
```

| Part | Where | What it shows |
| --- | --- | --- |
| Buffer line | Top row | The open buffers. Off by default |
| Gutter | Left of the text | Line numbers and marks |
| Statusline | Under each window | The mode, the file and the state of the window |
| Mode bar | Above the message area | The state and keys of watch mode, debug mode or a macro |
| Message area | Bottom row | Errors, the results of commands, prompts and pending keys |

Windows and the screens that are not text, such as a terminal or a diff, are described in [Windows
and screens](windows-and-screens.md).

## The buffer line

The buffer line lists the open buffers by file name, with `[+]` after a buffer that has unsaved
changes. The buffer of the focused window is highlighted. It is shown when `bufferline` is
`"always"`, or, with `"multiple"`, while more than one buffer is open.

```toml
[editor]
bufferline = "multiple"
```

## The gutter

The gutter is made of columns, chosen by `editor.gutters`. By default they are, from the left:
diagnostics, a space, line numbers, a space and changes.

| Column | Name | What it shows |
| --- | --- | --- |
| Diagnostics | `diagnostics` | Marks for diagnostics, bookmarks, breakpoints and the line where the debugged program stopped |
| Line numbers | `line-numbers` | The number of each line, and `~` for the empty line after the last |
| Changes | `diff` | The lines changed since the last commit, or by a watch session |
| Code actions | `code-action-hint` | `⋮` on the cursor's line when a code action is available. Not shown by default |
| Space | `spacer` | One empty column |

The diagnostics column holds one mark per line. The line where a debugged program stopped (`▶`)
comes first. Then, in debug mode, come breakpoints, and otherwise
[bookmarks](history-and-bookmarks.md), shown as their number from `1` to `9`, then `◆`. A diagnostic
shows as `●` in the colour of its severity, and a merge conflict as `◆`. A bookmark on a line with a
diagnostic takes the diagnostic's colour.

In the changes column, `▍` marks an added or changed line and `▔` marks the place where lines were
removed. During and after a [watch session](watch-mode.md), the column shows the changes of the
session, including the ones you accepted (`✓`) or rejected (`✗`).

With `line-number = "relative"`, lines are numbered by their distance from the cursor's line. The
numbers are absolute in insert mode and in windows without the focus.

## The statusline

Each window has a statusline, except a terminal, which has [a line of its
own](terminals.md#the-line-under-a-terminal). It has a left, a centre and a right section, each a list of elements.
Windows side by side are separated by `│`.

The mode is shown as `NOR`, `INS` or `SEL`, only in the focused window. While a sticky mode is
active, its own name is shown in its place, such as `MOV` in [move mode](editing.md#moving-lines). A
screen such as a diff or a Markdown page shows its own name there.

By default the statusline shows the mode, a spinner while a language server works, the file name,
the read-only and modification indicators on the left, and diagnostics, the watch and debug state,
the shell state, the number of selections, the selected register, the cursor position and the file
encoding on the right.

The reference lists [all elements](../reference/configuration.md#editorstatusline).

The `watch` mark blinks when a change arrives. Click it to return to watch mode.

## The mode bar

The mode bar is shown only while something changes what keys do: watch mode, debug mode or a running
macro. It stands between the windows and the message area, and the windows shrink to make room. A
menu of pending keys is drawn above it.

This is the bar of watch mode:

```text
 WATCH ● following                a.rs · 1/1 change · 1 file              followed a.rs:2
  v  look   n  next   N  previous   a  accept   x  reject   y  yank   c  changes   Esc  leave
```

| Bar | Rows | What it shows |
| --- | --- | --- |
| Watch mode | 2 | Following or looking, the current change, the latest activity, then the keys |
| Debug mode | 3 | The state of the program and the playback, a timeline, then the keys |
| Playing a macro | 1 | The register, the step reached and `Esc` to stop |

Each badge shows the key that the mode's keymap has for its command: a remapped command shows its
new key, and a command with no key has no badge. Click a badge to run its command. In a narrow
window the bar first cuts the note, then removes the labels of the badges, then the last badges, and
then cuts the information with `…`.

While watch mode or debug mode is on, the text windows have a background of their own, so that the
mode is visible at a glance. Terminals and screens keep theirs. Leaving a mode, however you leave
it, restores normal editing on the file and line that the mode was showing.

The details of each bar are in [Watch mode](watch-mode.md), [Debug mode](debugging/debug-mode.md)
and [Macros](macros.md).

## The message area

The bottom row shows errors (from a language server, from reading or writing files, from git or from
a command that failed), the short result of a command you ran, such as the outcome of `:w`, and
questions that wait for an answer, such as `y/n`. It also holds the [command line and other
prompts](pickers.md#the-command-line-and-other-prompts).

At its right end it shows the count and the keys typed so far, `[a]` while a macro is being recorded
into register `a`, and `[⚠]` in a [workspace that is not trusted](workspace-trust.md).

Keys and help are not written there. They are in the menus, the mode bar and the `?` help.

## Menus of pending keys

After a key that waits for another, such as `space`, `g`, `m`, `[`, `]`, `z`, `Z` or `C-w`, a box
lists the keys that can follow, with what each does. The keys typed so far are shown on its lower
border.

```text
┌Goto─────────────────────────────────────────────────┐
│ ── in the file ──────────────────────────────────── │
│ g  Goto line number `<n>` else file start           │
│ e  Goto last line                                   │
│ ...                                                 │
│ ── on the screen ────────────────────────────────── │
│ t  Goto window top                                  │
│ c  Goto window center                               │
│ b  Goto window bottom                               │
│ ── LSP ──────────────────────────────────────────── │
│ d  Goto definition                                  │
└─────────────────────────────────────────────────────┘
```

The keys are grouped under headings:

| Menu | Groups |
| --- | --- |
| `space` | files, search, git, LSP, clipboard, comments, windows and debug, commands |
| `g` | in the file, on the screen, LSP, files, history |
| `[` and `]` | diagnostics and changes, syntax, lines, terminal |
| `z` and `Z` | align, scroll, search |
| `C-w` and `space w` | splits, screens, focus, move |

Keys that your configuration adds are listed last, after a separator without a name. A command that
you move to another key keeps its place in the list. The setting `auto-info = false` turns the box
off. Every default key is listed in the [keymap](../reference/keymap.md), and you can change them as
described in [Key bindings](key-bindings.md).

## The `?` help

Screens and lists that have keys of their own show them with `?`: the commit log, the line history,
the lists of changes, the list of worktrees, the bookmark picker, the file tree, the side by side
diff, the hex view, the debug panel and debug mode. Any key closes the help.

In a picker, `?` lists the keys while the picker is in its normal mode. While you type the filter,
`?` is part of what you type. See [Pickers](pickers.md#normal-mode-in-pickers).

In the hex view, `?` is this help and not a backward search: type `/` and then `N`.

## Popups

Documentation, the output of `:!` and similar content appear in popups. `C-d` or `pagedown` scrolls
down, `C-u` or `pageup` scrolls up, and `esc` or `C-c` closes. Some popups also close when you press
another key or click, and the key then does what it usually does. When there are several hover or
signature help texts, `A-n` and `A-p` switch between them.

In a menu such as the completion list, `tab`, `down` or `C-n` selects the next entry, `S-tab`, `up`
or `C-p` the previous one, `C-d` and `C-u` move by a page, `ret` accepts and `esc` closes.

## The mouse

| Action | Result |
| --- | --- |
| Click in a window | Places the cursor and focuses the window |
| `A-click` | Adds a cursor |
| Drag | Selects |
| Release after a drag | Copies the selection to the mouse register, by default the primary clipboard `*` |
| Middle click | Pastes before the click |
| `A-middle click` | Replaces the selections with the mouse register |
| Wheel | Scrolls the window under the pointer, without focusing it |
| Click in the gutter, in debug mode | Sets or removes a breakpoint |
| Right click in the gutter, in debug mode | Edits the condition of the breakpoint |
| `A-right click` in the gutter, in debug mode | Edits the log message of the breakpoint |
| Click on a badge of the mode bar | Runs its command |

The copy after a drag and the two middle click actions need `middle-click-paste`. Screens handle the
mouse themselves, and a [terminal](terminals.md) passes it to a program that asks for it. While
watch mode follows changes, the mouse does not move the text. Pickers and prompts ignore the mouse.

## Settings

| Setting | What it is for |
| --- | --- |
| [`bufferline`, `auto-info`, `color-modes`, `popup-border`, `line-number`](../reference/configuration.md#editor) | The parts of the screen |
| [`mouse`, `middle-click-paste`, `mouse-yank-register`, `scroll-lines`](../reference/configuration.md#editor) | The mouse |
| [`[editor.statusline]`](../reference/configuration.md#editorstatusline) | The elements of the statusline and their separator |
| [`[editor.statusline.mode]`](../reference/configuration.md#editorstatuslinemode) | The names of the modes |
| [`[editor.gutters]`](../reference/configuration.md#editorgutters) | The columns of the gutter |
| [`[editor.gutters.line-numbers]`](../reference/configuration.md#editorguttersline-numbers) | The width of the line numbers |

The colours of every part are described in [themes](../reference/themes.md#scopes).

## Limitations

A menu of pending keys that is taller than the window is cut off at the bottom.
