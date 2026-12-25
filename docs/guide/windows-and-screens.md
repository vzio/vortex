# Windows and screens

A window shows one thing at a time: the text of a buffer, or a screen such as a terminal, a diff or
a Markdown page. You can split the editor into several windows and arrange them.

For example, `C-w v` splits the window into two side by side, each with its own statusline:

```text
    1  fn main() {                      │    1  fn main() {
    2      let total = 1;               │    2      let total = 1;
    3      println!("{}", total);       │    3      println!("{}", total);
    4  }                                │    4  }
    ~                                   │    ~
       a.rs                  1 sel  1:1 │ NOR   a.rs                 1 sel  1:1
```

## Keys and commands

Window keys follow `C-w`, or `space w`. The keys `s`, `v`, `q`, `o`, `w`, `h`, `j`, `k`, `l` and `t`
may also be typed with `C`, as in `C-w C-v`.

| Key | Command | What it does |
| --- | --- | --- |
| `C-w s`, `C-w v` | `:hsplit`, `:vsplit` | Split below or to the right, on the same buffer |
| `C-w n s`, `C-w n v` | `:hsplit-new`, `:vsplit-new` | Split with a new scratch buffer |
| `C-w T s`, `C-w T v` | `:terminal`, `:vterminal` | Split with a new [terminal](terminals.md) |
| `C-w f`, `C-w F` | | Open the files named in the selections, in splits below or to the right |
| `C-w V` | | The Markdown page of the buffer, in a split beside it |
| `C-w =` | | The diff of the file, in a split beside it |
| `C-w w` | | Focus the next window |
| `C-w h`, `j`, `k`, `l` | | Focus the window to the left, below, above or to the right. Arrow keys do the same |
| `C-w H`, `J`, `K`, `L` | | Swap the window with the one in that direction |
| `C-w t` | | Turn a split from side by side to stacked, or back |
| `C-w q` | `:quit` | Close the window |
| `C-w o` | | Close all other windows, screens included |

The command `rotate_view_reverse` focuses the previous window. It has no key by default.

`:vsplit` and `:hsplit` take a file to open in the new window. Their short names are `:vs`, and
`:hs` or `:sp`; `:vnew` and `:hnew` open scratch buffers.

`C-w q` and `:q` on the last window quit Vortex, unless buffers have unsaved changes.

## Screens

| Screen | How it opens | Where it opens | How it closes |
| --- | --- | --- | --- |
| [Markdown page](markdown/render-mode.md) | `V` in a Markdown buffer, `:markdown-view` | Over the current window | `V`, `esc` |
| | `C-w V` | A split to the side | `V`, `esc`, `C-w q` |
| [Diff](git/diff-view.md) | `space =`, the lists of changes, the commit log | Over the window of the file | `q`, `esc`, `C-c` |
| | `C-w =` | A split to the side | `q`, `esc`, `C-c`, `C-w q` |
| [Hex view](hex-view.md) | Opening a binary file, `:hex` | Over the current window | `esc`, `ga`, `:hex` |
| [Memory view](debugging/panel.md) | `M` in the debug panel, `m` in debug mode, `:debug-memory` | Over the window of the file | `esc`, `ga` |
| [Terminal](terminals.md) | `C-space`, `:sh`, `C-w T s`, `:terminal` | A split, or an edge of the editor | `:q`, `C-w q`, `exit`; `C-space` hides the scratch terminal |
| [Debug panel](debugging/panel.md) | `space G`, the start of a session, `P` in debug mode | An edge of the editor | `esc`, `q` or `P` hide it |
| [Codex](codex/README.md) | `V`, `space V`, `:codex`, `vx --codex` | Over the current window | `esc` at its top level, `V` |
| [Folio](codex/folios.md) | From Codex, `:folio` | A split to the side | See [Folios](codex/folios.md) |

A screen that covers a window keeps the buffer of that window underneath: closing the screen brings
back the buffer with its cursor and scroll position. A screen opened while another screen is focused
covers the window of the document, or opens in a split. A screen is shown in one window at a time;
opening it again focuses that window. A terminal, the debug panel and a Folio have windows of their
own, which no other screen covers.

Closing a screen that covers the only text window, when every other window is a screen, leaves that
text window hidden.

Where the terminal and the debug panel open is set in
[`[editor.terminal]`](../reference/configuration.md#editorterminal) and
[`[editor.debugger.panel]`](../reference/configuration.md#editordebuggerpanel).

## Keys on a screen

A screen answers to its own keys and to the commands of the editor that are not about text:

- the window keys under `C-w` and `space w`, window motions, splits, `C-w q` and `C-w o`;
- the pickers and the file tree (`space e`);
- `:` and the command palette;
- `ga`, `gA`, `gn` and `gp`;
- the commands of the debugger and of watch mode.

Commands that edit or select text do not run. A typed command that acts on text acts on the window
that the screen covers, or else on the text window focused last. On a Markdown page, `:w` writes the
source, and an editing key returns to the source at the line you are reading and runs there.

`:q` closes the focused window with everything that it covers. `:bc` closes the screen. `:bo` and
`:ba` count text buffers only.

## `esc` and `ga`

On a screen, `esc` first closes what is open on the screen itself, such as a search or a selection,
and then closes the screen. Two screens are different: in a terminal in insert mode `esc` goes to
the program, and the scratch terminal and the debug panel are hidden rather than closed.

[`ga`](history-and-bookmarks.md) on a screen that covers a window closes it as `esc` does, and keeps
it in the history of the window: `ga` again shows it. A diff, a Markdown page, a hex view and Codex,
when they covered a window, can be reached again this way, and from the history picker (`gA`), where
the screen you are on is listed as the present entry. A terminal and the debug panel are not
recorded.

After following a link from one Markdown page to another, `ga` switches between the two pages. In a
screen that has a window of its own and covers nothing, `ga` reports
`A screen's window has no history`.

## Modes on screens

Watch mode and debug mode act on the text window that was focused last, and open one beside the
screen when there is none. The screen keeps the focus. When a screen is focused, the first `esc`
belongs to the screen and a second one leaves the mode.

| Focused window | Which keys come first |
| --- | --- |
| Markdown page, hex view, memory view | The keys of the mode. In the hex view, not while it waits for input of its own, such as a search |
| Diff, debug panel | The keys of the screen |
| Terminal in insert mode | The program gets every key |
| Terminal in normal mode | The keys of the mode |

`esc` in a text window does not hide the debug panel while the panel does not have the focus. `esc`
or `q` in the focused panel hides it, and `C-g` goes back to the documents.

## Screens in the buffer picker

The buffer picker (`space b`) lists the open screens after the buffers. In place of a buffer number
it shows the kind of the screen: `terminal`, `hex` (also for the memory view), `diff`, `page`,
`debug`, `codex` or `folio`. Choosing one shows it.

## Text features and screens

Language servers, saving, `:wa`, the checks for changes on disk, git, the gutter, watch tracking,
completion, search and macros never apply to a screen; the [diff](git/diff-view.md#searching) has a
search of its own. A file opened from a screen is shown in a visible document window, else in the
window that the screen covers, else in a new split.

The hex view and the memory view hold bytes, which `:w` writes in their own way. See [Hex
view](hex-view.md). The dashboard and the pickers are not windows: they lie over the editor and take
no part in the history.

## Limitations

- A screen is shown in only one window at a time.
- The window of a terminal, of the debug panel or of a Folio cannot be covered by another screen.
- There is one debug panel. Its variables, watches, call stack, breakpoints and console are sections
  of it.
