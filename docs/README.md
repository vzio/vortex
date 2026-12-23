# Vortex

Vortex is a modal text editor for the terminal, on Linux and macOS. Its binary is `vx`. It is a fork
of [Helix](https://github.com/helix-editor/helix): you select text first and then act on it, with
several cursors at once. Language servers, tree-sitter syntax trees, git, terminals and a debugger
are part of the editor, and work without plugins.

If you are new to Vortex, read [Installation](getting-started/installation.md) and then
[First steps](getting-started/first-steps.md). If you already use
[Helix](https://helix-editor.com), read
[Coming from Helix](getting-started/coming-from-helix.md).

## Guide

### Git

| Page | What it covers |
| --- | --- |
| [Git](guide/git/README.md) | Which feature answers which question |
| [Diff view](guide/git/diff-view.md) | Two versions of a file side by side |
| [Uncommitted changes](guide/git/uncommitted-changes.md) | A live list of what differs from the last commit |
| [Staging hunks](guide/git/staging.md) | Staging, unstaging and reverting |
| [Commit log](guide/git/commit-log.md) | Commits, and what they changed |
| [Line and file history](guide/git/line-and-file-history.md) | The commits that changed a line or a file |
| [Past versions](guide/git/past-versions.md) | A file as it was at a commit |
| [Inline blame](guide/git/blame.md) | Who last changed a line |
| [Conflicts](guide/git/conflicts.md) | Merge conflicts as diagnostics |
| [Worktrees](guide/git/worktrees.md) | Working in several checkouts |

### Watching, debugging, practising

| Page | What it covers |
| --- | --- |
| [Watch mode](guide/watch-mode.md) | Following and reviewing changes that other programs make |

### Markdown

| Page | What it covers |
| --- | --- |
| [Markdown](guide/markdown/README.md) | What Vortex does with Markdown files |
| [Render mode](guide/markdown/render-mode.md) | Reading a file as a formatted page |
| [Links](guide/markdown/links.md) | Following, completing and checking links |
| [Writing](guide/markdown/writing.md) | Lists, tables, tasks and formatting |

## Reference

| Page | What it lists |
| --- | --- |
| [Keymap](reference/keymap.md) | Every default key, by mode and menu |
| [Commands](reference/commands.md) | Every command |
| [Language support](reference/language-support.md) | What Vortex can do with each language |

## Development

| Page | What it covers |
| --- | --- |
| [Writing the documentation](development/documentation.md) | The rules these pages follow |

[Credits](credits.md) names the projects and people that Vortex builds on.
