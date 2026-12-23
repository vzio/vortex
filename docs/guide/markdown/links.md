# Links

Links tie your notes together. Vortex follows them, completes them as you type, lists the files that
link to the one you are in, and marks the ones that lead nowhere.

```markdown
See [the setup](docs/setup.md#install) and [[today]].
```

With the cursor on either link, `gd` opens the file, and `ga` comes back.

## Keys

| Key | Command | What it does |
| --- | --- | --- |
| `gd` | `goto_definition` | On a link in the source, opens what it links to |
| `ret` | | On the [page](render-mode.md#following-links), follows a link |
| `space m` | `backlinks_picker` | Lists the files that link to this one |
| `]d`, `[d` | | Goes to the next or previous diagnostic, broken links included |
| `space d` | | Diagnostics of the buffer |
| `space D` | | Diagnostics of the workspace, with the broken links of all Markdown files |

`gd` asks the language servers only when the cursor is not on a link.

## How a link is resolved

Following, completion, broken links and backlinks use the same rules.

| Link | Goes to |
| --- | --- |
| `[a](setup.md)`, `[a](../README.md)` | A path relative to the file that contains the link |
| `[a](/docs/setup.md)` | A path from the root of the work tree, or else of the file system |
| `[a](setup.md#install)` | A heading of that file |
| `[a](#install)`, `[[#install]]` | A heading of the same file |
| `[a](main.rs#L12)` | Line 12 of a file that is not Markdown |
| `![a](shot.png)` | An image, checked like a link |
| `[[setup]]`, `[[setup\|the setup]]` | A file named `setup`, or `setup.md`, anywhere in the work tree |
| `[[setup#install]]` | A heading of that file |
| `[[docs/setup]]` | The same name, in a folder whose path ends in `docs` |
| `https:`, `mailto:` and other addresses | Nothing: the address is yanked, never opened or checked |

A `file://` prefix is ignored, as is a `?query` after a path. Percent escapes such as `%20` are
decoded. Links inside code blocks and inline code are not links.

The work tree is the git repository of the file. Outside a repository it is the current directory.
Files that git ignores and hidden files are not found by name.

### Wiki links

A name is matched without regard to case, among the file names of the work tree. A name without
extension matches Markdown files, such as `.md` or `.mdx`.

When several files have the name, Vortex offers all of them in a picker, the closest to the linking
file first. It never guesses.

The file names are listed once and kept in memory. A name that is not found causes them to be listed
again, so a new file is found shortly after it is created.

### Headings

An anchor names a heading as GitHub does: the text in lower case, punctuation dropped, spaces turned
into `-`. A repeated heading gets `-1`, `-2` and so on. A heading with a `{#id}` attribute uses that
as its anchor. A link may also name a heading by its text, as in `[[setup#Install steps]]`.

## Following a link

`gd` opens the target as text and records the jump. A heading or a `#L12` line is centred.

| Problem | What you see |
| --- | --- |
| The file does not exist | `No file docs/x.md`, or `No file named x` for a wiki link |
| The heading does not exist | The file opens at its top, with `No heading #x in docs/setup.md` |
| The target is a folder | `docs is a folder` |
| The link is a web address | `yanked https://example.com`: it is in the system clipboard |

On the [rendered page](render-mode.md#following-links), `ret` follows the same links, and a Markdown
file opens as a page.

## Completion

While you type a link in insert mode, the completion menu offers what it can go to. Inside a link it
takes the place of the path and word completion.

| After | Offered |
| --- | --- |
| `[[` | The Markdown files of the work tree by name, the closest first. A name that several files share is offered as its path, such as `docs/setup`. |
| `](` | The files and folders of the folder typed so far, relative to the file. Folders end in `/`. Hidden files are left out. |
| `#` in either | The headings of the target, as anchors; `](#` offers this file's own |

```text
  4 ▍[a](../docs/setup.md#)
    ~                        setup     heading
                             install   heading
                             install-1 heading
```

No link completion is offered inside inline code, after the `|` of a wiki link with an alias, or
once the link is closed. The [completion menu](../language-servers.md) works as usual.

## Backlinks

`space m` lists every link in a Markdown file of the work tree that goes to the current file, with
any anchor. It is useful for any file, not only Markdown. A wiki link whose name several files share
counts for each of them.

The rows are `file:line` and the line's text, one for each link, and the preview shows the line.
`ret` opens it, `esc` closes the list and `?` shows the keys. The top row says `links to` and the
file.

The work tree is read again each time the picker opens, with unsaved changes of open buffers
included. Rows appear as they are found, and closing the picker stops the search.

## Broken links

A link whose file or heading does not exist is a diagnostic of the source `markdown`, with the
lowest severity, hint. It marks the link itself and shows in the gutter and in the diagnostic keys
and pickers above.

| Message | Meaning |
| --- | --- |
| `No file x.md` | The path does not exist |
| `No file named x` | No file has the wiki link's name |
| `No heading #x`, `No heading #x in setup.md` | The file has no such heading |

An open Markdown buffer is checked when it opens, a moment after you stop editing it, and again
after you switch buffers. Headings of open files are read from their buffers, saved or not.

`space D` lists the broken links of every Markdown file in the work tree, open or not. Its rows read
`HINT`, `markdown`, the file and the problem, and `ret` goes to the link.

## Limitations

- Backlinks and `space D` look only into files with a Markdown extension (`.md`, `.markdown`,
  `.mdown`, `.mkd`, `.mdx`). Links in other files are not found.
- A missing image is a broken link.
- A reference-style link counts where it is used, not where it is defined.
- An HTML `<a href>` is not a link, and neither is a bare address in the text.
- Anchors of files that are not Markdown are not checked, so `#L12` past the end of a file is not
  broken.
- A new file with a name that another file already has is not among the choices of a wiki link until
  the file names are listed again, which `space m` and `space D` also do.
