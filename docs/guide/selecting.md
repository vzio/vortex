# Selecting

In Vortex you select text first and then act on it. You can have many selections at once, and an
action applies to each of them.

To change every `foo` in a file to `bar`:

```text
%          select the whole file
s foo ret  select every foo in it
c bar esc  change them all
,          back to one cursor
```

## Selections

A selection has two ends: the anchor, where it started, and the head, where the cursor is. A cursor
on its own is a selection one character wide. Motions such as `w` and `f` start a new selection from
the old cursor and end it where they move to; `h`, `j`, `k` and `l` move a one-character cursor.

With several selections, one is the primary. It is the one that the view follows, and `,` keeps. The
statusline shows how many selections there are, and with more than one, which is the primary:
`2/3 sels`.

Selections that come to overlap are merged into one.

## Select mode

`v` enters select mode, and `v` or `esc` leaves it. There, motions move the head and leave the
anchor, so they extend the selection. The statusline shows `SEL`.

Character, word and line motions, `f` and `t`, [`gw`](moving.md#jumping-to-a-word), the goto menu's
`gg`, `ge`, `g|`, `gj`, `gk` and `g.`, and `n` and `N` all extend. `n` and `N` add the next match as
another selection. See [Searching](search.md).

An action such as `y`, `d`, `c` or `>` returns to normal mode.

## Lines and the whole file

| Key | Command | What it does |
| --- | --- | --- |
| `x` | `extend_line_below` | Selects the line; pressed again, adds the next one |
| `X` | `extend_to_line_bounds` | Widens each selection to whole lines |
| `A-x` | `shrink_to_line_bounds` | Narrows a selection over several lines to the lines that it covers in full |
| `%` | `select_all` | Selects the whole file |

A count selects that many lines: `3x`. A line is selected with its line break.

On an empty line, `x` selects only that line, and `3x` exactly three lines starting with it. Press
`x` again to add the next line. This works for each cursor separately, so some can be on empty lines
and others on lines with text. A line with only spaces or tabs counts as a line with text.

`x` treats an empty line as already selected only directly after it selected it. After any other
movement or edit, the next `x` selects the line itself again, and so does `x` after `X` selected it.

## Several cursors

| Key | Command | What it does |
| --- | --- | --- |
| `C` | `copy_selection_on_next_line` | Copies each selection to the next line that is long enough |
| `A-C` | `copy_selection_on_prev_line` | Copies each selection to the previous line |
| `s` | `select_regex` | Selects every match of a pattern inside the selections |
| `S` | `split_selection` | Splits the selections at the matches of a pattern |
| `A-s` | `split_selection_on_newline` | Splits the selections into lines |
| `K` | `keep_selections` | Keeps the selections that contain a match |
| `A-K` | `remove_selections` | Removes the selections that contain a match |
| `,` | `keep_primary_selection` | Keeps only the primary selection |
| `A-,` | `remove_primary_selection` | Removes the primary selection |
| `(`, `)` | `rotate_selections_backward`, `rotate_selections_forward` | Makes the previous or next selection primary |
| `A-minus` | `merge_selections` | Merges all selections into one, from the first to the last |
| `A-_` | `merge_consecutive_selections` | Merges the selections that touch |

`C` and `A-C` keep the column. A count adds that many copies. A selection over several lines is
copied below or above itself.

`s`, `S`, `K` and `A-K` ask for a regular expression and show the result while you type. They keep
their history in the [search register](registers.md), so `n` then finds the same pattern. `s` with
no match, and `K` or `A-K` that would leave nothing, say so and change nothing.

## Shaping selections

| Key | Command | What it does |
| --- | --- | --- |
| `;` | `collapse_selection` | Collapses each selection to its cursor |
| `A-;` | `flip_selections` | Swaps the cursor and the anchor |
| `A-:` | `ensure_selections_forward` | Puts every cursor at the end of its selection |
| `_` | `trim_selections` | Removes blanks and line breaks from both ends of each selection |
| `&` | `align_selections` | Lines the cursors up in columns by inserting spaces |

`_` drops the selections that are only blank. If all are, it collapses to one cursor.

`&` aligns the first selection of every line with the others, then the second, and so on. It does
not work with selections that span lines. To line up the `=` of several assignments:

```text
%            select the file
s = ret      select the equals signs
&            align them
```

## More ways to select

- [Text objects](text-objects.md): a word, a paragraph, the inside of brackets, a function.
- [The syntax tree](syntax-tree.md): grow and shrink a selection by the structure of the code.
- [Searching](search.md): `*` searches for the selection.

## The mouse

A click moves the cursor, a drag selects, and `A-click` adds a cursor. Releasing a drag also copies
the selection. See [The interface](interface.md#the-mouse) for everything that the mouse does, and
[Registers](registers.md#the-clipboard) for where the copy goes.
