# Playback

Playback runs your program line by line at a speed you choose, like a video. You follow one thread,
pause anywhere to look or change a value, and scrub back through the stops you have seen.

In [debug mode](debug-mode.md), `space` plays and pauses, `l` and `h` go one line forward and back,
`L` and `H` go to the next and previous breakpoint, and `k` and `j` change the speed.

## Keys

| Key | What it does |
| --- | --- |
| `space` | Plays or pauses |
| `l`, `h` | One line forward; one stop back |
| `L`, `H` | To the next, the previous breakpoint |
| `k`, `j` | Faster, slower |
| `e` | Changes what playback steps into |
| `f` | Fast forward |
| `r` | Runs or plays to the cursor |
| `p` | From a rewind back to the present |
| `c` | Capture settings |
| `n`, `N` | The next, the previous change of the [followed variable](panel.md#following-a-variable) |
| `X` | Clears the time labels |

The full list, with threads and breakpoints, is in [Debug mode](debug-mode.md#keys).

## Playing

The speeds are 0.5, 1, 2, 3, 5, 8, 12, 18 and 25 lines per second, and playback starts at 2.
Recording each stop takes time of its own, more with a slow adapter, so a program may play slower
than the speed you choose.

A step that does not stop, because the program waits for input, a lock or a timer, shows
`blocked in FUNCTION` with a running timer after half a second. `space` pauses it, and you see where
it waits.

Your breakpoints, exceptions, a pause and the end of the program pause playback. A breakpoint hit on
another thread pauses it too, and the view moves to that thread.

`l` while playback is on pauses it. `l` while paused runs one line.

## How playback advances

By default playback sets a hidden breakpoint on every line of your code, so the program runs until
it reaches its next line, wherever that is. Vortex then decides whether to pause there or go on.
These breakpoints do not appear in the gutter or the panel.

This affects what you see:

- At the start of a session the program stops at the first line of your code that runs, on whichever
  thread, and Vortex says `Stopped at the first line of your code that ran`.
- Your code is every source file of the session's languages in the folders of your code, tracked by
  git or not, but not ignored, up to 5,000 files. A line with one of your breakpoints keeps your
  breakpoint.
- While the breakpoints are being set, the bar and statusline show a spinner and the number of files
  done. The open files, the program's own file and files with your breakpoints are done first. The
  program can start while the rest follow: until a file is done, playback passes its lines unseen
  and the timeline does not count them. When Vortex finds none of these files, the program waits
  until every file is done.
- `.`, `i` and `o` stop at the next line of your code that a step would have reached.
- A line with one of your breakpoints that does not stop (a false condition, a log message) is not
  counted on the timeline.
- A file with more than 4,000 lines of code gets hidden breakpoints on its first 4,000 only, and the
  console says so.
- With an adapter that stops every thread at a breakpoint (lldb), each hit of another thread stops
  all of them for a moment, so a program with busy threads runs more slowly.
- The hidden breakpoints do not follow edits you make while debugging.

If the adapter verifies no line breakpoint, the session falls back to stepping and says
`No line breakpoints verified in your code: playback steps instead`.

With `engine = "stepping"` in
[`[editor.debugger]`](../../reference/configuration.md#editordebugger), playback steps instead: it
steps in, then steps out until it is back in code it follows. The program does not stop at its first
line. Stepping out of a library this way passes over any of your code that the library calls back.

### Big programs

On a large program, setting the hidden breakpoints can take minutes, and the adapter can use
gigabytes of memory. Set `own-paths` in the [debugger configuration](adapters.md#options) to the
part you care about.

## What playback follows

`e` changes what playback enters, and the bar shows it, as in `2 lines/s · own`. Each press goes
from `own` to `std`, then `lib`, then back to `own`.

| Value | Playback enters |
| --- | --- |
| `own` | Only your code (the default) |
| `lib` | Your code and libraries |
| `std` | Everything, the language's runtime included |

`lib` and `std` are unfinished and very slow, and programs with timeouts may fail. Switching to
either warns you. Libraries whose files cannot be listed in advance are covered only once the
followed thread reaches them.

A frame is sorted by the path of its source:

| Kind | A frame is of this kind when |
| --- | --- |
| Runtime | It has no source, or its path contains one of the adapter's `std-paths` |
| Library | Its path contains one of the adapter's `lib-paths`, or is outside your folders |
| Yours | Otherwise |

Without `std-paths` or `lib-paths`, built-in lists cover the Rust sysroot, C system sources, Node's
internals, Cargo registries, `node_modules` and `vendor`.

Your folders are the workspace, and the folders of the program and its working directory when they
are elsewhere. [`own-paths`](adapters.md#options) replaces them.

## Time per line

After each step the line you left gets a dim label at its end:

```text
 parse(input);          Σ 3 ms active · 9 ms slept · 4.1M instr
```

| Part | What it is |
| --- | --- |
| `active` | The CPU time of the thread |
| `slept` | The rest of the time: waiting for a lock, a timer, a file or a free processor |
| `instr` | The instructions the processor retired for the thread, in user mode |
| `Σ` | The line calls functions, and the label is the total until execution returned to it |
| `×12` | The number of visits that the label adds up |

The labels add up over the session, so the code reads as a rough profile. `X` clears them. In a
narrow window the instructions give way first, then the sleep.

A line that calls a function has the same total whether playback went into the function or passed
over it, and the lines inside have labels of their own. Time is added up by call: in a recursive
function, a line that calls itself counts its outermost visit once, with everything inside it.

In a [rewind](#rewind) the labels are the ones of the stop shown.

### What is measured

- What the debugger costs is taken off. Half of the fastest steps give the cost of being stopped at
  a hidden breakpoint, in time and in CPU time, and nothing is labelled until five plain steps have
  measured it. A stop of another thread on the way is taken off as well.
- A time below `time-threshold` (1 ms), or below what watching it cost, has no label. A line that
  runs in microseconds cannot be measured this way.
- A breakpoint of yours, a step or a run at full speed in the middle of a call ends its measurement:
  the line has no total for that visit.
- `active` needs the CPU time of the thread, which is read on Linux for a program that runs locally,
  and on macOS for a program with one thread. Elsewhere the label is the whole time, as in
  `Σ 12 ms`.

### Instructions

The instructions come from the kernel's performance counters. They stand still while the program is
stopped, so the debugger does not add to them. Counts below 1,000 are not shown. They need:

- a local program on Linux;
- a processor whose counters the system can read. Many virtual machines and containers hide them;
- `/proc/sys/kernel/perf_event_paranoid` at 2 or lower.

Where one of these is missing, the labels leave that part out.

Turn the labels off with `time-labels = false`.

## Fast forward

`f` plays as fast as the adapter goes, without moving the view. At each stop of the followed thread
it compares your watches and the variables you marked with `*` in the panel (they show `◆`) with
their values when it started. At the first change it stops and says what changed, `old -> new`, on
the bar and in the console. A breakpoint or the program's end stops it too, and `f` or `space`
cancels it.

Without a watch or a marked variable, it says
`Nothing to fast forward to: watch an expression or mark a variable`. Values are compared as text.

## Run to cursor

`r` runs the program until the followed thread reaches the cursor's line. While playing, playback
goes on up to that line. Any other stop on the way ends it.

## Following a thread

Playback follows one thread, marked `◉ spectating` in the call stack, and shown in the statusline as
`T2 worker` when there are several. `<` and `>` move to the previous and the next thread, and `ret`
on a thread in the call stack follows it. A thread that starts or exits shows in the call stack.

## Freezing threads and running one alone

To force a race you suspect, schedule the threads yourself:

- `z` freezes the thread (`❄ frozen`). It does not run during steps, continues or playback until you
  thaw it, and a running thread is paused.
- `a` in debug mode, or `o` in the panel, makes steps and continues run only the followed thread.
- `p` in the panel continues or pauses the thread under the cursor.

Some adapters stop every thread at once: either one thread runs or all of them do. With these,
while any thread is frozen, a step or a continue runs only the thread you give it to.

For example, step thread A up to a check, freeze it, run thread B through, then thaw A and continue.

Running one thread alone needs an adapter that can do it (`supportsSingleThreadExecutionRequests`).
An adapter that can do it without saying so can be told to in its
[configuration](adapters.md#options).

An adapter that cannot may still freeze a thread through its debugger's console, with the
[`thread-commands`](adapters.md#options) of its configuration, as the default one of `lldb-dap`
does. A frozen thread then stays where it is while all the others go on. A running thread is paused
and frozen at the next stop. If the debugger cannot do it, Vortex says
`The debugger couldn't freeze thread N` (or `thaw`), with its answer, and the mark stays as it was.
`a` and `o` are not available with such an adapter.

With neither, `z` and `a` say
`This debug adapter runs every thread on each step (no singleThread support)`, unless the session
has only one thread. Threads of different sessions never run each other.

Setting `supportsSingleThreadExecutionRequests` for `lldb-dap` replaces its `thread-commands` and
gives mixed results: LLVM 18 ignores it, LLVM 20 keeps to it for `.` and `i` but not for `o`, and
with LLVM 21 playback stands still while a thread is frozen.

## Rewind

Every stop is recorded whole, because a value not recorded at a stop cannot be fetched later: the
thread, its place, its call stack, the variables of every frame and the watches. `h` and `H`, or `{`
and `}` in the panel, move back through these records, and a click on the
[timeline](debug-mode.md#the-timeline) seeks.

In a rewind the editor and the panel show the recorded stop, and nothing executes. The panel says
`REWIND · step 132/480 · nothing is executing`, the statusline `REWIND 132/480`, and values are
greyed. `ret` on a frame shows that frame's variables. You cannot change values or evaluate
expressions. A value that was [changed by hand](panel.md#overwriting) at a stop says so there. `p`, `l` past the last record, playing or stepping return to the present.

Rewind never runs the program backwards. It records the followed thread only; the timeline records
where every thread was, and the [thread cursors](debug-mode.md#thread-cursors) show it.

### What is recorded

| Limit | Default |
| --- | --- |
| Levels of variables below each scope | 3 |
| Children of one variable | 100, with the number of the rest |
| Stops kept | 2,000; the oldest go first |
| Bytes of each open memory view | 4,096, around what it shows |

Less is recorded where a level costs much and says little:

- frames that playback does not follow keep their own variables, not what is inside them;
- registers keep their groups only;
- an expensive scope (js-debug's global object) and a scope that every frame repeats (lldb's
  globals) are recorded in the top frame only.

A frame that has not moved since the stop before is not fetched again. Its variables are the ones
recorded then, and in a rewind it says `carried from step 128`. A frame counts as unmoved when it is
on the same thread, at the same depth from the bottom of the stack, in the same function and source
and at the same line. So a change that a callee makes to a caller's variables, through a pointer or
reference, shows only when the frame is fetched again: when its line moves or it is on top. The same
holds for a frame that runs again at the same line between two stops. The top frame is always
fetched.

A memory view records what it shows and 512 bytes each side. In a rewind it shows those bytes, with
the changes highlighted, and `··` elsewhere. A view opened after a stop was not recorded at it.

### Capture settings

`c` opens the capture settings in the panel:

```text
   Capture settings  what each stop records for rewind
     depth            3 levels
     collection size  100 elements
     history          2000 stops
     memory window    4 KB per view
     cost             7 requests per stop · 12 KB per stop · history 157 KB (13 stops), measured
```

`j` and `k` choose a setting, `h` and `l` (or `-` and `+`) change it, and `esc` or `q` closes. The
`cost` line says what a stop costs, measured, or estimated before the first stop. Each setting can
be `unlimited`, with a warning: a deep or large value can then take thousands of requests per stop
and slow playback badly. `history` can be `off`, which disables rewind.

## The record of lines

The timeline counts every line that runs, of every thread. It keeps up to 1,000,000 of them, about 8
MB, and drops the oldest first. A run at full speed is one mark, not a count of lines.

## Settings

[`[editor.debugger]`](../../reference/configuration.md#editordebugger) sets what a session starts
with: `speed`, `follow`, `engine`, the capture limits `capture-depth`, `capture-collection`,
`history` and `capture-memory`, the labels `time-labels` and `time-threshold`, and `line-record`.
They are read at startup and when you reload the configuration.

## Limitations

- Playback needs debug information, and it stops only on lines that the adapter can set a breakpoint
  on.
- `lib` and `std` are unfinished.
- The time per line is a measurement of a program under a debugger, for times well above the cost of
  a stop. It does not replace a profiler.
- Rewind records one thread, and it is history: nothing runs backwards.
- With js-debug, the hidden breakpoints are also set in its first session.
