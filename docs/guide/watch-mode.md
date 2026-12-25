# Watch mode

Watch mode follows the changes that other programs make to your working tree as they happen, such as
an agent at work, a formatter, a script or another editor. It opens each change, jumps to it and
lets you accept or reject it.

Type `:watch` in a git repository, or start Vortex with `vx --watch`. When a file changes on disk,
Vortex goes to the change:

```text
   28  line 28 of main
   29  line 29 of main
   30 ┃line 30 CHANGED by the agent
   31  line 31 of main
 NOR   src/main.rs                                                    1 sel  30:1
 WATCH ● following          src/main.rs · 1/1 change · 1 file    followed src/main.rs:30
  v  look   n  next   N  previous   a  accept   x  reject   y  yank   c  changes   Esc  leave
```

The two rows at the bottom are watch mode's [mode bar](interface.md#the-mode-bar). While watch mode
is on, its keys come before the other keys.

## Starting and leaving

| Command | What it does |
| --- | --- |
| `:watch` | Enters watch mode. While it is on, leaves it, like `esc` |
| `vx --watch [FOLDER]` | Starts Vortex in watch mode, in the folder when one is given |
| `:watch-stop` | Stops the session: the tree is no longer watched. Its changes stay |
| `:watch-clear` | Forgets the session: its markers go, and `n`/`N` search again. Without a session, it says `no watch session` |
| `:watch-changes` | Lists the changes of the session |

`:watch` is also in the command palette (`space ?`), and `w` on the [dashboard](dashboard.md) does
the same. Outside a git repository, the message says that there is nothing to watch.

A *session* starts when you first enter watch mode. It records what changes from then on, and
everything stays in memory: quitting drops it. After `:watch-stop`, the next `:watch` starts a new
session and drops the changes of the old one.

## Keys

| Key | Command | What it does |
| --- | --- | --- |
| `v` | `watch_look` | Looks around, or follows again |
| `n`, `N` | `watch_next_change`, `watch_prev_change` | Next or previous change, in the order they happened |
| `a` | `watch_accept` | Accepts the current change: stages it |
| `x` | `watch_reject` | Rejects the current change: restores its lines |
| `y` | `watch_yank` | Yanks the current change's `file:lines` to the clipboard |
| `c` | `watch_changes` | Lists the changes |
| `esc` | `watch_leave` | Leaves watch mode |

The keys are a layer of their own, `[keys.watch]`, which is looked up before the normal keymap while
watch mode is on. Each command has one key, without menus. To remap them:

```toml
[keys.watch]
F2 = "watch_look"
v = "no_op"
```

The bar shows the keys that the layer has, and a command without a key has no badge. The commands
are also in the command palette. See [Changing keys](key-bindings.md).

## Following

When files change, Vortex waits until no more changes arrive for 200 milliseconds (at most a
second), then opens the changed file, or shows it in the split that already has it. The cursor goes
to the first new hunk, which is centred and flashes for about a second. When one batch touches
several files, the most recently modified file is followed, and the others are only marked.

Keys do not stop following by accident:

| Keys | While following | While looking around |
| --- | --- | --- |
| Movement and search (`hjkl`, words, `gg`, `C-d`, `/`, ...) | Do nothing | Work |
| Editing and opening (insert mode, `d`, `o`, paste, pickers, `gf`, `gd`, buffer switches, splits, history, bookmark jumps) | Do nothing | Do nothing |
| `:`, the command palette, `C-space` ([terminals](terminals.md)), moving between windows, setting a bookmark (`C-s`) | Work | Work |

A key that does nothing makes the bar say why: that `v` looks around, or that `esc` leaves watch
mode first. A command chosen from a menu such as `space` is held in the same way as its key.

A typed command is taken as meant: `:goto` looks around, the watch commands keep watch mode on, and
any other command (`:w`, `:open`, ...) leaves watch mode first.

You can run an agent in a [terminal](terminals.md) and follow its changes in the window next to it.

## Looking around

Press `v` for your own cursor, drawn as in select mode, which moves and searches freely while new
changes are only counted. Press `v` again to follow again, from the newest change.

`n` and `N` go through the changes of all files in the order they happened, the newest last. They
stop at the ends and do not wrap: the bar says `at the newest change` or `at the oldest change`.
Going to an older change looks around, and reaching the newest with `n` follows again.

`n` goes on from the hunk under the cursor, or else from the change that you followed or went to
last. With neither, `n` goes to the oldest change and `N` to the newest. While watch mode is on, a
search (`/`, `?`, `*`) moves to its first match, but `n` and `N` still go to changes.

## The mouse

While following, clicks, drags and the wheel do nothing in the text, and the bar says that `v` looks
around. While looking around, the mouse works as usual. A middle-click paste waits until you leave
watch mode, in both states. The bar's badges and the statusline mark can always be clicked.

## Leaving and coming back

`esc` leaves watch mode: its keys and bar go, and you edit where you are. The same happens with
`:watch`, with other typed commands, and when you enter [debug mode](debugging/debug-mode.md)
(`space G`). Entering watch mode leaves debug mode; a debugger session keeps running either way.

On a focused [screen](windows-and-screens.md), the screen's own `esc` comes first.

The session goes on: the tree is watched and changes are recorded, with their markers, and `n`, `N`
and `:watch-changes` reach them, but nothing is followed. `:watch` enters watch mode again where you
were, following or looking around as you were. The bar counts the changes made meanwhile as new.

### Catching up

If you left while following, coming back follows the changes made meanwhile one after another,
oldest first, as if you had been watching. Each is shown for [`watch-catch-up`](#settings) seconds,
and then following goes on live. Changes that arrive meanwhile wait at the end. The bar reads
`WATCH ● catching up 2/5`.

| Key during a catch-up | What happens |
| --- | --- |
| `v` | Stops it and looks around; the rest stay new |
| `n`, `N` | Take over from where it is |
| `esc` | Leaves; the rest stay new, and coming back catches up again |

A file with unsaved edits is skipped. If you left while looking around, coming back does not move:
the changes are only counted as new.

## The bar

The first row holds the state (`WATCH ● following`, `WATCH ◌ looking` or `WATCH ● catching up`), the
current change with its number and the count of files and new changes
(`src/main.rs · 3/12 changes · 2 files · 3 new`), and on the right the latest activity: what was
just followed, a file skipped, a lockfile or binary file that changed, a key that was held, and
where the watch started and how many files were already uncommitted. The second row has the keys,
which you can click. `v` reads `look` or `follow`. None of this goes to the message area.

## The statusline

The `watch` element is in the default statusline, on the right after the diagnostics. It is empty
while watch mode is on, without a session, and after `:watch-stop`.

While a session that you left is still watching, it shows `●` and the number of changes made since
you left that you have not gone to (`● 3`). When a change arrives, it blinks: lit for one second in
every four, ten times, and then steady. A click on it enters watch mode.

To put it elsewhere:

```toml
[editor.statusline]
left = ["mode", "watch", "spinner", "file-name"]
```

Its colours are `ui.statusline.watch` and `ui.statusline.watch.lit`
([Themes](../reference/themes.md#scopes)).

## What counts as a change

A change of the session is a difference between a file now and its *baseline*, its content when the
watch started.

| File at the start | Its baseline |
| --- | --- |
| Clean in git | The committed version, as HEAD was then |
| Already modified, staged or untracked | Its content at the start |
| Not there | Empty: the whole file is a change |

So work that you had not committed before the watch never counts, and neither does a commit made
during it. A deleted file is listed as deleted and is not followed. A rename is a deletion and a new
file.

Files that git ignores are not watched. Lockfiles (`[editor.changes]` `lockfiles`) are listed with
their line counts, but are not followed, counted by the bar or visited by `n` and `N`. Binary files
are listed but not followed.

A *change* is the hunks that one write brought to one file, usually one hunk. `a`, `x` and `y` take
all its hunks, while `n` and `N` go hunk by hunk. A hunk that stays the same when its file changes
elsewhere keeps its place in the order. A new or grown hunk comes last.

## Accepting a change

`a` accepts the current change, which is the one followed, caught up to, or gone to with `n`, `N` or
the list. It [stages](git/staging.md) its hunks, and the message reads `staged src/main.rs:12-14`.
The change is marked as accepted.

In a file that already had uncommitted work of your own near the change, `a` may stage more than the
change.

## Rejecting a change

`x` puts the lines of the current change back to the baseline, writes the file, and marks the change
as rejected. The message reads `rejected src/main.rs:12-14`. `u` in the file's buffer undoes it.

`x` restores the baseline and not the index, unlike `r` in the [diff
view](git/staging.md#reverting), so uncommitted work that you had before the watch is kept.

A file that was created during the session, where the change is its whole content, is deleted after
a question:

```text
Delete src/new.rs, created this session? (y/n)
```

Rejecting is refused in these cases:

| Message | Why |
| --- | --- |
| `... has unsaved changes: write it first` | The buffer has edits of your own |
| `... is staged: unstage it first` | You accepted or staged the change |
| `... changed since: try again` | The file changed since the session read it |
| `no change yet: n goes to one` | There is no current change |
| `that change is gone: its lines were changed again` | It is another change now |
| `that change was rejected` | You rejected it already |

`y` yanks one `file:lines` for each hunk to the clipboard, relative to the workspace root; a removed
hunk is the line before it. In watch mode `y` does not yank the selection: use `space y`.

## Listing the changes

`c`, or `:watch-changes`, lists the changes of the session in the shape of the [lists of
changes](git/commit-log.md#lists-of-changes): one row per hunk under a divider for each file, the
most recently changed file first and, within a file, the newest hunk first.

```text
── src/main.rs  2 hunks  +2 -2 ─────────────────
          -+   src/main.rs:5
  ✓       -+   src/main.rs:30
── Cargo.lock  +1 ──────────────────────────────
── src/lib.rs  1 hunk  +1 -1 ───────────────────
          -+   src/lib.rs:1
── src/new.rs (new)  1 hunk  +2 ────────────────
          ++   src/new.rs:1-2
```

`✓` marks an accepted change and `✗` a rejected one. A rejected change keeps a row where it was,
with its old lines in the preview. The preview title says `accepted` or `rejected`, deleted files
read `(deleted)`, and the prompt row has the totals, such as
`this session: 5 changes in 4 files, +6 -3`. A lockfile, a binary file or a deleted file counts as
one of the files and as none of the changes. The bar and `:watch-stop` count the same way.

The keys are those of the lists of changes. `ret` goes to the change and closes the list, and `n`
goes on from there. `C-s` and `C-v` open it in a split. Opening the list looks around but does not
leave watch mode.

## Markers

The session's hunks have their own marks in the diff gutter, over those of git:

| Mark | The line |
| --- | --- |
| `┃` | Was added or changed during the session |
| `▔` | Has lines removed by the session |
| `✓` | Is the first of an accepted change; its other lines have `┃` |
| `✗` | Is where a rejected change was |

The marks follow your edits, also after watch mode ends. Lines that changed before the watch keep
git's marks. A rejected change's mark stays on its line number and does not move with later edits.
The colours are the `diff.watch.*` [scopes](../reference/themes.md#scopes), and the flash is
`ui.highlight.watch`.

Git's own gutter follows commits that are made meanwhile: a commit by an agent takes its lines out
of the gutter.

## History and bookmarks

Following, and going with `n` and `N`, do not add to the [history](history-and-bookmarks.md), so
`ga` after watch mode goes back to where your own last jump was. A change picked from the list is a
jump, as in any picker. Bookmarks that you set while watching stay on their lines while the files
change.

## Unsaved buffers

A buffer with unsaved edits of your own is never overwritten: the rules for [files that change on
disk](files.md) apply, and following skips that file. Other files are still followed. The marks of
the skipped buffer compare it with the baseline.

## Settings

[`watch-catch-up`](../reference/configuration.md#editor) is how long each change is shown while
catching up, in seconds. `0` goes straight to the newest change.

```toml
[editor]
watch-catch-up = 0.5
```

`lockfiles` is in [`[editor.changes]`](../reference/configuration.md#editorchanges), the keys in
[`[keys]`](../reference/configuration.md#keys) and the statusline element in
[`[editor.statusline]`](../reference/configuration.md#editorstatusline).

## Limitations

- Following shows one batch at a time: in a burst over several files, only the newest is jumped to.
  The others are marked, and `n` and `N` reach them.
- After you leave watch mode, `n` and `N` still go through the session's changes until you search,
  or run `:watch-clear`.
- The places that `n`, `N` and the list go to are those of the files on disk at their last change.
  In a buffer that you edited since, the line may have moved; the marks follow your edits.
- A change made in the instant between the start of the watch and the reading of an already modified
  file is part of the baseline.
- A session that you left keeps watching until `:watch-stop`, `:watch-clear` or quitting.
