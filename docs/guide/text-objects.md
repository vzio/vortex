# Text objects and surround

Match mode, `m`, works with what surrounds the cursor: it jumps between brackets, selects words,
paragraphs, functions and the contents of quotes, and adds, changes or removes pairs.

```text
mi(       select inside the parentheses
maf       select the whole function
ms"       put the selection in double quotes
mr"'      turn the double quotes around the cursor into single quotes
```

## Keys and commands

| Key | Command | What it does |
| --- | --- | --- |
| `mm` | `match_brackets` | Goes to the matching bracket |
| `mi` then a key | `select_textobject_inner` | Selects inside an object |
| `ma` then a key | `select_textobject_around` | Selects around an object |
| `ms` then a character | `surround_add` | Puts a pair around each selection |
| `mr` then two characters | `surround_replace` | Replaces a surrounding pair |
| `md` then a character | `surround_delete` | Deletes a surrounding pair |
| `mo` | `terminal_select_output` | In a terminal, selects a command's output: see [Terminals](terminals.md) |

## Matching brackets

`mm` goes from a bracket or a quote to its partner. In a file with syntax support, it also works
from inside a pair, and goes to the closing side. Elsewhere the cursor must be on a bracket. In
select mode, `mm` extends.

## Selecting objects

After `mi` or `ma`, a menu lists the objects:

| Key | Object | Needs syntax support |
| --- | --- | --- |
| `w` | Word | |
| `W` | WORD: everything up to whitespace | |
| `p` | Paragraph: lines between empty lines | |
| `(`, `[`, `{`, `<`, `"`, `'`, ... | The pair of that character | |
| `m` | The closest pair around the selection | |
| `f` | Function | yes |
| `t` | Type definition | yes |
| `a` | Argument or parameter | yes |
| `c` | Comment | yes |
| `T` | Test | yes |
| `e` | Entry of a list, map or other data structure | yes |
| `x` | (X)HTML element | yes |
| `g` | Change against git: the lines of the hunk at the cursor | |

`mi` leaves out the delimiters and `ma` includes them: `mi(` selects what is between the
parentheses, `ma(` the parentheses too. For a word, `ma` also takes the blanks after it, or if there
are none, before it.

Any character that is not a letter or a digit can stand for a pair. Either side of a bracket names
it: `mi(` and `mi)` are the same.

A count chooses a pair further out (`2mi(`, `2mim`) or more paragraphs (`2map`). The other objects
ignore it. Where there is no such object, the selection does not change.

Syntax support means a tree-sitter grammar and queries for the language. See [Language
support](../reference/language-support.md) for what each language has. `g` needs a file in a git
repository.

## Moving between objects

`]` and `[` followed by `f`, `t`, `a`, `c`, `e`, `T` or `x` jump to the next or previous object and
select it, and `]p`, `[p`, `]g` and `[g` do the same for paragraphs and changes. A count goes
further, and `A-.` repeats the jump. See [Moving around](moving.md#moving-by-brackets).

## Surround

`ms` adds a pair. Type either side of a bracket to get both sides, or another character to put it on
both ends. `ms ret` puts a line break on each side.

The indentation that a selection starts in and the line break that it ends on stay outside the pair.
So `x` then `ms(` turns `    let a = 1;` into:

```text
    (let a = 1;)
```

Over several lines, the pair goes from the first line's text to the end of the last line's text.

`md` deletes a pair and `mr` replaces one. Type the character of the pair that is there, then, for
`mr`, the new one. `m` in place of the old character means the closest pair, whatever it is. `mr`
shows cursors on the pair that it found while it waits for the new character.

A count reaches a pair further out: `2md(` deletes the second pair of parentheses around the cursor.

To turn every `(use)` in a file into `[use]`:

```text
%           select the file
s use ret   select every "use"
mr([        replace the parentheses around each with brackets
```

With several cursors, each acts on its own pair. If one has no such pair, nothing changes and the
message says `Surround pair not found around all cursors`. Two cursors in the same pair are refused
too.

## Limitations

- A pair is a single character on each side. Tags and longer delimiters are not pairs.
- With the cursor on a quote, Vortex cannot always tell which side it is, and says
  `Cursor on ambiguous surround pair`. Put the cursor inside the quotes.
