# Practice

`:practice` is a trainer built into Vortex. Each exercise teaches one feature with a short lesson,
gives you a text to turn into another, and counts your keystrokes, so that you can return to it and
solve it with fewer.

Run `:practice`. The exercise opens in its own buffer, with a panel that explains it:

```text
    1  class Counter:                  ┌1. 1/6 · Modes and moving──────────────────────┐
    2      def __init__(self):         │ Down, not across                              │
    3          self.count = 0          │                                               │
    4                                  │ Lesson                                        │
    5      def increment(self):        │ Vortex is modal. In normal mode keys are      │
    6          count += 1              │ commands; i switches to insert mode to type…  │
    7          return self.count       │ Goal                                          │
    ~                                  │ ▎ class Counter:                              │
                                       │ ▎     def __init__(self):                     │
                                       │ ▎         self.count = 0                      │
                                       │ ▎                                             │
                                       │ ▎     def increment(self):                    │
                                       │ ▎         self.count += 1                     │
                                       │ ▎         return self.count                   │
                                       │                                               │
                                       │ Keys 0 · par 10                               │
                                       │ :practice hint gives a hint (0/3)             │
                                       └───────────────────────────────────────────────┘
```

Change the text until it matches the goal. In normal mode, the exercise is then solved.

## Commands

| Command | What it does |
| --- | --- |
| `:practice` | Continues with the first exercise that is not solved |
| `:practice CHAPTER` | The first unsolved exercise of a chapter; `tab` completes the names |
| `:practice list` | Picks any exercise, with its status, par and your best |
| `:practice daily` | Picks from the five exercises of the day |
| `:practice hint` | Shows the next hint, of three |
| `:practice reset` | Starts the exercise again |
| `:practice next`, `:practice prev` | The next or the previous exercise |
| `:practice lesson` | Hides or shows the panel |

Once every exercise is solved, `:practice` continues with the first one whose best is above par.

## The panel

The panel shows the exercise's number and chapter, its title, the lesson, the goal, the hints you
have revealed, and your count of keys against the par. From 100 columns wide it is a column at the
top right; in a narrower window it is a band at the bottom. It makes way for the key hints menu.

When the window is short, the panel cuts the lesson first, ending it with `…`, then the title, the
hints and the goal. The count is always shown.

## Solving an exercise

The text of the buffer must equal the goal, and Vortex must be in normal mode. Vortex checks after
every key. Selections are not part of the goal. The count then stops, and the message area says how
you did:

```text
Solved in 10 keys · par 10 · new best
```

The panel then shows the solution that uses the feature, how many keys the same edit takes without
it and, once your best is at or under par, the shortest known solution if there is one.
`:practice reset` lets you try again, and keeps the hints you have seen.

### What counts as a key

- Every key counts: `esc`, counts, mode changes, undo, and what you type into a prompt such as `/`,
  `s` or `|`, or into another command. A paste from the terminal counts one for each character.
- `:practice` commands do not count, and neither do the keys in the list of `:practice list`.
- Keys that a macro replays do not count; the `q` that plays it does.

The par is the number of keys of the exercise's own solution. When you type text in insert mode, the
panel also shows `typed` and the number of characters: an exercise teaches editing keys, so it asks
for little typing.

## Chapters

Each chapter introduces some keys, and an exercise uses only the keys of its own chapter and of
those before it. A chapter starts with the keys alone, applies them to code, configuration and
prose, combines them with earlier ones, and ends with a challenge. In every exercise, the same edit
without the feature takes at least twice as many keys.

| # | Name | Title |
| --- | --- | --- |
| 1 | `basics` | Modes and moving |
| 2 | `edit` | Lines and characters |
| 3 | `motions` | Words, lines and counts |
| 4 | `yank-paste` | Yank, paste and move |
| 5 | `undo-repeat` | Undo, redo and repeat |
| 6 | `search` | Search and jump |
| 7 | `multi-cursor` | Many selections |
| 8 | `text-objects` | Text objects |
| 9 | `syntax` | The syntax tree |
| 10 | `surround` | Surround |
| 11 | `macros` | Macros |
| 12 | `shell` | Shell and commands |

## The daily set

While some exercises are unsolved, the set of the day is the next five of them. When fewer than five
are left, it is filled with others drawn from the date. Once every exercise is solved, all five are
drawn from the date, at most one from each chapter, the harder kinds more often. The same day gives
the same set.

## Progress

Your best count for each exercise is kept in `~/.local/share/vortex/practice.toml`. The list shows
each exercise as unsolved (`·`), solved (`✓`) or at or under par (`★`). The file is read when needed
and written on each solve, so two running Vortex instances keep each other's results. If it cannot
be read, Vortex says why and does not write to it. See [Files](../reference/files.md#data-folder).

The exercise buffer is never marked as modified, so it does not stop you from quitting. Starting
another exercise closes it.

## The tutor

`:tutor` opens a written tour of what the exercises cannot teach, because it does not change a text:
saving and quitting, buffers, pickers, the file tree, Markdown, history and bookmarks, going places,
scrolling, splits, the clipboard, language servers, git, the shell, settings, the debugger, watch
mode, terminals, the hex view, and a few editing keys without an exercise. It opens as a buffer
without a file name, so saving it does not overwrite the original.

Between them, `:practice` and `:tutor` cover every command of the default keymap. To write an
exercise, see [Practice exercises](../development/practice-exercises.md).

## Settings

`:practice` has no settings. Its colours are the `ui.practice` scopes; see
[Themes](../reference/themes.md#scopes).

## Limitations

- Git features have no exercise, since they do not change a buffer's text; the tutor explains them.
- Registers, your last search and macros from before stay available in an exercise, which can make a
  solution shorter than from a fresh start.
- Some keys save nothing in a short text and are explained in the tutor only: `G`, `C-s`, `C-i`,
  `g.`, `X`, `A-x`, `A-;`, `A-minus`, `A-i`, `A-I`, `A-e`, `A-b`, `] space`, and `C-u`, `C-k` and
  `A-d` in insert mode. So is the system clipboard (`space y`, `space p`), which an exercise never
  overwrites.
- The exercises are kept by name: renaming an exercise's file loses its progress.
