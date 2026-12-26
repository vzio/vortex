# The debugger: is this the right thing at all?

## 1. The verdict

No. The debugger is built around watching a program play, and
in 24 plays with twelve real bugs nobody played anything: they
ran to a breakpoint and looked for a value. That value is
what the screen shows worst: it stands in a panel away from the
line, usually as a bare address. After a crash inside a library
call the panel says `Locals: empty`, and in one recorded case
it showed a stale line as the current one. A third of the size
found the same bugs with about a third of the keys. The player
should go, not get better.

## 2. What I'd do

**Build B, "the stop in the code"**, then give it one question
about the past: *who wrote this value?* The program stops at a
line; the values stand on that line and below the text; there is
no panel, no timeline, no speed.

This is the running rough version, 60 columns, not a drawing:

```text
   55       it->next = NULL;
   56   } else if (first->prev) {
   57       struct item *last = first->prev;   │ first = →5…
▶  58       last->next = it;   │ last->next = NULL   it = →…
   59       it->prev = last;
   60       first->prev = it;
   61   }
 NOR   jtree.c                                  1 sel  58:9
 ▶ last->next = NULL
 ▶ it = →5a610 {next NULL, prev NULL, child NULL, key "ruler
 ▶ last = →5a590 {next NULL, prev →5a550, child NULL, key "w
 breakpoint · main:114 › run:104 › [add:58]
 . next  i into  o out  c go on  u U caller, back
 ret open value  x expression  t threads  p printed
 d breakpoint  r again  esc
```

A crash at 80x24. First today, then B, the same moment:

![Today: Locals empty, the cursor in main](report/today-crash-80x24.png)

![B: the line, the values, the chain of calls](report/b-crash-80x24.png)

**The keys of what I'd build** (16; today about 48, and about 30
more in the panel):

```text
d    breakpoint on this line, on or off
D    the same, with a condition
r    run, or run again
R    run with other arguments
.    next line
i    into the call
o    out of this function
c    go on; while it runs: stop it here
u    to the caller's line, with its values
U    back towards the innermost call
ret  open the value under the cursor
x    value of an expression
t    the threads: where each waits, who called it
w    who wrote this value
p    what the program printed
esc  give the keys back to the editor; the stop stays
```

**The path.** One PR each, the debugger usable after each:

1. **Stop saying false things.** After a stop inside a library,
   go to the first frame that has source. Name the signal. Drop
   the old stack, `▶` and values the moment the program runs.
   Worth doing even if you reject everything else.
2. **Values in the code.** At line ends and below the text, for
   the frame you look at. Only names the adapter's own
   variables contain, so it holds for any language.
3. **Look without the panel.** `u`/`U`, `ret`, `x`, and `t` with
   callers, in a list under the code. The panel stops opening
   by itself.
4. **One line to start.** `r` asks `run:` with the likely
   program filled in; the second `r` asks nothing. `D`.
5. **Delete** the player, timeline, line engine, panel and what
   hangs on them (next section). `h j k l` move again.
6. **`w`**, where the adapter has data breakpoints. Forwards
   first (go on until this changes), which runs nothing twice.
   Backwards second: it runs the program again, so it asks.
7. **Not yet: `a`**, a table of every time a line ran. Players
   loved it; the numbers don't show that it pays. Decide after
   a few months of 1 to 6.

Steps 2 to 4 and 6 are about 2,000 to 3,000 lines with tests
(an estimate: the rough code for all four designs is 2,056 and
has none). Step 5 removes about 9,000.

**What would change my mind.** If you can name three bugs from
your own work that you found *because you watched*, keep the
player. After step 4, watch these at work for a month:

- Do you still type `printf`? Then the start is still too dear.
- How often do you press `x` right after a stop? If it's most
  of the time, the chosen values are the wrong ones.
- Do you use `c` several times to reach the bad case? If it's
  often, `a` is worth step 7.
- Do you miss the panel in a deep structure?

## 3. What I'd delete

The three things I'd remove today:

1. **Playback at a speed**, with its timeline, rewind and
   recording, and the hidden breakpoints on every line that it
   needs. Used at a speed in 0 of 24 plays.
2. **The panel as the place for values**, with its focus, its
   five numbered sections and its keys.
3. **The bar when nothing is running.** It offers transport and
   `2 lines/s` with no program to transport.

By file, in `vortex-term/src/debug` (13,004 lines): `playback`,
`record`, `rewind`, `engine`, `follow`, `reveal`, `cursors`,
`counters`, `cpu`, `bar` (6,175), then `overwrite` and `memory`
(1,343), then `panel`, `render`, `screen` (1,546). Together
**9,064 lines, more than two thirds**. Sessions, breakpoints, launching
and the adapter client stay.

I'd be sorry about two. **Freezing a thread** is the only way to
force a race on purpose. **Overwriting a value** tests a fix
without building. Both are rare; `x` can take `name = value`
where the adapter allows it.

## 4. The criticism, strongest first

### It fails at the most common stop: a crash in a library

`gzhead` crashes in `memcpy`, called from line 67. Today:

```text
   93  int main(int argc, char **argv) {
   94      FILE *f = fopen(argc > 1 ? argv[1] : "archives.bi
   95      if (!f) { perror("open"); return 1; }
   96      static struct header heads[32];
   97      struct reader r = {0};
   98      unsigned char chunk[CHUNK];
   99      int n = 0;
  100      start(&r, &heads[0], 0);
 NOR   gzhead.c         DBG stopped: exception  1 sel  94:5
 1 Variables  2 Watch  3 Call stack  4 Breakpoints  5 Consol
 ▾ Locals
     empty
 ▸ Globals
 ▸ Registers


 DEBUG ❚❚ paused · exception    H    h      2 lines/s · own
 ██████████████████████┄full speed┄✕██████████████████████┃
  v    b    e    f    r    >    S    Tab    ?    Esc
```

The view is still where the program began. No `▶`, no signal, no
hint that `F`, down, `ret` would show line 67 and every value
you need. A person new to it would think the debugger is broken.

### It says something false

After a crash in another thread, the call stack showed
`▶ main squeeze.c:134`: the line `main` had its *first* stop at,
long gone. Also, while the program runs at full speed, the
values of the last stop stay on screen as if they were current.
Your own rule forbids both.

### The space goes to the player, not to the program

A stop with two pointers; how the rows are spent:

| Size | Rows of code | Other rows | Characters of values |
| --- | --- | --- | --- |
| 80x24 | 12 | 12 | 49 |
| 120x40 | 23 | 17 | 49 |
| 200x50 | 30 | 20 | 49 |

![Today at 120x40](report/today-stop-120x40.png)

The 49 characters are `group = 0x000055555555a6d0` and `it =
0x000055555555a750`. Neither says anything about the bug. At
120x40 the area holds 2,040 cells; the timeline is one solid
block, the console a third of the width with two lines in it. A
bigger terminal gives you more frame. **Missing:** what a pointer
points to, who called this, what it was before.

### Watching wasn't used

Of 24 plays with today's debugger:

| What | Plays |
| --- | --- |
| `L`, full speed to the next stop | 24 |
| `x`, an expression | 16 |
| playing at a speed | **0** |
| `space` to pause a program that ran | 5 |
| `h`, rewind | 1, by mistake |
| `f`, fast forward | 2 |

(The card they were given listed all of them.) The two uses of
`f` are the interesting ones: a watch on a buffer, then forward
*until it changes*. They built "who wrote this?" by hand, though
the adapter offers it directly as a data breakpoint.

What does the timeline say that a list of stops wouldn't? In
these bugs, nothing. It's one row of blocks, all
alike, and nothing in it says which one matters.

**When does watching help?** An argument, not a measurement:
when you *don't know the code* and want to see an algorithm move.
That's learning, not debugging. Holding `.` does it too, with
values on the lines. I'd agree the player is the one thing here
nobody else has. That isn't a reason to press it.

### You must know its words before it starts

`:dbg "./ring jobs.txt"` answers `No debug config with given
name`: the first word is a template's name. The right line is
`:dbg "binary with arguments" ./ring jobs.txt`. In 9 of the 24
plays this went wrong at least once, with an example in front of
the player (my card may share the blame). (`vx --debug PROG -- ARGS` exists and is better.)

From a bug to the first useful stop:

| | Today | B |
| --- | --- | --- |
| Start | `space G`, a 45-character line | `space G r`, arguments |
| Decisions | template, program, arguments | arguments |
| Second time | the same, or `R` while it lives | `r` |
| Crash in a library | 3 more keys to see values | 0 |
| Without an adapter | offers four templates, then fails | says so |

`R` doesn't start a program that has ended. Several players tried.

### Answers appear where you aren't looking

`x` puts its result in the console, a section that is often
closed or cut off: **four of the six players pressed it and
thought nothing had happened**. `C` and `M` refuse a line without a breakpoint.
`3` opens the call stack only when the panel has the focus;
otherwise it is a count. A condition that couldn't be evaluated
stopped anyway and didn't say why.

### A deadlock reads as an error

`space` on a hung program says `paused · exception`. The thread
picker lists both threads at `lock:17`, the wrapper, and not who
called it. The answer is one call further out:

```text
>1 in futex_wait from lock:17 ‹ net_shutdown:67 ‹ main:104
 2 in futex_wait from lock:17 ‹ release:44 ‹ net_close:56 ‹
```

### It's six tools

Playback, stepping, following, freezing, overwriting, rewinding,
watches and memory each have keys and a place, and each is well
made. For the twelve bugs, the order of use was: run to a stop;
values; callers; an expression; threads; when did it change.
Freezing, overwriting and the followed variable weren't used
once; memory was opened once, without result.

What is good and must survive: conditional breakpoints, the
thread picker, one breakpoint list for all files, and the honesty
about what an adapter can't do.

### The planner's five doubts

- **"Fun to watch, but you want the moment a value went wrong."**
  Agree. Missed: that moment is askable *today*, through
  a data breakpoint. No recording is needed.
- **"40 keys nobody remembers."** Agree, but the count isn't the
  worst. The same key means different things by focus: `3`,
  `space`, `ret`, `h`.
- **"Starting asks for things the project knows."** Half. There
  is a shorter start; it's hidden and misread. A project often
  knows *several* programs and never the arguments.
- **"The value is away from the line."** Agree, the most
  important of the five. Missed: moving `0x000055555555a6d0` next
  to the line would help nobody. It must say what's *there*.
- **"Built feature by feature, used least."** Agree, by the shape
  of it. Whether it's used least I can't see. Missed by all five:
  it's *wrong* at a crash, which matters more than all of it.

## 5. The designs

All screens of A, B and C, at every moment you asked for, are in
[report/screens.md](report/screens.md), taken from the running
versions.

### A, radical: print without printing

*Mark lines; run once; read a table of every time they ran.* It
answers "I must know where to stop". The program never stops.

```text
 the program ended · ./jtree
 time  where          [last->next]  group
>   1  add:58          NULL          →fb2f0 {next NULL, prev
    2  add:58          ·             →5a490 {next →5a4d0, pr
    3  add:58          ·             ·
    4  add:58          ·             →5a490 {next →5a4d0, pr
```

![A: the table](report/a-table.png)

```text
p    mark this line                 j k g G  row
P    all marks away                 h l      column
r    run (again)                    n N      next change
R    other arguments                /        only rows with…
x    add an expression              ret      the whole value
tab  code or table                  esc      leave
```

**Gives up:** stepping, looking around at a stop. Whoever doesn't
yet know what to ask misses it. **Editor:** keeps nearly
all its keys. **Terminal:** the program's lines stand between the
rows (in A they can stand in the *wrong place*, which is false;
only D orders them properly). **Codex:** could mark all callers of a function.
**Cost:** the log messages of today stay; everything drawn goes.

### B, a reduction: the stop in the code

*The program stops at a line, and that line tells you.* It
answers "the value is far from the line". Shown in section 2.

A deep structure is a list under the code, opened with `ret`:

```text
 breakpoint · main:114 › run:104 › [add:58]
>*first.next->next = {next NULL, prev →5a550, child NULL, ke
   next = NULL
   prev = →5a550 {next →5a590, prev →5a5d0, child NULL, key
     next = →5a590 {next NULL, prev →5a550, child NULL, key
       next = NULL
```

Keys: `d r R . i o c u U ret x t p esc`, as in section 2.

**Gives up:** the past, all of it; several values watched side by
side. Whoever used the player misses it, and so does whoever
debugs with the panel open on a second monitor. **Editor:** moving and
searching stay; `d r i o c u x t p` are taken while it's on.
**Terminal:** `p` opens what was printed. **Codex:** nothing
needed. **Cost:** sessions, breakpoints and launch stay; two
thirds go.

### C, radical: backwards from what is wrong

*Start from the wrong line it printed, and ask who wrote that.*
It answers "I see the wrong result, not the cause".

```text
▶  97      printf("%s/ %s..%s %d changes\n", new->name, from
 it prints this · m…f:83 › [diff:97] › __GI___libc_write
 time  from[0]: old ⇒ new                 in
    5  '\0' ⇒ '2'                         abbrev:50 ‹ diff:7
    6  '2' ⇒ '\0'                         abbrev:50 ‹ diff:7
>   7  '\0' ⇒ '6'                         abbrev:50 ‹ diff:7
 j k look  ret go to this moment  esc close
```

![C: who wrote it](report/c-writes.png)

```text
r    run to its end               w    who wrote this value
R    other arguments              W    …of an expression
ret  on a printed line: go there  a    all times of the line
u U  caller, back                 o    the moment before
x    value of an expression       t    threads
c    go on      p  printed        esc  close, leave
```

**Gives up:** stepping forward to learn the code. It needs a
program that runs the same way twice. **Editor, Codex:** as B.
**Terminal:** the printed text becomes the front door. **Cost:**
as B, and the rerun with its bookkeeping, the riskiest code here.

### D: the best one, changed once

B, plus `w` from C and the table from A under `a`, because players
of B kept missing conditions and players of C loved both.

![D: every time line 58 ran, with an added column](report/d-times.png)

![D: a deadlock](report/d-deadlock.png)

**It wasn't better than B.** See the numbers. Three more keys, more
to read, no measurable gain. That's why I recommend B and treat
the rest as steps that must earn their place.

### Where my own designs are weak

- **"Backwards" is the program run again.** If it sends mail or
  empties a table, it does so twice. Hence `w` forwards first.
- **With threads, another run is another story.** One player of C
  chose a moment with `used=43` and arrived at one with `172`.
  Nothing on screen said so: my design broke your rule. The real
  one must compare and say `this run went differently`.
- **At a crash the values are those *after* the damage.** `memcpy`
  had already overwritten `extra_max` (1768313868). Three players
  stumbled. The line must say `values now, inside the call`.
- **B shows garbage as if it were a value**: `c = 21845`, a local
  not set yet. Today's panel does too. The adapter can't tell.
- **`w` lists only writes that change the value**; lldb is silent
  about the others. One player missed the decisive `NUL` that way.
- **`d` in B isn't delete.** You see the bug, press `d`, and set a
  breakpoint. So `esc` must return the keys and keep the stop.
  In the rough versions `esc` ends the program.
- **Long structures push out the value you want.** The first
  field is rarely the one. That's the most frequent complaint about
  all my versions, and I haven't solved it.
- **Rust's `Vec` can't be opened** without rustc's formatters. A
  matter of the adapter's settings, but for you a daily one.

**Thrown away while drawing:** a graph of the heap (useless above
eight nodes at 80 columns); a second terminal pane for the
program; a "recorder" that saves everything (that's today's, with
more disk); going back by checkpoints with `fork` (dies with
threads); natural-language questions (no AI).

## 6. The numbers

Twelve small programs in C, C++ and Rust, each with a bug made
after a real one: a deadlock, a race, a use after free, a loop
that never ends, wrong lengths, a stale pointer. Every program
was played twice with each version, 120x40 and 80x24: **144
plays by 36 players**. Two graders, who weren't told which version
a play used, agreed on 142 of 144 plays about the first useful
note.

| Per play, median | Today | Print | A | B | C | D |
| --- | --- | --- | --- | --- | --- | --- |
| Right cause, of 24 | 24 | 24 | 24 | 24 | 24 | 24 |
| Keys | 132 | 328 | 69 | 60 | 52 | 46 |
| Keys to first useful fact | 91 | 322 | 56 | 23 | 20 | 27 |
| Actions (a key, a text) | 27 | 13 | 23 | 21 | 19 | 17 |
| Wrong turns, all 24 | 34 | 4 | 20 | 4 | 10 | 8 |
| Runs of the program, all | 46 | 44 | 58 | 29 | 68 | 61 |

Runs are counted from the keys, so roughly. A key is every
character typed, in the terminal too. Every play:
[report/plays.md](report/plays.md).

**Quite sure:** B needs 0.37 times the keys of today (95 %
interval 0.30 to 0.46, resampling the programs) and gets to the
first useful fact in 0.30 times. It's better in 23 of 24 pairs.
About 50 of today's keys are its start line; without it, today's
median is still 85.

**Not shown:** that B, C and D differ in keys. D against B: 0.87,
interval 0.69 to 1.09. C reaches the first fact a little earlier
than B (0.81; 0.71 to 0.94), the one measured argument for `w`.

**Was the debugger better than print?** Never at the *cause*:
print found all 24. In keys, today's debugger beat it in 21 of 24
pairs. **But print needed half the actions and made 4 wrong turns
against today's 34.** Someone who knows what to print loses
nothing but typing.

By bug, actions of both plays, today and print and B:

| Bug | Today | Print | B |
| --- | --- | --- | --- |
| 03 a loop that never ends | 40 | 37 | **26** |
| 10 use after free | 66 | 34 | **24** |
| 12 freed under a thread | 58 | 56 | **24** |
| 11 one past the end | 31 | **23** | 31 |
| 09 stale pointer in a list | 97 | **40** | 47 |
| 08 overwritten buffer | 79 | **43** | 55 |
| 07 deadlock | 71 | **22** | 42 |
| 02 length wraps round | 70 | **24** | 53 |
| 05 past the end of a word | 39 | **20** | 44 |
| 06 race in a log | 38 | **21** | 38 |
| 01 wrong capacity | 125 | **28** | 66 |
| 04 wrong match in a list | 58 | **17** | 98 |

So a debugger clearly wins where **the program stops by itself, or
won't stop**: crashes and hangs. Print wins where **one line runs
many times and one time is wrong**. That's 04, where D's table
took 37 actions and B 98. It's the best case for `a`, and the
reason `D` (a condition) must not be cut.

**What this can't show.**

- The players are language models. They read every cell at once,
  don't tire, and guess bugs from the source: all 144 were found,
  so correctness says nothing about the versions.
- The programs have about 100 lines and build in a second. In
  yours, print costs a build every time. I believe that turns
  several rows of the last table; it's an argument.
- They can't feel that watching is fun, or that a bar is ugly.
- They had a one-page card. Forgetting after two weeks, the
  strongest argument for few keys, is also not measured.
- They were told to press one key at a time and look, and were
  allowed small known sequences. Typing counts as one action.
- Eight plays were cut off by a limit on my side and replaced by
  fresh players, four of them for C. One play of A was replaced
  because my version crashed. D was built after seeing the
  others' troubles with the same bugs, which favours it, and it
  still didn't win.
- In print plays the first note mostly came with the answer, so
  "first useful fact" is unfair to print.

## 7. What the others do better

- **Values in the code.** JetBrains shows them at the end of the
  line while you're stopped ([CLion][clion]); in Neovim it's a
  plugin ([virtual text][nvt]). It works in cells, with less
  room. This is B, and it's no invention.
- **Who wrote this?** Pernosco: click a value and see where it
  came from, over a recording ([dataflow][pern], [demo][pdemo]).
  rr gives a plain gdb the same by running backwards over a
  recording ([rr][rr]). Both record first; Vortex may not write
  to disk, so it must run again. That's weaker, and C shows where.
- **Print, but asked later.** Replay lets you add a print to a
  finished recording ([Replay][replay]); Pernosco has the same
  ([printf][pprintf]). Chrome's logpoints do it live
  ([logpoints][chrome]). This is A.
- **A caution against my own radicals.** In a study with 20
  people, those with Replay were neither faster nor more
  successful than with the ordinary tools ([VL/HCC 2025][vlhcc]).
  My D says the same.
- **Breakpoints that depend on each other.** Visual Studio stops
  here only after having stopped there ([breakpoints][vs]). It
  fits in one `D` prompt; I'd wait until you miss it.
- **Few keys.** gdb's text screen has single letters for step,
  next, finish, up, down ([single-key mode][gdbkey]) and shows
  code, not values. B is that, plus the values.
- **Speed and a watch window as the centre.** RAD Debugger puts
  its work into one very good view of data ([RAD][rad]). In 80
  columns there's no room for a window that's always open; its
  lesson is "one place for values".
- **What people really use.** A study of developers in their
  editors found that they use few of a debugger's features, mostly
  plain line breakpoints ([Beller et al., 2018][beller]).
- **Notebooks** win because the value stands under the line that
  made it. They pay with state out of order, one of nine pain
  points in a study of their users ([CHI 2020][chi]).
- **Print** wins because it asks nothing: no start, no mode, and
  the history stays on screen. Every design should be held
  against it, and today's loses on wrong turns.

I read these sources, not used the tools here, except lldb.

[clion]: https://www.jetbrains.com/help/clion/examining-suspended-program.html.md
[nvt]: https://github.com/theHamsta/nvim-dap-virtual-text
[pern]: https://robert.ocallahan.org/2019/11/explaining-dataflow-in-pernosco.html
[pdemo]: https://robert.ocallahan.org/2021/04/demoing-pernosco-omniscient-debugger.html
[pprintf]: https://robert.ocallahan.org/2019/11/omniscient-printf-debugging-in-pernosco.html
[rr]: https://github.com/rr-debugger/rr/wiki/Usage
[replay]: https://docs.replay.io/reference-guide/debugging/print-statements
[chrome]: https://developer.chrome.com/docs/devtools/javascript/breakpoints
[vlhcc]: https://mason.gmu.edu/~rwang29/assets/pdf/VLHCC25-omniscient-debugging.pdf
[vs]: https://learn.microsoft.com/visualstudio/debugger/using-breakpoints
[gdbkey]: https://www.gnu.org/software/emacs/manual/html_node/gdb/TUI-Single-Key-Mode.html
[rad]: https://github.com/EpicGames/raddebugger
[beller]: https://www.spinellis.gr/pubs/conf/2018-ICSE-debugging-analysis/html/BSSZ18.pdf
[chi]: https://www.microsoft.com/en-us/research/uploads/prod/2020/03/chi20c-sub8173-cam-i16.pdf

## 8. Try them

You need Linux on x86-64 and `lldb-dap` in the `PATH`. The twelve
programs are in [report/try](report/try/README.md) (the answers
are at the end of that page). Get them once, from your clone:

```sh
git fetch origin
git worktree add ../dbg-report origin/design/debug-report
make -C ../dbg-report/report/try/08-tree
make -C ../dbg-report/report/try/02-gzhead
make -C ../dbg-report/report/try/07-net
```

Then one command per branch; put `a`, `b`, `c` or `d` for `X`:

```sh
X=b; git worktree add ../dbg-$X origin/design/debug-$X &&
  cargo build --release --manifest-path ../dbg-$X/Cargo.toml \
  -p vortex-term
```

Run it *inside* the program's folder, so that it finds the program:
`cd ../dbg-report/report/try/02-gzhead`, then
`../../../../dbg-b/target/release/vx gzhead.c`.

**B** (`design/debug-b`), the one I recommend:

1. `02-gzhead`: `space G r`, type ` archives.bin`, `ret`. You're
   at the crash, with values. Press `u`.
2. `07-net`: `space G r ret`, wait, `c`, `t`: a deadlock on two
   lines.
3. `08-tree`: a `d` on line 78, `r`, ` old.tree new.tree`, `ret`,
   then `.` and look at the line ends.

**A** (`design/debug-a`), with `08-tree`:

1. `space G`, a `p` on line 78, `r`, the arguments, `ret`.
2. `n` for the next change; `x` for another column.
3. `/` and part of a value.

**C** (`design/debug-c`), with `08-tree`:

1. `space G r`, the arguments, `ret`. It ran to its end.
2. `k` up to the line `src/ 612099..36de05`, `ret`: you're where it
   was printed.
3. `W`, then `from[0]`, `ret`: everyone who wrote it. `ret` again.

**D** (`design/debug-d`): B's three, then `a` on any line and `w` on
any value.

**What is fake.** They talk to `lldb-dap` with a client of their
own, wait for it without letting you type, and take the newest
program with debug information in the folder. A small library is
preloaded so that output comes in order. No attaching, no
settings, no tests; the checks a PR needs were not run. In A,
printed lines can appear above rows that ran before them. Killing
`vx` can leave a hung program behind. **They really start your
program, and D and C start it several times:** try them on a
clone, and not on one that sends or deletes anything.

One thing I got wrong on the way: `lldb-dap` 20 keeps two threads
busy in every session, up to 180 % of a processor. It's its own
bug, not Vortex's; my tests ran with a workaround for all versions.
