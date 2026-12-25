# Debug mode

Debug mode is where you drive the debugger. While it is on, its keys come before the editor's, one
key for each action, and a bar of three rows above the message area shows the state, a timeline of
the run and the main keys.

```text
 DEBUG ❚❚ paused · breakpoint           H  |◀   h  ◀◀   Space  ▶   l  ▶▶   L  ▶|           j  −  2 lines/s · own   k  +
 ████████████████████████████████████████████████████┄full speed┄●████████████████████████████████████████████████████┃
  v  view   b  breakpoint   e  own   f  change   r  cursor   >  thread   S  stop   Tab  panel   ?  keys   Esc  leave
```

## Entering and leaving

| Key or command | What it does |
| --- | --- |
| `space G`, `:debug-mode` | Enters debug mode. `:debug-mode` also leaves it |
| `vx --debug [PROGRAM] [-- ARGS]` | Starts in debug mode and launches the program (see [Debugging](README.md#vx---debug)) |
| `esc` | Leaves debug mode |

Leaving debug mode keeps the session as it is, paused or playing, and leaves the panel where it is.
With the panel focused, the first `esc` hides the panel and the second leaves the mode.

Only one mode can be on. Entering debug mode ends [watch mode](../watch-mode.md), and `:watch` or
`vx --watch` ends debug mode.

## Keys

The keys of the mode are in the `[keys.debug]` table of your configuration, and `?` lists them as
you have configured them. See [Changing keys](../key-bindings.md). In a rewind (see
[Playback](playback.md#rewind)) some keys act on the record.

### Playback

| Key | While live | In rewind |
| --- | --- | --- |
| `space` | Plays or pauses. A program running at full speed is paused | Plays on, from the present |
| `l` | Runs one step of playback: the next line | Goes one recorded stop forward; past the last, returns to the present |
| `h` | Goes one recorded stop back, into rewind | Goes one more stop back |
| `L` | Runs at full speed to your next breakpoint | Goes to the next breakpoint mark, or to the present |
| `H` | Goes to the previous breakpoint mark, into rewind | Goes to the previous breakpoint mark |
| `k`, `j` | Plays faster, slower | The same |
| `p` | Does nothing but say `live already` | Returns to the present |
| `f` | Fast forwards to the first change of a watched value; again to cancel | Returns to the present first |
| `r` | Runs or plays to the cursor's line | Returns to the present first |
| `e` | Changes what playback steps into: `own`, `std`, `lib` | The same |

### Stepping and threads

| Key | What it does |
| --- | --- |
| `.`, `i`, `o` | Steps over, into, out. In rewind, returns to the present first |
| `>`, `<` | Follows the next, the previous thread (the key help shows them as `gt` and `lt`) |
| `t`, `F` | Picks a thread, a stack frame |
| `z` | Freezes or thaws the followed thread |
| `a` | Runs only the followed thread during steps, or all threads again |

### View and breakpoints

| Key | What it does |
| --- | --- |
| `v` | Switches between view mode and following |
| `b` | Adds or removes a breakpoint on the cursor's line |
| `B` | Changes which threads the breakpoint on the line stops |
| `C` | Sets the condition of the breakpoint on the line |
| `M` | Sets the log message of the breakpoint on the line |
| `E` | Stops on exceptions, or stops doing so |

### Variables

| Key | What it does |
| --- | --- |
| `ret` | In view mode, shows the [variable under the cursor](panel.md#from-the-code-to-a-variable) in the panel |
| `n`, `N` | Goes to the next, the previous change of the [followed variable](panel.md#following-a-variable). When none is followed, to the next or previous match of the search |
| `O` | Turns [overwriting](panel.md#overwriting) on or off |

### Session, inspection and panel

| Key | What it does |
| --- | --- |
| `s` | Starts a session from a template |
| `S` | Ends the session |
| `R` | Restarts the program |
| `x` | Evaluates an expression in the selected frame; refused in rewind |
| `w` | Adds a watch expression |
| `V` | Focuses the panel on the variables |
| `m` | Opens the [memory](panel.md#memory) of the value under the panel's cursor |
| `c` | Opens the [capture settings](playback.md#capture-settings) |
| `X` | Clears the [time labels](playback.md#time-per-line) |
| `tab`, `C-g` | Focuses the panel; in the panel, goes back to the editor |
| `P` | Shows or hides the panel |
| `?` | Shows every key of the mode |
| `esc` | Ends overwriting; then leaves debug mode |

Evaluating and changing values are refused in a rewind, which is a record of the past.

Debugger commands without a key here, such as `dap_continue`, `dap_pause`, `dap_enable_exceptions`
and `dap_disable_exceptions`, can be [bound to one](../key-bindings.md).

Because `space` plays and pauses, the `space` menu (and with it the command palette) is not
available in debug mode. Type `:` commands as usual, or leave the mode.

## The bar

The first row is the transport. On the left is the state, with the
[followed variable](panel.md#following-a-variable) as in `following total`. In the middle are badges for the previous
breakpoint (`|◀`), the previous line (`◀◀`), play or pause (`▶` or `❚❚`), the next line (`▶▶`) and
the next breakpoint (`▶|`), and in a rewind `present`. On the right are the speed and what playback
follows, between the badges for slower and faster. Each badge shows its key, and a click runs it.

| State | When |
| --- | --- |
| `DEBUG ○ no session` | Nothing is running |
| `DEBUG ◌ starting` | The session is starting |
| `DEBUG ▶ playing` | Playback is on |
| `DEBUG ❚❚ paused` | The program is stopped. A breakpoint, exception or pause is named after it |
| `DEBUG ▶ running at full speed` | The program runs to a breakpoint |
| `DEBUG ▶▶ fast forward · 12` | Fast forward, with its count of steps |
| `DEBUG ▶ blocked in f 1.2 s` | A step has not stopped |
| `DEBUG ◀◀ rewind 2/13` | A rewind: the stop shown and the number recorded |
| `OVERWRITE` | The program's data can be [overwritten](panel.md#overwriting) |
| `DEBUG ○ exited 3`, `DEBUG ○ ended` | The program ended |
| `DEBUG ◜ ━━━─── installing breakpoints · 12/48 files` | Playback is setting its breakpoints |

The third row is the other keys, as badges: `start` without a session, `view` or `follow`,
`breakpoint`, `type` in view mode, and with a session what playback follows, `change`, `cursor`,
`thread` and `stop`, then `panel`, `keys` and `leave`.

On the right of that row is a note: what the last key did, or why it did nothing, such as
`following: v looks around to move`. Without a note it names the followed thread and its place, such
as `orders · orders.c:24`. In a narrow window the note gives way first, then the labels of the
badges, then badges from the end. Debugger messages go to this note while debug mode is on, and to
the message area otherwise. Errors always go to the message area.

## The timeline

The middle row is a timeline of the whole run, read like the timeline of a video: the oldest stop
kept is on the left, and the last column is the present.

```text
 ████████┄full speed┄●███████████████████████████████████████████████████████████████┃███████████████████████●        ▕
```

The height of a cell, from blank through `·░▒▓` to `█`, shows how often the followed thread ran in
that stretch. The last column is the live playhead `┃`. In a rewind it is `▕`, the end of the
record, and `┃` stands on the stop you are looking at. It is `■` once the program ended.

When several marks fall in one cell, the first in this table shows. A theme with the `ascii`
character set uses the second glyph.

| Mark | Glyph | Meaning |
| --- | --- | --- |
| Exception | `✕` `!` | An exception stopped the program |
| Breakpoint | `●` `*` | A breakpoint was hit, whether or not it stopped the program |
| Change | `▾` `w` | The value of the [followed variable](panel.md#following-a-variable) changed |
| Switch | `⇄` `/` | Playback started following another thread |
| End | `■` `$` | The program ended |
| Pause | `‖` `"` | You paused the program |
| Covered | `✓` `+` | From here on every file has its playback breakpoints |
| Read | `▿` `r` | A stop on a line that reads the followed variable |

Two more things appear in the row:

- `─` (`_`) marks the stretches before the followed thread started and after it exited.
- `┄full speed┄` (or a shorter `┄┄┄` or `┄` when space is short) is a run at full speed, whose lines
  are not counted.

A click on a cell seeks to the recorded stop of the followed thread nearest to it. A click on the
last column returns to the present.

The cell heights are sampled: they give a picture of a long run, not an exact count.

## Following and view mode

With a session the mode follows the program. Each stop moves the view to the line of the followed
thread, and a rewind follows the recorded stop the same way. The line stays in the middle third of
the window: the view does not scroll until the line leaves it, and then centres it. A stop in
another file opens that file.

While following, the keys that move or search do nothing, and keys that edit, open files or record
macros do nothing until you leave the mode. You can still move between windows (`C-w h`, `C-w w`);
the stops show in the window for documents.

`v` switches to view mode, with your own cursor, drawn as in select mode. You can move and search
freely. Playback goes on, but the stops no longer move the view. `v` again follows and jumps to the
current stop. A click or a scroll in the text also switches to view mode. Without a session, debug
mode starts in view mode, so that you can set breakpoints before you launch.

The keys of the mode remain its own in view mode: `h`, `j`, `k`, `l`, `w`, `b`, `e`, `f` and `x` do
not move or edit. Move with the arrow keys, `C-d`, `C-u`, the page keys, the `g` menu and `/`. `n` and
`N` go through the matches while no variable is followed.

`b`, `B`, `C`, `M` and `r` act on the cursor's line: the line of the stop while following, and the
line of your cursor in view mode.

While following, your own cursor stands at the start of the text of the line, under the followed
thread's [cursor](#thread-cursors).

Outside debug mode, with a session running, playback does not move the view. A stop at a breakpoint,
an exception or a pause still jumps there.

## Thread cursors

In debug mode every thread is drawn as a cursor at the start of the text of its line, in every
window that shows the file. A thread alone on a line shows the character under it. Several threads
on one line stand side by side, one on each character, and each shows its number. Here threads 2 and
3 are both at `usleep(1000);`, and threads 4 and 1 are alone at the lines above and below:

```text
  44          if (job.id < 0) {
▶ 49          23leep(1000);
  57      q->items[q->tail] = job;
```

Threads are numbered `1` to `9`, `a` to `z` and `A` to `Z`, in the order in which they are first
seen. On a shared line the followed thread comes first. When the threads do not all fit, the last
cell is `+`.

| Thread | How its cursor looks |
| --- | --- |
| The main thread | Like the editor's normal cursor |
| Another thread | Like the insert cursor; underlined in a theme that has no scope for it |
| The followed thread | Also bold |
| A frozen thread | Also crossed out; alone on a line it shows `❄` (`*` with the `ascii` character set) |

A theme can style each of them with [its own scope](../../reference/themes.md#debugger).

A click on a thread's cursor follows that thread and leaves view mode. In a rewind it goes to the
recorded stop of that thread nearest to the one shown, or to the present when there is none.

In view mode your own cursor stays on top of a thread's. In a [rewind](playback.md#rewind) the
cursors stand where the threads were at that moment.

Turn the cursors off with `thread-cursors = false` in
[`[editor.debugger]`](../../reference/configuration.md#editordebugger).

### Threads that are not drawn

A thread in code that playback does not [follow](playback.md#what-playback-follows), as `own` and
`lib` leave some out, has no cursor. The bar counts these beside the state, as in
`4 hidden threads`, and the [thread picker](#picking-a-thread) shows where they are. A thread inside
a library function that your line calls stands at that line. The followed thread is drawn whatever
code it is in.

- No thread is drawn while the program runs at full speed. After such a run a thread is drawn once
  it stops at a line again.
- A thread that has not stopped at a line of the followed code, for instance just after you attach,
  counts as hidden until it does.
- A rewind shows only the threads that existed at that moment, and does not mark frozen ones.
- With the [stepping engine](playback.md#how-playback-advances), only the threads whose stacks are
  loaded have a cursor, and a rewind shows only the thread of the stop.

## Picking a thread

`t` lists the threads of the session, and `ret` follows the one you choose. With one thread there
is nothing to pick, and it is followed at once.

| Column | What it shows |
| --- | --- |
| `#` | The number that the thread's cursor shows |
| `name` | The thread's name, with the adapter's id |
| `state` | Whether it is stopped or running; a frozen thread has `❄ frozen` |
| `where` | Its place, as `file:line` |
| `function` | The function there |

The place is the first frame in code that playback follows, or the top frame when there is none.
Moving through the list previews it. Opening the picker asks the debugger for the stacks of the
stopped threads that are not loaded. Typing filters by name.

## Breakpoints

Breakpoints are set only in debug mode, with `b` or a click in the gutter. Outside it, a command
that sets one says `breakpoints are set in debug mode`. They are kept while Vortex runs and sent to
the adapter whether or not debug mode is on.

In debug mode the breakpoint column of the gutter shows breakpoints and no
[bookmarks](../history-and-bookmarks.md). Outside it the column shows bookmarks and no breakpoints.
The line the program stopped at has `▶` in the gutter and a highlight, in every window of the file.

| Glyph | Meaning |
| --- | --- |
| `●` | Stops any thread, verified by the adapter |
| `▲` | Stops the main thread only, verified |
| `▼` | Stops other threads only, verified |
| `◯`, `△`, `▽` | The same three, not verified: there is no session, or the adapter has not accepted it |
| `○` | Turned off |

A breakpoint with a condition or a log message is drawn in a different colour. If the adapter does
not verify a breakpoint, its row in the [panel](panel.md) or the console says why. The adapter may
move a breakpoint to the next line with code; the gutter follows it.

### Threads it stops

`B` cycles a breakpoint between `any thread` (the default), `main thread only` and
`sub-threads only`. The main thread is the first one the adapter reported. A hit on a thread that
the type does not match does not stop the program: it is marked on the timeline and the program goes
on.

### Conditions and log messages

`C` asks for a condition, in the language of the adapter, and the breakpoint stops only when it is
true. `M` asks for a log message: the breakpoint writes it to the console instead of stopping. Each
prompt starts with the current value, and an empty answer removes it.

Both need a breakpoint on the line, and an adapter that supports them. Otherwise Vortex says
`The debug adapter does not support conditional breakpoints` (or `logpoints`).

You can also turn a breakpoint off without removing it, with `t` in the panel. It stays in the list
and the gutter and is not sent to the adapter.

### Exceptions

`E` stops on every kind of exception the adapter offers, or on none. Until you press it, a session
starts with the kinds the adapter enables by default. An adapter without exception breakpoints says
`The debug adapter has no exception breakpoints`.
