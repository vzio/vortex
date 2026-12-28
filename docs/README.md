# Vortex

Vortex is a modal text editor for the terminal, on Linux and macOS. Its binary is `vx`. It is a fork
of [Helix](https://github.com/helix-editor/helix): you select text first and then act on it, with
several cursors at once. Language servers, tree-sitter syntax trees, git, terminals and a debugger
are part of the editor, and work without plugins.

If you are new to Vortex, read [Installation](getting-started/installation.md) and then
[First steps](getting-started/first-steps.md). If you already use
[Helix](https://helix-editor.com), read
[Coming from Helix](getting-started/coming-from-helix.md).

## Getting started

| Page | What it covers |
| --- | --- |
| [Installation](getting-started/installation.md) | Building Vortex from source or with Nix, grammars, checking the result |
| [First steps](getting-started/first-steps.md) | Opening files, the modes, the tutor, where to find help |
| [Coming from Helix](getting-started/coming-from-helix.md) | Every difference in keys, defaults, configuration and behaviour |

## Guide

### The editor

| Page | What it covers |
| --- | --- |
| [The interface](guide/interface.md) | The parts of the screen: statusline, message area, mode bar, menus and key help |
| [Windows and screens](guide/windows-and-screens.md) | Splits, and the full-window views that are not text |
| [Pickers](guide/pickers.md) | Finding files, buffers, symbols and commands; the command palette |
| [Dashboard](guide/dashboard.md) | The menu that Vortex opens on |
| [Changing keys](guide/key-bindings.md) | Binding keys to commands |
| [Workspace trust](guide/workspace-trust.md) | What a repository may run and configure |

### Editing

| Page | What it covers |
| --- | --- |
| [Moving around](guide/moving.md) | Motions, going to places, jumping to words, scrolling |
| [Selecting](guide/selecting.md) | Selections and multiple cursors |
| [Editing text](guide/editing.md) | Inserting, deleting, yanking, undoing, moving lines, shell commands |
| [Text objects and surround](guide/text-objects.md) | Match mode: selecting and changing what surrounds the cursor |
| [The syntax tree](guide/syntax-tree.md) | Moving and selecting by syntax |
| [Searching](guide/search.md) | Searching in a file and in the workspace |
| [Registers](guide/registers.md) | Where yanked text goes |
| [Macros](guide/macros.md) | Recording, saving and playing back keys |
| [Whitespace and line breaks](guide/whitespace.md) | Showing whitespace, and what saving cleans up |
| [Soft wrap](guide/soft-wrap.md) | Wrapping long lines on the screen |

### Files

| Page | What it covers |
| --- | --- |
| [Files and buffers](guide/files.md) | Opening, saving and closing; files that change on disk |
| [The file tree](guide/file-tree.md) | Browsing and changing files and folders |
| [History and bookmarks](guide/history-and-bookmarks.md) | Going back to where you were |
| [Hex view](guide/hex-view.md) | Looking at and patching binary files |

### Code

| Page | What it covers |
| --- | --- |
| [Language servers](guide/language-servers.md) | Completion, diagnostics, navigation, renaming, code actions |
| [Terminals](guide/terminals.md) | A shell inside the editor |

### Git

| Page | What it covers |
| --- | --- |
| [Git](guide/git/README.md) | Which feature answers which question |
| [Diff view](guide/git/diff-view.md) | Two versions of a file side by side |
| [Uncommitted changes](guide/git/uncommitted-changes.md) | A live list of what differs from the last commit |
| [Staging hunks and lines](guide/git/staging.md) | Staging, unstaging and reverting |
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
| [Debugging](guide/debugging/README.md) | Starting a debugger |
| [Debug mode](guide/debugging/debug-mode.md) | Its keys, the bar and breakpoints |
| [The debug panel](guide/debugging/panel.md) | Variables, watches, the call stack, breakpoints and the console |
| [Playback](guide/debugging/playback.md) | Recording a program and moving through its execution |
| [Debug adapters](guide/debugging/adapters.md) | Installing and configuring them |
| [Practice](guide/practice.md) | Exercises for the keys |

### Markdown

| Page | What it covers |
| --- | --- |
| [Markdown](guide/markdown/README.md) | What Vortex does with Markdown files |
| [Render mode](guide/markdown/render-mode.md) | Reading a file as a formatted page |
| [Links](guide/markdown/links.md) | Following, completing and checking links |
| [Writing](guide/markdown/writing.md) | Lists, tables, tasks and formatting |

### Codex

| Page | What it covers |
| --- | --- |
| [Codex](guide/codex/README.md) | A map of the repository: what it is made of and how to move in it |
| [The Index](guide/codex/the-index.md) | Folders, files and symbols, and what each is |
| [The Bibliography](guide/codex/bibliography.md) | What uses what |
| [Searching](guide/codex/search.md) | From a name, a few words or an error message to the code |
| [The Atlas](guide/codex/atlas.md) | The repository as a picture |
| [The Archive](guide/codex/archive.md) | The history of the repository: its commits, and its files at each |
| [Folios](guide/codex/folios.md) | Pages of related code, side by side |
| [Folio documents](guide/codex/folio-documents.md) | Folios kept as Markdown files |
| [Running commands](guide/codex/running-commands.md) | Shell blocks and checklists in Folio documents |
| [Where the facts come from](guide/codex/facts.md) | Language servers, languages and limits |

## Reference

| Page | What it lists |
| --- | --- |
| [Configuration](reference/configuration.md) | Every setting |
| [Keymap](reference/keymap.md) | Every default key, by mode and menu |
| [Commands](reference/commands.md) | Every command |
| [Languages](reference/languages.md) | `languages.toml`, language servers, formatters, adding a language |
| [Language support](reference/language-support.md) | What Vortex can do with each language |
| [Queries](reference/queries/README.md) | The tree-sitter queries of a language |
| [Themes](reference/themes.md) | The built-in themes, the format, the scopes and the effects |
| [Files](reference/files.md) | Every file that Vortex reads or writes |
| [Command line](reference/command-line.md) | The arguments of `vx`, and the environment variables |

## Development

| Page | What it covers |
| --- | --- |
| [Contributing](development/contributing.md) | Setting up, the checks, what a pull request needs |
| [Design principles](development/design-principles.md) | What Vortex is, and what it is not |
| [Architecture](development/architecture.md) | How Vortex is built, and where a new piece goes |
| [Modules](development/modules.md) | Which files each feature lives in |
| [Testing](development/testing.md) | The kinds of tests, and how to write one |
| [Practice exercises](development/practice-exercises.md) | Writing an exercise for `:practice` |
| [Writing the documentation](development/documentation.md) | The rules these pages follow |
| [Releasing](development/releasing.md) | Versions and releases |

[Credits](credits.md) names the projects and people that Vortex builds on.
