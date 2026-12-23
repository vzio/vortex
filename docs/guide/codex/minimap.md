# The minimap

The minimap is the picture beside the columns of the [Index](the-index.md). It follows the cursor
and takes no keys.

On a file or a symbol, it shows what it is connected to:

```text
relations of session.rs
                        ┌────────────┐  ┌─>.../src/render/mod.rs
     .../src/main.rs ──>│ session.rs │──┼─>.../src/render/plain.rs
                        │ .../src/   │  └─>.../src/render/style.rs
                        └────────────┘
```

`m` hides it and shows it again. It is shown when at least 40 columns are left beside the Index.

## What it shows

| Under the cursor | On the left | On the right |
| --- | --- | --- |
| A file | The files that import it | The files that it imports |
| A function or a type | Its callers | Its callees |
| An interface, or a method of one | Its callers | Its implementations |
| A package outside the repository | The files that import it | The parts that are used |

What does not fit is counted: `+12 callers`. The entries are those of the
[Bibliography](bibliography.md), in the same order.

On a folder, the minimap shows a part of the [Atlas](atlas.md) around it, under the caption
`structure`: all of it at the top of the repository, and closer the deeper you are. Only the item
under the cursor and the folders above it are bright.

On a [Folio document](folio-documents.md), it shows the first diagram of the document.

## Animation

When the cursor moves, the picture glides to its new place in a fifth of a second. Keys do not wait
for it. `minimap` in
[`[editor.codex.animations]`](../../reference/configuration.md#editorcodexanimations) turns this
off. With `"auto"`, the default, it is off over SSH and on the Linux console.
