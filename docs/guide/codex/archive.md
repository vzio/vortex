# The Archive

The Archive is the history of the repository: the graph of its commits, and beside it a map of the
files as they were at one of them. Use it to see how a code base grew, and what each commit touched.

Run `:archive`, or press `a` in Codex:

```text
greeter  10 commits
●   3991e36 Greet in French              │
●─╮ f6442df Merge the sessions           │
│ ● e89744f Store sessions by user       │
│ ● 209bcb7 Expire old sessions          │
│ ● 75d2ec3 Keep a session               │
● │ af4e78f Greet in two languages       │
● │ 6896547 Greet the world by default   │
●─╯ 883953e Write the manual             │                     ┏━━━━━━━━━━━━━━━━━━━┓
●   eca7d0f Read the arguments           │                    ·┃ greeter           ┃  ·
●   4093336 Add the greeter              │                  +  ┃ 3 folders, 1 file ┃╌╌╌+ src/ - 3 files
                                         │                     ┗━━━━━━━━━━━━━━━━━━━┛·mod.rs +  +
                                         │                             ╱           ·          ╱
                                         │                        ·   ■               ■ i18n/ - 2 files
                                         │                           ■                ·
f6442df  2026-10-10  Ana  Merge the sessions  4 files (+4)
```

The commits are on the left, the map is on the right, and the line at the bottom describes the
commit under the cursor. `j` and `k` go to older and newer commits, and the map follows.

The Archive shows the history of HEAD. It never touches the working tree, writes nothing to disk and
uses no network.

## Opening it

| Key or command | Where it opens |
| --- | --- |
| `:archive` | At HEAD |
| `a` in the [Index](the-index.md) or the [Atlas](atlas.md) | At HEAD, with the map on the file or folder under the cursor |
| `ga`, after leaving the Archive | At the commit where you left it, without playing |

The Archive covers the window.

## Playing the history

When it opens, the Archive plays the history from the first commit to HEAD. A small repository takes
about ten seconds, and a large one at most about a minute. Commits that change much play more
slowly, and many commits can pass between two pictures.

| Key | What it does |
| --- | --- |
| `ret` | Skips to HEAD |
| `esc`, `V` | Leaves the Archive |

The play cannot be paused. The history is read in the background while it plays, and when reading is
slower than playing, the play waits.

During the play the map follows the branch of HEAD only, while the graph passes through every
commit.

[`editor.codex.animations.archive`](../../reference/configuration.md#editorcodexanimations) turns
the play off. With `"auto"`, the default, it is off over SSH and on the Linux console. Without the
play, the Archive shows a line of progress while it reads, and then HEAD.

## The graph

The graph has one row for each commit, the newest on top, with its hash and subject.

- The branch of HEAD, that is HEAD and its first parents, is always the first line on the left.
- Another branch runs beside it, from the merge that brought it in down to the commit where it
  began.
- The commits of a branch stand together under its merge, whatever their dates.
- At most 32 lines stand side by side.

## The map

The map shows the folders and files of the repository at the commit under the cursor, each near the
folder that holds it. It shows what is in what, not what imports or calls what: for that, see
[The Bibliography](bibliography.md).

- The item in the centre has a heavy border (`┏━┓`). Folders have rounded corners, files square
  ones.
- Dashed lines join a folder to what is in it.
- Heavy items are cards: a folder says how many folders and files it holds, a file its size. Others
  are a square with one line, such as `■ auth.rs - 14 KB`, or the square alone. A file that is too
  small for a card is a dot: `·`, or `:` for several.
- Each top folder has a tint, one of the scopes `ui.codex.tint.1` to `ui.codex.tint.6`.

Files that did not exist at that commit are not drawn, and a file has the same place at every commit
and at every zoom.

The places are computed from the paths that are known after about half a second of reading, together
with those of HEAD. A path that is found later takes the free room nearest to its folder. No file
ever moves.

### What a commit changed

| Mark | The file | Theme scope |
| --- | --- | --- |
| `+` | Was added | `ui.codex.archive.added` |
| `~` | Was changed | `ui.codex.archive.changed` |
| `-` | Was deleted. It is drawn at the commit that deleted it | `ui.codex.archive.deleted` |

The marks can be read without colour. See the [theme
scopes](../../reference/themes.md#scopes). When a folder is drawn as one card, the marks of its files
are on the lower edge of the card, or in place of its `■`. When a commit touches few files, their
names stand beside the marks that have room for one.

- A file that moved whole, with the same content under another path in one commit, is a deletion and
  an addition. When the camera movements are on, it travels between the two places.
- A merge commit is compared with its first parent.
- Commits are compared by their trees, not by the contents of their files.

The line at the bottom gives the hash, the date, the author and the subject of the commit, and the
number of files that it changed: `3 files (+1 ~1 -1)`. While the map has the focus, it says instead
what the card under the cursor of the map is.

## Keys on the graph

| Key | What it does |
| --- | --- |
| `j`, `k` | Goes to an older or a newer commit. Takes a count |
| `gg`, `ge` | Goes to the newest or the oldest commit. With a count, `gg` goes to that row |
| `ctrl-d`, `ctrl-u`, `ctrl-f`, `ctrl-b` | Goes half a page or a page of commits down or up |
| `h`, `l` | Goes to the branch on the left or the right, at a commit where a branch begins or is merged |
| `/` | Searches the subjects, the authors, and the hashes from 4 digits on |
| `n`, `N` | Goes to the next older or newer match, around the ends |
| `ret` | Lists the [changes](../git/commit-log.md#lists-of-changes) of the commit. Closing the list returns |
| `y` | Yanks the full hash to the clipboard |
| `tab` | Moves the focus to the map |
| `esc` | Leaves the Archive |
| `V` | Leaves the Archive from anywhere in it, and also a Codex under it |
| `?` | Lists the keys |

## Keys on the map

| Key | What it does |
| --- | --- |
| `h`, `j`, `k`, `l` | Moves the cursor to the nearest card in that direction |
| `H`, `J`, `K`, `L` | Moves it to the next group of cards |
| `+` or `=`, `-` | Zooms in or out |
| `t` | Shows or hides the lines between a card and what is in it |
| `c` | Shows or hides the tint of each top folder. The tints are off at first |
| `ret` | On a folder, goes to its view. On a file, opens it [as it was](../git/past-versions.md) at the commit; closing it returns |
| `tab` | Moves the focus back to the graph |
| `esc` | Goes one folder out, and at the top back to the graph |

## Narrow windows

As the window gets narrower, the subjects are left out first, down to a strip with the lines of the
graph. In the narrowest windows the map stands alone.

## Limitations

- Only the commits reachable from HEAD are shown.
- The Archive does not follow commits that are made while it is open.
- The history is kept in memory for the session only. It is dropped ten minutes after the last
  Archive closes, and it is read again when the Archive opens and HEAD has moved.
- In a shallow clone the history is cut, and the header says where it starts.
- A repository without commits has no history to show, and the Archive says so.
- A submodule is a single mark.
- In a partial clone, the size of a file whose content is not there is unknown.
- When more than 32 branches stand side by side, those beyond share the last line.
- A file that moved and changed in one commit is shown as a deletion and an addition, and does not
  travel between the two.
