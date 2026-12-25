# Inline blame

Inline blame shows, at the end of a line, which commit last changed it. It is off until you turn it
on.

```text
  5  line 5 changed by bob    a1b2c3d Bob Smith, 3 days ago • Change line five
 27  brand new line    Not committed yet
```

Press `space B` to turn it on or off for the session. To have it on from the start, enable it in the
configuration:

```toml
[editor.inline-blame]
enable = true
```

## Keys and commands

| Key | Command | What it does |
| --- | --- | --- |
| `space B` | `:toggle-inline-blame` | Turns inline blame on or off |
| `space O` | `line_commit_diff` | Opens the diff of the commit that last changed the line |
| `space i` | `:yank-diagnostic` | Yanks the diagnostic under the cursor, or else the hash of the line's commit |
|  | `blame_line` | Shows the blame of the cursor's line in the message area, also while inline blame is off |

`blame_line` has no default key. Run it from the [command
palette](../pickers.md#the-command-palette) or [bind it](../key-bindings.md).

## Opening the commit of a line

`space O` opens the [diff](diff-view.md) of this file in the commit that last changed the cursor's
line, at that line. It works with inline blame off too. `n` and `N` go to the other hunks of this
file in that commit, `m` shows the commit's message, and closing the diff comes back to the buffer.

On a line that is not committed, the message reads `Not committed yet`. The diff compares the commit
with its first parent; if the file does not differ there, the message says so and no diff opens.

## Which lines show it

By default only the line of the primary cursor shows its blame, after the cursor has rested there
for a moment. With `show = "all-lines"`, every visible line does.

Blame shows in normal and select mode, and hides in insert mode. With `show = "cursor-line"`, only
the focused window shows it.

| Line | What it shows |
| --- | --- |
| Committed | The commit that last changed it |
| New or edited, saved or not | `Not committed yet` |
| Staged but not committed | `Not committed yet` |
| Any line of a file that is not committed | `Not committed yet` |
| Empty | Nothing |
| Any line of a scratch buffer, or of a file outside a repository | Nothing |

## The text

The `format` setting says what the text looks like. The default is
`{commit} {author}, {time-ago} • {title}`.

| Variable | Value |
| --- | --- |
| `{commit}` | The commit's hash, abbreviated as git abbreviates it (`core.abbrev`) |
| `{author}` | The author's name |
| `{email}` | The author's email address |
| `{date}` | The date, as `YYYY-MM-DD` |
| `{time-ago}` | How long ago it was, such as `3 days ago` |
| `{title}` | The first line of the commit message |
| `{body}` | The rest of the commit message |

When a variable has no value, such as the `{body}` of a one-line message, the text before it is left
out with it.

## Yanking the commit's hash

`space i` yanks the messages of the diagnostics under the primary selection to the system clipboard.
Where there is no diagnostic and inline blame is on, it yanks the full hash of the line's commit
instead, and says so:

```text
No diagnostic here: yanked the commit a1b2c3d4e5f6… of line 12 to register +
```

To yank to another register, type it before the key (`"a space i`) or give it to the command
(`:yank-diagnostic a`).

When the line is not committed, or its blame is not computed yet, nothing is yanked and the message
says why.

## When it is updated

Blame is computed in the background, so it never delays a key. It is brought up to date when you
save, when you reload a buffer, when the terminal regains focus, and when you turn it on.

## Ignored revisions

Commits listed in `.git-blame-ignore-revs` at the root of the working tree, or in the file named by
git's `blame.ignoreRevsFile` setting, are passed over: their lines show the commit that changed them
before. Lines that such a commit added, beyond the ones it replaced, stay attributed to it.

## Settings

The table [`[editor.inline-blame]`](../../reference/configuration.md#editorinline-blame) has
`enable`, `show`, `format` and `delay`. The colours are the scopes `ui.virtual.inline-blame` and
`ui.virtual.inline-blame.hash`, described in [Themes](../../reference/themes.md#scopes).

## Limitations

- After a commit made outside Vortex, blame is updated at the next save, reload or terminal focus.
- A change to the list of ignored revisions applies to blame that is computed after it: at the next
  commit, or in a file opened afterwards.
