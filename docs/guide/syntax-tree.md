# The syntax tree

Vortex parses code with tree-sitter, so that you can select and move by its structure: an argument,
the list of arguments, the call around them.

With the cursor on `arg1`:

```js
func(arg1, arg2, arg3);
```

| Keys | Selects |
| --- | --- |
| `A-o` | `arg1` |
| `A-o A-o` | `(arg1, arg2, arg3)` |
| `A-o A-o A-o` | `func(arg1, arg2, arg3)` |
| `A-o A-a` | `arg1`, `arg2` and `arg3`, as three selections |

## Keys and commands

| Key | Command | What it does |
| --- | --- | --- |
| `A-o`, `A-up` | `expand_selection` | Selects the node around the selection |
| `A-i`, `A-down` | `shrink_selection` | Undoes the last expansion, or selects the first child |
| `A-n`, `A-right` | `select_next_sibling` | Selects the next node |
| `A-p`, `A-left` | `select_prev_sibling` | Selects the previous node |
| `A-a` | `select_all_siblings` | Selects all the named nodes beside this one |
| `A-I`, `A-S-down` | `select_all_children` | Selects all the named children |
| `A-e` | `move_parent_node_end` | Moves to just after the end of the node |
| `A-b` | `move_parent_node_start` | Moves to the start of the node |

They work for each selection, and `A-.` [repeats](moving.md#finding-a-character) them.

## Moving among nodes

`A-n` and `A-p` step through every node beside the current one, punctuation included: from `arg1`,
`A-n` selects the comma, and again `arg2`. Where there is no next node, they continue from the
parent. So `A-p` from `arg1` selects the `(`, and once more the `func` before the parentheses.

`A-a` skips punctuation. It goes up until there is a node with more than one child and selects its
named children. `A-I` selects the named children of the current node, and changes nothing where
there are none.

`A-b` on the first character of a node goes to the start of the node around it, so that repeating it
climbs out. In select mode `A-e` and `A-b` extend the selection.

In insert mode, [`tab`](editing.md#the-tab-key) does what `A-e` does when there is text before the
cursor.

## Jumping to functions and types

`]f`, `[t` and the other bracket keys jump to the next or previous function, type, argument,
comment, test or entry. See [Text objects](text-objects.md#moving-between-objects).

## Seeing the tree

| Command | Shows |
| --- | --- |
| `:tree-sitter-subtree` (`:ts-subtree`) | The smallest subtree that spans the primary selection |
| `:tree-sitter-scopes` | The scopes at the cursor |
| `:tree-sitter-highlight-name` | The name of the highlight at the cursor |
| `:tree-sitter-layers` | The languages at the cursor, where one is embedded in another |

These help when writing [themes](../reference/themes.md) and
[queries](../reference/queries/README.md).

## Limitations

The commands need a tree-sitter grammar for the file's language, and do nothing without one. Check
with `vx --health` and the language's name, such as `vx --health rust`.
