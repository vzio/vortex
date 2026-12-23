# Searching

You search the current file with a regular expression and select what matches, or search every file
of the working folder at once.

Press `/`, type a pattern and press `ret`. The match after the cursor is selected, and `n` goes to
the next one.

## Keys and commands

| Key | Command | What it does |
| --- | --- | --- |
| `/` | `search` | Searches forwards |
| `?` | `rsearch` | Searches backwards |
| `n` | `search_next` | Selects the next match |
| `N` | `search_prev` | Selects the previous match |
| `*` | `search_selection_detect_word_boundaries` | Takes the selected text as the pattern, matching whole words where it starts or ends at one |
| `A-*` | `search_selection` | Takes the selected text as the pattern, matching it anywhere |
|  | `make_search_word_bounded` | Makes the current pattern match whole words only |
| `space /` | `global_search` | Searches the files of the working folder |

`make_search_word_bounded` has no default key; see [Changing keys](key-bindings.md). `/`, `?`, `n`
and `N` also work in the [view menus](moving.md), `z` and `Z`.

## Searching in a file

The selection follows what you type. `ret` accepts it; `esc` returns the selection and the view to
where they were. A search starts after the selection, or before it with `?`, and wraps around the
end of the file. After `n` or `N` wraps, the message area says `Wrapped around document`. With
`wrap-around = false`, the search stops at the end and reports `No more matches`.

`n` always goes forwards and `N` always backwards, also after `?`. A count repeats them, as in `3n`.
An accepted search and each `n` or `N` are recorded in the [history](history-and-bookmarks.md), so
`C-o` takes you back.

In the search prompt, `up` and `down` (or `C-p`, `C-n`) go through earlier patterns, `tab` completes
them and `C-r` inserts a [register](registers.md). `ret` on an empty prompt repeats the last
pattern, which the prompt shows dimmed.

While [watch mode](watch-mode.md) is on, `n` and `N` go through the changes it has collected, until
you search again.

### Adding matches to the selection

In [select mode](selecting.md) (`v`), a search adds its match to the selections instead of replacing
them, and `n` and `N` add the next or previous one.

### The search register

The pattern is kept in the register `/`. To use another, name it first: `"a/` or `"a*`. `n` and `N`
use the register of the last search. `*` and `A-*` only set the pattern, and report it; press `n` to
go to the next match. With several selections, the pattern matches any of their texts.

## Patterns

Patterns are regular expressions in the syntax of the Rust
[regex](https://docs.rs/regex/latest/regex/#syntax) library.

| Pattern | Matches |
| --- | --- |
| `.` | Any character except a line break |
| `\d`, `\w`, `\s` | A digit, a word character, white space |
| `[a-f0-9]` | One character of a set |
| `a\|b` | `a` or `b` |
| `(ab)+` | A group, repeated |
| `*`, `+`, `?`, `{2,4}` | Repetition; add `?` to match as little as possible |
| `^`, `$` | The start and end of a line |
| `\b` | The edge of a word |
| `\n` | A line break, so a match may span lines |
| `\.`, `\(` | A character that otherwise has a meaning |

Look-around and back-references are not supported. An invalid pattern, when you press `ret`, shows
the error in a popup.

### Upper and lower case

With `smart-case` on, which is the default, a pattern with no upper case letter ignores case, and a
pattern with one matches case exactly. Any upper case letter counts, including one in an escape such
as `\S` or `\W`. Start a pattern with `(?i)` to ignore case in any event.

## Searching the workspace

`space /` opens a [picker](pickers.md) that searches the files under the working folder while you
type a pattern. Each row is a matching line, as `path:line`, and the preview shows it in its file.

| Key | What it does |
| --- | --- |
| `ret` | Opens the file and selects the line |
| `C-s`, `C-v` | Opens it in a split below or to the right |
| `space '` | Reopens the picker after you close it |

- The pattern follows the rules above, including smart case.
- Files with unsaved changes are searched as they are in the editor. Binary files are skipped.
- Which files are searched is decided by
  [`[editor.file-picker]`](../reference/configuration.md#editorfile-picker), with `.gitignore`,
  `.ignore` and `.vortex/ignore` files and the `ignore` file of your configuration folder.
- To filter by path, type `%path` (or `%p`) and part of the path, after the pattern. `fn \w+ %p lib`
  finds functions in files whose path matches `lib`. A `!` before the word leaves those paths out.
- To search for a text that starts with `%`, write `\%`.
- The pattern is kept in the register `/`, or in the one that you name before `space /`. After
  opening a result, `n` searches the file for it.
- `ret` on an empty prompt fills in the last pattern, so `*`, `space /`, `ret` searches the
  workspace for the selected text.

There is no command that lists matches into a buffer.

## Replacing what you find

Select every occurrence, then change them all at once with [multiple cursors](selecting.md).

In one file, `%` selects everything, `s` keeps the matches of a pattern as selections, and `c`
replaces them:

```text
%  s colour\b  ret  c hue  esc
```

On the text below, this replaces the three occurrences of `colour`, and leaves `colours` alone:

```text
let colour = 1;
let total = colour + colour;
fn colours() {}
```

To pick the occurrences one by one, select a word with `miw`, press `*`, then `v` and `n` for each
further match, and `c` to change them together. `,` returns to a single cursor.

## Settings

[`[editor.search]`](../reference/configuration.md#editorsearch) has `smart-case` and `wrap-around`.

## Limitations

- `n` cannot search backwards after `?`; use `N`.
- A search in a file does not go on to other files; use `space /`.
