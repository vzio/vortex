# The debug panel

The debug panel is where you read what the program holds: its variables, your watch expressions, the
call stack, the breakpoints and the console.

```text
 1 Variables  2 Watch  3 Call stack  4 Breakpoints  stopped: breakpoin… │ 5 Console
 ▾ Locals                                                               │   16 hidden breakpoints in 1 file (10 ms)
   ▸ prices = int[4] @ 0x7fffffffb4e0  int[4]                           │   › order.items * 2
   ▸ order = order @ 0x7fffffffb4f0  order                              │   (int) $0 = 8  (int)
     worker = 0  pthread_t                                              │
 ▸ Globals                                                              │
 ▸ Registers                                                            │
```

The panel opens when a session starts, without taking the keys, and hides when the session ends.
Press `tab` or `C-g` in debug mode, or `C-g` outside it, to focus it. `P` in debug mode shows or
hides it.

## Sections

| Section | What it shows |
| --- | --- |
| `1 Variables` | The scopes of the selected frame, as a tree |
| `2 Watch` | Your expressions and their values |
| `3 Call stack` | The threads, and the frames of each that you open |
| `4 Breakpoints` | Every breakpoint, by file |
| `5 Console` | The program's output, the adapter's messages and what you evaluated |

In a panel of 120 columns or more the console shows beside the other sections. In a narrower one it
is the fifth tab. The tab bar also shows the state of the session, its name, the number of lines run
and the search of the section.

The console follows new output while its cursor is on the last line.

## Keys

| Key | What it does |
| --- | --- |
| `j`, `k`, `down`, `up`, `C-n`, `C-p` | Moves down, up |
| `gg`, `G`, `home`, `end` | Goes to the first, the last row |
| `C-d`, `C-u`, `pagedown`, `pageup` | Moves by half a panel, by a whole one |
| `tab`, `S-tab`, `w`, `b`, `1` to `5` | Goes to the next, the previous or a given section. In debug mode `tab` returns to the editor |
| `ret` | Opens or closes a value (while [overwriting](#overwriting), edits it); selects a frame or thread; goes to a breakpoint; in the console, evaluates |
| `l`, `h`, `right`, `left` | Opens, closes. On a closed value, `h` goes to its parent |
| `s` | Searches the section as you type |
| `c` | Changes a variable's value, a watch expression or a breakpoint's condition |
| `m` | Sets a breakpoint's log message |
| `a` | Adds a watch expression; on a variable, watches it |
| `d` | Deletes the watch or breakpoint; in the console, clears it |
| `t` | Turns a breakpoint off or on |
| `y` | Yanks the value, frame name, console line or breakpoint's place to the default yank register |
| `i` | Evaluates an expression |
| `*` | Marks a variable, so that [fast forward](playback.md#fast-forward) stops when it changes |
| `M` | Opens the [memory](#memory) of the value |
| `z` | Freezes or thaws the thread under the cursor |
| `o` | Runs only the followed thread during steps, or all threads again |
| `p` | Continues or pauses the thread under the cursor |
| `u` | Changes the unit of a step: line, statement or instruction |
| `{`, `}` | Rewinds ten stops back, forward |
| `?` | Shows the panel's keys |
| `q` | Hides the panel |
| `esc` | Drops the value being typed; ends overwriting; clears the search of the section; stops [following a variable](#following-a-variable) and hides the panel. One press does the first that applies |
| `C-g` | Returns to the editor and leaves the panel open |
| `:`, `C-space` | The command line; the scratch terminal |

Outside the call stack, `z` and `p` act on the followed thread. `u` works only with an adapter that
offers a choice of step units.

A key in this table does what the table says while the panel is focused, even where debug mode has
the same key. Every other key goes to [debug mode](debug-mode.md#keys) while it is on, so `space`,
`H`, `L`, `.`, `f`, `r`, `e` and `<`, `>` work with the panel focused. For instance, `i` evaluates
here, and `.` still steps over.

The mouse works too. A click focuses the panel and puts the cursor on a row, a second click on the
row acts as `ret`, a click on a tab switches to it, and the wheel moves. A click elsewhere gives the
keys back.

## The window

The panel is a window of its own kind: the window keys, resizing and `:q` work on it (see [Windows
and screens](../windows-and-screens.md)). It opens at the bottom, a third of the editor high. To put
it elsewhere:

```toml
[editor.debugger.panel]
position = "right"
size = 40
```

`position` is `bottom`, `top`, `left` or `right`, and `size` is a percentage from 10 to 90. A wide
panel puts the console beside the data by itself. You do not split it.

## What a stop shows

At every stop the editor jumps to the top frame, and the panel loads, in the background:

- the threads and the call stack of the thread that stopped;
- the scopes of the frame, with the first inexpensive scope open;
- every value you had opened, found again by its path of names;
- the watches.

A value that differs from the previous stop in the same function is highlighted. A value loads its
children when you open it. A load that a newer stop has overtaken is dropped, so fast stepping does
not show old values.

## Threads and the call stack

```text
 ▸ 23823 orders  breakpoint
 ▾ 25153 orders  breakpoint  ◉ spectating
```

`◉ spectating` marks the thread that playback [follows](playback.md#following-a-thread). When an
adapter runs several sessions (js-debug runs each worker in its own), the threads are listed under
the session's name.

`ret` on a thread follows it and shows its top frame. `ret` on a frame shows its code and its
variables. A frame without source says `no source`.

In debug mode, `t` picks a thread and `F` a frame from a list.

## Watches

Add a watch with `w` in debug mode or `a` in the panel. A watch is an expression in the language of
the adapter, evaluated in the selected frame at every stop. An expression that cannot be evaluated
shows the adapter's error.

`c` on a watch edits its expression, and `d` deletes it. Watches are kept while Vortex runs.

## Following a variable

With the cursor on a variable in Variables, or on a watch that is a plain name, the editor shows
where the variable is used and when it changed. The bar names it: `following total`. On
a field, the variable it belongs to is followed.

```text
 let mut total = 0;                    declared: bold, italic, double underline
 total += price;                       written:  bold, underline
 println!("{total}");                  read:     dotted underline

 ██▿███▾██▿███▾██▿███▾███████▿█████████████████████████████████████████┃
```

**In the code**, in every window that shows the file, the places where the variable is declared,
written and read have a [style of their own](../../reference/themes.md#debugger). They come from the
language server: the definition, and the highlights of the document. When the server does not tell
reads from writes, every place but the declaration is drawn as a use. Without a language server
nothing is drawn in the code. The places disappear when the file is edited.

**On the [timeline](debug-mode.md#the-timeline)**, `▾` marks the recorded stops where the value
changed, and `▿` the stops on a line that reads it. `n` and `N` go to the next and the previous
change, into a [rewind](playback.md#rewind) when it is in the past.

- The variable is the one of the selected frame. When the name is declared more than once in the
  function, the declaration is the one that can be seen from the frame's line, as the language
  server says. The places and stops of the others are not marked.
- Only the stops of the same thread, in the same function and at the same depth of the call stack
  count. In another call of the function it is another variable.
- A change is marked at the first recorded stop where the value differs, within the
  [levels recorded](playback.md#what-is-recorded). What a callee changes through a pointer shows
  when the frame is fetched again.
- A read through a pointer or a reference is not tracked: after `let r = &x`, the line with `*r` is
  not marked as reading `x`.
- When several variables of a frame have the same name and the adapter does not say which is which,
  the stop is left out.

The variable stays followed when the cursor leaves the panel, until another one is chosen, `esc` in
the panel, or the end of the session.

## From the code to a variable

`ret` in debug mode's [view mode](debug-mode.md#following-and-view-mode) shows the variable under
the cursor in the panel, wherever it is in the tree, and opens what is above it. On a field, as on
`items` in `order.items.len()`, it is the whole expression up to the cursor: `order.items`.

What is not among the variables of the frame is evaluated by the adapter and shown in the watches
with `this stop only`. It goes when the program moves.

When there is no value to show, the note on the bar says why:

| Note | Why |
| --- | --- |
| `total: optimized out` | The compiler kept no value at this place |
| `total: not in scope here (count)` | The name belongs to another function, or to another declaration than the one seen from the line of the frame (`count` is its function) |
| `total: the program is running` | There is no stop to look at |
| `total: not recorded at this stop` | In a rewind, the record does not have it |

Telling a shadowed name from another needs a language server.

## Changing values

`c` on a variable or a watch asks for a new value and sends it to the program. It works where the
adapter can set values, and not in a rewind.

After a value was sent, everything shown is read back from the program: the row shows what the
program holds, which can differ from what was typed when the adapter rounds. The watches, the other
names of the same value and the memory views are loaded again. A value that differs says so, with
the value that the program had left:

```text
     total = 42  int  ✎ by hand, was 3
     ratio = 0.5  ✗ 'x' is not a valid value  float
```

When the adapter refuses, its answer stays beside the value until the program moves on.

A stop where something was changed by hand is recorded again, so that a rewind shows the mark there.
The followed variable does not count it as a change of the program's.

## Overwriting

`O` in debug mode turns overwriting on: one way to change variables, watches and memory. The bar
says `OVERWRITE`. `O` or `esc` turns it off.

- `ret` on a variable or a watch edits its value in its row, starting from the current one. `ret`
  sends it and `esc` drops it. `left`, `right`, `home`, `end`, `C-w`, `C-u` and `C-k` work as on the
  command line. `l` and `h` still open and close a value.
- `ret` on a variable in the code, in view mode, edits it at its place in the panel.
- A [memory view](#writing-memory) overwrites from the start, and its bytes are sent with `:write`. In
  it `esc` first ends the typing, and then the mode.

It can be on only while the program is paused at the present. It cannot be turned on in a rewind or
while the program runs, and it turns itself off when the program continues.

## Evaluating

`x` in debug mode, `i` in the panel, or `:debug-eval EXPRESSION` evaluates an expression in the
selected frame. The console shows it, then its value and type. The input keeps a history in the `=`
[register](../registers.md).

The result is text: an object cannot be opened there. Watch it to open it.

Long values are cut at the width of the panel. `y` yanks the whole value.

## Memory

With an adapter that reads memory, a value that lives in memory has `▦` after it. `M` in the panel
(`m` in debug mode) opens its memory in the [hex view](../hex-view.md), in the window for documents,
with the cursor on the value's address. `lldb-dap` 18 does not offer this.

| Command | What it opens |
| --- | --- |
| `:debug-memory` | The memory of the value under the panel's cursor |
| `:debug-memory 0x7ffee3b4a010` | The memory at an address |
| `:debug-memory EXPRESSION` | The memory that the value of the expression points to |

When there is nothing to show, Vortex says so:
`this debugger (NAME) doesn't support viewing memory`, `NAME has no memory to show`, or
`EXPRESSION doesn't point to memory`. Opening an address when no memory view of the session is open
needs an adapter whose memory references are addresses.

A stop does not replace a memory view that has the focus: the source appears in another window, and
in a new split when there is none.

The view has the hex view's modes, search and movement, and its offsets are addresses. The status
line shows the address, the byte and where it lies from the value, such as `buf+0x10`. It reads only
what it shows. Memory has no first or last byte, so `gg` and `ge` say so. Bytes that cannot be read
show as `??`. A search looks through the bytes read so far, not the whole address space. Opening the
same value again goes to its view.

At every stop the bytes on screen are read again, and those that changed since the stop before are
highlighted. While the program runs, the view keeps the last stop's bytes and says
`running · the last stop's bytes`, and after the session `session ended · its last bytes`.

### Writing memory

`i` overwrites bytes as in a file, where the adapter writes memory, and only while the program is
paused. It is refused while the program runs, plays or fast forwards, in a rewind, and on `??`.
`:write` sends the changed bytes to the program. `u` writes the old bytes back at once, and `U` the
new ones again, so that memory always matches the view. `:write PATH` is refused: memory is not a
file. `lldb-dap` writes memory from LLVM 21.

Writing a variable's memory changes what the program reads only where its code reads that memory. A
compiler can keep a copy of a value elsewhere, even in a debug build.

## Settings

[`[editor.debugger.panel]`](../../reference/configuration.md#editordebuggerpanel) has `position` and
`size`. The colours of the panel are scopes listed in [Themes](../../reference/themes.md#scopes).
