# Worktrees

Git worktrees are several checkouts of one repository, each with its own branch. The worktree picker
shows them with their state and takes you to one.

Type `:worktrees`:

```text
  ● ~/main main                1 staged · 3 unstaged · 1 untracked 1 unpushed · no upstream 2m ago
    ~/fix  fix                 1 staged · 1 unstaged               no upstream              just now
    ~/old  detached at 7b2cd54 clean                               no upstream              just now
```

The current worktree is first, marked `●`. The others follow by when they were last modified, the
most recent first.

## Keys and commands

| Key or command | What it does |
| --- | --- |
| `:worktrees`, `:wt` | Opens the picker. It has no key by default; [bind one](../key-bindings.md) if you like |
| `t` on the [dashboard](../dashboard.md) | The same, when the repository has other worktrees |
| `ret` | Goes to the worktree, as `:cd` does |
| `j`, `k`, `s` | Moves, filters by path and branch |
| `esc`, `q` | Closes the picker; `esc` clears a filter first |
| `?` | Lists the keys |

`ret` changes the working directory and nothing else: no buffer is closed or opened. On the current
worktree it only closes the picker. A missing worktree cannot be picked: the picker stays open and
says that it is missing.

Outside a repository, or when there is no other worktree, no picker opens and the message area says
`no other worktrees`.

## Columns

| Column | What it shows |
| --- | --- |
| Path | Where the worktree is, from your home directory (`~/...`) |
| Branch | The branch, `detached at HASH`, or `missing` |
| Changes | The number of staged, unstaged and untracked files, as `git status` counts them, or `clean` |
| Unpushed | The commits that the branch has and its upstream does not: `2 unpushed` or `all pushed` |
| Last modified | `just now`, `5m ago`, `2h ago`, `3d ago`, `4mo ago`, `2y ago` |

A branch without an upstream says `3 unpushed · no upstream`, counting the commits that are not on
the base branch, or just `no upstream` when there are none or HEAD is detached. The picker does not
show how far behind a branch is, because that would need a fetch.

A worktree was last modified at the newest of: the modification time of a file that its status lists
as changed, staged or untracked; the time of its index (`git add`, `git reset`); and that of its
HEAD (commits, checkouts, resets). Touching a file without changing it does not count.

## Loading

The picker opens at once with the paths and branches. The counts and times fill in from the
background, and the rows loading shimmer. When all are read, the rows are put in order once, with
the cursor staying on its row, unless you are filtering. Only local git is read, never the network,
and nothing is written.

A worktree whose folder is gone (deleted without `git worktree remove`), or that git has lost track
of, shows as `missing`, last. `git worktree prune` forgets such worktrees.

## Limitations

- The list is read when the picker opens. Worktrees added or removed while it is open do not show.
- A large repository with many worktrees takes a while to fill in, one status per worktree.
- The current worktree is the one that holds the working directory. Picking it from a subfolder does
  not move to its root.
