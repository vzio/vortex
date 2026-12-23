# Debugging

Vortex debugs programs through debug adapters, which speak the Debug Adapter Protocol (DAP). You set
breakpoints, step or play through the program, inspect and change its values, and scrub back through
the stops you have already seen.

Vortex ships no debug adapter. As with language servers, you install one, and `languages.toml` says
how to start it: see [Debug adapters](adapters.md).

## A first session

This example debugs a C program with `lldb-dap`. Save it as `orders.c` and compile it with debug
information:

```c
#include <pthread.h>
#include <stdio.h>
#include <string.h>

struct order { char name[8]; int items; int total; };

static int sum(const int *prices, int n) {
    int total = 0;
    for (int i = 0; i < n; i++) {
        total += prices[i];
    }
    return total;
}

static void *ship(void *arg) {
    struct order *order = arg;
    order->total += 1;
    return NULL;
}

int main(void) {
    int prices[] = {3, 5, 8, 13};
    struct order order = {"books", 4, 0};
    order.total = sum(prices, order.items);
    pthread_t worker;
    pthread_create(&worker, NULL, ship, &order);
    pthread_join(worker, NULL);
    printf("%s: %d\n", order.name, order.total);
    return 0;
}
```

```sh
gcc -g -O0 -pthread -o orders orders.c
vx orders.c
```

1. Press `space G` to enter debug mode. Without a session you can move freely with the arrow keys
   and the `g` menu.
2. Go to line 24 (`24gg`) and press `b` to set a breakpoint.
3. Press `s`, choose the template `lldb-dap: binary`, and answer the prompt `binary:` with `orders`.
4. The program stops at the first line of your code that runs, and the debug panel opens below the
   file.
5. Press `L` to run to your breakpoint, then `i` to step into `sum` and `.` to step over its lines.
6. Press `space` to watch the program run line by line, and `h` to look back at the stops before.
7. Press `S` to end the session, or `esc` to leave debug mode and keep the session.

In a program with several threads, each thread is drawn as a
[cursor](debug-mode.md#thread-cursors) on its line.

To start with the program already launched, run:

```sh
vx --debug ./orders
```

## Starting a session

| How | What it does |
| --- | --- |
| `s` in debug mode, or `dap_launch` | Opens a picker of the templates for the file's language, or of every language's templates when the file's language has no debugger. It then asks the template's prompts |
| `vx --debug [PROGRAM] [-- ARGS]` | Starts in debug mode and launches the program |
| `:debug-start NAME PARAMETERS...` (`:dbg`) | Starts the template `NAME` of the file's language, with its prompts answered by the parameters in order |
| `:debug-remote ADDRESS NAME PARAMETERS...` (`:dbg-tcp`) | As `:debug-start`, with an adapter that already listens at `ADDRESS` (such as `127.0.0.1:4711`) |

`:debug-start` and `:debug-remote` ask the prompts of the template that the parameters do not
answer. Put a template name that has spaces in quotes. Without a name, the first template
of the language is used.

```text
:debug-start binary ./orders
:debug-start "binary with arguments" ./orders "--fast 3"
```

A debugger starts only where [workspace trust](../workspace-trust.md) allows it. By default it
starts in every workspace except one you have excluded.

Only one session can run at a time. Starting another says `A debug session is already running`.

### vx --debug

`vx --debug` starts in debug mode without the dashboard. With no program, it opens the picker of
every template.

With a program, it looks for templates that launch it. A source file (a file of a language that has
a debugger) is launched with that language's templates. Anything else is treated as an executable
and is offered to the templates of every language. A template fits when all of these hold:

- it launches (`request = "launch"`) and one of its prompts is a file name that fills `program`;
- its `takes` agrees with the file: `takes = "executable"` or `takes = "source"`, and unset means
  either;
- its prompts are exactly the program, plus one that fills a list argument whole (`args = ["{1}"]`)
  when you gave arguments;
- its adapter's command is installed.

Of the fitting templates of one adapter, the first in the configuration is used. When one template
is left, the program launches at once, with your arguments filled in. When several adapters fit, a
picker asks which. When none does, Vortex says so, for example
`no installed debugger of c launches a source file`.

```sh
vx --debug ./orders
vx --debug ./server -- --port 8080 "two words"
```

## How a session runs and ends

The session opens the [debug panel](panel.md) without moving the keys into it. Vortex never waits
for the adapter while you type: launching, loading values and setting breakpoints happen in the
background.

A session ends when the program ends, or when you press `S` in debug mode. `S` ends a program that
you launched and detaches from one that you attached to, which keeps running. The panel then hides,
and `P` in debug mode shows it again with the last console output.

`R` restarts the program, when the adapter supports restarting (`lldb-dap` does).

Some adapters, such as js-debug, run the program in a session of their own that they ask Vortex to
start. The panel follows the session that stopped last, and the end of the first session ends them
all.

## The statusline

The statusline shows the session, in the element `debug`, which the default statusline includes (see
[`[editor.statusline]`](../../reference/configuration.md#editorstatusline)).

| Text | Meaning |
| --- | --- |
| `DBG starting`, `DBG running` | The session is starting, or the program runs |
| `DBG stopped: breakpoint` | The program is stopped, and why |
| `DBG ▶ 2 l/s · own` | Playback is on, with its speed and what it follows |
| `DBG ⏩ fast forward · 12 steps` | Fast forward |
| `DBG blocked in read 1.2 s` | A step that has not stopped |
| `REWIND 132/480` | You are looking at a recorded stop |
| `DBG exited 3`, `DBG ended` | The program ended (`ended` when the adapter gave no exit code) |

With several threads the text ends with the thread that playback follows, such as `T2 worker`. While
Vortex sets its own breakpoints it also shows a spinner and a count of files.

The section `THE DEBUGGER` of `:tutor` walks through debug mode.

## Pages

- [Debug mode](debug-mode.md): its keys, the bar, thread cursors and breakpoints.
- [The debug panel](panel.md): variables, watches, the call stack, the console and memory.
- [Playback](playback.md): playing, rewinding, threads and time per line.
- [Debug adapters](adapters.md): installing and configuring them.

## Settings

The [`[editor.debugger]`](../../reference/configuration.md#editordebugger) table sets how playback
and recording start, and
[`[editor.debugger.panel]`](../../reference/configuration.md#editordebuggerpanel) where the panel
opens. The external terminal for programs that need one is
[`[editor.terminal]`](../../reference/configuration.md#editorterminal) `command`. The colours are
scopes listed in [Themes](../../reference/themes.md#scopes).

## Limitations

- One session at a time (with the sessions an adapter starts under it).
- Breakpoints do not follow edits made while you debug.
- There are no data breakpoints, function breakpoints, disassembly or module list.
- Code that an adapter holds only in memory (js-debug's internal and evaluated code) shows
  `no source` and does not open.
- Breakpoints and watches are kept while Vortex runs. They are not saved when you quit.
