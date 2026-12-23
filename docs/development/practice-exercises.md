# Practice exercises

`:practice` is the trainer built into Vortex. Its exercises are TOML files, and a test replays the
solutions of every one of them, so they cannot go stale when a key or a command changes. Every
feature that edits text ships with at least one exercise; a feature that does not (a picker, a
view, git) goes in the [tutor](#every-command-is-taught) instead.

## Where they are

```text
runtime/practice/index.toml                    # the chapters, in order
runtime/practice/CURRICULUM.md                 # what each chapter teaches, and the writing guide
runtime/practice/<chapter>/<nn>-<name>.toml    # one exercise
```

Read [`CURRICULUM.md`](../../runtime/practice/CURRICULUM.md) first: it has the chapters, their keys
and how to write lessons and hints. Its `Keys:` line of each chapter must equal the chapter's `keys`
in `index.toml`.

An exercise may use only the keys of its chapter and of the chapters before it. Put a feature in the
chapter where it fits, and add its keys to that chapter in both files. The kinds of a chapter go
`learn` (the new keys alone), `apply` (realistic text), `combine` (with earlier chapters) and
`challenge` (the shortest solution takes thought).

## The format

```toml
title = "The end of the line"           # at most 40 characters
chapter = "basics"                      # the folder name
kind = "learn"                          # learn | apply | combine | challenge
feature = "A appends at the end of the line"
lesson = """
`A` starts insert mode at the end of the line, wherever the cursor is in it.
`I` is its twin for the start of the line (after the indentation).
"""
start = '''
const path = process.argv[2]
const text = await readFile(path, "utf8")
'''
goal = '''
const path = process.argv[2];
const text = await readFile(path, "utf8");
'''
# language = "rust"                     # for tree-sitter features and indentation
# before = ["older text"]               # texts the buffer had before `start`: its undo history
# base = '''...'''                       # the diff base, as if it were the file in HEAD
# typing = "Why teach types this much"  # only above the chapter's limit
hints = [
  "Every line is missing the same thing at its very end.",
  "`A` jumps to the end of the line and starts insert mode, from anywhere in the line.",
  "`A`, `;`, `<esc>`, then `j` to the next line; `A;<esc>` again on the last.",
]
teach = "A;<esc>jA;<esc>"               # the solution with the feature: par is its number of keys
naive = "llll...a;<esc>..."             # without the feature, with earlier keys only
# gold = "..."                          # shorter than teach, shown once the user is at par
```

Use literal strings (`'''`) for code, so that backslashes stay as they are.

## The text

- `start` and `goal` are realistic text (code in several languages, configuration, logs, prose), at
  most 16 lines of at most 50 characters. The same limit holds for `before` and `base`.
- `start` may mark the selection with the markup of the tests: `#[|x]#` for the primary selection,
  `#(|y)#` for another. Without it the cursor is on the first character. The other texts have no
  markup.
- An exercise is solved when the text equals `goal` in normal mode. It is checked after every key.
  Spaces at the ends of lines, and empty lines at the start and end of the text, do not count;
  selections do not count. A solution that types text therefore ends with `<esc>`, and it must not
  reach the goal before its last key.
- `start` must differ from `goal`.

## Keys

Keys use the notation of macros: `<esc>`, `<ret>`, `<space>`, `<C-w>`, `<A-o>`. A literal `<` or
`>` is `<lt>` or `<gt>`. Every key event is one keystroke. Par is computed, never written.

- Use the keymap of `vortex-term/src/keymap/default.rs`.
- Shell commands (`|`) belong to the `shell` chapter only, with POSIX tools (`sort`, `uniq`, `tr`,
  `cut`, `nl`, `rev`).
- An exercise sets up its own state (registers, history, bookmarks, the last search). `before` is
  how it gets an undo history.
- Auto-pairs and auto-indent apply while a solution is replayed: typing `(` or a quote may insert
  the closing one, and a new line is indented like the last. Replay rather than reason.

## The rules that are checked

| Rule | What the test requires |
| --- | --- |
| The feature wins | `naive` has at least twice as many keys as `teach`, and so does retyping the goal (`%c`, the goal, `<esc>`) |
| Only taught keys | `teach` and `naive` use only keys of the chapter and the ones before it |
| Every key is used | Each key a chapter lists is used by the `teach` or `gold` of one of its exercises |
| Typing | `teach` types at most the chapter's `typing` characters in insert mode, unless the exercise gives a `typing` reason; a reason with no need for it fails too |
| `gold` | Strictly fewer keys than `teach` |
| Files | `<nn>-<name>.toml`, numbered from 01 without gaps in each chapter, the name in kebab case; `chapter` is the folder's name |
| Kinds | A chapter starts with `learn`, the kinds never go back, and it ends with one or two `challenge`s |
| Sizes | Title at most 40 characters; lesson at most 6 lines of 80; `typing` reason at most 80 |
| Hints | Exactly three, none empty |

Get the feature to win with repetition, several places to edit and text where it pays off, not with
toy lines of one edit. Type as little as you can: put the text the goal needs somewhere in `start`.

## Lessons and hints

A lesson is two to four short sentences: why the feature exists, then how it works, with the keys.
It does not restate the goal, which is shown beside it. The three hints are about this exercise:

1. what to look at in the text, without naming keys;
2. the feature by name, and what it does here;
3. the exact keys, step by step, matching `teach` (or another solution at par).

Do not write advice that fits any exercise, such as "try using selections".

## Testing an exercise

The replay test loads every exercise, checks the rules and replays `teach`, `gold` and `naive`, each
in a fresh editor. It prints a table of par, naive and retype for each exercise.

```sh
cargo integration-test -- the_solutions_of_all --nocapture       # all of them, a few minutes
PRACTICE_FILTER=search/ cargo integration-test -- the_solutions_of_all --nocapture
PRACTICE_DIR=path/to/drafts cargo integration-test -- the_solutions_of_all --nocapture
```

`PRACTICE_FILTER` keeps the exercises whose identifier (`chapter/file-name`) holds the text; the
check that every key of a chapter is used is then skipped. `PRACTICE_DIR` reads the exercises,
`index.toml` and `CURRICULUM.md` from another folder.

While you write one, `practice_try` types keys one at a time and prints, after each, the buffer with
its selections, the mode and the recorded commands:

```sh
PRACTICE_TRY=runtime/practice/basics/03-end-of-the-line.toml PRACTICE_KEYS='A;<esc>j' \
  cargo integration-test -- practice_try --ignored --nocapture
```

Without `PRACTICE_KEYS` it types the `teach` solution, or the one named by
`PRACTICE_SOLUTION=gold` or `naive`. Keys typed into a prompt, such as `/`, are not shown as
commands; check those with the replay test.

## Every command is taught

A test (`every_command_of_the_default_keymap_is_taught`) fails for a command bound in normal or
insert mode that is neither in a chapter's `keys` nor in the tutor. A command counts as taught when
any of its keys is. To put a key in the tutor, write it on a line that starts with exactly two
spaces, as the other key lists do:

```text
  C-w v  C-w s   split vertically, horizontally
```

For an insert-mode key, put the line after one that ends in `In insert mode:`. A command that is
deliberately taught nowhere goes in `NOT_TAUGHT` in `vortex-term/src/practice/coverage.rs`, with
the reason.
