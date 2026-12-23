# The Atlas

The Atlas is the whole repository in one picture: its folders, files and symbols as cards, each near
the folder or file it belongs to. It gives you an idea of the shape and the size of a code base.

Press `e` in the [Index](the-index.md) to open it, and `e` again to go back:

```text
                                       ┌─────────┐
                                       │ main.rs │
                                       │ 11 loc  │
   ╭────────────────────╮              └─────────┘
   │ greeter            │           ■╲         ╲              ╭─────────╮
   │ 2 folders, 3 files │             ■╌╌╌╌╌╲┏━━━━━━━━┓       │ render/ │
   │ 77 loc             │╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌╌┃ src/   ┃╌╌╌╌╌╌╌│ 3 files │╌╌■ mod.rs - 7 loc
╌╌╌│ src/ 77            │                    ┗━━━━━━━━┛    ■╌╌╰─────────╯
   ╰────────────────────╯                             ╲╌
           ╱                                   ■ session.rs - 30 loc
    ╭────────╮                                          ╱
    │ docs/  │                                ■ Session - 2 methods
    ╰────────╯
```

The Atlas shows only what belongs to what, not what imports or calls what. For those relations, see
[The Bibliography](bibliography.md).

## Keys

| Key | What it does |
| --- | --- |
| `h`, `j`, `k`, `l` | Moves the cursor to the nearest card in that direction |
| `H`, `J`, `K`, `L` | Moves it to the next group of cards |
| `ret` | Goes into the item under the cursor: the view centres on it, one level closer. On a function, or on the file or type at the centre, opens it in the editor |
| `esc` | Goes one level out, and at the top leaves Codex |
| `+` or `=`, `-` | Zooms in or out around the centre item |
| `t` | Shows or hides the lines between a card and what is in it |
| `c` | Shows or hides the tint of each top folder |

The [keys of all of Codex](README.md#keys-everywhere-in-codex) work here too. The view moves only
when the cursor reaches its edge.

`a` opens the [Archive](archive.md), which shows this map at each commit of the history.

## Reading it

- The item in the centre has a heavy border (`┏━┓`). Folders have rounded corners, files and symbols
  square ones.
- Dashed lines join a folder or a file to what is in it. Nothing is drawn inside another card.
- Heavy items are cards with details. A folder says how many files and folders it has and names its
  heaviest files; a file its public functions, its types and the number of its imports; a function
  its signature and the number of its callers and callees. Others are a square with one line, such
  as `■ auth.rs - 124 loc`, or the square alone.
- The positions come from the hierarchy and the sizes alone, so a place stays where it is while
  Codex loads more, and at every zoom.
- The six tints are the scopes `ui.codex.tint.1` to `ui.codex.tint.6`.

## Animation

The view glides when it moves or zooms. Keys do not wait for it. `atlas` in
[`[editor.codex.animations]`](../../reference/configuration.md#editorcodexanimations) turns this
off. With `"auto"`, the default, it is off over SSH and on the Linux console.

## Limitations

- Going into a [submodule](facts.md#submodules) for the first time adds its files, and the cards
  move once to make room.
