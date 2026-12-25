# The file tree

The file tree shows the files of the workspace as a tree, over the editor, with a preview of the
selected entry. You browse it, filter it, and create, rename, move and delete files in it.

Press `space e` to open it at the workspace root, or `space E` to open it on the file you are
editing:

```text
┌─────────────────────────────────────┐┌─────────────────────────────────────┐
│                                 9/9 ││ pub fn add(a: i32, b: i32) -> i32 { │
│─────────────────────────────────────││     a + b                           │
│   + docs/                           ││ }                                   │
│   - src/ ●                          ││                                     │
│ >     lib.rs                        ││                                     │
│       main.rs M                     ││                                     │
│   + target/                         ││                                     │
│     .gitignore                      ││                                     │
│     image.bin U                     ││                                     │
│     notes.txt U                     ││                                     │
│     README.md                       ││                                     │
└─────────────────────────────────────┘└─────────────────────────────────────┘
```

## Keys and commands

The tree opens in normal mode, where keys move in the tree and act on entries.

| Key | What it does |
| --- | --- |
| `space e` | Opens the tree at the workspace root, with nothing expanded (`toggle_explorer_root`) |
| `space E` | Opens it expanded down to the file of the current buffer (`toggle_explorer`), or in Codex to the item under the cursor |
| `j` `k`, `up` `down`, `C-n` `C-p`, `tab` `S-tab` | Move |
| `C-d` `C-u`, `pagedown` `pageup` | Move a page |
| `gg`, `ge` or `G`, `home` `end` | Go to the top or the bottom |
| `l`, `right` | Expand a directory, or move into an expanded one; open a file and close the tree |
| `h`, `left` | Collapse a directory, or go to the parent directory |
| `ret` | Expand or collapse a directory; open a file and close the tree |
| `A-ret` | Open a file and keep the tree open |
| `C-s`, `C-v` | Open a file in a split below or to the right, and close the tree |
| `V` | Open [Codex](codex/the-index.md) on the selected entry, and close the tree |
| `C-t` | Show or hide the preview |
| `C-y` | Yank the path of the selected entry to the clipboard |
| `s` | Filter |
| `a` | New file or directory |
| `r` | Rename |
| `x`, `p` | Cut, then paste |
| `d`, `y` | Delete, then confirm |
| `R` | Read the tree from disk again |
| `H` | Show or hide the files that git ignores, until you quit the tree |
| `?` | List the keys; any key closes the list |
| `esc` | Clear the filter if there is one, else close |
| `q`, `C-c` | Close |

The keys of the tree are built in and cannot be changed. The two commands that open it can be bound
to other keys; see [Changing keys](key-bindings.md).

## What the tree shows

The tree starts at the [workspace root](files.md#the-working-directory-and-the-workspace-root).
Directories come before files, in name order, whatever the case. Each level is indented by two
spaces. `+` marks a collapsed directory and `-` an expanded one, and a directory's name ends in `/`.
The `.git` directory is never listed. Hidden files are listed. The file of the current buffer is in
bold.

Directories are read in the background, and the tree shows what is known. An expanded directory that
is being read has ` …` after its name, rows appear as they are read, and the cursor stays on its
entry. With `space E`, the cursor goes to the file once its row is there, unless you press a key in
the tree before that.

Files and directories that git ignores are dimmed. That covers `.gitignore` files, including nested
ones and those of parent directories, `.git/info/exclude` and your global excludes file.

### Git marks

A changed file takes the colour of its change and a letter after its name.

| Mark | Meaning |
| --- | --- |
| `M` | Modified |
| `A` | Added (staged) |
| `U` | Untracked |
| `R` | Renamed |
| `!` | In conflict |

A directory that holds changes, deleted files included, shows `●` in the colour of its most
important change: conflict, then modified, deleted, renamed, added and untracked.

## Filtering

`s` moves the cursor to the prompt. Type to filter the whole workspace, not only the expanded
directories. The matching is fuzzy, against paths relative to the workspace root, with smart case.
The tree shows the matches with all the directories above them, expanded, and puts the cursor on the
best one.

| Key | In filter mode |
| --- | --- |
| `C-n` `C-p`, `up` `down`, `tab` `S-tab` | Move |
| `ret` | Open a file, or expand or collapse a directory |
| `A-ret`, `C-s`, `C-v`, `C-y` | As in normal mode |
| `esc` | Return to normal mode and keep the filter |
| `C-c` | Close the tree |

The other keys edit the query as in any [prompt](pickers.md#keys-in-a-prompt). With the filter kept,
the keys of normal mode work on the filtered tree; collapsing a directory hides its matches. `s`
edits the query again, and `esc` clears it. The tree then returns as it was, with the selected entry
shown in it.

`ret` on a directory that matched only by its own name clears the filter and opens the directory in
the tree.

Files that git ignores are not searched. Hidden files are.

## Creating, renaming, moving and deleting

| Operation | How |
| --- | --- |
| Create | `a`, then a name. A name ending in `/` creates a directory. Missing parent directories are created. The entry goes into the selected directory, or beside the selected file |
| Rename | `r`, then a new name. A name with `/` moves the entry into a subdirectory. Changing only the case works |
| Move | `x` on the entry, then `p` on a directory, or on a file beside which to put it |
| Delete | `d`, then `y`. Any other key cancels. A directory is deleted with everything in it |

Creating, renaming and moving never replace an existing file. A directory cannot be moved into
itself.

Open buffers follow renamed and moved files, including files inside a moved directory. Deleting a
file closes its buffers, and is refused while one of them has unsaved changes. Language servers are
told of each operation, so that they can update references.

The tree stays open after an operation, with the cursor on the affected entry. A filter is cleared.

Deleting is permanent. There is no trash.

## Keeping up to date

The tree reads the git status when it opens, after each of its operations and when you save a
buffer. It does not watch the disk: press `R` to see what another program created, or after a git
command run outside the editor. `R` also picks up changes to your global excludes file, to
`.git/info/exclude` and to a `.gitignore` above the workspace root.

Which directories are expanded is remembered only while the tree is open.

Opening a Markdown file from the tree may show it as a rendered page; see [Render
mode](markdown/render-mode.md).

## The file explorer picker

`space .` opens a picker on the directory of the current buffer, listing one directory at a time.
`ret` on a directory opens it, `../` goes to the parent, and `ret` on a file opens it. It takes the
[keys of a picker](pickers.md#keys-in-a-picker).

It lists directories first, and hidden files and files that git ignores too. A chain of directories
with a single directory in each is shown as one entry. It honours `ignore` files in your
configuration directory and in `.vortex/`. The commands `file_explorer`,
`file_explorer_in_current_buffer_directory` and `file_explorer_in_current_directory` open it on the
workspace root, on the buffer's directory and on the working directory.

## Settings

[`[editor.explorer]`](../reference/configuration.md#editorexplorer) configures the tree:
`hide-gitignored` leaves ignored files out instead of dimming them, and `git-status` turns the git
marks on or off.

[`[editor.file-explorer]`](../reference/configuration.md#editorfile-explorer) configures the file
explorer picker.

The colours are described in [Themes](../reference/themes.md#scopes): `ui.explorer.ignored` and
`ui.text.directory`, with the `diff` scopes for the marks.

## Limitations

- One entry at a time: several files cannot be moved or deleted together.
- Files cannot be copied, only moved.
- The preview is hidden in a narrow window.
- The mouse does nothing in the tree.
