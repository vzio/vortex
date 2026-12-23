# Vortex

Vortex ([vzio/vortex](https://github.com/vzio/vortex)) is a personal fork of
[Helix](https://github.com/helix-editor/helix): upstream Helix as of
[ba40e5474](https://github.com/helix-editor/helix/commit/ba40e547426b0f9896c8bdc699a4ab11f2b37dbc)
(25.07.1, see [History](#history)) plus the features below. It doesn't sync with upstream anymore.
Everything else works as described in the [Helix documentation](https://docs.helix-editor.com/),
under Vortex's own names: the binary is `vx`, the config is in `~/.config/vortex/` (a workspace's
in `.vortex/`), the log is `~/.cache/vortex/vortex.log` and the variables are `VORTEX_*`
(`VORTEX_RUNTIME`, ...). Vortex never reads upstream Helix's directories; when it has no config of its
own but upstream's exists, it says once at startup how to copy it. Vortex runs on Linux and macOS
only.

README.md is the owner's (agents don't edit it). Vortex issues and PRs stay in this repository:
never send them upstream.

Every feature, original or ported, ships with at least one `:practice` exercise (see
[Practice](#practice), and [CLAUDE.md](CLAUDE.md) for how to write one).

## Credits

The git diff viewer and the file explorer are ported from
[marcos-venicius/helix](https://github.com/marcos-venicius/helix) by Marcos Sousa:

- [PR #2](https://github.com/marcos-venicius/helix/pull/2): side by side git diff view, staged
  files in the changed files picker
- [PR #3](https://github.com/marcos-venicius/helix/pull/3): file explorer side panel (in this
  fork it has become an overlay built on Vortex's picker, see [File tree overlay](#file-tree-overlay))
- [PR #4](https://github.com/marcos-venicius/helix/pull/4): git commit log picker with per-commit
  diffs, `C-g` in the changed files picker
- Later fixes from his `marcos` branch: diff view soft wrap (`9ccc1e16a`, `f1d06509a`), explorer
  git status markers and sideways scrolling (`cde8ec5d1`, `673ba0d33`; the scrolling went with
  the side panel)

His commits are cherry-picked with their authorship kept. The design changes in this fork: the
explorer is on `space e` (at the workspace root) and `space E` (revealing the current file),
replacing upstream's file explorer picker on those keys, it is rooted at the workspace root rather
than the working directory, and it is a modal overlay built on Vortex's picker rather than a side
panel.

Inline git blame is ported from upstream Helix
[PR #13133](https://github.com/helix-editor/helix/pull/13133) by Nik Revenco (nik-rev), which
hadn't landed upstream when it was ported. It is adapted to current master and reworked so that
blame is computed entirely in the background (see [Inline git blame](#inline-git-blame)).

Moving lines up and down is a rewrite, not a port, but it started from two earlier attempts:
upstream Helix [PR #4545](https://github.com/helix-editor/helix/pull/4545) by sireliah (never merged) and the
bug-fixed version of it in omentic's [helix-ext](https://github.com/omentic/helix-ext) fork. See
[Move lines](#move-lines).

The syntax trees are built by [tree-house](https://github.com/helix-editor/tree-house) 0.4.0, by the
[Helix project](https://github.com/helix-editor/helix) (MPL-2.0). It is vendored as
`vortex-tree-house` so that its update after an edit could be made incremental
(`vortex-tree-house/src/incremental.rs`). The crate's authors are in its `Cargo.toml`.

## History

The history starts with one root commit, "Branched from upstream Helix ba40e5474 (25.7.1)":
upstream's tree at that commit, with the mechanical part of the rename already applied (the
`helix-<crate>/` directories and crate names became `vortex-<crate>`, Rust paths `helix_<crate>`
became `vortex_<crate>`). Upstream's history isn't included (it is in
[helix-editor/helix](https://github.com/helix-editor/helix), and CHANGELOG.md is upstream's up to
the fork point). Every later commit is this fork's own, rewritten with the same mechanical rename;
the history before the rewrite is kept under the tag `pre-vortex-master`. The rest of the rename
(the `vx` binary, directories, variables, prose) is the single commit
"feat!: rename Helix to Vortex (#24)", listed in [`.git-blame-ignore-revs`](.git-blame-ignore-revs) so that blame skips it: git with
`git config blame.ignoreRevsFile .git-blame-ignore-revs` (once per clone), GitHub's blame view,
and Vortex's own inline blame (which reads that file, or git's `blame.ignoreRevsFile`).

So a file this fork never changed has only the root commit in its history, once the ignored revs
are left out. To check a file:

```sh
# the commits that changed it, except those in .git-blame-ignore-revs:
# only the root commit means untouched upstream code
git log --format='%H %s' -- FILE | grep -vFf <(grep -oE '^[0-9a-f]{40}' .git-blame-ignore-revs)

# line by line (after the blame.ignoreRevsFile config above)
git blame FILE
```

## Toolchain

Vortex builds with Rust **1.100.1** (`rust-toolchain.toml`; `rust-version = "1.100"` in
`Cargo.toml`, the CI's `MSRV`), the stable release when it was bumped from 1.90, on edition 2021.
The Nix flake builds with the same toolchain, from rust-overlay, rather than nixpkgs' `rustc`,
which can be older than `rust-version`. Notable in the bump:

- rustup's rust-analyzer follows the toolchain, so the pinned one is the current one.
- The crates of [Mermaid diagrams](#mermaid-diagrams) need Rust 1.92 and edition 2024 (a crate's
  edition is its own: Vortex's crates stay on 2021, which nothing here needs to leave).
- New clippy lints were fixed rather than allowed, but one: `result_large_err` on a closure in
  `vortex-vcs/src/git/blame.rs`, whose large error is gix's own.
- `homepage` is gone from the manifests (cargo now warns that it repeats `repository`).

## Contents

- [The status line](#the-status-line)
- [The mode bar](#the-mode-bar)
- [Menus and key help](#menus-and-key-help)
- [The command palette](#the-command-palette)
- [Screens](#screens)
- [Side by side git diff](#side-by-side-git-diff)
- [Git commit log](#git-commit-log)
- [Line history](#line-history)
- [Uncommitted changes, live](#uncommitted-changes-live)
- [Stage, unstage and revert hunks](#stage-unstage-and-revert-hunks)
- [Files changed on disk](#files-changed-on-disk)
- [Conflict diagnostics](#conflict-diagnostics)
- [Staged files in the changed files picker](#staged-files-in-the-changed-files-picker)
- [File tree overlay](#file-tree-overlay)
- [Inline git blame](#inline-git-blame)
- [`x` on an empty line](#x-on-an-empty-line)
- [A line break is a space you can see](#a-line-break-is-a-space-you-can-see)
- [Saving touches only what you changed](#saving-touches-only-what-you-changed)
- [Whitespace you can see](#whitespace-you-can-see)
- [Move lines](#move-lines)
- [Soft wrap for Markdown](#soft-wrap-for-markdown)
- [Selective soft wrap](#selective-soft-wrap)
- [Markdown render mode](#markdown-render-mode)
- [Markdown links](#markdown-links)
- [Markdown writing helpers](#markdown-writing-helpers)
- [Saved macros](#saved-macros)
- [`gw` with case](#gw-with-case)
- [Yank `file:lines`](#yank-filelines)
- [Terminals](#terminals)
- [The debugger](#the-debugger)
- [Codex](#codex)
- [Hex view](#hex-view)
- [Dashboard](#dashboard)
- [Worktrees](#worktrees)
- [Watch mode](#watch-mode)
- [History and bookmarks](#history-and-bookmarks)
- [The built-in themes](#the-built-in-themes)
- [The vortex theme](#the-vortex-theme)
- [Theme effects](#theme-effects)
- [The phosphor theme](#the-phosphor-theme)
- [The mono theme](#the-mono-theme)
- [A theme per language](#a-theme-per-language)
- [Practice](#practice)
- [Tutor](#tutor)

## Code layout

A feature is a module of its own that registers itself: its hooks in the ordered list of
`vortex-term/src/features.rs` (on the events of `vortex-term/src/events.rs`), its screens as a
`ScreenType` and a `ScreenUi`, its modes as an `EditorMode` (`vortex-term/src/modes.rs`), its
commands in the table of `vortex-term/src/commands.rs`, each with the `Effect` it has
(`vortex-term/src/commands/effect.rs`). Its state is in `Editor::extensions` or
`Document::extensions` (`vortex-view/src/extensions.rs`), not in statics. `docs/architecture.md`
says how it all fits and how to add one. The table says where each feature's code is, the paragraphs
after it which core files it still changes:

| Feature | Modules |
| --- | --- |
| The shape of the core | `docs/architecture.md`, `vortex-term/tests/core_guard.rs` (state in statics, kinds of screens, long files), `vortex-term/tests/still.rs` (a still screen wakes nothing) |
| The status line rule | `vortex-term/tests/status_line_guard.rs` (the test that keeps key hints out of it) |
| The mode bar | `vortex-term/src/modes.rs` (the `EditorMode` trait and the list `MODES`: which mode is on, leaving it, `restore_editing`, the mode's screen), `vortex-term/tests/test/modes.rs`, `vortex-term/src/ui/modebar.rs` (segments, the layout and its truncation, badges, the mouse), `Layer`, `Keymaps::layer_get` and `layer_reverse_map` in `vortex-term/src/keymap.rs`, `layers()` in `vortex-term/src/keymap/default.rs`, `RawKeys` in `vortex-term/src/config.rs` (`[keys.watch]`, `[keys.debug]`), debug mode's bar in `vortex-term/src/debug/bar.rs` |
| Menus and key help | the `["group"]` form of `keymap!` in `vortex-term/src/keymap/macros.rs`, `KeyTrieNode::groups` and `grouped_infobox` in `vortex-term/src/keymap.rs`, `Info::grouped` in `vortex-view/src/info.rs`, `vortex-term/src/ui/keyhelp.rs` (the `?` overlay), `with_help`, `key_help`, `without_header` and `with_info` in `vortex-term/src/ui/picker/options.rs`, `vortex-term/tests/test/menus.rs` |
| The command palette's recent commands | `recent_commands`, `remember_command`, `palette_key` and `command_palette` in `vortex-term/src/commands/palette.rs` (the recent commands are kept in `Editor::extensions`), `with_tie_rank` and `with_after_close` in `vortex-term/src/ui/picker/options.rs`, `vortex-term/tests/test/palette.rs` |
| Screens | `vortex-view/src/screen.rs` (`Screen`, `ScreenKind`, the trait `ScreenType` that each kind implements, the `Screens` store, `Placement`, opening, showing, hiding and closing a screen's window), `vortex-view/src/tree.rs` (`Content::Screen`, `ScreenView`, covers: `cover`, parking and unparking, `text_focus`, `windows`), `vortex-term/src/screens.rs` (the trait `ScreenUi`, what each kind draws and takes, the list `SCREENS`, the `allows` gate of commands, `close`, `leave` and `reopen`), the `ScreenType` and `ScreenUi` of each screen in its own module (`vortex-term/src/terminal/screen.rs`, `vortex-term/src/ui/diff_view/screen.rs`, `vortex-term/src/markdown_view/screen.rs`, `vortex-term/src/debug/screen.rs`, `vortex-term/src/codex/kind.rs`, `vortex-term/src/codex/folio/screen.rs`, `vortex-term/src/commands/hex.rs`, with `vortex-view/src/terminal.rs`, `vortex-view/src/debug/mod.rs` and `vortex-view/src/hex/view.rs`), `vortex-term/tests/test/counter_screen.rs` (a screen that exists only in the tests), `vortex-term/src/history.rs` (`step`: `ga`, the toggle, and screens), `[editor.debugger.panel]` in `vortex-view/src/debug/config.rs` |
| Diff view | `vortex-term/src/ui/diff_view.rs` (the screen, the side by side and stacked layouts, `t`), `vortex-term/src/ui/diff_view/` (`rows.rs` the rows and the words that changed, `render.rs` the drawing, `scroll.rs` scrolling and `go_to_lines`, `input.rs` the keys, `screen.rs` its `ScreenType` and `ScreenUi`), `vortex-term/src/commands/diff_view.rs`, `[editor.diff]` in `vortex-view/src/editor/config/vcs.rs` |
| Hunk actions, `n`/`N` across files | `vortex-term/src/commands/hunks.rs` (stage, unstage, revert), `vortex-vcs/src/staging.rs` (the texts of the index and of the working tree after an action), `vortex-vcs/src/git/stage.rs` (reading and writing one entry of the index), the `Actions` and `FileNav` of the diff view, `base` of `:practice` exercises, `vortex-term/tests/test/hunks.rs` |
| Commit log | `vortex-term/src/commands/git_log.rs` (also the background reading of a commit's changes), `vortex-vcs/src/commit.rs`, `vortex-vcs/src/git/log.rs`, `range_changes` and `for_each_range_file` in `vortex-vcs/src/git.rs` (the files of a commit or range, read with one repository open) |
| Line history, file history | `vortex-vcs/src/line_history.rs` (mapping lines through a diff, the merge rule), `vortex-vcs/src/git/line_history.rs` (the walk through the repository), `vortex-vcs/src/git/file_history.rs` (the file history's walk and its merge rule), `vortex-term/src/commands/line_history.rs` (from the buffer to HEAD, the two modes and what they share, the search on its thread and its status line, the rows and their preview, `Enter`), `vortex-term/src/commands/git_log.rs` (`%`: switching and where the cursor goes), `:file-history` in `vortex-term/src/commands/typed/views.rs`, `go_to_lines` of `vortex-term/src/ui/diff_view/scroll.rs` (the first hunk without lines), `vortex-term/tests/test/file_history.rs`, `vortex-vcs/src/git/line_history_test.rs`, `vortex-term/tests/test/line_history.rs`, `vortex-term/tests/test/repo_gen.rs` (big repositories for performance tests) |
| A file as it was | `vortex-term/src/past.rs` (which version each place means, reading it, the buffer, putting the lists or the diff aside and back, the messages, `q` before the command, what each frame sets right; its state in `Editor::extensions`), `vortex-vcs/src/git.rs` `version_at` and `Version` in `vortex-vcs/src/lib.rs` (a file at a commit or its parent, with its size and short hash), `vortex-view/src/document/past.rs` (`Past`), `vortex-view/src/document.rs` (`past_version`, the name), `vortex-view/src/document/edit.rs` (edits refused in `apply_impl`), `vortex-view/src/gutter.rs` (the marks), `vortex-term/src/features.rs` (`past::before_command` and `past::before_frame`), `vortex-term/src/commands/mode.rs` (insert mode refused in `enter_insert_mode`, the one way into it), `vortex-term/src/ui/editor/keys.rs` (`.` replays nothing after a refusal), `vortex-term/src/commands/typed/buffers.rs` (`:bc`, and the other closing of a past version), `vortex-term/src/yank_place.rs` (`@ hash`), `vortex-term/src/ui/picker/options.rs` (`with_normal_key_handler`), the `<`/`>` keys in `commands/changes.rs`, `commands/git_log.rs`, `commands/uncommitted.rs`, `commands/diff_view.rs` and `ui/diff_view/input.rs`, `vortex-term/tests/test/past_versions.rs`, `vortex-term/tests/insert_mode_guard.rs` (insert mode is entered in one place) |
| Uncommitted changes, live views | `vortex-term/src/commands/uncommitted.rs` (the list of uncommitted hunks, their marks, unsaved edits), `vortex-term/src/commands/changes.rs` (the lists of changes of the uncommitted changes and of commits: hunk rows, file dividers, `+`/`-` marks, lockfiles), `with_groups` and `with_section_keys` in `vortex-term/src/ui/picker/options.rs` (dividers that head groups, `w`/`b` between them), `with_drawn_preview` in `vortex-term/src/ui/picker/options.rs` (a preview drawn by its owner), `vortex-term/src/live.rs` (the shared watch, background refreshes), `vortex-view/src/watcher.rs` (the reusable watcher), `RepoState` and `log_entries` in `vortex-vcs/src/lib.rs`, `[editor.changes]` in `vortex-view/src/editor/config/vcs.rs`, `vortex-term/tests/test/uncommitted.rs`, `vortex-term/tests/test/change_lists.rs` |
| Files changed on disk | `vortex-term/src/handlers/disk.rs`, `vortex-term/src/handlers/diff_base.rs` (the git gutter's base read again when `HEAD` moves), the disk state of `Document` in `vortex-view/src/document/disk.rs` and `vortex-view/src/document/io.rs`, `vortex-term/tests/test/stale_buffers.rs` |
| Conflict diagnostics | `vortex-vcs/src/conflict.rs` (finding the blocks), `conflicted_files` in `vortex-vcs/src/git.rs` (the unmerged files), `vortex-term/src/handlers/conflicts.rs` (when to look, the documents' state), `vortex-term/tests/test/conflicts.rs` |
| Staged files, commit diffs | `vortex-vcs/src/git.rs`, `vortex-vcs/src/lib.rs`, `vortex-vcs/src/status.rs` |
| File tree | `vortex-term/src/ui/explorer.rs`, `vortex-term/src/ui/explorer/`, `vortex-term/benches/explorer.rs` |
| Inline blame | `vortex-vcs/src/git/blame.rs`, `vortex-vcs/src/git/blame/ignore_revs.rs`, `vortex-vcs/src/blame_stub.rs`, `vortex-vcs/benches/blame.rs`, `vortex-stdx/src/time.rs`, `vortex-view/src/blame.rs`, `vortex-term/src/handlers/blame.rs`, `vortex-term/src/commands/blame.rs`, `vortex-term/src/ui/text_decorations/blame.rs` |
| `x` on an empty line | `vortex-term/src/handlers/line_select.rs` |
| A line break is a space you can see | `after_line_break` and `append_mode` in `vortex-term/src/commands/mode.rs`, `paste_impl` in `vortex-term/src/commands/yank_paste.rs`, `replace` in `vortex-term/src/commands/change.rs`, `surround_add_bounds` in `vortex-term/src/commands/textobjects.rs`, `line_end_spaces` in `vortex-view/src/document.rs` and `remove_bare_line_end_spaces` in `vortex-view/src/document/edit.rs`, `enter_normal_mode` in `vortex-view/src/editor/windows.rs`, `vortex-term/tests/test/paste_line_end.rs`, `vortex-term/tests/test/line_break_guard.rs` |
| Saving touches only what you changed | `vortex-term/src/whitespace_fixes.rs`, its `BeforeSave` line in `vortex-term/src/features.rs`, the write paths in `vortex-term/src/commands/typed/write.rs`, `DiffHandle::changed_lines` and `diff_base` in `vortex-vcs/src/diff.rs`, `whitespace-fixes` in `vortex-view/src/editor/config/whitespace.rs`, `vortex-term/tests/test/whitespace_fixes.rs` |
| Whitespace you can see | `Grapheme::Newline` and `CarriageReturn` in `vortex-core/src/graphemes.rs`, `TextFormat::line_breaks` and `LineBreakWidths` in `vortex-core/src/doc_formatter.rs`, `line_break_widths` and `draws_whitespace` in `vortex-view/src/document/format.rs`, `WhitespaceCharacters` in `vortex-view/src/editor/config/whitespace.rs`, `TextRenderer` in `vortex-term/src/ui/document.rs`, `vortex-term/tests/test/whitespace_render.rs` |
| Move lines | `vortex-term/src/commands/move_lines.rs` |
| `gw` with case | `label_index` and `label_target` in `vortex-term/src/commands/labels.rs` (`jump_to_label`), `vortex-term/tests/test/goto_word.rs` |
| Yank `file:lines` | `vortex-term/src/yank_place.rs` (the places and the clipboard); the commands in `vortex-term/src/commands/yank_paste.rs`, `Space :` in `keymap/default.rs`; `C-y` in the lists of changes (`commands/changes.rs`), the line history (`commands/git_log.rs`, `LineRow::places` in `commands/line_history.rs`), the bookmark and history pickers (`vortex-term/src/history.rs`) and the file tree (`ui/explorer.rs`); tests in `vortex-term/tests/test/yank_place.rs` |
| Soft wrap for Markdown | the markdown entry of `languages.toml`, `vortex-term/tests/test/soft_wrap.rs` |
| Selective soft wrap | `vortex-core/src/selective_wrap.rs` (the unwrapped lines, found in the syntax tree; `LineOffsets`), `TextFormat::{wraps, col_offset, is_selective}` and the formatter's `wraps` in `vortex-core/src/doc_formatter.rs` (tests in `doc_formatter/test.rs`), `char_idx_at_screen_offset` in `vortex-core/src/position.rs`, `vortex-term/src/ui/text_decorations/rulers.rs` (rulers per line), `vortex-term/src/ui/document/drawing_cost.rs` (the measurement), `vortex-term/tests/test/selective_wrap.rs` |
| Markdown render mode | `vortex-term/src/markdown_view.rs` (the view: when it is up, the reading line, going back to the source), `vortex-term/src/markdown_view/` (`keys.rs` the keys, the mouse, the commands it takes over, the outline; `links.rs` stepping through links and following them; `search.rs` the search; `render.rs` the drawing and the code blocks scrolled sideways; `screen.rs` its `ScreenType` and `ScreenUi`; `parse.rs` Markdown to styled blocks, `page.rs` the layout of the page and its headings, links and code blocks, `wrap.rs` wrapping styled text, `table.rs` the tables' columns and cells, `tests.rs` and `snapshots/` the rendering tests, with `snapshots/mermaid-*.txt` for the diagrams), `vortex-term/tests/test/markdown_view.rs`, `vortex-term/src/diagram.rs` (diagrams as text: Mermaid by the `mermaid-text` crate, the glyph mapping, the `[editor.markdown-diagrams]` commands, the cache of drawings; `markdown_diagrams` in `vortex-view/src/editor/config.rs`, `fn diagram` in `markdown_view/parse.rs`) |
| Markdown links | `vortex-term/src/markdown_links.rs` and `vortex-term/src/markdown_links/` (`parse.rs` the links and headings of a text, `resolve.rs` the resolver and the names of the work tree, `goto.rs` `gd` and `Enter` on a link, `complete.rs` the completion of notes, paths and headings, `check.rs` the broken links as diagnostics, `scan.rs` the backlinks picker and the scan of broken links), `vortex-term/tests/test/markdown_links.rs` |
| Markdown writing helpers | `vortex-term/src/markdown_writing.rs` and `vortex-term/src/markdown_writing/` (`lists.rs` list continuation and renumbering, `actions.rs` the Markdown actions, `format.rs` format on save and its fallback, `tables.rs` the table alignment), `vortex-term/src/builtin_actions.rs` (the built-in actions of `space a`), `vortex-term/tests/test/markdown_writing.rs` |
| Terminals | `vortex-terminal/` (the shell, pty and emulator, OSC 133 and 7, the command line report, bash/zsh integration, the snapshot of the lines), `vortex-view/src/terminal.rs` (the terminals' state, `[editor.terminal]`, its `ScreenType`), `vortex-view/src/screen.rs` (the screens, the window for documents, showing and hiding them: see Screens), the tree's shares, places and covers in `vortex-view/src/tree.rs`, `vortex-term/src/screens.rs` (the `ScreenUi` trait), `vortex-term/src/terminal/` (`window.rs` starting, showing and closing terminals, `:sh`, the rerun, the `vx` requests; `modes.rs` the two modes, the mod, normal mode over the terminal's lines, the prompt commands; `edit.rs` the command line in a buffer; `render.rs` drawing; `mouse.rs` the mouse; `input.rs` the encoding of keys, mouse and paste; `shim.rs` the `vx` shim; `phosphor.rs` the filter; `screen.rs` its `ScreenUi`), `vortex-term/tests/test/terminal.rs` |
| The debugger | `vortex-term/src/debug/` (`session.rs` the sessions, the adapter's events and reverse requests, `load.rs` what the panel loads at a stop, `breakpoints.rs` breakpoints per session (yours and the engine's hidden ones in one request), `engine.rs` and `engine/` the per-line breakpoint engine (`files.rs` which files and lines it covers, `send.rs` sending the hidden breakpoints, `install.rs` installing and lifting them, `fast.rs` full-speed runs, `hits.rs` the hit decision), `panel.rs` the keys and the mouse, `render.rs` the drawing, `screen.rs` the panel's `ScreenUi`; spectator mode: `playback.rs` automatic stepping, fast forward and run to cursor, `threads.rs` spectating, freezing and running threads alone, `record.rs` what each stop records, `rewind.rs` scrubbing, `cpu.rs` a thread's CPU time from the OS; `memory.rs` a debugged program's memory in the hex view: opening, reading, refreshing, writing, recording for rewind), `vortex-view/src/debug/` (`mod.rs` the panel's state and rows, its `ScreenType`; `spectator.rs`, `history.rs`, `timing.rs`, `config.rs` spectator mode's state, `[editor.debugger]`; `engine.rs` the engine's state and decisions, `lineline.rs` the record of every hit), `vortex-dap/src/hits.rs` (the engine's fast path: hits of unwatched threads continued by the client), `vortex-term/src/ui/text_decorations/step_times.rs` (the time per line), `vortex-dap/src/requester.rs` (requests that borrow nothing, for background tasks), child sessions in `vortex-dap/src/registry.rs`, `vortex-term/src/commands/dap.rs` (the debug commands, the templates); debug mode: `vortex-term/src/debug/mode.rs` (entering and leaving, view mode and following, the camera, the lineline's seeks, the held keys and the notes), `vortex-term/src/debug/bar.rs` (the three rows: the transport, the lineline's layout and cells, the keys; clicks), `vortex-term/src/debug/launch.rs` (the template of `vx --debug`, the template picker), `vortex-term/tests/test/debug/` (a scripted fake adapter and the tests) |
| Codex | `vortex-codex-layout/` (no dependencies, pure functions of the graph: `graph.rs` the graph and its text format, `layout.rs` the spiral, `cards.rs` the forms and the cards' contents, `render.rs` the tree lines and the painter (no edges), `zoom.rs` the camera and weights, `cards.rs` also the forms held during an animation (`Held`, `Hold`, `place_holding`), `render.rs` also `render_held` and `weights`, `navigate.rs` the cursor's moves, `index.rs` and `index/` the Index (`items.rs` the items of a level, `plan.rs` the columns' plan, `draw.rs` the drawing): the three columns, tiers, numbers, overflow; `folio.rs` and `folio/` the Folio's model (`relations.rs` the relations among its items, `arrange.rs` the layout, `router.rs` the routing, `draw.rs` the drawing, `view.rs` what part of the page to show); `sections.rs` what is below a node, in sections (the Bibliography: children, symbols, imports, callers, implementations, references, changes with, used...), their labels and their order; `cycles.rs` import cycles (strongly connected components); `minimap.rs` the minimap, structure and relations (`camera`, `minimap_at`); `glide.rs` the path of cameras between two (ease-out cubic, zoom in log scale, an even pan speed on screen, an out-and-in arc for jumps beyond the view, exact ends); `tests/snapshots.rs` with `tests/fixtures/vortex.graph` and `tests/snapshots/`; `examples/render.rs`, `examples/index.rs`, `examples/frame.rs`), `vortex-codex/` (`model.rs` and `model/` the data model (`build.rs` building it, `access.rs` what it answers, `apply.rs` applying updates, `graph.rs` the graph for the map): relations, history, coupling, used parts, packages, `coupling.rs` the change-coupling rules, `scan.rs` the repository walk (nested repositories are found, not entered), `syntax.rs` imports and call sites from tree-sitter, `lsp.rs` the requests (incoming calls, implementation, type definition, streamed references, hover, used parts), `documents.rs` temporary documents; `tests/measure.rs` the measurement harness, ignored), `vortex-term/src/codex/` (`animate.rs` the animations: durations, 60 frames a second, `Motion` (retargeting), `Fade` (the minimap's cross-fade), `Wake` (one redraw asked for at a time, none at rest) and the test clock `set_clock`; `mod.rs` the ways in, `screen.rs` the screen, its keys and `help()` (and the Atlas's frames), `kind.rs` its `ScreenType` and `ScreenUi`, `screen/index.rs` the Index on the screen (its place, keys, numbers, settling, the minimap, its frames and its cross-fade), `session.rs` the session cache, the background layout and scans (import sites too), the history walk, the plan, starting the servers and the "no server" notes (`start_servers`, `no_server`), `gather.rs` the task that asks the language servers (callers and the symbol relations on demand, streamed references), `folio.rs` and `folio/` the Folio's screen (`stories.rs` the stories and what arrives, `wants.rs` what it asks of the servers, `draw.rs` the drawing, `keys.rs` the keys, `send.rs` sending and showing, `document.rs` the window bound to a block, `screen.rs` its `ScreenType` and `ScreenUi`), its state in the session, the `codex_package` completer in `vortex-term/src/ui/mod.rs`), `vortex-vcs/src/git/history.rs` (`for_each_commit_files`, `head_id`: the walk of the newest commits) and the `DiffProviderRegistry` methods that reach it, partial results in `vortex-lsp` (`Client::partial_results`, `Partial`, and `$/progress` with a registered token routed to its request in `transport.rs`), `vortex-term/tests/test/codex.rs`, `vortex-term/tests/test/codex_facts.rs`, `vortex-term/tests/test/codex_servers.rs` (starting the servers, the notes), `vortex-term/tests/test/codex_streaming.rs` (answers and files arriving after the layout), `vortex-term/tests/test/codex_folio.rs` (the Folio: sending, stories with the fake server, relations, drawing, keys), `vortex-term/tests/test/codex_submodules.rs` (a generated repository of 16,000 folders: responsiveness and submodules), `vortex-term/tests/test/codex_animations.rs` (the animations with the test clock), `vortex-term/tests/test/codex_animation_settings.rs` (`"auto"`, `:set`), `vortex-view/src/animations.rs` (`fit`: the rule "not under SSH, not on the Linux console", shared by the dashboard and the Codex animations). Core files it changes: `vortex-term/src/commands/views.rs` (`codex_view`, `codex_folder`), `vortex-term/src/commands/typed/views.rs` (`:codex`, `:codex-browse`), `vortex-view/src/editor/config/startup.rs` (`CodexConfig`, `[editor.codex] history-commits` and `start-servers`, `CodexAnimations` and `[editor.codex.animations]`; `DashboardStartup` uses `animations::fit`), `vortex-term/src/commands/typed/config.rs` (`:set` also takes a word that isn't JSON as text, so `:set codex.animations.atlas auto` works), `vortex-term/src/keymap/default.rs` (`V`, `Space V`), `vortex-term/src/screens.rs` (the Codex screen is a line of `SCREENS`), `vortex-term/src/history.rs` (`ga` inside Codex), `vortex-lsp/src/client.rs` and `transport.rs` (`Client::requests_sent`, partial results), `vortex-vcs/src/lib.rs` (the history walk), `vortex-core/src/syntax/config.rs` (the five picker keys are gone), `vortex-term/src/ui/editor/mouse.rs` (the wheel no longer asks a screen window for a cursor), `vortex-term/src/args.rs` (`--codex`, started by `codex::started` in `vortex-term/src/features.rs`), `vortex-term/src/dashboard.rs` and `dashboard/render/actions.rs` (`c`), `vortex-view/src/theme.rs` (the tints, the cursor and the relations: `CODEX_TINTS`, `codex_cursor`, `codex_relation`), `theme.toml` and `phosphor_theme.toml`, `vortex-view/src/contrast_tests.rs`, `runtime/queries/*/tags.scm` (`@public`, `@import`, `@reference.call`) |
| Folio documents | `vortex-term/src/folios.rs` and `folios/` (`doc.rs` the Markdown additions: pin, snippets, references, captured text, diagram blocks; `pin.rs` snippets at the pin and their lines mapped to today, captures; `diagram.rs` a block's Folio compared with today, and the window's changes merged back; `commands.rs` the commands and the pin on `:w`; `show.rs` what render mode draws, `Enter` and `T`, the open picker; `export.rs` the export and its Mermaid; `scan.rs` the documents read for the Index), `vortex-codex-layout/src/block.rs` (the diagram block's grammar: parse and write), `vortex-vcs/src/git/trail.rs` (`file_trail`: a file's versions from the pin to HEAD), `vortex-term/tests/test/folio_documents.rs`, `codex_folios_index.rs`. Core files it changes: `vortex-codex-layout/src/sections.rs`, `index.rs` and `index/plan.rs` (entries that aren't nodes: `Text`, `SectionKind::Folios`/`Outline`, `in 2 folios`), `vortex-term/src/codex/screen/index.rs` (the Folios rows, their cursor, outline and diagram), `vortex-term/src/codex/session.rs` (`folio_docs`), `vortex-term/src/handlers/disk.rs` (read again when the disk is looked at), `vortex-term/src/codex/folio/document.rs` (the window bound to a block: `bind`, `unbind`, `flush`), `vortex-codex-layout/src/folio.rs` (provenance: `Origin`, labels, notes, hidden, rounded lines), `vortex-term/src/markdown_view/parse.rs`, `page.rs` and `links.rs` (the `Additions` hook, `Target::Place`) and `keys.rs` (`T`), `vortex-term/src/commands/typed/folio.rs` (the commands), `BeforeSave` in `vortex-term/src/features.rs` (the pin on `:w` and `:wa`), `vortex-term/src/commands/views.rs` and `keymap/default.rs` (`space o`), `vortex-vcs/src/line_history.rs` (`map_forward`), `vortex-vcs/src/lib.rs` (`Trail`), `vortex-view/src/theme.rs` (`codex_mark`: `ui.codex.mine`, `.new`, `.changed`, `.gone`) |
| Folio runs | `vortex-term/src/folios/runs.rs` (asking for a run, the question, starting it in its terminal, its end, stopping, going back, the hooks: staleness, marks, always-wrapped lines) and `folios/runs/` (`blocks.rs` the runnable blocks and checklist items, read with the render mode's parser; `chars.rs` the characters that ask and their marks; `store.rs` the results in memory, staleness, the summary; `check.rs` the checkbox rule and its edit; `draw.rs` the labels in the editing view and what render mode draws), `vortex-terminal/src/shell.rs` (`ShellOptions::banner`, `Shell::show`, `Shell::signal_group`, `Exit`: the exit status or signal from the process), `vortex-term/tests/test/folio_runs.rs`. Core files it changes: `vortex-view/src/terminal.rs` (`Terminal::run`, `RunTerminal`), `vortex-term/src/terminal/modes.rs` (keys in an ended run's terminal), `vortex-view/src/document.rs` and `document/decorations.rs` (`CharMarks`) and `view.rs` (the marks drawn), `vortex-core/src/selective_wrap.rs` (`UnwrappedLines::without`, `all_but`), `vortex-term/src/markdown_view/keys.rs`, `parse.rs` and `page.rs` (`r`, `Block::Run`, the summary, wrapped run blocks), `vortex-term/src/folios/show.rs` and `scan.rs` (the page's runs, the Index's counts and outline), `LineEnds`, `DocumentDidSave` and `PreviewDidOpen` in `vortex-term/src/features.rs` (the labels' decoration, a save makes results stale), `vortex-term/src/commands/views.rs`, `commands/typed/folio.rs` and `keymap/default.rs` (`space x`, `:folio-run`, `:folio-run-stop`) |
| Hex view | `vortex-view/src/hex/view.rs` (the screen's state, its `ScreenType` and how the editor opens it), `vortex-view/src/hex/mod.rs` (the bytes: windowed reads, the overwritten bytes, undo, cursors, search, the row layout), `vortex-view/src/hex/memory.rs` (a debugged program's memory as the bytes: the page cache, what each byte is as drawn), `vortex-term/src/ui/hex_view.rs` (drawing, the statusline texts), `vortex-term/src/commands/hex.rs` (keys, mouse, prompts, its `ScreenUi`), `:hex` in `vortex-term/src/commands/typed/buffers.rs`, `vortex-term/tests/test/hex_view.rs` |
| Dashboard | `vortex-term/src/dashboard.rs` (the overlay: when it is up, its keys), `vortex-term/src/dashboard/` (`stats.rs` the background reading, `languages.rs` the line counts, `render.rs` and `render/` the layout and the panels (`rows.rs` the project panel's rows, `layout.rs` the layouts and margins, `actions.rs` the actions, `draw.rs` the drawing), `timeline.rs` when things move, `title.rs` the title, `vortex.rs` the vortex, `charset.rs` blocks or ASCII, `wrap.rs` long values on two rows, `snapshots/` the drawings the tests compare with), `vortex-vcs/src/git/summary.rs` (the git summary), `vortex-term/tests/test/dashboard.rs` |
| Worktrees | `vortex-term/src/commands/worktrees.rs` (the `:worktrees` picker: its rows, columns, background jobs and `Enter`), `vortex-vcs/src/git/summary.rs` (the worktrees, missing ones flagged; `Repo::status`, the last modified time; `Repo::dated_worktrees`; `Worktree::details`), `vortex-stdx/src/time.rs` (`format_ago`), the dashboard's worktree rows and `t` in `vortex-term/src/dashboard/`, `vortex-term/tests/test/worktrees.rs` |
| Watch mode | `vortex-view/src/watch.rs` (the session: the baseline, the files and hunks numbered in the order they changed, following, `n`/`N`, the new count), `vortex-term/src/watch.rs` (`:watch` and the other commands, the keys of the mode, reading the changed files on the watcher's thread, following, the flash, which commands are held, the mode bar's rows, the statusline element and its blinking, catching up, review (`watch_accept`, `watch_reject`, `watch_yank`), the `:watch-changes` picker), `RepoWatch::start_tapped` in `vortex-term/src/live.rs`, `vortex-term/src/handlers/diff_base.rs` (the git gutter's base read again), the session's gutter markers and review marks (`reviews`) in `vortex-view/src/gutter.rs`, `vortex-term/tests/test/watch.rs` |
| History and bookmarks | `vortex-view/src/history.rs` (what records a jump, `Editor::record_jump`, the places of a view, the toggle), `vortex-view/src/bookmarks.rs` (the bookmarks of a buffer, mapped through its changes; the closed files' bookmarks; the ring), `vortex-term/src/history.rs` (`ga`, the toggle, the history picker, showing a screen again, the bookmark commands and picker), the `bookmarks` gutter in `vortex-view/src/gutter.rs`, `vortex-term/tests/test/history.rs` |
| The vortex theme | `theme.toml` (the theme), `helix_theme.toml` (upstream's default theme), the built-in themes in `vortex-view/src/theme.rs` |
| Theme effects | `vortex-view/src/effects.rs` (the `[effects]` table: parsing, validation, inheritance), `vortex-term/src/ui/glitch.rs` (the glitch and its wake-ups), `vortex-term/src/dashboard/charset.rs` (blocks or the measured ASCII ramp), `vortex-term/src/terminal/phosphor.rs` (the phosphor filter), the glitch over error diagnostics in `vortex-term/src/ui/text_decorations/diagnostics.rs` (where the ghost text of errors is) and the `diagnostic_glitch` and `diagnostic_cells` of `EditorView` in `vortex-term/src/ui/editor.rs` |
| The phosphor theme | `phosphor_theme.toml` (the theme and its effects), built in by `vortex-view/src/theme.rs` (with its old name `matrix`, `MATRIX_ALIAS`), `vortex-view/src/contrast_tests.rs` (the contrast test) |
| The mono theme | `mono_theme.toml` (the theme), built in by `vortex-view/src/theme.rs` (`MONO_THEME_DATA`, merged over the vortex theme's), `vortex-view/src/mono_tests.rs` (no purple, every syntax scope set, the weights, the reds by meaning, the modes), the mono rows of `vortex-view/src/contrast_tests.rs`; the scopes it added: `ui.picker.match` (`Theme::picker_match`, read in `vortex-term/src/ui/picker/render.rs` and `ui/explorer/row.rs`), `ui.dashboard.language.N` (`vortex-term/src/dashboard/render.rs`), `diff.plus.line` (the hunk previews, `vortex-term/src/commands/changes.rs`) |
| A theme per language | `vortex-view/src/language_theme.rs` (which theme to show, the themes loaded, the toggle); `theme` on `LanguageConfiguration` in `vortex-core/src/syntax/config.rs`; `theme_swapped` in `vortex-view/src/editor.rs`; the call before each frame in `Application::render` (`vortex-term/src/application.rs`); `:theme` and `:language-themes` in `commands/typed/config.rs`; tests in `vortex-term/tests/test/language_theme.rs` |
| Saved macros, the literal register, playback | `vortex-view/src/key_macro.rs` (the recording with its literal steps, the macro text and its parsing, `Playback`, `UndoBase`), `vortex-term/src/macros/` (`mod.rs`; `saved.rs` the TOML files, `:save-macro` and `:delete-macro`, trust, `.git/info/exclude`; `actions.rs` the provider of `space a`; `literal.rs` the literal paste; `play.rs` stepping, the timer, `Esc`, the mode bar's row, `frames` for tests), `History::squash` in `vortex-core/src/history.rs`, `vortex-term/tests/test/macros.rs`, `runtime/practice/macros/05-the-fixed-word.toml` |
| Syntax trees, incremental update | `vortex-tree-house/` (tree-house 0.4.0, vendored: `src/lib.rs` the layers and their injections, `src/parse.rs` the parse and its update after an edit, `src/incremental.rs` what an edit changes in a layer, so that the update looks at that and not at the whole file and a key in a big file costs the same as in a small one), used by `vortex-core/src/syntax.rs` and `vortex-loader` |
| Practice | `vortex-term/src/practice.rs`, `vortex-term/src/practice/`, `runtime/practice/`, `vortex-term/tests/test/practice.rs`, `vortex-term/tests/test/practice_daily.rs` |

Hooks into core files: commands and keys in the table of `vortex-term/src/commands.rs` (a command's
function is in its family's file under `vortex-term/src/commands/`), in the table of
`vortex-term/src/commands/typed.rs` (the functions are under `commands/typed/`) and in
`vortex-term/src/keymap/default.rs`; `C-g`, the hooks the file tree needs (an external filter,
replacing the items, the query), the ones of the commit log (dividers, marked rows), the ones of the
lists of changes (dividers that head groups and filter with them, `w`/`b` between groups), the
opt-in modal mode both use (`Picker::with_modes`: normal mode where the letters are keys, filter
mode where they are typed) and the cursor accessors in `vortex-term/src/ui/picker.rs` and
`vortex-term/src/ui/picker/` (`options.rs`, `rows.rs`); `[editor.explorer]` in
`vortex-view/src/editor/config/startup.rs` and `[editor.inline-blame]` in
`vortex-view/src/editor/config/vcs.rs`. Inline blame keeps its state in the document's extensions
(`DocumentBlame`, `vortex-view/src/blame.rs`), draws through the `LineEnds` line of `features.rs`
and `is_last_visual_line` in `vortex-term/src/ui/document.rs`, and refreshes on save and on focus
(lines of `features.rs`) and in `:reload`/`:reload-all` (`commands/typed/buffers.rs`). The move mode
label (`MOV`) is a generic `mode="..."` option of sticky nodes in the `keymap!` macro (`mode_label`
on `KeyTrieNode`, `vortex-term/src/keymap.rs` and `keymap/macros.rs`), which `render_view`
(`vortex-term/src/ui/editor/render.rs`) passes to the statusline's mode element
(`RenderContext::mode_label` in `vortex-term/src/ui/statusline.rs`). Saved macros change core files:
`record_macro`, `replay_macro` and `insert_register` in `vortex-term/src/commands/registers.rs`, the
paste commands (`paste_after`, `paste_before`, `replace_with_yanked`) in
`vortex-term/src/commands/yank_paste.rs`, `:save-macro`, `:delete-macro` and `:macro-watch` in
`vortex-term/src/commands/typed/macros.rs`, recording in `vortex-term/src/compositor.rs`, the start
of each command in `vortex-term/src/ui/editor.rs`, the timer branch of the event loop and the
interception of keys while a macro plays in `vortex-term/src/application.rs`, the `PlaybackEnded`
event (`vortex-term/src/events.rs`, sent by `vortex-term/src/macros/play.rs`), `Macros` in
`vortex-view/src/key_macro.rs`, `macro-speed` in `vortex-view/src/editor/config.rs`, `macros` and
`squash_undo` in `vortex-view/src/editor.rs`, `undo_base` and `squash_history` in
`vortex-view/src/document/edit.rs`, a view's revision in `vortex-view/src/view.rs`,
`History::squash` in `vortex-core/src/history.rs`, the macro's row in
`vortex-term/src/ui/modebar.rs`, `Provider` taking `&mut Editor` in
`vortex-term/src/builtin_actions.rs`, and `playback_ended` in `vortex-term/src/practice/session.rs`.
`:practice` plugs in through `vortex-term/src/features.rs`: it counts keys on `BeforeInput` and
`AfterInput`, draws its panel on `AfterWindows` and follows the end of a macro on `PlaybackEnded`.
It keeps its session in `Editor::extensions`, has one entry in the table of `commands/typed.rs`, and
opens its buffers with `Editor::new_file_from_document` (`vortex-view/src/editor/files.rs`), made
public.

Screens change core files directly: `Editor::documents` holds text documents only and
`Editor::screens` the screens, `Content::Screen` and `ScreenView` are leaves of the tree beside
the text windows, `Node::under` parks the window a screen covers, and `Tree::get`, `views` and
`try_get` give text windows only while `text_focus` is the window text commands act on
(`vortex-view/src/tree.rs`, `screen.rs`; in `vortex-view/src/editor/windows.rs`: `switch`, `focus`,
`close`, `close_window`; `close_document` in `editor/files.rs`; `_refresh` in `editor.rs`;
`[editor.diff]` in `editor/config/vcs.rs`); `current!`, `doc!` and `view!` go through
`text_focus` (`vortex-view/src/macros.rs`); a screen's lines for a terminal's normal mode
(`screen_lines`) in `vortex-view/src/document.rs` and the refused transactions in
`vortex-view/src/document/edit.rs`; places that hold a closed screen in
`vortex-view/src/history.rs`; the panel as a screen in `vortex-view/src/debug/mod.rs` and
`terminal.rs`, `[editor.debugger.panel]` in `vortex-view/src/debug/config.rs`;
`in_source_view` in `vortex-view/src/handlers/dap.rs`. In `vortex-term`: the windows' drawing,
keys, paste and mouse going through `screens.rs`, from `ui/editor.rs`, `ui/editor/keys.rs` and
`ui/editor/mouse.rs`; the `allows` gate in `MappableCommand::execute` (`commands.rs`) and `C-w V`,
`C-w =` in `keymap/default.rs` (`markdown_view_vsplit` in `commands/views.rs`); the screens in the
buffer picker, `goto_buffer` (buffers only, `commands/goto.rs`), `:q`, `:q!`, `:qa`
(`commands/typed/quit.rs`) and `:bc` (`commands/typed/buffers.rs`); `ga` on and to a screen in
`history.rs`; `take_overlays`, `put_back` and `find_layer` in
`compositor.rs`; the lists of changes set aside under a diff in `commands/changes.rs` and
`commands/uncommitted.rs`; the disk check on leaving a screen in `handlers/disk.rs`.

The terminals change core files directly (the fork no longer syncs with upstream): in
`vortex-view/src/editor.rs`, `Editor::terminals` and `_refresh` (which tells each shell its window's
size); in `vortex-view/src/editor/windows.rs`, `switch`, `close` and `focus`; in
`vortex-view/src/editor/files.rs`, `close_document` (an awaited buffer closing answers `vx` and
focuses the terminal); `[editor.terminal]` (`vortex-view/src/terminal.rs`), which also absorbed the
debugger's `command`/`args`; the terminals' lines document, with its refused transactions and no
soft wrap, in `vortex-view/src/document.rs` and `document/edit.rs`; `View::gutter_offset`;
`Node::share`, `split_root`, `place` and `insert_at` in `vortex-view/src/tree.rs`; `in_source_view`
in `vortex-view/src/handlers/dap.rs`. In `vortex-term`: `EditorView`'s render, keys, paste, mouse,
cursor, `layer_key` and mode background in `ui/editor.rs`, `ui/editor/render.rs`, `keys.rs` and
`mouse.rs`; `toggle_terminal`, `rerun_last_command` and the new commands in `commands/terminal.rs`;
`hsplit`/`vsplit` in `commands/windows.rs`; `goto_buffer` in `commands/goto.rs`; `before_command` of
the terminal's `ScreenUi` (`terminal/screen.rs`); `:terminal`, `:vterminal` and `:sh` in
`commands/typed/terminal.rs`; `:w` and `:q` of the command line buffer in `commands/typed/write.rs`
and `commands/typed/quit.rs`; `C-space` for `toggle_terminal`, `]$`, `[$` and `mo` in
`keymap/default.rs`, and `[keys.terminal]`/`[keys.terminal-view]` ignored in `config.rs`; the disk
check on leaving a terminal in `handlers/disk.rs`; completion skipping screens in
`handlers/completion.rs`; the `shell` element and the mode in `ui/statusline.rs`; watch's `go_to`
and its command lists, and debug's `camera`; the client mode at the top of `main.rs`.

Line history shares the commit log's picker: `CommitLog::new` and the line history's rows, preview,
`o` and range `Enter` in `commands/git_log.rs`; `sections` of `vortex-vcs/src/git/log.rs`, for the
walk to sort commits as the log does; `Injector::is_shut_down` in `ui/picker/injector.rs`, which the
walk checks to stop; `go_to_lines` in `ui/diff_view/scroll.rs`; `open_lines_in_commits`,
`open_lines_uncommitted` and how many pickers a commit's diff closes in `commands/diff_view.rs`;
`draw_hunk`, `place` and `PreviewStyles`, shared previews of hunks, in `commands/changes.rs`;
`line_history` in `commands/views.rs`, `commands/typed/views.rs` (`:line-history`) and
`keymap/default.rs` (`space L`).

The uncommitted changes and files changed on disk also change core files: the disk state of
`Document` (`disk_change`, and `save_impl`, whose external-change check now compares content
instead of the modification time) in `vortex-view/src/document/disk.rs` and `document/io.rs`; the
checks before writing in `write_impl` and `write_all_impl` (`commands/typed/write.rs`), on focus
(`disk::focus_gained`, a line of `features.rs`) and when leaving the terminal (`handlers/disk.rs`);
the `notify` watcher in `vortex-view`; `[editor.changes]` in `vortex-view/src/editor/config/vcs.rs`.

The conflict diagnostics change core files: `Severity::Conflict` and `DiagnosticProvider::Conflict`
in `vortex-core/src/diagnostic.rs`, and every match on them (gutter, statusline, the inline and
popup diagnostics in `ui/editor/highlights.rs`, `ui/editor/render.rs` and
`ui/text_decorations/diagnostics.rs`, the pickers in `commands/lsp/diagnostics.rs`,
`DiagnosticFilter`); `Document::set_conflicted` and `update_conflict_diagnostics`, and
`replace_diagnostics` without a provider keeping the editor's own diagnostics, in
`vortex-view/src/document/diagnostics.rs`; `Conflicts` (kept in `Editor::extensions`) and
`workspace_count` in `vortex-term/src/handlers/conflicts.rs`; `Theme::get_or`; refresh calls in
`disk::check_all`, `live.rs` and the `Started` line of `features.rs`.

The debugger changes core files directly: the `Editor::debug` field and the per-session state of
`Breakpoint` (`disabled`, `sessions`) in `vortex-view/src/editor.rs` and
`vortex-view/src/editor/breakpoints.rs`, where the old event handler of
`vortex-view/src/handlers/dap.rs` moved to `vortex-term/src/debug/session.rs` (the module keeps its
small helpers); the gutter's breakpoint and `▶` markers in `vortex-view/src/gutter.rs`; the layout
(the panel is a screen window, `[editor.debugger.panel]`), its keys and its cursor through its
`ScreenUi` (`debug/screen.rs`), its mouse (`debug::panel::before_input`) and the frame line limited
to its file (`debug::lines::frame_line`) as lines of `features.rs`, and a gutter click in
`ui/editor/mouse.rs`; the adapters' messages in `Application`; the `debug` statusline element;
`:debug-eval` (raw input) in `commands/typed/servers.rs`; `space G` (`debug_mode`) and `C-g` in
`keymap/default.rs`; in `vortex-dap`, the client's `Requester`, child sessions, bodyless responses,
the TCP connect retry, and `supportsStartDebuggingRequest`; `SetVariable`/`SetExpression` and signed
exit codes in `vortex-dap-types`. Spectator mode adds: `Editor::current_stack_frame`
(`vortex-view/src/editor.rs`) showing the recorded frame in rewind (and the last one while a step
runs) and `[editor.debugger]` in `vortex-view/src/debug/config.rs`; not opening a frame's missing
file in `handlers/dap.rs`; the time-per-line decoration (`debug::lines::times`, a `LineEnds` line of
`features.rs`); playback and REWIND in the `debug` statusline element; `std-paths`, `lib-paths` and
`capabilities` in `DebugAdapterConfig` (`vortex-core`); the step requests' `singleThread` and
granularity, paged `variables`, the configured capabilities and the arrival time of `stopped` events
in `vortex-dap`; `supportsSingleThreadExecutionRequests` and `SteppingGranularity` in
`vortex-dap-types`. Memory in the hex view adds: `Editor::open_memory` in
`vortex-view/src/hex/view.rs`; `in_source_view` in `handlers/dap.rs` (a stop moves the source in
another window than a memory view); reading memory around the windows' drawing
(`debug::memory::before_windows` and `after_windows`, lines of `features.rs`); `:debug-memory` in
`commands/typed/servers.rs` and `:w` writing memory in `commands/hex.rs`; the memory note in
`ui/statusline.rs`; `readMemory`/`writeMemory`, `supportsMemoryReferences` and `supportsMemoryEvent`
in `vortex-dap` and `vortex-dap-types`; a `capabilities` event merged into the capabilities instead
of replacing them, in `vortex-term/src/debug/session.rs`. The engine adds: `stopped` events going
through the engine first, the configuration installing hidden breakpoints before the rest,
`continued` and `breakpoint` events redrawing only when something shown changed, in
`debug/session.rs`; every send of your breakpoints carrying the hidden ones, in
`debug/breakpoints.rs`; `L` running at full speed in `commands/dap.rs`; the loading animation in the
`debug` statusline element; the `own-paths` of `DebugAdapterConfig` (`vortex-core`);
`[editor.debugger]` applied at startup and on reload (`DebugState::apply_config`, called from
`Editor::new` and `refresh_config`); in `vortex-dap` the client's hit filter and `Event::taken`,
`breakpointLocations` and `loadedSources`; `BreakpointLocations` and `LoadedSources` in
`vortex-dap-types`; the vortex theme's loading scopes in `theme.toml`.

Debug mode changes core files: `Layer::Debug` and `Keymaps::layer_infobox` in
`vortex-term/src/keymap.rs`, the debug layer in `layers()` and `space G` in
`vortex-term/src/keymap/default.rs`, `[keys.debug]` in `vortex-term/src/config.rs`; the layer's keys
first (`layer_key`, `ui/editor/keys.rs`), the gutter click (a breakpoint only in debug mode,
`ui/editor/mouse.rs`) and the view mode cursor style in `ui/editor.rs`; `Content::Spans`, `Line`,
`Drawn::spots`, `click_spot` and the three rows in `ui/modebar.rs`; the new commands (`debug_mode`,
`debug_view`, `debug_play_pause`, `debug_line_forward`, `debug_line_back`,
`debug_breakpoint_forward`, `debug_breakpoint_back`, `debug_breakpoint_kind`, `debug_help`,
`debug_leave`, `debug_panel_focus`, `debug_panel`) in the table of `commands.rs`,
`commands/debug.rs` and `commands/dap.rs` (a breakpoint command outside debug mode is an error);
`:debug-mode` in `commands/typed/watch.rs`; `--debug` in `args.rs` and `debug::launch::started`
(`features.rs`); the gutter rule (breakpoints in debug mode, bookmarks outside it) in
`vortex-view/src/gutter.rs`; `BreakpointKind` in `vortex-view/src/editor/breakpoints.rs` and
`breakpoint_pauses` in `vortex-view/src/debug/engine.rs`; `DebugState::mode` in
`vortex-view/src/debug/mod.rs`; `History::seek` and `nearest` in `vortex-view/src/debug/history.rs`;
`takes` of `DebugTemplate` in `vortex-core/src/syntax/config.rs` and `languages.toml`; the debug
mode scopes in `theme.toml` and `phosphor_theme.toml`.

The `@public` captures of `runtime/queries/rust/tags.scm` and the definitions added to
`runtime/queries/typescript/tags.scm`; hierarchical document symbols in the client's capabilities
(the `space s` picker fills its container column from the parent symbol, in
`commands/lsp/symbols.rs`), `Registry::hidden_documents` in `vortex-lsp`; the publishDiagnostics
handler dropping hidden documents' diagnostics and `jump_to_position` made `pub(crate)` in
`commands/lsp/locations.rs`; `autotests = false` and the test targets listed in
`vortex-term/Cargo.toml`, for the fake server's binary.

Codex changes core files: the Folio's placement in `show_screen` (`vortex-view/src/screen.rs`), the
Codex and the Folio being two lines of `SCREENS` (`vortex-term/src/screens.rs`); `codex_view` (`V`,
which stays the render toggle on a Markdown buffer) and `codex_folder` (`Space V`) in
`commands/views.rs` and `keymap/default.rs`; `:codex` and `:codex-browse` in
`commands/typed/views.rs`, and the `:folio*` commands in `commands/typed/folio.rs` with the
`folio_story` completer in `ui/mod.rs`; `ga` inside Codex in `history.rs`; `--codex` and `-C` in
`args.rs`, started by `codex::started` (`features.rs`); `c` in `dashboard.rs` and
`dashboard/render/actions.rs`; `CODEX_TINTS` and `Theme::codex_tint`, `codex_cursor`,
`codex_relation` in `vortex-view/src/theme.rs`, with `Theme::codex_folio` and the `ui.codex.folio`
scope (falling back to `info`), and the `ui.codex.tint.*` and `ui.codex.cursor` scopes and
`ui.codex.relation` (which falls back to `keyword`), all set in `theme.toml` and
`phosphor_theme.toml` and checked in `vortex-view/src/contrast_tests.rs`; `TempDocument` in
`vortex-codex/src/documents.rs`; `Client::requests_sent` (`vortex-lsp/src/client.rs`) and the type
hierarchy in the client's capabilities (`vortex-lsp/src/client/capabilities.rs`); the mouse wheel
over a screen's window in `vortex-term/src/ui/editor/mouse.rs`; the type hierarchy in the client's
capabilities and `type_hierarchy_provider` in `ServerCapabilities` (`vortex-lsp-types`); the
`@import` and `@reference.call` captures in the `tags.scm` of Rust, TypeScript, Go, C and Lua, and
the `@public` captures of the languages listed under [Codex](#codex); the two crates in the
workspace's `Cargo.toml` and `vortex-term/Cargo.toml`.

The hex view changes core files: binary files opening with `open_binary` in `Editor::open`
(`vortex-view/src/editor/files.rs`); `is_binary`, moved from `vortex-term/src/lib.rs` to
`vortex_view::hex`; its routing (keys, mouse, drawing, the modes' keys before its own) by its
`ScreenUi` (`vortex-term/src/commands/hex.rs`) and the `modes_first` of
`vortex-term/src/screens.rs`; the statusline texts in `ui/statusline.rs`; `:hex` in
`commands/typed/buffers.rs`, `:goto`/`:0x…` going to an offset in `commands/typed/goto.rs`, and `:w`
writing in place in `commands/hex.rs`; the hex preview of binary files in `ui/picker/preview.rs`;
`ui.hex.*` in `theme.toml`.

The dashboard changes core files: it is a layer of the compositor, over everything and taking every
key (`dashboard.rs`), not a field of `EditorView`; the startup decision (`opens_at_start` in
`dashboard.rs`) in `Application::new` (and no file picker for `vx <folder>` when it shows), and
`dashboard::started` in `features.rs`; `:dashboard` and `:vortex` in `commands/typed/views.rs`;
`dashboard` and `dashboard-background` (`DashboardBackground`) in
`vortex-view/src/editor/config/startup.rs`; `Args::initial_working_dir` in `args.rs`, used by
`main.rs`.

Worktrees change core files: `:worktrees` (`:wt`) in `commands/typed/views.rs`, and
`apply_directory_change` (what `:cd` does, `commands/typed/directories.rs`), which is `pub(crate)`
for the picker's `Enter`; the dashboard calls `Dashboard::follow_cwd` (`dashboard.rs`), so it
reloads when the working directory changes.

Watch mode changes core files: the `watch` field of `Editor` (`vortex-view/src/editor.rs`),
`watch-catch-up` (`vortex-view/src/editor/config.rs`) and `CatchUpPace` and the `watch` element in
the default statusline (`vortex-view/src/editor/config/statusline.rs`); the session's diff of
`Document` (`watch_diff`, `set_watch_base`, kept up to date on every edit like git's) in
`vortex-view/src/document.rs` and `document/diffs.rs`; the `diff` gutter in
`vortex-view/src/gutter.rs`, which draws the session's hunks and the review marks over git's;
`MappableCommand::execute` in `commands.rs` and `execute_command` in `commands/typed.rs`, which ask
the mode (`EditorMode::before_command` and `before_typed`, `modes.rs`) whether a command runs;
`search_next_or_prev_impl` in `commands/search.rs` (`n`/`N`); the mouse (held while following), the
click on the statusline's `watch` mark and the select cursor while looking around in
`ui/editor/mouse.rs` and `ui/editor.rs`, the keys of `[keys.watch]` first (`layer_key`) in
`ui/editor/keys.rs`, the flash (`watch::flash_lines`, a `LineBackgrounds` line of `features.rs`);
`Marks::review` and the review column in `commands/changes.rs`; `Side::without_file` and `y` in
`ui/diff_view.rs` and `commands/diff_view.rs`; the `watch_*` commands in `commands/watch.rs`;
`RepoWatch` in `live.rs` (a tap that sees each batch of paths on the watcher's thread); `--watch` in
`args.rs` and `watch::started` (`features.rs`); `Diff` exported by `vortex-vcs`; `blend` of
`ui/diff_view/render.rs`, now `pub(crate)`.

The vortex theme changes `vortex-view/src/theme.rs` (the built-in themes and their names, the
`default` alias), the `:theme` completion in `vortex-term/src/ui/mod.rs` and the theme check in
`xtask`; the phosphor and mono themes are two more built-in themes there, and `VORTEX_THEMES`
lists the three for the checks that cover them all.

Theme effects change core files: the `effects` of `Theme` and `Theme::effects`, the `effects` key
taken out of the styles in `build_theme_values` and merged key by key in `Loader::merge_themes`,
in `vortex-view/src/theme.rs`; `InlineDiagnostics::new` taking the list of cells to keep, in
`ui/text_decorations/diagnostics.rs`; the `diagnostic_glitch` and `diagnostic_cells` of
`EditorView` and the glitch after the views in `render`, in `ui/editor.rs`; the terminals' colors
through the filter in `terminal/render.rs`; `DashboardBackground` (`settle` with its `load`
alias, `drain`, `grow`, `grow-on` the default) in `vortex-view/src/editor/config/startup.rs`.

The hunk actions add `Saving::say` (`vortex-view/src/editor/saving.rs`), a message shown
instead of `'file' written` when a document's save completes (`handle_document_write` in
`application.rs`), so that a revert says how to undo it.

History and bookmarks change core files: the jumplist in `vortex-view/src/view.rs` became
`View::history` (`View::push_jump` is gone); `Editor::switch` (`vortex-view/src/editor/windows.rs`)
records a buffer switch and the old `Editor::jump_forward`/`jump_backward` are gone, `jump_to`
(`vortex-view/src/editor.rs`) shows a history place, `new_document` and `close_document` hand a
file's bookmarks over (`vortex-view/src/editor/files.rs`, with the `history` field of `Editor`);
`Document::bookmarks`, mapped in `apply_impl` (`vortex-view/src/document/edit.rs`); the recording
calls (`jump_from` and `record_jump` where `push_jump` was) in `commands/goto.rs`,
`commands/movement.rs`, `commands/search.rs` (`n`/`N`), `commands/labels.rs`,
`commands/lsp/locations.rs`, `commands/typed/goto.rs` (`:<line>`), `ui/mod.rs` (a search prompt;
`regex_prompt` says what its prompt records); `Picker::pick` in `ui/picker.rs` and `without_jumps`
(the command palette) in `ui/picker/options.rs`; `ga`/`gA`, leaving and coming back in
`ui/diff_view/input.rs`; `ga`/`gA` in the hex view (`commands/hex.rs`); entering the debug panel
(`debug/panel.rs`) and the debugger's stops not recording (`handlers/dap.rs`); the opening of each
diff (`commands/diff_view.rs`); the keys in `keymap/default.rs`; `ui.gutter.bookmark` in both
themes. With watch mode: the new commands (`history_toggle`, `history_back`, `history_forward`,
`history_picker`) declare their `Effect` in the table of `commands.rs`, and its following and
`n`/`N` run without recording.

The mode bar changes core files: `EditorView::render` takes its rows from the bottom of the editor's
area, above the message line (`ui/editor/render.rs`), and keeps where its badges were drawn for a
click (`EditorView::click_modebar`, `ui/editor/mouse.rs`), and `handle_event` runs the keys of the
layer of the mode that is on first (`EditorView::layer_key`, `ui/editor/keys.rs`); `Keymaps` has the
layers (`with_layers`, given `Config::layers` by `Application::new`); `Config` reads `[keys.watch]`
beside the modes' tables (`RawKeys`); the infobox moves up over the bar (`ui/info.rs`); while a mode
is on, `EditorView::render` paints the views' background with the mode's screen
(`modes::paint_screen`), and `EditorView::cursor` draws looking around as select mode.

Menus and key help change core files: `KeyTrieNode` has the groups of its keys and
`KeyTrieNode::infobox` draws them; `Info` has `separators`, drawn dim by `ui/info.rs`;
`keymap/default.rs` groups the menus; `Picker` (`ui/picker.rs`, `ui/picker/options.rs`) has
`header`, `info`, `help` and `tie_rank`, and opens the key help on `?` in normal mode;
`Picker::render_picker` (`ui/picker/render.rs`) draws the info before the count.

The status line rule changes the fork's messages in the files that print them (the commit log,
line history, the lists of changes, hunks, the diff view, the file tree, the hex view, the
worktrees, bookmarks, files changed on disk, the debugger, practice); `:watch-stop` prints
`Watch ended: N changes`.

The dashboard's startup changes core files: `dashboard` is a `DashboardStartup` (`"auto"`, `true`,
`false`) in `vortex-view/src/editor/config/startup.rs`, read by `Application::new` with
`Args::plain` (`--plain`, `-p`, in `args.rs` and the help text of `main.rs`).

The command palette's recent commands change core files: `recent_commands` and
`remember_command` (`commands/palette.rs`), called by `command_palette` (the same file) and
`execute_command` (`commands/typed.rs`).

The Markdown render mode changes core files: the page is a screen (`markdown_view/screen.rs`), so
its keys before the hex view's, its mouse and its drawing go through `screens.rs`, and the commands
of the keymap it takes over (`handle_keymap_event` in `ui/editor/keys.rs`) through its `ScreenUi`;
the cover rule of `Editor::place` (normal mode, a modified buffer allowed) in
`vortex-view/src/history.rs`, and showing it again and leaving it for its own text in
`vortex-term/src/history.rs`; `markdown-view` (`MarkdownViewStartup`) in
`vortex-view/src/editor/config/startup.rs` and `markdown-width` in
`vortex-view/src/editor/config.rs`; a file named on the command line opening rendered
(`markdown_view::started`, a line of `features.rs`; and `Application::with_markdown`, the tests' way
to the page); the file tree's `open_selected` (`ui/explorer.rs`); `markdown_view` in
`commands/views.rs` and `V` in `keymap/default.rs`; `:markdown-view` in `commands/typed/views.rs`;
`ui::markdown` made public for `highlighted_code_block`; the Markdown scopes and `ui.markdown.*` in
`theme.toml` and `phosphor_theme.toml`.

Markdown links change core files: `goto_definition` in `vortex-term/src/commands/lsp/locations.rs`
(the resolver first, the language servers when the cursor isn't on a link), the diagnostics pickers'
own rows (`doc_own_rows` for `DiagnosticProvider::Links`) and the workspace scan of
`workspace_diagnostics_picker` in `vortex-term/src/commands/lsp/diagnostics.rs`, and
`backlinks_picker` in `vortex-term/src/commands/views.rs`; the completion handlers
(`vortex-term/src/handlers/completion.rs`, `completion/request.rs`) for the link source;
`DiagnosticProvider::Links` in `vortex-core/src/diagnostic.rs` and `CompletionProvider::Link` in
`vortex-core/src/completion.rs`; `handlers.rs` (the checker's task and hooks); `Target::Wiki` in the
render mode's parser (`markdown_view/parse.rs`), followed in `markdown_view/links.rs`; `space m` in
`keymap/default.rs`.

Markdown writing helpers change core files: `insert_newline` in `vortex-term/src/commands/insert.rs`
and `open` in `vortex-term/src/commands/lines.rs` (list continuation, and the renumbering composed
into the same transaction), `make_format_callback` in `vortex-term/src/commands/mode.rs` (the
fallback when the formatter fails), `code_action` in `vortex-term/src/commands/lsp/actions.rs` (the
built-in actions merged, the source column), `format_and_save` (the on-save tail shared by `:write`
and `:write-all`, with the fallback) in `vortex-term/src/commands/typed/write.rs` and `:format` in
`vortex-term/src/commands/typed/text.rs`, `vortex-view/src/action.rs` (an action's source),
`Saving::note` in `vortex-view/src/editor/saving.rs` and the `written` message in
`vortex-term/src/application.rs`, and Markdown's `formatter` and `auto-format` in `languages.toml`.

Selective soft wrap changes core files: `TextFormat` (the `unwrapped` lines, `wraps`, `col_offset`,
`is_selective`) and the formatter's `wraps` in `vortex-core/src/doc_formatter.rs`;
`char_idx_at_screen_offset` in `vortex-core/src/position.rs`; `except` of `SoftWrap` in
`vortex-core/src/syntax/config.rs`; `Document::text_format` and its cache of the unwrapped lines
(`unwrapped_lines`) in `vortex-view/src/document/format.rs` and `document/wrapping.rs`;
`offset_coords_to_in_view_center` (the offset rule), `screen_coords_at_pos`,
`text_pos_at_visual_coords` and the inline diagnostics' offsets (`LineOffsets`) in
`vortex-view/src/view.rs` and `vortex-view/src/annotations/diagnostics.rs`; `draw_eol_diagnostic` in
`vortex-term/src/ui/text_decorations/diagnostics.rs` (the sideways offset);
`TextRenderer::set_col_offset` (an offset per visual line) and `render_text` in
`vortex-term/src/ui/document.rs`; `Decoration::finish_rendering` in
`vortex-term/src/ui/text_decorations.rs`; the rulers and the cursor column in `render_view` and
`highlight_cursorcolumn` (`ui/editor/render.rs`); `align_view_middle` in `commands/scroll.rs`;
Markdown's `except` in `languages.toml`.

To build: `cargo install --path vortex-term --locked`.

## The status line

The message area at the bottom, under the statuslines, is for errors (an LSP, I/O or git failure,
a command that failed) and the short result of a command you ran (`:w`, `:cd`, `:reload`, a staged
hunk, `Watch ended: 12 changes`). It is never for key hints, "how to use this" text, progress
chatter or notes from the fork's features: those are in the UI they belong to:

- a mode's state and keys on the [mode bar](#the-mode-bar) (watch mode);
- a modal picker's or view's keys in its `?` help ([below](#menus-and-key-help));
- a list's totals, a range, what is loading, on the picker's prompt row, before the count
  (`ui.picker.info`, falling back to `ui.text.inactive`);
- the rest in the panel the feature already has, or nowhere.

A confirmation question that waits for its answer (`Delete src/old.rs? (y/n)`) stays there: the
answer is typed right there. The test `vortex-term/tests/status_line_guard.rs` reads every message
the sources write there (`set_status`, `set_error`, `set_warning`, `saving.say`) and fails on
text that names a key and what it does (`n/N go through...`, `press p...`, `:reload to load it`,
`s filter, enter cd`); its allowlist explains the exceptions. A message built elsewhere and passed
in isn't seen by it: the rule in [CLAUDE.md](CLAUDE.md) covers those.

## The mode bar

A bar of one to three rows above the message area, shown only while a mode that uses it is on, and
costing nothing otherwise: no row is taken, nothing is laid out. [Watch mode](#watch-mode) uses two
rows; [debug mode](#debug-mode) uses three; a [playing macro](#playback) uses one.

```text
 WATCH ● following      src/main.rs · 3/12 changes · 2 files      followed src/main.rs:30
  v  look   n  next   N  previous   a  accept   x  reject   y  yank   c  changes   Esc  leave
```

**Layout.** A mode supplies rows of segments, each placed left, middle or right; the bar draws
them, a column of padding on each side, the middle centered (moved aside when it would touch the
others). A segment is the mode's **state**, **information**, a passing **note** (what the last key
did: debug mode's), or a **key badge**; a row can also be a **line** of cells as wide as the bar
(debug mode's lineline). When a row is too narrow, a note goes first (cut with `…`, then gone), then
the keys collapse (all their labels go, leaving the keys, then the last badges go), then the
information is cut with `…` (the widest first), then the state. The bar takes its place
under the splits and the debug panel (which stays above it), and the infobox
moves up over it.

**Key badges** are drawn like the dashboard's, the key then its label (` v  look`). A badge names a
command, not a key: it shows the key the mode's keymap has for that command, so a remapped key
shows as remapped and a command without a key has no badge. A click on a badge (on its key or its
label) runs the command. A label may be a glyph (`▶`) rather than a word.

**Theme.**

| Scope | What | Falls back to |
| --- | --- | --- |
| `ui.modebar` | the bar's background | `ui.statusline` |
| `ui.modebar.state` | the state (a mode adds its own, like `ui.modebar.state.following`) | `ui.statusline.normal` |
| `ui.modebar.info` | the information | `ui.statusline` |
| `ui.modebar.key` | a badge's key | `ui.dashboard.key` |
| `ui.modebar.label` | a badge's label | `ui.dashboard.action` |

**The mode's screen.** While a mode is on, the views (the text and the gutter, not the bars, the
panels or the cursor line and selections) get the background `ui.background.mode`, falling back to
`ui.popup`'s, so it is obvious the buffer isn't being edited. A mode and its screen are atomic: one
is never on without the other, and leaving a mode, however it is left (`Esc`, its command again,
`:watch-stop`, `:watch-clear`, a typed command, or the other mode starting), gives plain editing
back through `modes::restore_editing`: normal mode, the buffer's keys and cursor (a focused debug
panel is unfocused, watch mode's flash is cleared), on the file and line the mode was showing.
While a mode is on, looking around (watch mode, `v`) and view mode (debug mode, `v`) draw the cursor
as in select mode. `vortex-term/src/modes.rs` has which mode is on (`modes::current`), leaving it,
and the screen's style.

| Scope | What | Falls back to |
| --- | --- | --- |
| `ui.background.mode` | the background of the views while watch mode or debug mode is on | `ui.popup` |

**How debug mode uses it.** Debug mode is one more mode of the bar, the same way as watch mode:

1. a layer `Layer::Debug` in `vortex-term/src/keymap.rs` with its default keys in `layers()`
   (`[keys.debug]` in a config), looked up before the normal mode's while debug mode is on (one
   line in `EditorView::layer_key`);
2. `debug::bar::bar(editor, &keys, width)` in `vortex-term/src/debug/bar.rs`, returning three rows:
   the transport, the lineline, the keys; `modebar::current` and `modebar::height` call it while
   debug mode is on (`height` is 3);
3. the transport's badges are plain glyphs (never emoji: no variation selector), each naming its
   command, so each shows its key and a click runs it: `|◀` is `debug_breakpoint_back`, `◀◀`
   `debug_line_back`, `▶` or `❚❚` `debug_play_pause`, `▶▶` `debug_line_forward` and `▶|`
   `debug_breakpoint_forward`; the speed is information on the right;
4. the lineline is a `Line`: a full-width row of cells, not segments. A cell has a style and may carry
   a click `spot`, a number the mode decides the meaning of; the bar records the cells that have one
   in `Drawn::spots`, and the mouse calls `modebar::click_spot`, which hands the spot to the mode
   that is on (`debug::bar::click` seeks);
5. the state is styled: `Content::Spans` is text with a style for each piece, which is how the
   loading animation (a spinner, the bar filling, the glow) is drawn in the state's place, under
   `ui.modebar.state.loading`;
6. the third row is badges for the other keys, and the note on its right: what the last key did,
   or why it waited (`DebugState::note`).

The test `three_rows_like_debug_mode` in `vortex-term/src/ui/modebar.rs` stays as the layout test:
it lays out three rows like debug mode's with a fake mode. The real bar's tests (the lineline's
layout, its cells and glyphs, the clicks, the states) are in `vortex-term/src/debug/bar.rs`.

## Menus and key help

**Categories.** The `space` menu, the `g` menu, `[` and `]`, `z` and `Z`, `C-w` (`space w`) group their entries under short labels, drawn in the infobox as dim
separator lines (`ui.infobox.separator`, falling back to `ui.text.inactive`):

```text
┌Space──────────────────────────────────────┐
│── files ──────────────────────────────────│
│f  Open file picker                        │
│F  Open file picker at current working dir │
│...                                        │
│── git ────────────────────────────────────│
│g  Open changed file picker                │
│...                                        │
│── commands ───────────────────────────────│
│?  Open command palette                    │
└───────────────────────────────────────────┘
```

| Menu | Groups |
| --- | --- |
| `space` | files, search, git, LSP, clipboard, comments, windows and debug, commands |
| `g` | in the file, on the screen, LSP, files, history |
| `[`, `]` | diagnostics and changes, syntax, lines |
| `z`, `Z` | align, scroll, search |
| `C-w`, `space w` | splits, focus, move |

The groups are part of the default keymap: in `keymap!`, a `["label"]` before keys puts them under
that label (`keymap/default.rs`); a menu without labels looks as before. A key a config adds to a
menu has no group: it comes last, under a separator without a label. A key a config remaps keeps its
place. The `space` and `g` menus have no `?` and no expanded help: only the separators.

**`?` help.** In the fork's modal pickers and views, `?` in their normal mode opens a box over them
listing their keys, in groups; any key closes it: the commit log and line history, the lists of
changes (of commits, the uncommitted changes, watch mode's changes), the worktrees, the bookmarks,
the file tree, the side by side diff, the hex view, the debug panel and [debug mode](#debug-mode)
(its groups: playback, stepping, threads, view and breakpoints, session, inspect, panel, mode; the box is
built from the keymap, so a remapped key shows as remapped). A box taller than the screen (debug
mode's, on a small terminal) is laid out in two columns, split between groups. Where `?` is typed text
(a picker's filter mode, after `s`), it stays text. Their keys are no longer printed to the status
line, nor in the diff's footer. The hex view's `?` was a backward search: `/` and then `N` searches
backward.

**No table headers.** The fork's pickers and lists (the commit log, line history, the lists of
changes, the worktrees, the bookmarks) have no header row with the names of their columns: what
each column shows is clear from it. Upstream's pickers keep theirs.

## The command palette

The command palette (`space ?`) lists the commands you ran this session first, the most recent
first, then the rest as before. A command counts when you run it from the palette or the command
line (`:`), not from its key. With a query, matches are ranked as before and a recent command wins
a tie (same score). The list lives in memory only: nothing is saved, it is gone when `vx` quits.

## Screens

A window shows one of two things: a **text document**, or a **screen**. A screen is a full-window
view that isn't text of a file, and a type of its own, not a document: the
[terminals](#terminals), the [side by side diff](#side-by-side-git-diff), the
[Markdown page](#markdown-render-mode), the [debug panel](#the-panel), the [hex view](#hex-view) and
the debugger's [memory view](#memory). Screens are windows of the
tree like any other, so they follow the window motions, splits, resizing, `:q`, focus, the mouse
and the window menu. Pickers, popups, the command line and the [dashboard](#dashboard) are not
screens: they stay overlays.

### Where a screen opens

| Screen | Opens | Closes |
| --- | --- | --- |
| Markdown page (`V` on a Markdown buffer, `:markdown-view`) | In the current window, covering it | `V`, `Esc` |
| The same, `C-w V` | In a vertical split of the current window | `V`, `Esc`, `C-w q` |
| Diff of a file (`space =`, a list of changes, the commit log) | In the window for documents, covering it | `q`, `Esc`, `C-c` |
| The same, `C-w =` | In a vertical split of the current window | as above, or `C-w q` |
| Hex view (a binary file opened from anywhere, `:hex`) | In the current window, covering it | `Esc`, `ga`, `:hex` again |
| Memory view (`M` in the panel, `m` in debug mode, `:debug-memory`) | In the window for documents, covering it (in the current window when that shows text) | `Esc`, `ga` |
| Terminal | In a split or along an edge, per `[editor.terminal]` | `:q`, `C-w q`, `exit`; the mod hides the scratch one |
| Debug panel (`space G`, a session starting, `P`) | Along an edge, per `[editor.debugger.panel]` | `Esc`, `q` or `P` hide it |
| Codex (`V`, `Space V`, `:codex`, `vx --codex`; see [Codex](#codex)) | In the current window, covering it | `Esc` at the top level, `V`; history doesn't keep it |

A screen **covers** a window when it opens in it: the window stays in the tree, parked, and comes
back, with its buffer, cursor and view as they were, when the screen closes. A screen opened from a
text window covers that window; opened from another screen it covers the window for documents (a
file picked from a terminal or the debug panel opens there, too), or goes to a split when there is
none. A screen is shown in one window at a time: opening it again focuses its window.

`C-w V` and `C-w =` are in the window menu with the other window commands (`C-w`, or `space w`).

### The keys on a screen

On a focused screen only the screen's own keys and the **window and editor commands** run (a terminal's insert mode sends every key to the program, the mod apart):
`C-w` and `space w`, the window motions (`C-w h j k l`, `C-w w`), splits, `C-w q`, `C-w o`, the
pickers (`space f`, `space b`, `space g`...), `space e`, `:` and the command palette, `ga`/`gA`,
`gn`/`gp`, the debugger's and watch mode's commands, `V` and `C-w V`, `space =` and `C-w =`. The
text commands (`d`, `x`, `w`, `i`...) have no text to act on there, so they don't run. A page is the
exception: it is a view of its source, so the edit keys put the cursor at its reading line and
run there, and the page goes (see [Markdown render mode](#markdown-render-mode)).

The commands of the command line that act on text act on the window the screen covers, else the
last focused text window: `:w` on a page writes its source. `:q` closes the focused window and
everything it covers; `:bc` on a focused screen closes the screen; `:bo` and `:ba` close text
buffers only.

### `Esc` and `ga`

- **`Esc`** is the screen's own first: its modal layers (a search, a prompt, a filter, the keys
  help) take it before the screen closes. Then it closes the screen, and the window shows what it
  covered. A terminal keeps its own rules (`Esc` in its insert mode goes to the program); the
  scratch terminal and the debug panel are only hidden, and come back where they were.
- **`ga`** from a screen that covers a window does what `Esc` does and goes on from there: the
  window shows what it held, and history keeps the screen, so `ga` again shows it again, a diff or
  a page as it was, and so on: the screen and what it covers toggle. On a page reached by
  following a link from another page, `ga` goes to the page you left and `ga` again comes back to
  the linked page. A screen in a window of its own (a terminal, the debug panel) has no history:
  `A screen's window has no history`.
- Closing a diff, a page or a hex view that covered a window records it in that window's history
  (see [History and bookmarks](#history-and-bookmarks)); a terminal or the debug panel never.
- **`gA`** (the history picker) on a screen that covers a window lists the screen as the present
  row (marked), then what it covers, then the places; picking a place leaves the screen as `ga`
  does.
- Closing a screen (`:q`, `C-w q`) that covers the **last** text window, when the other windows are
  all screens, hides that text window instead of leaving the editor without one: its buffer,
  cursor and view come back in the next window a document opens in.

### Modes on screens

[Watch mode](#watch-mode) and [debug mode](#debug-mode) act on windows: they follow edits and
stops in the last focused text window (opening one beside the screen when there is none), and a
focused screen keeps the focus. `Esc` on a focused screen gives the screen's `Esc` first (hiding
the debug panel, closing a page); a second `Esc` leaves the mode. Before, the first one left the
mode and kept the screen.

The modes' keys go **before** the keys of a focused page, hex view and memory view (so `n`, `s`,
`c`... step the debugger while the memory view is focused), except while the hex view is in a modal
state (a key pending, overwriting after `i`, a selection with `v`): then its keys go first. The
diff and the debug panel keep their own keys first. A terminal's insert mode takes every key (the
mod apart); in its normal mode the modes' keys come before the normal keymap.

`Esc` in a text window no longer hides an unfocused debug panel (it used to): `Esc` or `q` in the
focused panel hides it, and `C-g` goes back to the documents.

### The buffer picker

The buffer picker (`space b`) lists the screens after the buffers. The id column says the kind:
`terminal`, `hex` (the hex view and the memory view), `diff`, `page`, `debug`. Picking one shows it: it goes to its window, or opens
it again where it opens.

### Configuration

All the settings of screens, with their defaults:

```toml
[editor.terminal]           # the scratch terminal and new terminals
position = "bottom"         # "bottom", "top", "left" or "right"
size = 33                   # percent of the editor in that direction (10 to 90)

[editor.debugger.panel]     # the debug panel's window
position = "bottom"         # "bottom", "top", "left" or "right"
size = 33                   # percent of the editor in that direction (10 to 90)

[editor.diff]
stack-below = 120           # stack the diff in windows narrower than this; 0: never
```

`markdown-view` and `markdown-width` under `[editor]` are the page's, see
[When it opens rendered](#when-it-opens-rendered). `[editor.terminal] size` used to be the debug
panel's height too: it isn't any more.

### Cost

A screen that isn't open costs nothing: nothing of it exists until it opens. A closed screen
releases its state. History keeps a lightened copy of a closed diff or page, enough for `ga` to show
it again (the diff drops its watch of the working tree and reads its sides again when it comes
back). Nothing is saved to disk and nothing uses the network.

### Behaviour

- **Text code never meets a screen.** Screens aren't in the list of documents, so language
  servers, saving, `:wa`, the disk checks, git, the gutter, watch mode's file tracking,
  completion, search and macros never see one; the window accessors give text windows only, and the
  window the text commands act on is the focused one when it is text, else the last focused text
  window.
- Opening a file from a screen (a picker, `:e`, `gf`) shows it in the visible window for documents,
  else in the text the focused screen covers (the screen closes), else in a split.
- `:w <path>` on the memory view is refused (`memory isn't a file: it can't be written to one (:w
  writes it to the program)`); `:w` without a path writes the overwritten bytes to the program.

### Practice

Screens don't change text, so they have no `:practice` exercise; they are in the tutor: section 9
(splits) has `C-w V` and `C-w =` and says what a screen is, and sections 5, 6, 12, 16 and 18 say
how the page, history, the diff, the debug panel and the terminals behave as screens, and section 19
(the hex view) says that it is a window too.

### Limitations

- A screen shows in one window at a time.
- The debug panel is one screen, with its sections (variables, watch, call stack, breakpoints,
  console) sharing one stop and one cursor model; from 120 columns it puts the console beside the
  data, by its own layout, not by splitting windows.
- A terminal or the debug panel in a window of its own can't be covered by another screen.
- The dashboard and the pickers are overlays, so they are never a window of the tree or a place of
  history.

## Side by side git diff

Shows a file's HEAD version (left) next to its current contents (right), read-only. Changed lines
are aligned, with `╱` filler where one side has no line. Both sides get syntax highlighting, and
within a changed line, only the words that changed are highlighted. When the file is open with
unsaved changes, the right side shows the buffer and its title says `[modified]`.

The diff is a [screen](#screens): a window of its own kind that covers the window for documents
(the file's window, or the one a list was opened from) and gives it back on `q` or `Esc`. In a
window narrower than 120 columns it stacks the two sides into one unified column.

### Usage

| Keys | Action |
| --- | --- |
| `space =` | Open the diff of the current file, in the current window (covering it). |
| `C-w =` | The same, in a vertical split beside the file. |
| `C-g` in the changed files picker (`space g`) | Open the diff of the selected file in the window for documents: the picker waits, set aside, and comes back when the diff closes. `Enter` still opens the file. |

Inside the diff:

| Keys | Action |
| --- | --- |
| `n` / `N`, `]c` / `[c` | Next / previous hunk; past the last (first) one, around to the first (last), or, in a diff opened from the [commit log](#git-commit-log), on to the next (previous) file |
| `s` `u` `r`, `S` `U` `R` | Stage, unstage, revert the hunk, or the whole file, see [hunks](#stage-unstage-and-revert-hunks) |
| `j` / `k`, `C-d` / `C-u`, `C-f` / `C-b`, `PageDown` / `PageUp`, mouse wheel | Scroll |
| `gg` / `ge`, `G` | Top / bottom |
| `y` | Yank the current hunk's `file:lines` to the clipboard: the new side's lines, or the old side's for a hunk that only removes lines. A buffer without a file says so |
| `h` / `l`, `0` | Scroll horizontally, back to the start of the line |
| `gh` / `gl` | Scroll horizontally all the way to the start / to the end of the longest line |
| `w` | Wrap long lines, or scroll them horizontally again |
| `t` | Switch between the side by side and the stacked layout, and keep it for this diff, whatever the width |
| `<`, `>` | The file as it was before, after the commit, at the current hunk ([a file as it was](#a-file-as-it-was)); in diffs of a commit, a range or the uncommitted changes |
| `Enter` | Close the diff and open the file at the current hunk in its window; the lists set aside under the diff (pickers) are dropped |
| `q`, `Esc` | Close: the window shows what it held, and the lists it was opened from come back |
| `ga` | Close, like `Esc`, and keep the diff in the window's history: `ga` again shows it again |

The footer shows the current hunk (e.g. `hunk 2/5`), whether it is staged, the number of the file
in a diff opened from a list of files (`file 1/3`), and ` DIFF · stacked` in the stacked layout;
`?` lists the keys (`t` among them). The line numbers of the current
hunk are bold. The last line of the screen stays the editor's, for its messages. New files
(untracked or staged) only have a right side, and deleted files only have a left side. Renamed files
are compared with their old path in HEAD.

Long lines wrap when soft wrap is on for the file, as in the editor: the setting of its buffer when it
is open, otherwise `soft-wrap.enable` of its language or of `[editor.soft-wrap]`. Continuation lines
have no line number, and scrolling goes one screen line at a time, so a line taller than the screen
can be read whole. `w` switches between wrapping and horizontal scrolling.

### The stacked layout

Two columns need room. When the diff's window is narrower than `stack-below` columns, the sides
stack: one column, unified, with the old lines of a hunk above the new ones, each row with its own
line number (the old side's for a removed line), the changed words highlighted as before, and the
two titles joined in the header (`old → new`). The layout follows the window as it
changes: resizing the terminal or the split switches it live. `t` forces the other layout for that
diff, and the diff keeps it from then on, resize or not. Hunk navigation (`n`/`N`, `]c`/`[c`), the
`file:lines` yank (`y`) and staging, unstaging and reverting hunks work the same in both layouts.

```toml
[editor.diff]
stack-below = 120    # columns; 0: never stack by itself (`t` still does)
```

### History

Closing a diff that covered a window with `ga` or `Esc` keeps it in that window's history, as it
was (its scroll, its hunk). History drops its watch of the working tree, so a kept diff costs
nothing while closed; shown again, it reads its sides again, in case the file changed.

### Limitations

- Binary files can't be shown.
- Lines wrap at the last column, not at word boundaries, and without the `wrap-indicator`.
- A line ending change (CRLF ↔ LF) marks every line as changed.
- The background tints need a theme with true colors. With other themes, only the changed words are
  marked (reversed).

### Ideas

- Search inside the diff.
- Fold long runs of unchanged lines.
- Stage part of a hunk (a selection of its lines).

## Git commit log

A picker of the commits reachable from HEAD, with their short hash, date, author and summary. The
commits are in sections by branch, newest first in each, each section under a divider with the
name of the branch. Choosing a commit lists its changes, one row per hunk under a divider per
file (see [Lists of changes](#lists-of-changes)), and choosing a hunk opens the
[side by side diff](#side-by-side-git-diff) of that file in the commit at that hunk: its version
in the commit's parent on the left, in the commit on the right. Several commits can be selected, to
list and diff their combined change.

### Sections

The sections are made of the commits reachable from HEAD (`B` is the current branch):

| Section | Commits | Divider |
| --- | --- | --- |
| 1 | not on the upstream of `B`, nor on the base branch | `B (unpushed)`; `B (unpushed · no upstream)` if `B` has no upstream; `HEAD (detached)` for a detached HEAD |
| 2 | on the upstream of `B`, not on the base branch | `B` |
| 3 | on the base branch | the name of the base branch as git shows it: `origin/main`, or `main` |

- The upstream is the remote tracking branch of `B` (`branch.<B>.remote` and `.merge`) if it is
  configured and exists. Without one nothing of `B` counts as pushed: all its commits that aren't
  on the base branch are section 1, there is no section 2. A detached HEAD may well be on a remote
  (a tag, a remote branch), so its commits aren't called unpushed.
- The base branch is the first that exists of: the branch `refs/remotes/origin/HEAD` points to
  (`<remote>/HEAD` if the upstream is on another remote), `<remote>/main`, `<remote>/master`, the
  local `main` and `master`. A local branch is never the base of itself.
- Sections without commits have no divider, and there is no section 3 without a base branch. If
  there is no base branch, the commits that aren't in section 1 are in section 2.
- On `main` with `origin/main` as its upstream (and base), section 1 is `main (unpushed)`, section 2
  is empty and section 3 is `origin/main`. Without a remote or an upstream there's only the
  section `B (unpushed · no upstream)` (`main (unpushed · no upstream)` on `main`), plus the base
  branch if there's a local `main` or `master` that isn't the current branch.
- The dividers of the unpushed sections (`B (unpushed)`, `B (unpushed · no upstream)`) are drawn with
  the theme scope `ui.picker.divider.unpushed`, falling back to `warning`, over the divider's style.
  The other dividers, `HEAD (detached)` included, are not.
- Commits are put in a section by reachability, not by their parent: a merge commit of `main` into
  the feature branch is in the section of the feature branch, and the commits it brought in that are
  on the base branch are in the section of the base branch. Every commit is listed once.
- Sections 1 and 2 are found first, with the commits of the current branch only, then the rest of
  the history streams into section 3 as before.

The short hash is abbreviated as git abbreviates it (`core.abbrev`, 7 characters or more, unique
in the repository, the same as `git log --oneline`), and drawn subtly, with the style of
`ui.text.inactive` (else `comment`): it is there to be found, not read.

Dividers are not entries: the cursor skips them (`j`, `k`, `Up`, `Down`, `Tab`, `C-n`, `C-p`,
`PageUp`, `PageDown`, `Home`, `End`, wrapping around the ends), they are not counted in the numbers
above the list, and a query hides them. They are drawn as a line across the picker, with the style of the
theme scope `ui.picker.divider` if the theme has it, else `ui.text.inactive`, else `comment`.

### Usage

| Keys | Action |
| --- | --- |
| `space l`, `:git-log` | Open the commit picker, in normal mode, with the cursor on its first row, the [uncommitted changes](#uncommitted-changes-live). `?` lists its keys. |
| `s` | Filter mode: typing filters by summary, and by hash: a query of 4 hex digits or more (`a1b2c3`) lists the commits whose hash starts with it first, then the commits whose summary matches it. `%commit`, `%author`, `%date` filter by the other columns. `Esc` goes back to normal mode and keeps the query. |
| `j`/`k`, `Down`/`Up`, `C-n`/`C-p`, `Tab`/`S-Tab`, `C-d`/`C-u`/`PageDown`/`PageUp`, `gg`/`ge`/`G`, `Home`/`End` | Move. The keys that aren't letters work in filter mode too. |
| `Enter` in the commit picker | List the changes of the commit, or of the selected commits, or the uncommitted changes, on top of the commit picker: one row per hunk, under a divider per file ([Lists of changes](#lists-of-changes)). Its prompt row shows the commit or the range and the totals: `a1b2c3d: 12 changes in 4 files, +80 -31 · Fix the parser`. The changes of a commit or range are read in the background: the log stays usable meanwhile, and its prompt row says `Loading changes of a1b2c3d…` if it takes more than a tenth of a second. Moving on and pressing `Enter` on another row, or closing the log, drops the list being read. |
| `v`, `A-v` | Toggle extend mode: while it's on, every movement extends the selection from the commit where it started to the commit under the cursor. `A-v` works in filter mode too. |
| `w`, `e` | Extend the selection down (older) to the oldest commit of the section the cursor is in, and put the cursor on it. Pressed again they do nothing, they never go past the divider. |
| `b` | Extend the selection up (newer) to the newest commit of the section the cursor is in, and put the cursor on it. |
| `S-Down`, `S-Up` | Extend the selection by one commit, in or out of extend mode. It doesn't wrap around the ends of the log. |
| `A-s` | Select all the commits of the section the cursor is in ("diff the entire branch"). |
| `Esc` | In normal mode: if several commits are selected or extend mode is on, select the commit under the cursor alone and leave extend mode; else clear the query if there is one; else close the picker. In filter mode: back to normal mode. |
| `q`, `C-c` | Close the picker. |
| `Enter`, `C-g` in the list of changes | Open the diff of the file at the hunk, a [screen](#screens) in the window for documents; the lists wait, set aside, until it closes. |
| `C-s` / `C-v` in the list of changes | Open the file as it is now in a split, closing both pickers. |
| `<`, `>` in the list of changes or the diff | The file as it was before, after the commit or range ([a file as it was](#a-file-as-it-was)). |
| `q`, `Esc` in the diff | Close it, back to the list of changes. |
| `Esc` in the list of changes | Back to the commit picker. |
| `Enter` in the diff | Open the file as it is now, at the current hunk, dropping both pickers. |

The diff keys are the same as in the [side by side diff](#side-by-side-git-diff), which stacks its sides in a narrow window (`t` switches). Renames are
detected, so a renamed file is compared with its old path. The picker opens in normal mode, where
the letters are keys (the other letters do nothing, and pasting is ignored), the way the
[file tree](#file-tree-overlay) works; the prompt shows its cursor in filter mode only. `w`, `e`,
`b` and `v` are for Termux, where `Shift` and the arrows don't make `S-Down`. `w`, `e` and `b`
don't turn extend mode on or off: from normal mode without a selection they start one at the
commit under the cursor, and with a selection or in extend mode they keep the commit it started
from. With a query, they go to the last commit of the section that is shown in their direction,
and the selection has every commit between (see below).

### Ranges

The selected commits are shown in the rows with the style of `ui.selection` (the commit under the
cursor keeps the style of the cursor), and on the prompt row, oldest to newest, with `[extend]`
in front when extend mode is on:

```
[extend] a1b2c3d4e..d4e5f6a7b (5 commits)
```

- A selection is always contiguous in the log, dividers excluded: all the commits between the
  commit where it started and the commit under the cursor, in the order of the log without a
  query. With a query, the cursor moves among the commits that match, but the selection still has
  every commit between the two ends, matching or not (so does the count).
- A selection across sections takes the commits of both, in the order they are listed in.
- The uncommitted changes are never part of a range: extending from their row selects from the
  first commit.
- Any movement that isn't extending (and typing a query that moves the cursor) goes back to the
  commit under the cursor alone, unless extend mode is on. `A-v` itself keeps the selection.
  After `A-s`, extending goes on from the oldest commit of the section.
- `Enter` on several commits lists the combined change: the files that differ between the first
  parent of the oldest selected commit (nothing if it is a root commit) and the newest selected
  commit. A file added and deleted in the range isn't there, a file changed twice is there once.
  The diff of a file has the first parent of the oldest commit on the left (`a1b2c3d4e^: path`) and
  the newest commit on the right (`d4e5f6a7b: path`).
- One commit, selected alone, is listed and diffed as it always was: against its first parent, the
  root commit against nothing.

### Lists of changes

The changes of a commit, of a range, and the [uncommitted changes](#uncommitted-changes-live) are
listed in the same shape: one row per hunk, grouped under a divider per file.

```
   edit change
── gone.txt (deleted)  1 hunk  -1 ───────────────────
   --   gone.txt:1
── logo.png (binary) ────────────────────────────────
── src/lib.rs (new)  1 hunk  +2 ─────────────────────
   ++   src/lib.rs:1-2
── src/main.rs  3 hunks  +3 -3 ──────────────────────
   -+   src/main.rs:3
   -    src/main.rs:9
   +    src/main.rs:20
── src/old.rs → src/new.rs  1 hunk  +1 ──────────────
   +    src/new.rs:4
── Cargo.lock  +2 -1 ────────────────────────────────
```

- **Dividers** are drawn like the commit log's (`ui.picker.divider`, else `ui.text.inactive`, else
  `comment`), with the file's counts: hunks, lines added and removed and, in the uncommitted
  changes, how many hunks are staged and unsaved. Zero counts are left out. A renamed file shows
  `old → new`; a new, deleted or untracked file says so: `(new)`, `(deleted)`, `(untracked)`.
- **Files without hunk rows** are a divider alone: [lockfiles](#lockfiles), with their counts,
  last; binary files, `(binary)`; files without changed lines (an empty new file, a change of
  mode), `(new, empty)` or `(no lines changed)`. The cursor stops on these dividers, which are
  drawn with its `>` marker when it is on them, and Enter opens their diff.
- **The `edit` column** says what a hunk does, `-` in the color of `diff.minus` and `+` in the
  color of `diff.plus`, as the signs of the diff view:

  | Mark | The hunk |
  | --- | --- |
  | `+` | only adds lines |
  | `-` | only removes lines |
  | `-+` | removes and adds lines |
  | `++` | is in a file that is created (new or untracked) |
  | `--` | is in a file that is deleted |

  In the uncommitted changes it comes after the `S`/`M`/`•` marks of where the change is.
- **Rows** say where the hunk is, `src/main.rs:12-14` (removed lines: the line before them).
  Files are sorted by path, lockfiles last, and hunks by line.

| Keys | Action |
| --- | --- |
| `j`/`k` (and the other movements) | Move from hunk to hunk, skipping the dividers of files that have hunk rows. |
| `w`, `b` | The first hunk of the next file; the first hunk of the file the cursor is in, or of the previous file when it is there already. They don't wrap around. |
| `s` | Filter: a hunk matches by its row (`src/main.rs:12-14`), so a query matching a path lists all the hunks of that file. A divider is listed while any of its hunks match, and hidden otherwise; the rows stay in their order. `%edit ++`, and `%marks S` in the uncommitted changes, filter by the other columns. |
| `Enter`, `C-g` | The diff of the file at the hunk, where `n`/`N` go through the hunks of every file of the list. On a divider without hunk rows: its diff. |
| `<`, `>` | The file of the hunk or file divider under the cursor as it was before, after the commit or range ([a file as it was](#a-file-as-it-was)); on the uncommitted changes, `>` is the file itself and `<` its version in HEAD. Binary files say so in the status line. |

The preview shows the hunk with a few lines of context, under its place, its counts and, in the
uncommitted changes, its marks: `src/main.rs:5 · +1 -1 · staged`. A divider's preview shows the
first hunk of its file.

### Limitations

- Merge commits are compared with their first parent only. In a range, the same goes for the
  parent of the oldest commit; the changes a merge brought in are part of the combined change,
  because they are in the newest commit.
- `Enter` in the diff opens the file as it is now in the working tree, so the line it jumps to may
  have moved since the commit. Files deleted since then can't be opened.
- Only the history of HEAD is listed, sorted by commit time within each section; there's no graph.
- The upstream is found with the default fetch refspec of its remote
  (`refs/heads/*:refs/remotes/<remote>/*`) when the configuration of the repository can't be
  trusted (workspace trust).
- The base branch is guessed by name, not by looking for the branch the current branch was
  created from.
- Queries with a negation (`!word`) match dividers: they are listed, but the cursor still skips
  them.
- In a shallow clone, the oldest commit can't be shown: its parent isn't in the repository.

### Ideas

- ~~List the commits that changed the current file~~: `%` then `space L`, the
  [file history](#file-history), or `%` in the line history.
- Show the commit message and stats in a preview.
- Pick another branch.

## Line history

"Who changed this line, and why": the [commit log](#git-commit-log), showing only the commits
that changed the cursor's line, or the selected lines, like `git log -L`. It looks and works like
the commit log: the same columns, branch sections and dividers, modal keys and side by side diff.

```
   commit    date       author    summary
 > ...                            Uncommitted changes
── main (unpushed) ─────────────────────────────────
   d4e5f6a7b 2026-11-12 Ana       Handle empty input
── origin/main ─────────────────────────────────────
   a1b2c3d4e 2026-10-02 Bruno     Parse the header once
   9f8e7d6c5 2026-09-14 Ana       Add the parser (added)
```

### Usage

| Keys | Action |
| --- | --- |
| `space L`, `:line-history` | Open the line history of the cursor's line in normal mode, or of the lines every selection covers (several selections make several ranges). When the selections cover every line (`%` then `space L`), the [file history](#file-history) opens instead. |
| `:file-history` | Open the file history, whatever is selected. |
| `%` | Switch to the file history, and back (see [below](#file-history)). |
| `<`, `>` | The followed file as it was before, after the commit, at the followed lines ([a file as it was](#a-file-as-it-was)). |
| `Enter` | The side by side diff of the file in that commit, at the hunk that changed the lines (the first one, when several did). `n`/`N` go through that commit's hunks of this file. `q`/`Esc` close the diff and come back to the line history. On the uncommitted changes: the diff of the file against HEAD (the buffer, with its unsaved edits), at the lines. |
| `o` | The whole commit: its list of changes, as `Enter` in the commit log. On a range, the list of the range; on the uncommitted changes, their list. |
| `Enter` on a range (`v`, `w`/`b`, `A-s`...) | The combined change of the file over the range (the [range rules](#ranges) of the commit log), at the first hunk that touches the lines as they are in the newest commit of the range. |
| `Enter` in the diff | Open the file as it is now, at the hunk, dropping the line history. |
| `s`, `j`/`k`..., `v`, `A-v`, `w`/`e`/`b`, `S-Down`/`S-Up`, `A-s`, `Esc`, `q` | As in the [commit log](#usage-1). |

- **Rows**: the commits, newest first in the sections of the commit log (`B (unpushed)` or
  `B (unpushed · no upstream)`, `B`, the base branch, with the same rules); the last one, which added the lines, is marked `(added)`.
  The first row is the uncommitted changes when any of the lines has uncommitted changes, staged
  or not, saved or not.
- **Prompt row**: what's followed and the count: `src/main.rs:12-14 · lines · 7 commits`. While it
  searches it says how far it is: `searching… 1,240 commits` (the commits looked at). Several
  ranges read `src/main.rs:3,12-14`. `?` lists the keys.
- **Preview**: the hunks of the commit that touched the lines, each under its place and counts
  (`src/main.rs:12-14 · +3 -1`) with a few lines of context, as the lists of changes preview
  hunks.
- **No picker**, but a message, for a buffer without a file, a file outside a git repository, or
  one git doesn't track (or that has no commit yet). When none of the lines is committed (they were
  all added since HEAD), the prompt row says `these lines aren't committed yet` and the only row
  is the uncommitted changes.

### From the buffer to HEAD

The lines are those of the buffer, which may differ from HEAD. They are mapped to their place in
HEAD through the buffer's diff against HEAD, the one the gutter shows, the same way they are
mapped from a commit to its parent (below). A line edited since HEAD is followed into the line it
replaced; lines only in the buffer have no history and are left out (the uncommitted changes row
still shows them).

### Following the lines back

From HEAD, each commit's diff of the file against its parent maps the lines to the parent, as
`git log -L` does:

- a line the diff doesn't touch keeps its place, shifted by the lines added and removed above it;
- a range that starts or ends inside a hunk starts or ends with the hunk's old lines, so lines a
  commit rewrote (edited, split, joined) are followed into the lines they replaced;
- lines a commit added (a hunk without old lines) stop there: that commit is where they come from,
  marked `(added)` when a whole range ends there;
- a commit is listed when its diff touches the lines: replaces or adds some of them, or removes
  lines between two of them (not lines right above or below them);
- ranges that meet are merged, as git merges them.

The walk ends when every line has reached the commit that added it, without looking at the older
history. **Renames** are followed: when a commit's parent doesn't have the file, the parent's
version is found by rename detection (the one of the lists of changes, 50% similarity), and the
lines are followed under the old path from then on. A commit whose rename didn't change the lines
isn't listed.

**Merges** follow the rule of `git log -L` without `--first-parent`, which simplifies the history
of the lines as `git log <path>` simplifies a file's: when the lines are the same in one of the
parents (the first such parent, in order), the merge isn't listed and only that parent is followed;
when every parent's diff touches them, the merge is listed and each parent is followed with the
lines mapped to it. A listed merge is previewed and diffed against its first parent, like the commit
log does.

### Performance

`git log -L` walks the whole history before printing anything, so line history has its own walk
with gix, which lists commits as it finds them:

- **The picker opens at once**, with the uncommitted changes when they're there, and fills as
  commits are found, newest first. The walk runs on a thread of its own; the prompt row shows
  its progress.
- **A commit costs a lookup of the file in its tree**: when the file is the same blob as in the
  parent, the lines pass on without reading anything. Only the commits that changed the file are
  read and diffed.
- **It stops at the origin**, once every line reached the commit that added it.
- **Closing the picker stops it**: the walk checks after each commit whether its picker is still
  open, so nothing goes on in the background after it closes (with `q`, `Esc`, or opening a file
  from a diff on top of it).
- Commits are taken by section (unpushed, pushed, base branch), then newest first, so that a commit
  comes after its children and the lines a commit gets from all its children are known when it's
  looked at. Finding the commits of the first sections takes a walk of the branch's own commits,
  as in the commit log; the base branch's section needs none.
- Everything is in memory and goes when the picker closes: no cache, no file written.

Measured in a debug build, on repositories made by the tests' generator (`repo_gen.rs`), following
a whole file that one commit in 25 changes: with 20,000 commits, the first commit is listed after
20-35 ms and the walk ends after about 1 s (800 commits listed); with 50,000 commits, after about
25 ms and 2.3 s (2,000 listed). Closing the picker stops the walk within about 15 ms.
The [file history](#file-history) of the same file, which reads only the commits that changed it:
with 20,000 commits, first commit after about 25 ms, walk ended after 0.5 s (line history of all
the lines, measured the same day: 40 ms and 0.8 s); with 50,000 commits, 40 ms and 1.6 s (line
history: 60 ms and 2.1 s).

### Limitations

- The lines followed are a snapshot of the buffer when the picker opens: edits after that don't
  change the list.
- A commit dated before one of its children (clock skew) can be looked at before that child's
  lines reach it; those lines are then not followed further.
- When two sides of a merge renamed the file differently, the lines are followed under the path
  of the first side that reaches the common ancestor.
- In a shallow clone, the oldest commit is marked `(added)`: its parent isn't in the repository.
- A listed merge's preview and diff are against its first parent, which may not show the change
  that came from another side (the preview then says so).
- Resuming the picker (`space '`) after closing it shows what was found until then: the search
  isn't resumed.
- `Enter` in the diff opens the file at its path in that commit; if the file was renamed since,
  it opens the old path, which no longer exists.

### File history

`%` in the line history switches to the history of the whole file: every commit that changed it,
like `git log --follow <path>`, in the same picker, with the same rows, sections, keys and diff.
`%` again goes back to the lines. `%` then `space L` (any selections that cover every line) and
`:file-history` open it directly; from there, `%` is the line history of all the lines.

```
src/main.rs · file · 23 commits
```

- **What's listed**: every commit that changed the file, whether the change is still there or
  not (the line history of all the lines misses a line added and then removed again). Renames are
  followed (the same rename detection, 50% similar), and the commit of a rename is listed, even
  when it didn't change the text (its preview says so). The commit that created the file is
  marked `(added)`. A file that was deleted and added again has its whole history: the commit
  that deleted it is listed, marked `(deleted)`, and the walk goes on before it to the file's
  first life and its own `(added)`.
- **Merges** follow `git log <path>`'s default simplification: a merge whose file is the same as
  one of its parents' (same path, same content) isn't listed and only that parent is followed (the
  first such parent); a merge whose file differs from every parent's is listed, and each parent
  is followed. The list is then the one `git log --format=%s -- <path>` prints, renames aside.
- **The uncommitted row** is there when the file has uncommitted changes anywhere (the buffer
  against HEAD, saved or not).
- **Prompt row**: `src/main.rs · file · 23 commits`, with its progress while it searches.
- **`Enter`** opens the commit's diff of the file at its first hunk; **the preview** shows all the
  commit's hunks of the file. `o`, ranges, `C-y` (the file's path), `<`/`>` work as in the line
  history.
- **Switching** keeps the query, and puts the cursor on the same commit when the other list has
  it (else at the top); a selected range stays when both its ends are in the other list, else it
  collapses to the cursor. When the other list is still being walked, the cursor goes there as
  soon as the commit arrives, unless a key moved it first.
- **Each mode keeps its walk**: the first `%` starts the other mode's walk; switching back shows
  its rows as they were, and the walk of the mode not shown waits until it's shown again. Both
  stop when the picker closes.
- **Cost**: a commit costs a lookup of the path in its tree and its parents' trees; only listed
  commits are read and diffed, and rename detection runs only where a commit has the file and its
  parent doesn't. Unlike the line history, the walk doesn't stop at the commit that created the
  file: it goes through the history behind it, to find an earlier life of the file.

## A file as it was

`>` opens the file as it was after a commit, `<` as it was before it, in a buffer of its own:
read-only, with the commit's changes marked. They work wherever a commit's change of a file is
shown:

| Where | `>` (after) | `<` (before) |
| --- | --- | --- |
| A [list of changes](#lists-of-changes) of a commit or a range, on a hunk or a file's divider | the newest commit's version, at the hunk | the version in the first parent of the oldest commit, at the hunk there |
| The list of the uncommitted changes, and their row in the histories | the file itself (its buffer), at the hunk | the version in HEAD |
| The [diff](#side-by-side-git-diff) of a commit or a range | at the current hunk | at the current hunk |
| The [line history](#line-history) | the followed file under its path in that commit, at the followed lines | its version in the first parent, at the lines there |
| The [file history](#file-history) | at the commit's first hunk | at the first hunk |

A range is from the first parent of its oldest commit to its newest commit, as its diff is; a
merge's "before" is its first parent. A file renamed by the commit opens under its old path for
`<`.

- **The buffer** is named `path @ hash`: `src/main.rs @ a1b2c3d`, the hash of the version shown
  (the parent's for `<`), abbreviated as git abbreviates it. The name is the one of the statusline,
  the buffer picker, the bufferline and `:ls`. The same file at the same commit opens the same
  buffer: a second press focuses it.
- **It opens in the window of the documents**, and the lists or the diff it was opened from are
  put aside, not closed: **`q`** (in normal mode), `:q`, `:q!` or `:bc` on it, while you look at
  it, close it and bring them back as they were, cursor and all.
- **Leaving it for good drops them**, quietly, their walks stopped as when a list closes: as soon
  as no window shows it (another buffer took its window, with `ga`, `:bn`, the buffer picker or
  `:o`, or its window closed), or when it closes any other way (`:bco` from another buffer,
  `:bca`). A list or the diff can never come back over other work. It stays in the
  buffer list after you switch away, and closing it later brings nothing back. A split showing it
  keeps them waiting, and so does a screen covering its window.
- **Read-only**: insert mode is refused before it starts (`i`, `a`, `I`, `A`, `o`, `O`, `c`, and
  `.` repeating one of them): the mode stays normal, nothing is typed or recorded, and a playing
  macro stops there. `p`, `d`, `r`, formatting, `:w` and `:w path` are refused too, with
  `src/main.rs @ a1b2c3d is a past version: it can't be edited` (or `can't be written`). Yanking,
  selections, search and jumps work. `C-y` yanks `src/main.rs:12-14 @ a1b2c3d`.
- **Marks**: the lines the commit added or changed (after), or the lines it then removed or
  changed (before), are marked as [watch mode](#watch-mode) marks its changes (`┃` and `▔` for
  removals, the `diff.watch.*` scopes); a range marks its combined change. The git gutter is off.
  `]g`/`[g` go from one marked change to the next. `n`/`N` stay the search keys.
- **Highlighting** is the language of the path. It has no file: no language server, no Codex, no
  watch mode, no editorconfig, and nothing is written to disk or cached.
- **Errors** open nothing and say why in the status line: the file isn't in that commit (`<` on a
  created file, `>` on a deleted one, `<` on a root commit), is binary, is larger than 16 MiB, or
  git can't be read.

### Limitations

- The buffer is a snapshot: closing it forgets it, and it isn't restored with a session.
- A text that isn't UTF-8 is treated as binary.
- `n`/`N` don't go through the marked changes (they stay the search keys of a text buffer);
  `]g`/`[g` do.

## Uncommitted changes, live

The [commit log](#git-commit-log) starts with a row for what isn't committed yet, above the first
divider: `Uncommitted changes (3 files, 1 unsaved)`. Enter on it lists every change that isn't
committed, in the shape of the [lists of changes](#lists-of-changes), one row per hunk under a
divider per file, with where the change is:

```
   marks edit change
── notes.md (untracked)  1 hunk  +20 ────────────────
    M    ++   notes.md:1-20
── src/lib.rs  1 hunk  +1 -1  1 staged ──────────────
   SM    -+   src/lib.rs:3
── src/main.rs  2 hunks  +4 -1  1 staged  1 unsaved ─
   S     +    src/main.rs:12-14
    M•   -+   src/main.rs:40
── src/new_idea.rs (untracked)  1 hunk  +6  1 unsaved
     •   ++   src/new_idea.rs:1-6
── Cargo.lock  +340 -12 ─────────────────────────────
```

- `S`: the change is in the index (staged).
- `M`: it is in the file on disk and not in the index (unstaged).
- `•`: it is in the buffer and not on disk yet (unsaved).

A hunk has any combination of them: staged, changed again on disk since, and edited again in its
buffer is `SM•`. The hunks are those of the [side by side diff](#side-by-side-git-diff): HEAD
against the buffer of the file when it is open, with its unsaved edits, else against the file on
disk. So it doesn't matter who made a change: you, a formatter or an agent, written or not. A
buffer whose file has no other change (or isn't on disk yet, or is ignored by git) lists its
unsaved edits against the file on disk. Lines are those of the buffer when it is open, as in the
right side of the diff.

The list is a modal picker like the log, with the keys of the
[lists of changes](#lists-of-changes): `j`/`k` move, `w`/`b` jump between files, `s` filters (by
the `change` column; `%marks S` by the marks). The preview draws the hunk with a few lines of
context. Rows are sorted by path, then by line, with lockfiles last.

- **Enter** opens the diff of the file at that hunk (on a divider without hunk rows, its diff), where `s`/`u`/`r` stage, unstage and revert it
  ([hunk actions](#stage-unstage-and-revert-hunks)) and `n`/`N` go through the hunks of every file
  of the list.
- On a change that is only in the buffer (`•` alone), Enter opens the buffer at its first line
  instead, closing the log.
- `C-s`, `C-v` and the like open the file at the change, closing the log.
- `>` opens the file itself (its buffer), `<` its version in HEAD, at the hunk or file divider under
  the cursor ([a file as it was](#a-file-as-it-was)). Binary files say so in the status line.

The prompt row says how much there is: `Uncommitted changes: 6 changes in 5 files, +80 -31, 2
unsaved` (a file without hunk rows is one change). The totals follow the list as it changes.

While the commit log, or anything opened from it, is open, the working tree is watched, and what
is on screen follows it:

- the count of the first row;
- the list of uncommitted changes, also while buffers are edited: the cursor stays on the same
  hunk (the same file and line), or on the first change of the same file, or at the same place
  when the file is gone; and its totals on the prompt row;
- the diff of an uncommitted file: the line at the top of the screen stays there, and so does the
  horizontal scroll. A diff with no changes left stays open, empty, with `no changes` in the
  footer;
- the log itself when HEAD moves (a commit, a checkout, a reset), with the cursor on the same
  commit;
- the open buffers of the files that changed, with the rule of
  [files changed on disk](#files-changed-on-disk).

The watch covers what git doesn't ignore (`.gitignore` files at any depth, `.git/info/exclude`, the
global excludes file), plus `HEAD`, the index and `logs/HEAD` in the git dir. A nested repository
(a directory holding a `.git` file or directory: a submodule, a repository cloned inside this one)
is left out, as git leaves its files out of this repository's status: it isn't walked, and changes
inside it are dropped; its own entry (created, removed, renamed) still counts. How the tree is
watched depends on what the platform's file watching can do:

- **One watch per directory** (inotify on Linux, and every backend but FSEvents), so `target/` or
  `node_modules/` cost nothing. The walk that places them runs in the background, on the
  watcher's thread: opening the log never waits for it (in a release build on Linux, about
  75 ms for 400 directories, 1.3 s for 15,000). A file changed in a directory the walk hasn't reached yet
  isn't missed: the walk reports what was modified since the watch started, and the views
  refresh once with it.
- **One recursive watch on the root** (FSEvents on macOS), which watches a whole tree for the cost
  of one watch, so there is no walk at all; events from ignored directories are dropped by the
  same rules. A watch per directory would restart FSEvents' stream for every directory watched.

Changes are applied 200ms after the last one (at most a second after the first, when they never
stop). The watch stops when the last of these views closes.

### Lockfiles

In the lists of changes, of a commit or uncommitted, lockfiles are never hidden, but each is
a divider alone, without hunk rows, with the lines it adds and removes, after the other files:

```
── src/main.rs  1 hunk  +2 -1 ───────────────────────
   -+   src/main.rs:12-13
── Cargo.lock  +340 -12 ─────────────────────────────
```

The cursor stops on it, and Enter opens its diff like any file. The other files are sorted by path. Which files are
lockfiles is set by their name in `[editor.changes]`:

```toml
[editor.changes]
lockfiles = ["Cargo.lock", "package-lock.json", "pnpm-lock.yaml", "yarn.lock", "bun.lock",
  "bun.lockb", "poetry.lock", "uv.lock", "go.sum", "Gemfile.lock", "composer.lock", "flake.lock"]
```

A binary lockfile (`bun.lockb`) shows `(binary)` instead of counts.

### Limitations

- The uncommitted changes are one row per hunk, but a hunk is still staged whole, from its diff.
- The changes of a commit or range are read when the list opens, all of them before it shows,
  in the background: 2,000 changed files take about a quarter of a second (in a release build),
  a range of tens of thousands a few seconds, during which the log stays usable. They don't
  stream in as they are read. The uncommitted changes are still read on the main thread when
  their list opens (they are refreshed in the background).
- The cursor never rests on the divider of a file that has hunk rows, as in the commit log: the
  file's first hunk is where `w`/`b` go, and Enter there opens the diff at it.
- A buffer with unsaved edits is listed by its path: a buffer without a file (a scratch buffer)
  isn't.
- Only the commit log's views update live. The changed files picker (`space g`) and `space =` don't,
  and the changes of a commit don't need to.
- A directory that a `.gitignore` edit stops ignoring isn't watched until it is created again
  (with a watch per directory).
- Symlinked directories are not followed.
- A change inside a submodule or another nested repository isn't seen live. Its files aren't part
  of this repository's status either, but a submodule as a whole is (new commits, a dirty
  checkout): that shows at the next refresh another change brings, or when the log opens again.
  With a watch per directory, a directory whose `.git` is removed is watched again only when the
  watch restarts.

## Stage, unstage and revert hunks

In the diff of a file of the working tree (the [uncommitted changes](#uncommitted-changes-live) of
the commit log, `space =`, `C-g` in `space g`), the current hunk, or the whole file, can be staged,
unstaged and reverted:

| Keys | Action |
| --- | --- |
| `s`, `S` | Stage the hunk, the file (`git add`; a deleted file is staged as deleted) |
| `u`, `U` | Unstage the hunk, the file (back to its version in HEAD; a new file becomes untracked) |
| `r`, `R` | Revert the hunk, the file, to its version in the index |

The footer shows the state of the current hunk, `hunk 2/5 staged`, and `?` lists the keys. On the separator
between the two sides, a staged hunk is marked `┃` and a partly staged one `╏` (the colors of
`diff.plus` and `diff.delta`), and the background of a staged hunk is quieter.

- **Staging** changes no text, so it is not part of undo: `u` is its inverse. Each action writes
  one entry of the index, with the git CLI (`git hash-object`, `git update-index`), from the texts
  the diff shows: the hunk is applied to the index version, never as a patch, so it can't fail on
  context. Git doesn't run the filters or the fsmonitor of the repository's configuration: the
  conversion to what is stored (like `core.autocrlf`) is done by the same code as the reads, with
  the same workspace trust rules (`:workspace-trust`).
- **Reverting** is an edit: the file's buffer (opened in the background if it isn't open) gets one
  transaction, and is written. `u` in that buffer undoes it, and a whole file is one undo step.
  It goes back to the index, like `git restore`: what is staged is kept, so a staged hunk has
  nothing to revert (`The hunk is staged: unstage it first`).
- An **untracked file** has no version to go back to: reverting it deletes it, after asking
  (`Delete untracked x.rs? (y/n)`: `y` deletes it, any other key keeps it), since git can't bring
  it back.
- A buffer with unsaved changes can't be staged or reverted (write it first): the diff shows the
  buffer, which is not what is on disk.
- After an action the diff is built again at once; in the commit log it also follows changes made
  from elsewhere, like `git add` in a terminal.

`n`/`N` go through the hunks of every file of the entry the diff was opened from: the uncommitted
changes, a commit, or a range of commits. Past the last hunk of a file, `n` opens the diff of the
next file at its first hunk (`N`: the previous file at its last hunk), and the cursor of the list of
files follows. At the end of the list they go around to the first (last) file. Lockfiles and files that can't be shown (binary) are
skipped.

### Limitations

- A hunk is staged whole. When the index has part of a hunk's change, the hunk is partly staged,
  and `s` stages the rest.
- The diff is HEAD against the working tree, so a change that is staged and then undone in the
  working tree has no hunk (`U` unstages it).
- Reverting a renamed file reverts its new path only.
- Symlinks and submodules can't be staged.

## Files changed on disk

Open buffers are compared with their file when it matters, without a background watcher:

- after switching to another buffer (`ga`, the buffer picker, `:bn`, a jump, a split that shows
  another buffer...);
- when the terminal regains focus, and when going back to the editor from the
  [terminal](#terminals) (the mod, a click, `vx`);
- right before writing (`:w`, `:wq`, `:x`, `:wa`, auto-save);
- while the [uncommitted changes](#uncommitted-changes-live) are watched, on every change of a
  file.

Every open buffer is checked on focus; the other cases check the buffers concerned. What happens
depends on the buffer:

| The buffer | What happens |
| --- | --- |
| has no unsaved changes | It is reloaded silently, as one undoable step (`u` brings the old text back). Cursors and selections are mapped through the change, so they stay on the same text when it is still there |
| has unsaved changes | The statusline warns once, `<file> changed on disk`. `:write` (and `:wq`, `:wa`...) refuses with the same message until `:reload` (the disk wins, undoable) or `:write!` (the buffer wins) |

**The git gutter's base** (the file at `HEAD`) is read again at the same moments as the disk check,
when the editor gets the focus back, and when `HEAD` moves under a watcher of the working tree
(see [Watch mode](#watch-mode)). A commit made by another program (an agent, say) moves `HEAD`
without changing the file, so without this the gutter would keep showing as uncommitted what was
just committed. The bases of the open files are read in the background and replaced only when
they differ (`vortex-term/src/handlers/diff_base.rs`).

A change is a change of content: the modification time and size are compared first, and when they
differ the file is read and hashed, so `touch` or a checkout that rewrites the same bytes changes
nothing. A file that was deleted is left alone (writing creates it again), and so is a buffer
whose file didn't exist when it was opened.

### Limitations

- Nothing is checked while Vortex is focused and idle, unless the uncommitted changes are watched:
  the check comes with the next buffer switch, focus or write.
- Terminals that don't report focus (or tmux without `focus-events on`) only get the checks on
  switching and writing.
- Writing a buffer to another path (`:w other.txt`) doesn't check that path.

## Conflict diagnostics

The conflict blocks git writes into a file it couldn't merge are diagnostics, of their own
severity, `conflict`:

```
fn main() {
◆   <<<<<<< HEAD                  └─ Conflict: HEAD vs feature-x
        let a = 100;
    ||||||| 1a2b3c4               (with merge.conflictStyle diff3 or zdiff3)
        let a = 1;
    =======
        let a = 10;
    >>>>>>> feature-x
}
```

- **Only in unmerged files**: those git reports as unmerged (with conflict stages in the index,
  as `git status` lists them under "Unmerged paths"). Docs and test fixtures with marker-like
  lines aren't flagged, and neither is a file once it is `git add`ed.
- **One diagnostic per block**, from the `<<<<<<<` line to the `>>>>>>>` line, with the labels of
  the markers: `Conflict: HEAD vs feature-x` in a merge, `Conflict: HEAD vs 1a2b3c4 (Add the
  cache)` in a rebase or cherry-pick (`ours`/`theirs` when a marker has no label). Markers are at
  the start of a line, at least 7 characters long (longer with the `conflict-marker-size`
  attribute), and only complete blocks count.
- **Above errors**:
  - The gutter shows `◆` on the block's first line.
  - `space d` and `space D` list conflicts first (severity `CONFLICT`, source `git`).
  - `]d` and `[d` go to them, selecting the whole block.
  - The diagnostic shows inline like the others, and `conflict` passes every minimum-severity
    filter (`[editor.inline-diagnostics]`, `end-of-line-diagnostics`).
- **`space D` also lists the conflicts of the unmerged files that aren't open**, read from the
  file on disk. Enter opens the file with the block selected.
- **Statusline**: `conflict` is a severity of the `diagnostics` and `workspace-diagnostics`
  elements (`◆ 2`), and is in their default lists: `["warning", "error", "conflict"]`. The
  workspace count includes the unmerged files that aren't open.

### Live

- **On every edit** of an unmerged file, its blocks are found again in the text, so deleting the
  markers of a block clears its diagnostic at once (and `u` brings it back).
- **Which files are unmerged** is read from git's index:
  - when a file is opened, and after switching buffers;
  - when the terminal regains focus, and when going back to the editor from the
    [terminal](#terminals), with the [disk checks](#files-changed-on-disk);
  - while the [uncommitted changes](#uncommitted-changes-live) are watched (the commit log or a
    diff view is open), on every change of the repository: a merge, rebase or cherry-pick that
    starts or ends shows up at once;
  - when `space D` opens.

The repositories looked at are those of the working directory and of the open files. There are
no commands to take one side: a block is resolved by editing it (`:practice multi-cursor` has an
exercise).

### Theme

| Scope | Falls back to | Used for |
| --- | --- | --- |
| `conflict` | `error` | the gutter symbol, the statusline count, the pickers' severity column, the popup at the cursor |
| `diagnostic.conflict` | `diagnostic.error` | the text of the block |
| `conflict.diagnostic.inline` | `error.diagnostic.inline` | the inline message |

The default theme, `vortex`, underlines the text of a block twice (`diagnostic.conflict`); with
the other bundled themes conflicts look like errors with their own gutter symbol.

### Limitations

- A block missing a marker (half resolved, with the `=======` or a `>>>>>>>` line left) isn't
  reported: only complete blocks are.
- A conflict without markers (binary files, a file modified on one side and deleted on the
  other) has no diagnostic and no row in `space D`.
- While Vortex is focused and idle, with no live view open, a merge started from another terminal
  shows up with the next buffer switch or focus. A merge run in a [terminal](#terminals)
  shows up when going back to the editor.
- Nested repositories (a submodule inside the working directory) are only looked at for the files
  open in them, when no file of the outer repository is.

## Staged files in the changed files picker

Upstream's changed files picker (`space g`) only lists unstaged changes, so files disappear from it
as soon as they are `git add`ed. In this fork it lists every change compared to HEAD, like
`git status`, staged or not:

- new files that are staged are listed as `+ added` (unstaged ones stay `+ untracked`);
- staged renames (`git mv`) are listed as renamed;
- a file that is staged and then changed again is listed once;
- a file that is added and then deleted from disk is not listed, since it matches HEAD again.

## File tree overlay

A file tree that looks and works like the file picker (`space f`): the same overlay, the prompt line
on top, the rows of the tree on the left and a preview of the selected file or directory on the
right. It is built on Vortex's own picker, so the overlay, the prompt and the preview are the
picker's. Like the file picker it hides the preview on narrow screens (below 73 columns), where the
rows get the whole width; `C-t` hides and shows the preview.

The tree is rooted at the workspace root (the git repository holding the working directory, like
upstream's file explorer picker). Directories come first, then files, in the order of their names
regardless of case. Each row shows the indentation (two spaces per level), `+` for a collapsed
directory and `-` for an expanded one (a blank for a file), and the name, with a `/` after the name
of a directory. The `.git` directory is never listed. Files and directories ignored by git
(`.gitignore` files, including nested ones and the ones of parent directories,
`.git/info/exclude` and the global excludes file) are shown dimmed instead of hidden, or are left
out with `hide-gitignored`. The file of the current buffer is shown in bold. There are no icons.

Files changed in git are marked like in VS Code's explorer: the name takes the color of the change
and a letter follows it, `M` modified, `A` added (staged), `U` untracked, `R` renamed and `!` in
conflict. Directories holding changes, deleted files included, show a `●` in the color of their
most important change (conflict, then modified, deleted, renamed, added, untracked).

In this fork the tree replaces upstream's file explorer picker on `space e` (and takes `space E`).
The picker is still on `space .` (current buffer's directory) and in the command palette
(`file_explorer`).

### Usage

Vortex pickers send the letters typed to their prompt, but the tree needs them as keys, so it uses
the modes of the picker (`Picker::with_modes`, which the [commit log](#git-commit-log) uses too).
In normal mode (the one it opens in) the keys move in the tree and act on its entries, and the
other letters do nothing; `s` enters filter mode, where the keys go to the prompt. The prompt shows its cursor in filter mode only.

| Keys | Action |
| --- | --- |
| `space e` | Open the tree at the workspace root, with nothing expanded. |
| `space E` | Open the tree expanded down to the file of the current buffer, with the cursor on it. |
| `j`/`k`, arrows, `C-n`/`C-p`, `Tab`/`S-Tab` | Move. `C-d`/`C-u`/`PageDown`/`PageUp` move a page, `gg`/`ge` (or `G`), `Home`/`End` go to the top/bottom. |
| `l`, `Right` | Expand a directory (or move into an expanded one), open a file and close the tree. |
| `h`, `Left` | Collapse a directory, or go to the parent directory. |
| `Enter` | Expand/collapse a directory, open a file and close the tree. |
| `A-Enter` | Open a file and keep the tree open. |
| `C-s`, `C-v` | Open a file in a horizontal/vertical split and close the tree. |
| `C-t` | Show/hide the preview. |
| `s` | Filter mode: see below. |
| `a` | Create a file in the selected directory (or next to the selected file). Missing parent directories are created, and a name ending in `/` creates a directory. |
| `r` | Rename. The new name may contain `/` to move the entry to a subdirectory. Changing only the case of a name works on case-insensitive filesystems too. |
| `x`, then `p` | Cut the selected entry, then move it into the selected directory (or next to the selected file). |
| `d`, then `y` | Delete the selected file or directory (directories are deleted recursively). Any other key cancels. |
| `R` | Read the whole tree from disk again. |
| `H` | Show/hide git ignored files for this session. |
| `?` | List the keys in a box over the tree; any key closes it. |
| `Esc` | Clear the filter if there is one, otherwise close the tree. |
| `q`, `C-c` | Close the tree. |

Filter mode, entered with `s`, is the prompt of the file picker: type to filter, edit with the usual
prompt keys, and move with `C-n`/`C-p`/`Up`/`Down`/`Tab`/`S-Tab`. The query is matched fuzzily
against the paths relative to the workspace root, with the same smart case and path scoring as the
file picker, over the whole workspace and not only over the expanded directories. The tree then
shows the matching files and directories with all the directories above them, expanded, in tree
order, with the matched characters of the names highlighted and the cursor on the best match.
`Enter` expands/collapses a directory or opens a file as in normal mode; on a directory that
matched by its name only (nothing in it matches), it clears the filter and opens the directory in
the tree. `Esc` goes back to normal mode
and keeps the filter, so that the keys above work on the filtered tree (collapsing a directory hides
its matches); `s` resumes editing the query; `Esc` in normal mode clears it. With the filter cleared,
the tree is back as it was, with the entry that was selected shown in it.

Files that git ignores are not part of the filter (they are not walked, which keeps `target` and
`node_modules` out of it), hidden files are. The walk of the workspace runs in the background the
first time a filter is typed and is kept until the tree is closed or read again (`R`); until it is
done the tree is shown unfiltered.

Creating, renaming, moving and deleting go through the same code as `:move`, so language servers
are notified (`willRename`, `didCreate`, ...). Open buffers follow renamed and moved files,
including files inside a moved directory. Deleting a file closes its buffers, and deleting is
refused when one of them has unsaved changes. Moves and renames never overwrite an existing file.
The names for `a` and `r` are asked in Vortex's usual prompt on the command line. After an operation
the tree stays open and shows the affected entry with the cursor on it (the filter is cleared if
there was one, so that it can't hide the entry).

The expanded directories are kept while the tree is open, and not between two openings. Directory
listings are kept too: after an operation only the directories whose modification time changed (or
their `.gitignore`'s, with everything below it) are read again. `R` reads everything again. The git
status is read in the background (the same as `space g`) when the tree opens, after each operation
and when a buffer is saved.

### Configuration

```toml
[editor.explorer]
hide-gitignored = false  # hide git ignored files instead of dimming them
git-status = true        # mark files changed in git and the directories holding them
```

The options of the side panel this tree used to be (`width`, `icons`, `auto-reveal`) are still
accepted in a config file and ignored, so that existing configs keep loading.

The commands are `toggle_explorer` (`space E`) and `toggle_explorer_root` (`space e`); they keep the
names they had as the toggle of the side panel, so that existing keymaps keep working.

Theme scopes: `ui.explorer.ignored` (ignored entries, defaults to `ui.text.inactive`, or dim text),
`ui.text.directory` (directories), `special` (the matched characters of a filter), and the scopes
of the file picker for the rest (`ui.text.focus` for the selected row, `ui.background`,
`ui.background.separator`, ...). The git markers use the scopes of the changed files picker:
`diff.plus` (added, untracked), `diff.delta` (modified), `diff.delta.moved` (renamed), `diff.minus`
(deleted) and `diff.delta.conflict` (conflict).

### Limitations

- The tree doesn't watch the disk: files created outside the editor show up when the tree is
  opened again or on `R`. The same goes for the git status after a git command run outside the
  editor (`git commit`, `git checkout`).
- Changes to the global git excludes file or `.git/info/exclude`, and to a `.gitignore` of a
  directory above the workspace root, are only picked up by `R`.
- One entry at a time: there is no multi-selection for moving or deleting several files.
- Deleting is permanent, there is no trash.
- Directories are read on the UI thread. That takes about 1 ms per 1,000 entries (see
  `cargo bench -p vortex-term --features bench --bench explorer`), so only a directory with tens of
  thousands of entries, or a slow network filesystem, pauses the editor noticeably. Filtering
  matches every path of the workspace on each key typed, which the same benchmark measures too.
- Copying files isn't supported, only moving.
- The mouse does nothing in the tree, like in other pickers.

### Ideas

- Copy and paste (`c`/`p`), and a multi-selection for batch moves and deletions.

## Inline git blame

Greyed-out text at the end of a line about the commit that last changed it, GitLens style:

```
  5  line 5 changed by bob    a1b2c3d Bob Smith, 3 days ago • Change line five
 27  brand new line    Not committed yet
```

The commit's short hash comes first, abbreviated as git does (`core.abbrev`, unique in the
repository); lines that aren't committed have none.

Off by default; turn it on with `space B` or in `[editor.inline-blame]` (below).

### Usage

| Keys | Action |
| --- | --- |
| `space B`, `:toggle-inline-blame` | Turn inline blame on or off |
| `blame_line` (command palette, unbound) | Show the current line's blame in the statusline, also when inline blame is off |
| `space i`, `:yank-diagnostic` | Yank the diagnostic under the cursor to the clipboard; with none, and inline blame on, yank the full hash of the line's commit instead (see below) |

### Configuration

```toml
[editor.inline-blame]
enable = true              # default false
show = "cursor-line"       # or "all-lines" (every visible line)
format = "{commit} {author}, {time-ago} • {title}"   # also {date} {email} {body}
delay = 300                # ms the cursor rests on a line before it shows; 0 = at once
```

The variables of `format`: `{commit}` (the short hash), `{author}`, `{email}`, `{date}`
(`YYYY-MM-DD`), `{time-ago}`, `{title}` (the first line of the message) and `{body}` (the rest).
The text before a variable that has no value (`{body}` of a one-line message) is left out with it.

Theme scope `ui.virtual.inline-blame`; themes that don't define it use `ui.virtual.inlay-hint`,
so it looks like inlay hints everywhere. The hash (`{commit}`) has its own scope,
`ui.virtual.inline-blame.hash`, patched over the blame's style (so without it, it looks like the
rest of the blame).

### Yanking the commit hash

`:yank-diagnostic` (upstream's, unbound there) is on `space i` in this fork, "the info under the
cursor". It yanks the messages of the diagnostics under the primary selection, to the clipboard
(`+`) by default, to a register given as its argument (`:yank-diagnostic a`) or typed before the
key (`"a space i`). When there is no diagnostic there and inline blame is on, it yanks the full
hash of the commit of the cursor's line instead, and says so:
`No diagnostic here: yanked the commit a1b2c3d4e5f6… of line 12 to register +`. Diagnostics
(git [conflicts](#conflict-diagnostics) included) always win. On a line that isn't committed,
with blame off or not computed yet, it yanks nothing and the error says why.

### Behaviour

- Shown in normal and select mode only, hidden in insert mode. `cursor-line` shows only in the
  focused view; the diff viewer never shows it.
- New and edited lines, unsaved ones included, show "Not committed yet", and so does every line of
  a file that is in a repository but not committed. Files outside a repository, scratch buffers
  and empty lines show nothing.
- The blame of a file is computed in the background (at most one computation per file and two
  at once) and cached per document. It's refreshed on save, `:reload`, terminal focus and when
  turned on; a refresh only reads `HEAD` (~0.3 ms) unless a commit was made, and then it also
  updates the diff base so the git gutter follows external commits (the base is also read again on
  its own, see [Files changed on disk](#files-changed-on-disk)).
- Commits listed in [`.git-blame-ignore-revs`](.git-blame-ignore-revs) at the root of the
  working tree, or in a file named by git's `blame.ignoreRevsFile` setting, are passed over like
  `git blame --ignore-revs-file` does: their lines show the commit their parent blamed them on
  (so the rename commit never shows, see [History](#history)). A line is matched to the parent's
  line at the same offset within its hunk; lines a listed commit added beyond what it replaced
  stay on it (`vortex-vcs/src/git/blame/ignore_revs.rs`).
- Cost (release build, measured on upstream's full history): `vortex-term/src/commands.rs` before
  it was split into `commands/`, 7,273 lines touched by 1,141 commits, takes 1.5 s; small files
  3-160 ms. It depends on the file's history, not its size. Showing a line is a lookup (~0.4 µs).
  `cargo bench -p vortex-vcs --features git --bench blame`.

### Limitations

- In a debug build blame takes ~6x longer than release (`commands.rs` before the split: ~9 s; the
  crates it spends its time in are optimized even in debug builds via `[profile.dev.package]`,
  otherwise it would be ~2 minutes). The editor stays responsive meanwhile.
- After a commit made outside the editor, blame updates on the next save, `:reload` or terminal
  focus, not by itself.
- Blame is for the committed file at `HEAD`; staged-but-uncommitted lines show "Not committed yet".
- A change to the ignored revisions applies to blames computed after it: the next commit, or a
  file opened afterwards.

## `x` on an empty line

Upstream's `x` (`extend_line_below`) on an empty line selects that line and the next one
([helix-editor/helix#3077](https://github.com/helix-editor/helix/issues/3077)): the cursor on an
empty line already covers the whole line (its line ending), so `x` takes the line as selected and
extends. That breaks `xd` and `<count>x` (with relative line numbers, `3x` should select 3 lines).
In this fork `x` selects only the empty line, `3x` selects exactly 3 lines starting at it, and
pressing `x` again extends by one line as usual (`xx` selects 2 lines, `xxx` 3).

- It works for each cursor, so multiple cursors can be on empty and text lines at once. Lines with
  only whitespace are text lines, and `X`, `extend_line_above` and `extend_line` are unchanged.
- An empty line selected by `x` can't be told from a cursor on it, so `x` remembers the selection
  it set (`vortex-term/src/handlers/line_select.rs`) and forgets it on any other selection change or
  edit: `x`, `k`, `j`, `x` on an empty line selects just that line, but a selection that moved and
  came back is a cursor again. An empty line selected by another command (`X`, for example) is a
  cursor to `x` too.

## A line break is a space you can see

A line break is a character, drawn as a space at the end of its line. Edits treat it that way and
never cross it by surprise: nothing lands at the start of the next line because the cursor was on a
break. Upstream's `p` and `a` on a break put text on the next line.

**The rule.** Acting before the break (`P`, `i`) works at the end of the line's text, right before
the break. Acting after it (`p`, `a`) works after a space: the space becomes real, then the text
follows. `foo` with the cursor on its break and `p` of `bar` gives `foo bar`; `P` gives `foobar`.

- **Selections.** A selection that ends on a break (`x` selects a line with its break) acts after
  a space at the end of its last line. This changes upstream's `xa`, which typed on the next line,
  and this fork's earlier `p`, which pasted before the break with no space.
- **Several cursors** each apply the rule on their own line.
- **No double space.** An empty line gets no space: `p` and `P` put the text on the empty line, and
  `a` types with no space. A line already ending in a space or tab gets no second one.
- **Linewise pastes** (text ending in a newline) still go on the next line. `o` and `O` stay the
  way to open a line.
- **`A` then `a` or `i`.** `A...<esc>` leaves the cursor on the break, so `Afoo<esc>abar` gives
  `foo bar` while `Afoo<esc>ibar` gives `foobar`.
- **End of a file without a final newline** has no break: `a` on the last character works as before.
- `space p`, `space P` follow `p`, `P`. `C-r` in insert mode after `a` pastes after the space.

**The space is real only once text follows.** `a` puts the space in as it enters insert mode, so
you see where your text goes. Leaving insert mode removes every such space that no text followed,
even if you typed and deleted it. The removal is composed into the same pending changes: `a<esc>`
leaves the line as it was, adds no history step and doesn't mark the document modified. Undo takes
back the space and the text in one step, also with `C-r` in insert mode.

**`ms` (surround add)** leaves the leading indentation (spaces and tabs) and the trailing break
outside the pair: `x` then `ms(` on `    let a = 1;` gives `    (let a = 1;)`. With several lines the
pair goes from the first line's text to the last line's text. Each cursor trims its own selection.
A break inside a charwise selection stays inside. A selection of only whitespace wraps whole, still without its final
break, and a lone break gets an empty pair before it. Every pair, `ms<ret>` too.

**`r` keeps line breaks.** `r` on a break does nothing. Over a selection with breaks (`x`, then
`r-`) every other character is replaced. `r<ret>` still turns characters into breaks.

`d` on a break still deletes it, which joins the lines. `c` and `R` on a lone break are unchanged.

The code is `after_line_break` and `append_mode` in `vortex-term/src/commands/mode.rs`, `paste_impl`
in `vortex-term/src/commands/yank_paste.rs`, `replace` in `vortex-term/src/commands/change.rs`,
`surround_add_bounds` in `vortex-term/src/commands/textobjects.rs`, `Document::set_line_end_spaces`
and `remove_bare_line_end_spaces` in `vortex-view/src/document/edit.rs`,
and `enter_normal_mode` in `vortex-view/src/editor/windows.rs`. The tests are
`vortex-term/tests/test/paste_line_end.rs` and `line_break_guard.rs`.

## Saving touches only what you changed

On save, three fixes can run, each when the config or `.editorconfig` asks for it: trim trailing
whitespace, trim extra final newlines, insert a final newline.

- **Only your changes.** In a git repository, trailing whitespace is trimmed only on lines that
  differ from `HEAD` (added or modified, the gutter's hunks). The final-newline fixes apply only if
  the end of the file (its last line with text and the line endings after it) differs from `HEAD`.
  A file not in `HEAD` (new, untracked) or outside git gets the fixes on the whole file.
- **`:w --no-format` writes exactly what you see.** It skips all three fixes, and so do `:wa`,
  `:x`, `:wq`, `:wqa` and the others with the flag. It is the flag, not the `auto-format` config:
  `auto-format = false` doesn't turn the whitespace fixes off. Auto-save writes without formatting,
  so it skips them too (it no longer trims the line you are typing on).
- **The diff is never stale.** The gutter's diff is used when it is of the exact text being saved
  and of the current base. When the gutter's worker lags (it is debounced), the same line diff is
  computed at save, in memory. Save makes no git call and reads no file: the base is the one the
  gutter already holds (read when the file opens, read again when `HEAD` moves). The base is loaded
  even with the diff gutter turned off. A file too large to diff (the gutter's limit) gets no
  fixes, rather than whole-file fixes.
- **Setting.** `[editor] whitespace-fixes = "changed-lines"` (the default) or `"whole-file"`, which
  restores whole-file fixes. `.editorconfig` still decides whether each fix runs; this setting
  decides where.

Formatters could later do the same through range formatting (LSP `rangeFormatting`); this is not
built.

The code is `vortex-term/src/whitespace_fixes.rs`, `DiffHandle::changed_lines` and `diff_base` in
`vortex-vcs/src/diff.rs`, the write paths in `vortex-term/src/commands/typed/write.rs` and the
`whitespace-fixes` option in `vortex-view/src/editor/config/whitespace.rs`. The tests are
`vortex-term/tests/test/whitespace_fixes.rs`.

## Whitespace you can see

Whitespace rendering is off by default (`[editor.whitespace] render = "none"`). Turn it on:

```toml
[editor.whitespace]
render = "all"             # spaces, tabs, line breaks, no-break spaces

# or per kind: "all" or "none" for each
# render.newline = "all"   # line breaks only
# render.tab, render.space, render.nbsp, render.nnbsp
```

| Kind | Default glyph |
| --- | --- |
| line break (LF) | `\n` |
| line break in a CRLF file | `\r\n` |
| tab | `\t`, then `tabpad` (a space) up to the tab's width; `→` for a tab only 1 cell wide, where `\t` can't fit and a lone `\` would look like a stray character |
| carriage return that is not part of a CRLF break | `\r` |
| space | `·` |
| no-break space (`nbsp`) | `⍽` (U+237D, the ISO 9995 symbol for it: a space that isn't a space, unlike `·`) |
| narrow no-break space (`nnbsp`) | `␣` |

The glyphs are strings, set in `[editor.whitespace.characters]`: `space`, `nbsp`, `nnbsp`, `tab`,
`tabpad`, `newline` and the new `crlf` and `cr`. A one-character string works as before. Each must
be non-empty and at most 4 cells wide, `tabpad` exactly 1 cell; the config load checks it.

- **Wider glyphs get their room and never overdraw.** The layout (the document formatter) knows a
  line break's glyph width the way it knows tab widths. End-of-line virtual text (inline
  diagnostics, inline blame, step times) starts after the glyph. A cursor or selection on a break
  covers the whole glyph. Soft wrap moves a word to the next visual line rather than draw a break
  past the edge. Vertical movement and mouse clicks use the same layout. Inlay hints at a line's
  end are inline text before the break, so the glyph follows them.
- **No cost when off.** With rendering off a break is 1 cell, as before.
- **Drawn dim.** `ui.virtual.whitespace` styles every glyph. The vortex theme uses `n_3` for it
  and the phosphor theme `faint`, the indent guides' colors, so dotted indentation and `\n` on every
  line read as quiet background. The contrast test checks a "quiet" bound: visible against the
  background, at most half of `ui.text`'s contrast, no brighter than the indent guide.
- **Where it is drawn:** text documents, the practice buffer and the previews of files in pickers.
  **Where it is not:** terminal windows (their lines aren't text you edit), Codex screens, the hex
  view, the rendered Markdown view, the dashboard, the practice lesson panel, popups, the picker
  list rows and the command line.

The code is `Grapheme::Newline { ending, width }` and `Grapheme::CarriageReturn` in
`vortex-core/src/graphemes.rs`, `TextFormat::line_breaks`, `LineBreakWidths` and the wrap rule in
`vortex-core/src/doc_formatter.rs`, `Document::line_break_widths` and `draws_whitespace` in
`vortex-view/src/document/format.rs`, `WhitespaceCharacters` in `vortex-view/src/editor/config/whitespace.rs` and
`TextRenderer` in `vortex-term/src/ui/document.rs`. The tests are
`vortex-term/tests/test/whitespace_render.rs`.

## Move lines

Moves the lines touched by the selections up or down by one line, or by a count of lines, and keeps
the selections on the moved text. Upstream has no such command
([#2245](https://github.com/helix-editor/helix/issues/2245) was rejected); the usual macro
workaround overwrites registers, misbehaves at the end of the file, loses text with several
selections and drops the column.

### Usage

`M` in normal or select mode enters the sticky *move mode* (like `Z` is for the view), where:

| Keys | Action |
| --- | --- |
| `j`, `down` | `move_lines_down` |
| `k`, `up` | `move_lines_up` |

`3j` moves the lines 3 lines down, as one undo step. The mode stays until `Esc` (in select mode
that `Esc` also leaves select mode, as it does in the view mode), so `Mjjj` moves three times, as
three undo steps. Other keys do nothing in the mode. The which-key popup shows the keys and the
statusline shows `MOV` in place of `NOR`/`SEL`, in the colors of the mode that it was entered from.

There are no Alt or Ctrl keys, they are taken by window managers on some systems. `A-up` and
`A-down` are upstream's `expand_selection` and `shrink_selection` as before. The commands are
static commands, so they can be bound anywhere, for example in `config.toml`:

```toml
[keys.normal]
"C-j" = "move_lines_down"
"C-k" = "move_lines_up"
```

They are also in the command palette, and as the typable commands `:move-lines-down [count]` and
`:move-lines-up [count]` (one undo step too).

### Behaviour

- Every line touched by a selection (`Range::line_range`, so a selection that ends at the start of
  a line doesn't touch that line) moves. Each selection stays on the moved text, with the same anchor
  and head, so the direction and the column are kept.
- Line ranges that overlap or are adjacent are one block, which moves as a whole. Moving a block
  down swaps it with the single line below it. With several blocks every block moves by the same
  number of lines, and the lines between them stay between them. A count of `n` is `n` of these
  moves, in one transaction.
- At the top (bottom) of the file, everything moves by the room the nearest block has, and by
  nothing if there is none: then nothing changes, not even the undo history. The empty line after
  the final line ending is not a line, a cursor on it doesn't move.
- A last line without a line ending stays the last line without one: the line ending is passed on to
  the line that takes its place. `\r\n` files keep `\r\n`.
- No register or the clipboard is used. The lines are moved by a transaction that only deletes and
  inserts the lines that the blocks jump over, so the blocks themselves are not edited and the
  selections of other views on the same file follow them.

### Limitations

- The indentation is not changed to fit the new place of a line.
- If the file has no final line ending, a selection that ends with the line ending of the line that
  becomes the last one is shortened by it, as that line ending is gone.

## Soft wrap for Markdown

Markdown buffers wrap long lines by default: the markdown entry of `languages.toml` has
`soft-wrap = { enable = true }` (prose has long lines; code doesn't). The language's setting wins over
the editor's `[editor.soft-wrap]`, as for any language, so a `config.toml` without `soft-wrap` changes
nothing, and `:set soft-wrap.enable false` doesn't unwrap a Markdown buffer. To turn it off, set it in
your own `languages.toml`:

```toml
[[language]]
name = "markdown"
soft-wrap = { enable = false }
```

Tested in `vortex-term/tests/test/soft_wrap.rs`.

## Selective soft wrap

With soft wrap on, every line wraps to the window. That's right for prose and wrong for tables and
code, whose lines must stay one above the other. So wrapping is selective:

- **Normal text wraps** to the window, as soft wrap does.
- **The lines of some syntax nodes never wrap**: Markdown's tables and code blocks, for example.
  Each stays one visual line and runs past the right edge, as in a buffer without soft wrap.
- **One sideways offset, for the unwrapped lines only.** Moving the cursor right along a wide table
  row scrolls the view sideways to keep the cursor visible: every unwrapped line on the screen
  shifts by the same amount, so the rows of a table stay aligned, while the lines that wrap stay
  put, starting at the left edge. When the cursor goes to a line that wraps, the offset goes back
  to 0 and the tables start at the left edge again: the screen reads as a page whenever you aren't
  working in a wide block. Back in the table, the offset comes back as soon as the cursor needs it.
- With soft wrap off nothing changes: every line shares the offset, as before.

Which nodes never wrap is a setting of the language, `soft-wrap.except`, a list of tree-sitter node
types; it sits next to `soft-wrap.enable` in `languages.toml`. Markdown's defaults:

```toml
[[language]]
name = "markdown"
soft-wrap = { enable = true, except = ["pipe_table", "fenced_code_block", "indented_code_block", "html_block", "minus_metadata", "plus_metadata"] }
```

Tables, fenced and indented code blocks (diagrams and math in fences included), HTML blocks (hand
laid out, indented markup) and the YAML or TOML front matter. Any language can list its own, say
long string literals:

```toml
[[language]]
name = "rust"
soft-wrap = { enable = true, except = ["raw_string_literal"] }
```

`except = []` wraps everything again. The setting is also read from `[editor.soft-wrap]` for the
languages that don't set it, like the other `soft-wrap` keys. Names a grammar doesn't have match
nothing, and a language without a grammar wraps everything.

How it works:

- A node's lines are all the lines it touches, from the line of its first byte to the line of its
  last: wrapping is decided per document line. The nodes are looked up in the root layer of the
  syntax tree (an injected language's nodes aren't), once per version of the text, when the view is
  first drawn after an edit, and kept with the document.
- The document formatter (`DocumentFormatter`) asks at each line start whether the line wraps; the
  set travels in its `TextFormat`.
- Everything that maps text to screen cells and back takes the sideways offset of the line it is
  on (`TextFormat::col_offset`): the drawing (text, selections, search and other highlights, the
  jump labels of `gw`, inlay hints, indent guides, the cursor), the ghost text of diagnostics and
  its layout, the end-of-line diagnostic (which was drawn off the screen on any line scrolled
  sideways, and panicked in debug builds on a line ending left of the offset), inline blame, the debugger's time per line, mouse clicks and drags, the cursor's
  position for popups, the cursor column, the rulers (drawn per line when the offset differs
  between lines) and keeping the cursor in view. Row-wide things (the cursor line, the debugger's
  frame line, watch mode's flash, the gutter and its markers) have no column to map.

**The cost.** Drawing a 120x50 view in the middle of a 7,600-line Markdown file (400 sections of
prose, a wide table and a Rust code block), with syntax highlighting: the median of 300 frames,
then the median of three runs, release build, on this branch and on `main` before it
(`vortex-term/src/ui/document/drawing_cost.rs`; the runs vary by about 10%):

| | `main` | selective soft wrap |
|---|---|---|
| every line wraps (`main`; here `except = []`) | 479 µs | 471 µs |
| Markdown's defaults: tables and code unwrapped | | 527 µs |
| the same, scrolled 40 columns sideways | | 538 µs |
| soft wrap off | 625 µs | 558 µs |

- The machinery itself costs nothing measurable per frame: with every line wrapping, or none, the
  times are those of `main`, within the noise.
- With tables and code unwrapped a frame costs between the two: an unwrapped line is laid out
  whole, as without soft wrap, even the part past the right edge.
- Finding the unwrapped lines costs about 4 ms after an edit, once, at the next frame, on this file
  (a walk of its syntax tree, without the inside of tables and code blocks). The edit itself, with
  its reparse, costs about 62 ms here, so it adds about 6%. Moving and scrolling cost nothing:
  the lines are kept until the text changes.
- Big files parse slowly: 25,000 lines of this kind take longer than the parser's timeout (7,600
  don't), and such a buffer has no syntax tree, so no highlighting and no unwrapped lines: it
  wraps everything, as before.

### Limitations

- Wrapping is per line: a listed node that starts or ends in the middle of a line keeps the whole
  line from wrapping.
- Only the root language's nodes are looked at: a Rust string inside a Markdown code block is
  already unwrapped as part of the block, but `except` of an injected language does nothing.
- The rulers on the rows of ghost text (diagnostics, blame) take the offset of the line above them;
  past the end of the file, none.
- There's no way to scroll the unwrapped lines sideways without moving the cursor (as without soft
  wrap: `z` has no sideways scroll), and the mouse wheel scrolls up and down only.

## Markdown render mode

Markdown is fine for editing and poor for reading: long prose, tables that break when wrapped,
markers everywhere. The render mode shows a Markdown buffer as a rendered, read-only page, like a
README on GitHub, one key away from its source. Browsing shows the page; editing is one key away.

The page is a [screen](#screens): a window of its own kind, in the window you opened it from
(covering it) or in a split of its own.

```
 V              the page, or back to the source (also :markdown-view)
 C-w V          the page in a vertical split, beside the source
```

### What it renders

CommonMark and GitHub's extensions, with `pulldown-cmark`:

- **Headings** in the theme's style for their level, levels 1 to 3 on a band behind the heading's
  own characters, line by line (not across the page: that looked bad); the `#` markers hidden.
  The editing view matches: Markdown's highlight query gives the level's style to the heading's
  text, not to its line ending, which banded one cell past the text.
- **Emphasis, strong, strikethrough, inline code**, their markers hidden.
- **Paragraphs** wrapped to the reading width.
- **Lists**, nested, with bullets (`-`, `*`, `+` by depth) or right-aligned numbers and hanging
  indents; task lists as `[ ]` and `[x]`. A loose list keeps a blank line between its items.
- **Block quotes** behind a bar (`▎`); GitHub's alerts (`> [!NOTE]`...) with their name on the first
  line. **Rules** as a line across the page.
- **Code blocks** on their own background, highlighted by their language (tree-sitter, as in hover
  popups), never wrapped. A block whose lines are too long for the window scrolls sideways on its own,
  like GitHub's: a cut line shows `>` in the block's last cell, and `<` on the left once it is
  scrolled.
- **Tables** with box-drawing borders, aligned columns (`:---`, `:---:`, `---:`) and a bold header.
  When the table is wider than the window, each cell wraps inside its own column, so a table stays
  a table at any width: each column first gets its widest word (or all its text, if shorter), and
  what is left goes to the columns in proportion to what they still lack; when even the widest words
  don't fit, words are cut. Rows of several lines are separated by a rule.
- **Links** as styled text with their address dimmed after it in parentheses; none for an autolink
  (already an address) or a link to a heading of the page.
- **Footnotes** as `[1]` where they are referenced, numbered in the order of the references, and
  listed at the end of the page under a short rule.
- What a terminal can't show stays readable, dimmed: images as `[image: alt]`, HTML as it is, math
  (`$x$`, `$$...$$`) as code, front matter as a YAML block. Diagrams are drawn as text, see
  [Mermaid diagrams](#mermaid-diagrams).

**The reading width**: prose (paragraphs, lists, quotes, headings) takes the window less a cell on
each side, capped at `markdown-width` (100 by default) and centered on wider windows. Tables and code
blocks break out of it: they take the window's whole width (less the margins), moving left of the
prose only as far as they need, so their cells wrap or their lines scroll only when the window itself
is too narrow. `markdown-width = 0` fills the window with everything.

**Characters**: what the page adds is ASCII (bullets, task boxes, the `<` and `>` of code blocks)
plus the box-drawing and block characters the fork already draws (tables' borders, rules, the quote
bar), which every terminal font has. The document's own text passes through as it is, emoji
included; shortcodes like `:sob:` stay as written.

### Mermaid diagrams

A ```` ```mermaid ```` code block is drawn as text, with the
[`mermaid-text`](https://crates.io/crates/mermaid-text) crate (MIT, pure Rust, no browser):
flowcharts, sequence, state, class, ER and gantt diagrams, pie charts and more.

- **Characters.** The crate's box-drawing output is kept: its ASCII mode reads worse. Its other
  glyphs are mapped to ASCII or to what the fork already draws: arrow tips to `>` `<` `^` `v`,
  rounded corners to square ones, a diamond's sides to `/` and `\`, dotted vertical lines to `:`,
  markers to `*` `o` `#` `x`. Labels pass through as written.
- **Styles.** The lines are styled like table borders, the arrow tips like bullets.
- **A diagram is a code block.** It is never wrapped; a diagram wider than the window scrolls
  sideways like the other code blocks (`h`/`l`...).
- **What can't be drawn** shows its source, dimmed. It is never an error.
- The editing view shows the source.
- **Drawings are kept in memory**, by source and width (the last 64), so laying the page out again
  doesn't draw them again. A diagram is drawn only when a page that has one is shown.

**Another renderer.** `markdown-diagrams` under `[editor]` maps the language of a code block to a
command, for diagrams that `mermaid-text` doesn't draw well, or other languages:

```toml
[editor.markdown-diagrams]
mermaid = "mermaid-ascii"
dot = "graph-easy --as=boxart"
```

The command gets the block on its standard input and the width in `COLUMNS`, and prints text: ANSI
escapes are stripped, and the glyphs are mapped the same way. The line is split like shell words
but run without a shell, and killed after 3 s. A failure shows the source, dimmed. It is empty by
default: Mermaid is drawn built in.

The renderer can be reused: `vortex_term::diagram::mermaid(source, width, styles)` returns lines of
styled runs (Codex will use it).

### Keys

The page has a **reading line**, highlighted (and marked `│` in the margin), which moving, headings,
search and links move: it is the line edit keys and `Enter` act on, and where `V` lands in the
source.

```
 j  k           the reading line down, up (the page follows)
 C-d  C-u       half a page; C-f  C-b a page
 gg  ge         the top, the end
 ]  [           the next, previous heading, at the top of the screen
 t              the outline: a picker of the headings
 /  n  N        search the page's text (a regex, case-insensitive unless it has capitals)
 Tab  S-Tab     the next, previous link (selected)
 Enter          follows the selected link, or the reading line's first
 h  l           scroll the reading line's code block sideways (a count goes further)
 H  L           by half its width; gh  gl to its start, its end
 ?              the keys
 V  Esc         back to the source
 ga             back to what the window held; ga again, the page again
```

- **Links**: a local file opens (a Markdown file rendered, at its `#heading` if the link has one;
  another file in the editor, at its `#L12` line); `#heading` jumps to that heading (anchors as
  GitHub makes them); a footnote's `[1]` jumps to the footnote, and the footnote's own `[1]` back.
  A web link (any address with a scheme but `file:`) is **yanked to the clipboard**, never opened:
  `yanked https://...` in the status line.
- **Back to the source** (`V`, `Esc`): the cursor on the source line of the reading line, and the
  source's view starting at the source line of the page's top line. `V` from the source opens the
  page at the cursor's line, the page's top at the view's top. `Esc` comes after the page's own
  modal layers (a search, the outline, `?`), which take it first.
- **One window at a time**: `V` toggles the page in the focused window only; another window
  showing the same buffer stays as it is, source or page. `C-w V` opens the page in a vertical
  split of the current window, leaving the source where it was: edit on the left, read on the
  right. In a buffer that isn't Markdown it says `Not a Markdown buffer`.
- **Edit keys switch to editing at once**, like GitHub's pencil but instant: any other key goes to
  the source with its cursor put on the reading line's source line (on its first character that isn't
  a space), and does what it does there. `i` inserts there, `o` opens a line below it, `c` changes
  its first character, `x` then `d` delete it; the page vanishes as soon as the buffer is edited or
  normal mode is left. `:`, `space` and the window commands work as usual, with the page
  staying; `:w` writes the source.
- **Each code block remembers how far it is scrolled** while the page is up; going to the source and
  back starts at 0 again. Nothing is saved.
- **History** (`ga`): from the page, `ga` closes it, as `Esc` does, and the window shows what it
  held; history keeps the page, so `ga` again shows it again. A page reached by following a link
  from another page: `ga` goes to the page you left, and `ga` again comes back to the linked page.
- The mouse: the wheel scrolls the page (sideways over a code block that scrolls), a click puts the
  reading line there and selects the link under it.

### When it opens rendered

`markdown-view` under `[editor]`:

- `"browse"` (the default): a Markdown file opened from the file tree (`space e`, `space E`), named
  on the command line (`vx README.md`, any path) or followed from a link in the render mode opens
  rendered; anywhere else (the file picker, `:open`, a buffer already open, search results, the
  fork's pickers) it opens as text.
- `"always"`: whenever the focus comes to a Markdown buffer (opened, switched to, its split focused).
- `"never"`: never by itself. `V` and `:markdown-view` work with any setting.

"Markdown" is the language of the buffer (`markdown` in `languages.toml`), not the file's extension.

```toml
[editor]
markdown-view = "browse"   # "always", "never"
markdown-width = 100       # the prose's widest; 0: the window's width

[editor.markdown-diagrams]  # a command per code block language; empty by default
```

### Limitations

- A page is a screen in one window: other windows on the same buffer keep their own state, and a
  page shows in one window at a time.
- No images, no HTML layout, no math typesetting: what a terminal can't show stays as text.
- Search matches whole lines of the page's text: a match across a line break isn't found. Lines of
  a table are searched as drawn (with their borders).
- Links are followed by line: `Enter` on a line with several links takes the first unless `Tab`
  selected another. Following a link to a folder is an error.
- The page is laid out again on each change of the buffer, the width or the theme; a very long
  document takes a moment then (the parser is fast, the code blocks' highlighting less so).

## Markdown links

Notes link to each other, and you want to jump along the links and to see which notes link here.
Both are built in: Markdown is in every repository and needs no language server.

```
 gd             on a link: open what it goes to (the heading, for an anchor)
 space m        backlinks: the files that link to this one
 [[  ](  #      completion of note names, paths and headings, as you type a link
```

Broken links are also hints on the link itself, in the gutter and in `]d`/`[d`; `space D` lists them.

### The resolver

One resolver serves `gd`, `Enter` in the render mode, completion, the broken links and the
backlinks:

- **Normal links** (`[text](docs/setup.md#install)`) are relative to the linking file. One that
  starts with `/` is relative to the work tree, as on GitHub. `#install` alone is a heading of the
  same file.
- **Wiki links** name a file: `[[setup]]`, `[[setup|alias]]`, `[[setup#install]]`. The name is
  looked up in the whole work tree, by file name: `setup.md` or a file named `setup`, without regard
  to case. `[[docs/setup]]` narrows it to a folder. Files of the same name are sorted by their
  distance from the linking file, the closest first; **several matches are always offered in a
  picker**, never a silent guess.
- **Anchors** match a heading by GitHub's slug rules: lowercase, punctuation dropped, spaces to `-`,
  repeats numbered `-1`, `-2`, and a `{#id}` attribute is the heading's own anchor. A wiki link may
  also name a heading by its text (`[[setup#Install steps]]`). The anchors of other files
  (`main.rs#L12`) aren't checked.
- **Parsing** is pulldown-cmark's, so a link in a code block or in inline code never counts.
- **The work tree** is the git work tree of the linking file, skipping what git ignores and hidden
  files; outside a repository, the current directory.
- **The file names** of the work tree are listed once, when a wiki link or `[[` completion first
  needs them, and kept in memory. They are listed again only for a name that isn't found: at most
  every 5 s for the diagnostics, every 1 s when following a link. Nothing is saved to disk.

### Following links

`gd` on a link in a Markdown buffer (the editing view) opens the target as text: at the heading's
line for an anchor, at the line for `#L12`. The jump is recorded, so `ga` comes back.

- A missing file is the error `No file ...` (`No file named ...` for a wiki link).
- A missing heading opens the file at its top, with `No heading #x in ...`.
- A link to a folder is an error (`... is a folder`).
- A web link is yanked to the clipboard, never opened (no network).
- `Enter` on the [render mode's](#keys) page follows wiki links like the others: a Markdown file
  opens rendered, at its heading.

**Decision:** the built-in resolver goes first on a link, and `gd` asks the language servers only
when the cursor isn't on a link. A Markdown language server such as marksman would give the same
file, but the built-in one also knows the case of several files, and needs no server.

### Completion

A built-in completion source next to paths and words, in Markdown buffers only, through the usual
completion menu. Inside a link it replaces the path and word sources.

- `[[` offers the notes by name, the closest to the file first. A name that several files share is
  offered as its path in the work tree (`docs/setup`).
- `](` offers the files and folders of the folder typed so far, relative to the file. Folders end
  with `/`, to go on.
- After a `#` in either, the target's headings, as slugs. `](#` offers the buffer's own.

### Backlinks

`space m` (`backlinks_picker`) lists the files that link to the current one: normal and wiki links,
with any anchor. A wiki link whose name several files share counts for each of them.

- **A fresh scan each time it opens.** It runs on a background thread, the results streaming in as
  they are found, and stops when the picker closes. Files that don't mention the current file's name
  are skipped before they are parsed.
- **Modal**, like the fork's other lists: the rows are `file:line` and the line's text, the preview
  is at the line, `Enter` opens it and `?` lists the keys. The prompt row says `links to <file>`.

### Broken links

A link whose file or heading doesn't exist is a diagnostic: a hint (the least severity), source
`markdown`, on the link itself. It comes from the editor, like
[conflict diagnostics](#conflict-diagnostics), so it shows in the gutter, in `]d`/`[d`, in
`space d` and in `space D`.

- **When**: for an open Markdown buffer on open, 250 ms after an edit stops, and again for every
  open Markdown buffer after switching buffers.
- **How**: on a background thread, resolving only the buffer's links; the repository isn't
  rescanned. A heading of another file comes from its open buffer, or from the file, read again
  only when its modification time or size changed. Web links are never checked.
- A link to a file that appears is fixed at the next check.
- `space D` also lists the broken links of every Markdown file of the work tree: a fresh scan when
  it opens, streamed into the picker on a background thread and stopped when the picker closes. The
  open buffers are read as they are in the editor. Its rows are hints like the others: `HINT`,
  `markdown`, the problem, and the file; `Enter` selects the link.

### Cost when unused

- Buffers that aren't Markdown pay nothing: no hook does anything for them.
- Nothing scans the repository until a picker opens: `space m`, or `space D`, which now also lists
  the broken links of the work tree's Markdown files (a walk of the work tree and a read of its
  Markdown files, on a background thread, even in a repository without any).
- A Markdown buffer without wiki links never lists the work tree.
- The diagnostics resolve again only on a change.

The backlinks scan of a work tree of 3,000 Markdown files (about 3 KB of prose each, in 30
folders, every tenth linking to the current file) takes about 22 ms, the files in the page cache
(release build; the median of five runs, `scan_time` in `markdown_links/scan.rs`). The broken links
of the same tree, every link of every file resolved, take about 100 ms.

### Limitations

- Only Markdown files are scanned for backlinks: links from other file types aren't found.
- An image `![](x.png)` counts as a link, so a missing image is a broken link.
- A reference-style link counts where it is used, not at its definition.
- HTML `<a href>` links aren't links.
- A wiki link with an alias is completed only up to the `|`.
- The names are listed again only on a miss, so a deleted file that a wiki link named is noticed
  through its path, which is checked on every resolve.
- Anchors of non-Markdown files aren't checked, so a `#L12` past the end of a file isn't broken.

## Markdown writing helpers

Markdown links made notes easy to move around in; this makes them easy to write. It is built in for
buffers whose language is `markdown` (by the language configuration, never the file extension),
except the formatter, which is a connector (prettier, installed by the user).

```
 Enter  o  O    continue the list item, task or quote under the cursor
 space a        actions: the language servers' code actions and Vortex's own (Toggle task, Make a link)
 :w             formats the file: prettier, or else the tables aligned
```

### List continuation

- In insert mode `Enter`, and `o`/`O` in normal mode, continue the list item under the cursor:
  bullets (`- `, `* `, `+ `), ordered items (`1. `, `1) `) and tasks (`- [ ] `; `- [x] ` continues
  as `- [ ] `), keeping the indentation, the nesting and the spaces after the marker. Block quotes
  continue too (`> `, `> > `).
- **An empty item ends the list**: `Enter` on an item with nothing after its marker removes the
  marker and leaves a plain line (as GitHub, Obsidian and VS Code do). Only the innermost marker
  goes: `> - ` becomes `> `, then `> ` becomes an empty line; a nested `  - ` keeps its indentation
  (the line continues the parent item's text).
- **Ordered lists renumber** the items after the new one, down that list, at that level only
  (nested items and other lists keep their numbers). A list whose items all share a number (`1.`
  `1.` `1.`, which Markdown numbers by itself) keeps it: the new item gets the same number and
  nothing is renumbered.
- `Enter` in the middle of an item's text splits it into two items (the spaces at the split are
  dropped). `Enter` with the cursor in the leader (before the text, e.g. at the start of the line)
  is a plain newline: it moves the item down.
- `o`/`O`: the new line is the next item (`O` takes this item's number and renumbers it and the
  ones after); with a count, `3o` opens three numbered items.
- Inside code blocks (fenced and indented) and front matter (`---`/`+++` at the top), nothing
  happens: `Enter` is a plain newline there. The syntax tree says where they are; without the
  Markdown grammar, the fences above the line are counted.
- With several cursors, each continues its own item. One undo step per `Enter`, as before: the
  renumbering is in the same change.
- It follows `continue-comments` (under `[editor]`, on by default): turning that off turns list
  continuation off too, as it continues comment leaders the same way. **Decision:** this gives an
  off switch without a new setting.

### Built-in actions in `space a`

`space a` (the actions) now also lists Vortex's own actions, merged into the same menu as the
language servers' actions, and works with no language server at all. Each row shows its source in a
second, dim column: a server's name for its actions, `built-in` for Vortex's. Built-in actions are
offered only where they apply, rank with a server's quick fixes, and are listed before them.

Two Markdown actions:

- **Toggle task**: `[ ]` and `[x]` swap on the task items on the lines of the cursors and
  selections, each line flipped on its own. Offered when one of those lines is a task item (not in
  code blocks).
- **Make a link**: with text selected (more than one character) and a URL in the clipboard (the
  default yank register, or else the system clipboard register `+`), turns the selection into
  `[text](url)` (spaces around the selected text stay outside the link), for each selection.
  Offered only when both are true. A URL is `scheme://...` or `mailto:...` with no spaces. Pasting
  never turns into a link by itself.

**The mechanism** (for contributors) is `vortex-term/src/builtin_actions.rs`. A feature offers
actions with a provider, a `fn(&mut Editor) -> Vec<Action>` listed in `PROVIDERS`; each
`vortex_view::action::Action` is labelled with `with_source`. Providers run only when `space a`
opens, before the menu appears, from what is in memory or a few small files. [Saved macros](#saved-macros)
add their macros to the menu as one more provider with its own source (`macro`); other languages can
get built-in actions the same way.

### Format on save, with a fallback

- `languages.toml` makes prettier Markdown's formatter
  (`formatter = { command = "prettier", args = ["--parser", "markdown"] }`) with
  `auto-format = true`. prettier also realigns tables.
- When prettier isn't installed (and no language server formats Markdown), or it fails, a built-in
  **table alignment** runs instead: pipe tables are realigned (columns padded to their widest cell,
  at least 3 wide, alignment colons kept, cells aligned as the colons say, outer pipes added, wide
  characters measured as the terminal shows them), nothing else touched. A table it can't read with
  certainty (a row with more cells than the header, rows with different block quote or indentation
  prefixes) is left as it is. Tables in code blocks are not tables.
- It never blocks a save: the file is still written, and the `written` message ends with a short
  note: `'notes.md' written, 12L 340B (prettier not found: tables aligned)` or
  `(prettier failed: tables aligned)`.
- `:w --no-format` (an existing flag, reused) skips both prettier and the fallback, and the
  [whitespace fixes](#saving-touches-only-what-you-changed) too; so do
  `auto-format = false` for Markdown and the editor's `auto-format = false`.
- `:format` in a Markdown buffer without prettier aligns the tables too (status:
  `prettier not found: tables aligned`).
- The fallback is only for Markdown; other languages keep their behaviour. When prettier is
  missing but a language server formats Markdown, the server formats (the usual order) and the
  fallback doesn't run.

### Cost when unused

- Non-Markdown buffers: a language-name comparison per `Enter`/`o`/`O`, nothing else; no hooks, no
  allocations.
- List continuation: in a Markdown buffer, per `Enter`, the cursor's line is read; the syntax tree
  is asked only on a line with a list marker or quote; renumbering walks the list's lines below
  only after a new ordered item.
- Built-in actions: computed only when `space a` opens (reading the lines under the selections, and
  the two registers for Make a link; reading `+` asks the system clipboard).
- The fallback runs only on save (or `:format`) of a Markdown buffer whose formatter is missing or
  failed: one parse of the text with pulldown-cmark to find the tables.
- No new crates; nothing saved to disk; no network.

### Limitations

- A continuation line of an item (its text on a following line, indented) doesn't continue the
  list; only lines that start with a marker or `>` do.
- Lazy lines (an item's text continued on an unindented line) end the renumbering there.
- Markdown injected in other languages (doc comments) gets no list continuation: only buffers whose
  language is `markdown`.
- Toggle task only flips existing task boxes: it doesn't turn a plain item into a task.
- The table alignment pads to display width; it doesn't reflow cells or fix rows with too many
  cells.
- `Enter` between auto-pairs on a list item (`- foo(|)`) continues the item rather than opening the
  pair.

### Practice

These helpers have no `:practice` exercise: they aren't keybinding katas, and an exercise's buffer
never gets them, even when the exercise is Markdown for its highlighting (some are): its keys are
counted as plain editing, so `o` on a list item opens a plain line there, as the exercises expect.
Exercise buffers have no file either, so nothing formats them. The helpers are in the tutor, in
section 5 (Reading Markdown).

### Keys

No key changes: `Enter`, `o`, `O` and `space a` keep their keys; only their behaviour in Markdown
buffers changes.

## Saved macros

Three additions around macros: saving a recorded macro under a name and finding it in `space a`, a
register that keeps a text for macros (`=`), and playing a macro one step at a time so you can watch
it. Recording (`Q`) and replaying (`q`) are unchanged otherwise.

`space a` is now called **actions**: it holds the language servers' code actions, Vortex's own
actions and your saved macros. The `code_action` command keeps its name (keys map it). LSP terms stay
as the protocol has them: `lsp_code_action_priority`, `code-action-hint`, `code-actions-on-save`,
`:w --no-code-actions`.

### Saving and deleting

- `:save-macro <name>` saves the macro of the macro register (`@`) for the current file's language
  (`text` for a file with none). `"a:save-macro <name>` saves the macro of register `a`. The name is
  the rest of the line, spaces included.
- `:save-macro --all <name>` saves it for every language.
- Saving a name that already exists in that file replaces it: `Replaced macro 'x' for rust`.
  Otherwise `Saved macro 'x' for rust` (or `... for every language`).
- `:delete-macro <name>` removes it, from the current language's file first, else from `all.toml`:
  `Deleted macro 'x' for rust`, or `No saved macro 'x' here`. `Tab` completes the saved names, the
  current language's first.
- Errors: `Register [@] empty: record a macro first`, `Invalid macro: ...` (keys that don't parse),
  and a broken file (below), which is never written over.

### The files

One TOML file per language, `<language>.toml`, and `all.toml` for the macros of every language, in
a folder chosen by `[editor] macros`:

| `macros` | Folder |
| --- | --- |
| `"user"` (default) | `~/.config/vortex/macros/` (the config folder is `vortex`) |
| `"repo"` | `.vortex/macros/` in the repository's root (found from the file's folder) |

```toml
# Vortex's saved macros (see FORK.md, "Saved macros").

[[macro]]
name = 'wrap in Some'
description = 'Wraps the selection in Some(...)'
keys = 'cSome(<C-r>")<esc>'
```

- `keys` is the register's text: keys in keymap notation, plus literal insertions (see
  [the literal register](#the-literal-register)). `description` is optional, written by hand, and
  kept when a macro is saved again. The file is meant to be edited: `:save-macro` and
  `:delete-macro` change one `[[macro]]` table as text; comments right above a table go with it, and
  the rest of the file stays as written.
- For `repo`, the first write creates `.vortex/` and adds `.vortex/` to `.git/info/exclude` (never
  `.gitignore`), unless it is listed already. A worktree uses the common git directory's file.
- **Repo macros are read and written only in a trusted workspace**: a macro can run shell commands
  (`|`). In an untrusted one, `:save-macro` and `:delete-macro` fail with `macros in .vortex/ are
  read only in a trusted workspace` and `space a` shows none. A write to a workspace you trusted
  explicitly keeps it trusted (its trust hash is updated).
- The files are read when `space a` opens and when a macro command (or its completion) runs, and
  never cached: an edit shows up the next time.
- A broken file is reported as `<file>:<line>: <what>` (the path with `~`). Nothing crashes: `space
  a` shows no macros and its other actions still show.

### In `space a`

For the file's language, then `all.toml`, each macro is two rows: `macro - <name>` and
`macro - <name> (watch)`, with `macro` in the source column. They come after the servers' and
built-in actions, and only the macros of the file's language and of `all` are offered. Picking a row
plays the macro; `(watch)` plays it at the `:macro-watch` speed.

### The literal register

`=` is a register like the others when you aren't recording: `"=y` yanks into it, `"=p` pastes from
it. It matters while recording (`Q`): a paste from it, with `p`, `P`, `R` (`replace_with_yanked`) or
`C-r =` in insert mode, is recorded as the text pasted instead of the keys. The macro then inserts
that text whatever any register holds when it replays. That is the point: `d`, `y` and `c` inside a
macro overwrite the default register, so a text yanked before recording would be gone.

- In the macro text a literal is `<paste_after "text">`, and `<paste_before ...>`,
  `<replace_with_yanked ...>`, `<insert_register ...>` for the other three. Values escape `\\`,
  `\"`, `\n`, `\t` and `\r`.
- One value per cursor, in order: with three cursors it is `<paste_after "a" "b" "c">`, and each
  cursor gets its own on replay (extra cursors get the last, as pastes do). A count repeats each
  value.
- The count and the register prefix of the recorded command go into the literal.
- Replaying inserts the text as the paste would: no auto-pairs, no auto-indent, no completion, since
  it isn't typed.
- Outside recording `=` is a plain register. A paste with `C-r` in a prompt (`:` or `/`) is not
  turned into a literal (see Limitations).

### Playback

- `[editor] macro-speed` is the number of steps per second (default `20`). A step is one key or one
  literal insertion. `0` plays the whole macro at once, as before. The first step runs at once and
  the others every 1/speed second, on a clock that starts with the macro. Each step is drawn.
- `q` (and `3q`) plays at that speed. `:macro-watch [count]` plays the macro register (`"a:macro-watch`
  for register `a`) at `macro-speed`, or at 20 steps a second when `macro-speed` is `0`.
- While a macro plays step by step, the [mode bar](#the-mode-bar) shows one row: `▶ MACRO [@]` (the
  saved name for a saved macro), `step N of M` and an `Esc stop` badge.
- `Esc` stops it. The steps left are dropped. An `Esc` is fed to the editor only when something is
  half done: insert or select mode, a prompt or a menu, a pending key (`g` waiting for its second
  key), a count or a register prefix. Then insert mode ends or the prompt closes. In plain normal
  mode no `Esc` is fed (it would leave watch mode or go back a screen). Every other key, mouse
  event and paste is dropped, not queued.
- The whole macro, count repeats included, is **one undo step**, whether it finished or was
  stopped, at any speed (also `macro-speed = 0`). `History::squash` folds the revisions committed
  since it began into one (`Editor::squash_undo` does it for every document).
- A count (`3q`) repeats the macro, with the clock running through all of them. A macro played from
  inside a macro (a `q`, or another register) plays inside it, its steps first. A macro that plays
  its own register is refused, as before.
- Macros bound to keys in a config (`"@..."`) play at once, unchanged. A macro started from inside
  one of them (a `q` in its keys) plays at once too, so the keys that follow find its result.
- `:practice` checks "solved" when a macro that plays step by step finishes.

### Cost when unused

- No macro playing: the event loop asks for a deadline (an `Option` check) per iteration, key
  interception is one `Option` check per key, and no timer is armed.
- Not recording: a paste checks `register == '='` and returns; `EditorView` sets the start of a
  command only while recording.
- Saved macros: nothing is read from disk until `space a` opens or `:save-macro`, `:delete-macro` or
  their completion runs; then two small files.

### Limitations

- A paste from `=` in a prompt (`C-r =` in `:` or `/`) is recorded as keys, not as a literal.
- A macro played step by step blocks other input until it ends or you press `Esc`; keys are dropped,
  not queued.
- A repo macro in an untrusted workspace is invisible rather than offered and refused.

### Practice

The literal register has an exercise, "The word that stays"
(`runtime/practice/macros/05-the-fixed-word.toml`), a challenge of the Macros chapter: on each line a different host moves behind the pooler and its
old name goes into a comment. Deleting the host fills the default register, which the comment
needs, so the macro must paste an address yanked before recording, with `"=y` and `"=P`. Saving and the playback speed
change no text, so they are in the [tutor](#tutor), section 21.

### Keys

| Key or command | What |
| --- | --- |
| `Q`, `q` | record, replay (unchanged), now at `macro-speed` |
| `"=` then `y`, `p`, `P`, `R` | the literal register; in insert mode `C-r =` |
| `space a` | the actions, with the saved macros |
| `:save-macro [--all] <name>`, `:delete-macro <name>` | save, remove a macro |
| `:macro-watch [count]` | play the macro at a watchable speed |
| `Esc` | stop a macro that is playing |

## `gw` with case

`gw` puts a two-letter label on every word on screen; typing a label selects that word. The case
of the label adds options, with no new keys:

| Label typed | Selects | Cursor |
| --- | --- | --- |
| `ab` | the word (as upstream) | at its end |
| `Ab` | the word | at its start |
| `aB` | the WORD around the word: everything up to whitespace, as `W` is to `w`, so the label on `bar` in `foo.bar` selects `foo.bar` | at its end |
| `AB` | that WORD | at its start |

- **Select mode** (`gw` there extends): the same rules. The selection grows from the primary
  selection's far side to the cursor's place in the word or WORD: a target after the selection
  starts from its start, one before it from its end.
- **Only with a lowercase alphabet.** The options exist when `jump-label-alphabet` has no
  uppercase letters, which is the default (`a` to `z`). An alphabet with uppercase letters takes
  the characters as they are, as before: `A` is then a label letter of its own.
- The labels are drawn as before, in lowercase; Shift is the only difference.

Code: `label_index` and `label_target` next to `jump_to_label` in `vortex-term/src/commands/labels.rs`.

## Yank `file:lines`

`Space :` yanks to the clipboard where the selections are, as a place other tools understand:
`src/main.rs:42` for a cursor, `src/main.rs:12-14` for a selection over several lines. Paste it
in a chat, an issue, a terminal (`vx src/main.rs:42` opens it there).

- **The path** is relative to the workspace root (the folder with `.git`, `.jj`, `.svn` or
  `.vortex` above the working directory, as the file picker's), whatever the working directory
  is; a file outside the workspace gets its absolute path. A buffer with no file says so in the
  status line and yanks nothing.
- **Several selections** give one place per line, in the order of the selections, without
  repeats (two cursors on one line are one place).
- **The lines** are those the selection covers: a whole line selected with `x` is that line, not
  the next one too. Lines count from 1.
- **Two variants without a key**, in the command palette (`Space ?`): `yank_place_absolute`
  (the absolute path) and `yank_place_column` (`src/main.rs:42:7`, the line and column of each
  cursor, columns counting from 1 in characters).
- **In the pickers that list places**, `C-y` yanks the place of the row under the cursor and
  keeps the picker open: the lists of changes (a hunk is `src/main.rs:12-14`, a file's divider
  the file), the line history (one place per range of the lines followed, in that commit's
  file), the bookmarks and the history pickers (`file:line`; a screen in the history has no file
  and says so) and the file tree (the path of the file or directory). It is in each one's `?`
  help. `C-y` because a letter would be typed in the filter, and `C-y` is free in all of them.
- The status line says what was yanked: `yanked src/main.rs:12-14`, or `yanked 3 places`.

`Space :` was free; `:` reads as the separator of `file:line`.

## Terminals

Shells in windows. A terminal is a window of the tree like any other, so splits, window motions
and the mouse work on it. The first one is the scratch terminal, which the mod (`Ctrl-Space`) shows and hides;
a statusline indicator tells what its shell is doing while it is hidden.

### Usage

| Key or command | What it does |
| --- | --- |
| `Ctrl-Space` (the mod) | From the editor: shows the scratch terminal (starting a shell when none runs) at `position`, `size`% of the editor, and focuses it in insert mode; pressed again from another window while it shows: hides it, the shell keeps running. Alone in the tree, it first opens a scratch buffer split. While the strip of a rerun shows: grows it to the full size and focuses it. In a terminal's insert mode and normal mode it has its own uses ([below](#the-mod)) |
| `Ctrl-Shift-t` | Reruns the scratch terminal's last command ([below](#rerunning-the-last-command)). In normal mode and in the insert mode of text windows; in a terminal's insert mode it goes to the program |
| `:sh cmd`, `:run-shell-command cmd` | Shows and focuses the scratch terminal and runs `cmd` in its shell, as if typed and Enter pressed |
| `:sh` | Shows and focuses the scratch terminal, starting a shell only if none runs |
| `:! cmd`, `:shell-popup cmd` | Runs `cmd` on its own and shows its output in a popup. `:!cmd` without a space works too |
| `:q`, `Ctrl-w q` | On the scratch terminal: hides it (as usual when it is the last window). On another terminal: closes it and kills its shell |
| `exit`, `Ctrl-d` in the shell | Closes the terminal's window and document. The next `Ctrl-Space` or `:sh` starts a fresh shell |

Window motions (`Ctrl-w h/j/k/l`, `Ctrl-w w`, a click) go to and from a terminal like any window.
A hidden scratch terminal comes back where it was, in the same place of the tree with the same
share. Entering a terminal's window by any means (focus, a click, a window motion, showing the
scratch terminal, `:sh`) lands in insert mode, whatever mode it was left in.

#### More terminals

| Key or command | What it does |
| --- | --- |
| `Ctrl-w T s`, `space w T s` | A new terminal in a horizontal split of the focused window (`hsplit_terminal`; `C-s` too) |
| `Ctrl-w T v`, `space w T v` | The same, a vertical split (`vsplit_terminal`; `C-v` too) |
| `:terminal`, `:term` | A new terminal in a horizontal split |
| `:vterminal`, `:vterm` | A new terminal in a vertical split |
| `Ctrl-w s`, `Ctrl-w v`, `:hsplit`, `:vsplit` in a terminal | The same as the two commands above: a new terminal, not a copy of the window |

The mod doesn't hide these. Close one with `:q`, `Ctrl-w q` or `exit`; its shell is killed.

### Rerunning the last command

`Ctrl-Shift-t` (`rerun_last_command`) runs the scratch terminal's last command again, from any
window but a terminal's insert mode, without moving the focus or the mode. The command is what was typed between the end of the
prompt (OSC 133 `B`) and the command running (`C`), read back from the terminal's cells; no Up and
Enter are sent. The line being typed at the prompt is cleared first (Vortex's integration, bash and
zsh), then the command is typed and Enter pressed.

If the scratch terminal is hidden, it shows as a small strip at its `position`: at the top or
bottom, `rerun-size` lines of the terminal plus its statusline, never more than its usual `size`.
At the left or right a strip of lines can't stand, so it shows at its usual width. If it is already
shown, the command reruns there at its current size. A strip opens at the edge; when hidden, the
terminal goes back to where it was hidden from before the strip, if anywhere.

When the command ends, the statusline's message area shows the result: the command, a mark and the time
for a success (`cargo check ✓ 3.2s`, `1m 05s` past a minute), the exit code as an error for a
failure (`cargo check ✗ exit 101`). A shell that gives no exit code: the command and the time, no
mark.

The strip never hides itself, after a success or a failure. It stays until hidden: `:q`,
`Ctrl-w q` on it, or the mod twice. The mod pressed from the editor while the strip shows grows it
to the scratch terminal's usual size and focuses it in insert mode; pressed again from the
terminal's normal mode it hides it, as always.

Refusals, as an error in the statusline:

| Message | When |
| --- | --- |
| a program is still running in the scratch terminal | A command is running |
| no command has run in the scratch terminal yet | Nothing to rerun |
| the shell sends no OSC 133 markers: its last command is unknown | `sh`, or `shell-integration = false` |
| no scratch terminal is running | None is started; the key doesn't start one |
| the last command spans several lines: it isn't rerun | A command typed over several lines |

Nothing runs and nothing is watched until the key is pressed: the command text is read from the
cells when a command starts running, only at a prompt with markers, and the end of a rerun is
looked at only while one is pending.

### The modes

A terminal window has two modes: **insert** (`INS` in the statusline) and **normal** (`NOR`, and
`SEL` while selecting); the cursor follows. There is no separate view mode: normal mode is it.

**Insert is the default.** Every key goes to the program, encoded as xterm does, `Esc`, `Ctrl-w`,
`Ctrl-t`, `Ctrl-Shift-t` and `Ctrl-c` included, every time. Pastes go to the program. The only key
Vortex takes is the mod. Entering a terminal's window always lands in insert mode, whatever mode it
was left in. Leaving a terminal in normal mode drops its lines, so the next entry is live.

#### The mod

The mod is `Ctrl-Space`. One key, three uses:

| Where | What it does |
| --- | --- |
| The editor (normal mode, or a text window's insert mode unless `[keys.insert]` binds the key) | Shows the scratch terminal and focuses it in insert mode. Pressed from another window while it shows: hides it. While the rerun strip shows: grows it and focuses it |
| A terminal's insert mode | Enters the terminal's normal mode |
| A terminal's normal mode | Hides the scratch terminal (the shell keeps running). Another terminal loses the focus to the last text window |

It is one setting: the key bound to `toggle_terminal` at the top level of the normal keymap.
`[keys.normal] "C-o" = "toggle_terminal"` moves all three uses to `Ctrl-o`. When no single key is
bound to it, `Ctrl-Space` stays the mod in a terminal's insert mode, so you can always get out.
Programs never receive the mod key. `Ctrl-t` has no default binding any more (it used to toggle the
scratch terminal).

If your terminal emulator can't send `Ctrl-Space` (some macOS setups take it for switching input
sources, some input methods too), remap `toggle_terminal`. Check with `cat -v` in a shell outside
Vortex: pressing `Ctrl-Space` should print `^@`. If nothing prints, the key doesn't get through.

#### Normal mode

The mod in insert shows the terminal's lines as a read-only text document in a text window over the
terminal's: the scrollback and the screen as they were at that moment, with colors, the cursor
where the program's cursor was. They are frozen while normal mode lasts. The mouse acts as in a
document.

- **Keys are read with the normal keymap**, as in a buffer: movement, words, `/`, `n`, `gg`, `ge`,
  `Ctrl-w` window motions, the space menu, `:`, the pickers, and every remap of `[keys.normal]`.
  There is no terminal keymap.
- **`v` starts selecting straight away** (select mode, as in a buffer). Motions extend, `y` yanks
  and ends selecting.
- **`i`, `a`, `I` and `A` snap back to insert**: the lines go, the live screen shows at its bottom,
  and typing goes to the shell's prompt, wherever the cursor roamed.
- **`Esc` snaps back to insert too**, from normal and from select mode. A pending key, count or
  register is cancelled first, as in a buffer. The rule: `Esc` always drops a window back to its
  default mode, normal in a buffer, insert in a terminal.
- **Keys that change text** (`d`, `c`, `p`, `u`, `o`, `r`, `>`...) do nothing and say
  `a terminal has no text to edit` as an error. The mode and the lines stay.
- Files opened from a terminal's normal mode (a picker, `gf`) open in the window for documents,
  never over the terminal. A split with a file (`:vsplit file`, `:vnew`) splits the terminal's
  window, its lines gone.
- The typed commands treat the lines as the terminal: `:w` says `a terminal's lines aren't a
  file: they can't be written`, `:bc` and `:q` close the terminal (hide the scratch one), `:bco`
  keeps the buffer of the last text window.

#### The terminal commands

They are commands, not keys of a layer, so they don't shadow any normal key. They work in a
terminal's normal mode, on its lines; in a buffer they say `not a terminal`. From insert mode they
aren't reachable: insert types.

| Static command | Typed command | Key | What it does |
| --- | --- | --- | --- |
| `terminal_next_prompt` | `:terminal-next-prompt [count]` | `]$` | The next prompt (that many with a count). Extends the selection in select mode |
| `terminal_prev_prompt` | `:terminal-prev-prompt [count]` | `[$` | The previous prompt |
| `terminal_select_output` | `:terminal-select-output` | `mo` | Selects the whole output of the command under the cursor: the lines after its prompt and command lines, up to the next prompt, trailing blank lines dropped, with the last newline. On the last prompt, the previous command's output |
| `terminal_edit_command` | `:terminal-edit-command` | none | Opens the command being typed at the prompt in a buffer ([below](#editing-the-command)) |

The prompt commands need OSC 133 markers (see limitations). The old keys of the terminal layer
(`e`, `v`, `Enter`, `]`, `[`, `o`) are gone.

#### Editing the command

`:terminal-edit-command` in a terminal's normal mode, at a prompt, opens the command being typed in
a buffer in a split below the terminal (30% of it), in the shell's language (bash; fish and nu for
those shells), with the cursor at its end, in normal mode.

| Command | What it does |
| --- | --- |
| `:w` | Sends the buffer back to the shell's line, replacing it. It is not run |
| `:wq`, `:x` | Sends it and closes the buffer |
| `:q`, `:q!` | Close the buffer and leave the line as it was |

Closing the buffer focuses the terminal, in insert mode. While a program runs, the command says
"a program runs: there is no command line to edit".

### `vx` in a terminal

The shell gets a `vx` first on its `PATH` (the only program a terminal adds), and `EDITOR`,
`VISUAL` and `GIT_EDITOR` set to `vx --wait` (its absolute path), which never starts a nested
Vortex. It is the `vx` binary itself in a client mode, talking to this editor over a private Unix
socket (`VORTEX_TERMINAL_SOCKET`); each terminal has its own socket:

- `vx` alone focuses the window for documents (the terminal stays shown).
- `vx file[:line[:col]] ...` opens the files in the window for documents and focuses it.
- As `$EDITOR` (`git commit`, `git rebase -i`, `crontab -e`...) it opens the file and waits until
  that buffer is closed. `:wq`, `:q` or `:q!` on it closes the buffer (not the window, nor the
  editor, even when it is the last one) and focuses the terminal it came from again, in insert
  mode. `:q!` closes it unsaved, so git aborts as usual on an empty message.
- `vx --help`, `--version`, `--health` and `--grammar` run normally.

### Shell indicator

The statusline element `shell` (in the default layout, before the selections) shows `SH` while a
shell runs, in a color for its state. A terminal window's statusline shows its own shell's state;
every other window shows the scratch terminal's, also while it is hidden.

| State | Theme scope | Fallback |
| --- | --- | --- |
| at the prompt | `ui.statusline.shell` | the statusline's colors |
| a command runs | `ui.statusline.shell.running` | yellow |
| the last command exited 0 | `ui.statusline.shell.success` | green |
| the last command failed | `ui.statusline.shell.failure` | red |

Success and failure stay until that terminal's window is focused, then it is back to idle. The
states come from OSC 133 markers (prompt, command, exit code), injected into bash and zsh when the
shell starts, the way VS Code does it, without touching your rc files: bash runs with `--init-file`
pointing to a script that sources your `~/.bashrc` and then adds its hooks (`PS0`, or a `DEBUG`
trap before bash 4.4, and the front of `PROMPT_COMMAND`, keeping `$?` for your own prompt); zsh
runs with a `ZDOTDIR` whose startup files source yours and then add `precmd`/`preexec` hooks, and
restore your `ZDOTDIR`. The integration also reports the working directory (OSC 7) at each prompt,
and binds two private sequences to read and clear the command line, which `:terminal-edit-command` and the rerun use.
Each prompt ends with the `B` marker (bash: put back at the end of `PS1` before each prompt when a
`PROMPT_COMMAND` set `PS1` anew; zsh: at the end of the right prompt when there is one, else the
left one). Shells that send OSC 133 themselves work too. For other shells, a command is running
when the terminal's foreground process group isn't the shell's; there is no exit code then, so the
indicator goes back to idle.

### Watch mode and debug mode

A terminal's insert mode takes every key, so the keys of [watch mode](#watch-mode) and
[debug mode](#debug-mode) never reach it. In a terminal's normal mode the modes' keys come before
the normal keymap, as their bars say (watch's `n`, `N`, `a`, `x`, `y`, `c`; debug's playback
keys...). `Esc` stays the terminal's: back to insert. Leave a mode from an editor window or with
its commands (`:watch-stop`...).

Watch's following and catch-up, `n`/`N`, and the debugger's stops and playback act in the window
for documents and never take the focus from the terminal: you keep typing to an agent while the
split next to it follows. So moving the focus between windows (`Ctrl-w h/j/k/l`, `Ctrl-w w`)
isn't held by either mode, also while following: go to the editor window and back to the agent's
terminal at will. The commands that walk a terminal's lines aren't held by the modes. The mode's
background (`ui.background.mode`) isn't painted over terminals.

### Configuration

```toml
[editor.terminal]
position = "bottom"      # of the scratch terminal: "bottom", "top", "left" or "right"
size = 33                # percent of the editor in that direction (10 to 90)
rerun-size = 4           # lines of the strip `Ctrl-Shift-t` shows, at a top or bottom edge
shell = []               # the shell and its arguments; empty: $SHELL, else /bin/sh
shell-integration = true # inject the OSC 133 markers into bash and zsh
scrollback = 10000       # lines

[editor.statusline]
right = ["diagnostics", "shell", "selections", "register", "position", "file-encoding"]

```

`height` is the old name of `size` and still works for a while; when both are set, `size` wins.
The default size was 30 percent of the height and is 33 now. The `[editor.terminal]` table is also
the debugger's: `command` and `args` are its external terminal. The debug panel has its own
`[editor.debugger.panel]` table (see [Screens](#configuration)).

`[keys.terminal]` and `[keys.terminal-view]` are ignored now (a log warning says so): a terminal's
normal mode reads the normal keymap, so remaps go in `[keys.normal]`, `]$`, `[$` and `mo` included.

The terminals' colors are `ui.terminal` (background and default text; falls back to
`ui.background`). A theme can draw every terminal in one color at each color's own brightness,
like an old monochrome monitor, with `terminal-phosphor` in its [effects](#the-phosphor-filter).

### Behaviour

- Each terminal window tells its shell its size whenever its window changes size (splits added or
  closed, the editor resized), right away, not at the next frame.
- A file opened from a terminal (a picker, `:e`, `vx file`) opens in the last focused window for
  documents and focuses it; with none, in a vertical split.
- The buffer picker lists terminals after the buffers, with `terminal` in the id column and named
  `<shell> <cwd>` (`bash ~/src/x`); the scratch one also while hidden. Picking one goes to its
  window, or shows the hidden scratch terminal. `gn` and `gp` skip terminals. `:bc` on a focused
  terminal closes it.
- `exit` or `Ctrl-d` closes the terminal's window. Quitting Vortex kills the shells (and what runs
  in them).
- Typed input waits for the shell to be ready: `:sh cmd` on a new shell holds `cmd` until the
  first prompt (bash and zsh drop what is typed while they start), 3 seconds at most.
- The disk checks of [files changed on disk](#files-changed-on-disk) run when focus leaves a
  terminal.
- Switching to or from a terminal (`Ctrl+Space`) closes the popups of the window it leaves (hover,
  signature help...; pickers and prompts stay). A hover shows only in the window it was asked in:
  one a slow server answers after the focus moved shows nothing.

### Windows that aren't documents

A terminal shows live output that isn't text of a file, yet it is a window of the tree and shares
its commands. It is a [screen](#screens): a type of its own, not a document, drawn and driven by
the terminal UI by its kind. The window motions, splits, resizing, `:q`, focus, the mouse and
the window menu all work on it, and on a focused terminal only the window and editor commands and
the mod and the normal keymap in normal mode run (see [the keys on a screen](#the-keys-on-a-screen)).

- A terminal opens in a split or along an edge per `[editor.terminal]` (the scratch one at
  `position` and `size`), not over a window: it never covers one, and a terminal's window can't
  be covered by another screen (a file or a diff opened from a terminal goes to the window for
  documents).
- `Esc` always reaches the program in insert mode, and drops the window back to insert from
  normal mode. The scratch terminal is hidden by the mod from its normal mode; the others close
  with `:q`, `Ctrl-w q` or `exit`.
- A screen's window has no history: `ga` in a terminal says so.
- Normal mode shows the terminal's lines in a read-only text window that covers the terminal's
  window until it ends.

### Practice

Terminals, `:sh` and `:!` don't change text, so they have no `:practice` exercise; they are in
the tutor's "THE TERMINALS" section. The keys that put shell output into the text are
upstream's: `|` is practised in the shell chapter, and `!` and `A-!` stay in the tutor, since
with the POSIX tools the exercises may use no short text makes them beat typing the output.

### Limitations

- Normal mode is a frozen snapshot: output that arrives while it lasts shows after going back to
  insert.
- A terminal shows in one window at a time.
- A long line the program wrapped is several lines in normal mode, and so when yanked.
- The prompt commands (`]$`, `[$`, `mo`) need OSC 133 markers. Editing the command (`:terminal-edit-command`) needs Vortex's
  integration (bash and zsh). Shells with markers of their own (fish...) get prompts and output but
  not editing ("editing the command line needs Vortex's shell integration (bash, zsh)"). Without
  markers (`sh`, or `shell-integration = false`) there are windows and modes only, and
  the commands say "no prompts: the shell sends no OSC 133 markers".
- In a terminal's normal mode the keys of watch mode and debug mode win over the normal keymap;
  debug mode's `i` shadows snapping back to insert while the mode is on (`Esc` still snaps back).
- `Esc` stays the terminal's, so modes are left from an editor window or by their commands.
- The debugger's `runInTerminal` still uses the external terminal, not a terminal window.
- `vx` in a shell started in a terminal over `ssh` or in a container doesn't reach this editor.
- A command typed with `:sh` while a full screen program runs goes to that program.
- `Ctrl-Shift-t` needs a terminal with the enhanced keyboard protocol (kitty keyboard protocol) to
  be told apart from `Ctrl-t`; elsewhere it arrives as `Ctrl-t`, which has no default binding
  now. There is no fallback key.
- A command typed over several lines isn't rerun.
- The strip of a rerun is only lines tall at a top or bottom edge; at the left or right it has the
  usual width.

### Theme effects

Themes are data, and so are their effects: an optional `[effects]` table in a theme file says how
the dashboard draws its background and title, what glitches, and whether the terminals go
phosphor. Every effect is off when a theme doesn't set it, and an effect that is off costs
nothing: a theme without the table draws and idles exactly as one with no effects at all.

```toml
[effects]
dashboard-charset = "ascii"     # "blocks" (default) or "ascii"
dashboard-logo = "classic"      # "runes" (default) or "classic"
glitch-logo = 0.06              # chances per cell per second, 0 (default, off) to 10
glitch-background = 0.004
glitch-diagnostics = 0.02
terminal-phosphor = "phosphor"  # a color: a palette name, "#rrggbb" or 0-255; default off
```

| Key | Values | Default | What it does |
| --- | --- | --- | --- |
| `dashboard-charset` | `"blocks"`, `"ascii"` | `"blocks"` | The dashboard's vortex and the title's opening drawn with shaded blocks, `·░▒▓█`, or with an ASCII ramp, `.:=#&@` |
| `dashboard-logo` | `"runes"`, `"classic"` | `"runes"` | The large title: the runic wordmark, or the block letters with a shadow the dashboard had first |
| `glitch-logo` | 0 to 10 | 0 | The glitch rate of the title's letters (not their shadow) |
| `glitch-background` | 0 to 10 | 0 | The glitch rate of the vortex's cells (never in a panel) |
| `glitch-diagnostics` | 0 to 10 | 0 | The glitch rate of the ghost text of error diagnostics |
| `terminal-phosphor` | a color | off | The terminals drawn through a phosphor filter of that color |

The rates are chances per cell per second: `glitch-diagnostics = 0.02` gives each character of an
error's ghost text a 2% chance a second to glitch.

The table is read once, when the theme loads, and inherited through `inherits` key by key, like
the palette: a theme that inherits from `vortex_phosphor` and sets only
`dashboard-logo = "runes"` keeps the phosphor theme's other effects. A wrong value (a name that
isn't one of the choices, a rate that isn't a number from 0 to 10, something that isn't a color, a
key that isn't an effect) is a warning like the theme's other ones (in the log, and in `cargo xtask themecheck`), and that effect keeps its
default: the theme still loads.

### The glitch

A glitched cell keeps glitching for 0.4 s: it shows four different random characters, one every
0.1 s, then goes back to what it was. One
component does it (`vortex-term/src/ui/glitch.rs`), for any set of cells on screen: the title,
the vortex and error diagnostics use it now, each with its own rate and duration.

- **When.** Glitches are a Poisson process over the cells on screen: with `n` cells at a rate `r`,
  the time to the next glitch is drawn from an exponential distribution of rate `n × r`, and it
  lands on one of the cells at random. At any moment about `r × 0.4 s` of the cells are glitched:
  the phosphor theme's `glitch-logo = 0.06` keeps about 3 of the classic title's 126 letter cells
  changing at once, its `glitch-background = 0.004` about 8 of a 160 × 50 vortex's 5,000 cells.
- **What.** ASCII letters, digits and `@#$%&*+=-:;/\|<>?!`, one column each, in the cell's own
  color: no other Unicode, nothing double-width, so every terminal and font shows it.
- **No constant redraws.** After a frame, the glitch asks for one more frame at its next change,
  a glitch starting, showing its next character or ending, and nothing else: it schedules a single wake-up, kept until a
  sooner one is needed. Only cells drawn in the frame count, so a vortex or a diagnostic that is
  off screen (or under a panel) asks for nothing, and with no glitch to come the editor stays
  idle. Measured in a pseudo-terminal (release build), over a
  minute at rest with an error diagnostic on screen, its message 44 characters long: with
  `glitch-diagnostics = 0.02`, 3.5 frames a second (under 0.9 glitches a second over its 44
  characters, five frames each: the start, three more characters, the end), 265 bytes a second
  written to the terminal, 0.33% of a CPU; the same file in a theme without
  effects, 0 frames and 0%.
  The phosphor theme's dashboard is where frames keep coming: with a `static` vortex, about 20
  glitches a second over its 5,000 cells and 8 over the classic title's 126 letters draw 24 frames a second,
  writing 5.3 KiB/s and taking 2.8% of a CPU. Each of those frames draws the whole
  dashboard, but a still vortex reuses the light of its last frame.
- **Error diagnostics.** Only the ghost text Vortex draws for diagnostics of severity error, at
  the end of the line and inline under it, over its characters (not the spaces between words);
  never warnings, info or hints, never their `┘├─` connectors, never the buffer's own text.
- The random source is seeded once per run; nothing is saved.

### The ASCII charset

`dashboard-charset = "ascii"` draws the vortex with `.:=#&@` and opens the title through `:=#`,
with the same geometry, the same math and the same frame cost as the blocks. The ramp was
measured rather than guessed: the ink of each character, the share of its cell it covers, averaged
over DejaVu Sans Mono, JetBrains Mono and Liberation Mono:

| | `.` | `:` | `=` | `#` | `&` | `@` |
| --- | --- | --- | --- | --- | --- | --- |
| ink | 2.6% | 5.0% | 10.1% | 19.8% | 22.2% | 27.0% |
| relative to `@` | 9% | 18% | 37% | 74% | 82% | 100% |
| light it needs | 0.10 | 0.22 | 0.41 | 0.76 | 0.89 | 1.15 |

`.` takes the place of `·` and `@` that of `█`, at the same thresholds of light, so the same cells
are lit. The others sit where the blocks' ink (a quarter for `░`, a half for `▒`, three quarters
for `▓`) reaches their ink relative to `@`, so the gradient reads the same, one step finer. The
other symbols the glitch uses are no denser than `@` or fall between these with nothing to add
(`-` and `:`, `*`, `+` and `=`, `#` and `%` measure within a few tenths of a percent).

### The phosphor filter

With `terminal-phosphor` set, every color in a terminal is drawn as that color at the
original's brightness: `ls`, `htop` and the prompt all turn phosphor and stay readable, since what
was bright stays bright and what was dark stays dark. Indexed colors are resolved to RGB first
(with xterm's default palette, as the outer terminal's own can't be read), RGB colors are taken as
they are, and the default colors are the terminal's (`ui.terminal`, else `ui.background`; xterm's
light grey on black when the theme leaves them to the terminal). Brightness is the perceived one
(HSP, the square root of the weighted squares of the channels), which ranks a pure blue as dim
but visible rather than black. Up to the phosphor's own brightness the color is the phosphor
scaled down; brighter colors go on from it towards white, so white stays white.

The filter is off by default, and then costs one check per frame of a terminal.

## The phosphor theme

`vortex_phosphor`, built in like `vortex`: phosphor green on pure black, a CRT's glow. A bit of
a joke, and genuinely usable: with one hue, contrast and style carry the meaning.

```toml
theme = "vortex_phosphor"
```

`theme = "matrix"`, the name it had before, still loads it (also in `inherits` and in a language's
`theme`), but it isn't listed.

- **Greens by brightness**, each step meaning one thing: bright (`#7dff9b`) for what leads
  (functions, headings, the primary cursor), normal (`#33dd66`) for the code, a step below for
  qualifiers (attributes, namespaces, labels), dim (`#2fa84f`) for comments, line numbers and
  inactive things, and softer still (`#279a45`) for punctuation and operators. The one other hue
  is **red for errors** (`#ff3b3b`): error diagnostics, their gutter and statusline marks, a
  failed shell or debug session.
- **Style does the rest**: bold for keywords, functions and what matters; italics for comments,
  types, parameters and hints; tinted green backgrounds for strings and constants, selections,
  search matches, the current line, diagnostics and diff lines.
- Warnings, info and hints differ by brightness and weight only (bold with a curly underline,
  normal with a dotted one, dim italic). Diffs: additions bright, deletions dim, with the `+`/`-`
  marks; conflicts bright on a tinted background.
- Every scope the vortex theme sets is set too (selections and cursors, the dashboard, the debug
  panel, the hex view, the commit log, watch mode's markers, bookmarks, line history,
  `:practice`...), so nothing falls back to an unreadable default.
- Its effects: the ASCII charset and the classic logo on the dashboard (runes and phosphor
  don't mix), a glitch on the logo (0.06), a slow one on the vortex (0.004), 0.02 on error
  diagnostics, and the terminals through a phosphor filter of its text green.

**What it took from Alabaster.** tonsky's [Alabaster](https://tonsky.me/blog/syntax-highlighting/)
highlights few things so that they stand out. The phosphor theme keeps its bolds and italics, its
character, and takes Alabaster's discipline about what deserves attention:

- *Not everything is highlighted*: only functions are bright and bold. Keywords stay bold at the
  text's green, so the code's definitions and calls lead; constructors, enum variants, builtins,
  macros, tags and `self` step down from bright to the text's green with their bold or italics.
- *Strings and constants are one family*: numbers, constants, booleans and characters sit on the
  strings' shade (`g_1`); escapes, regular expressions and special strings on the stronger
  `g_2`.
- *Punctuation and operators recede*: from 7.8:1 and 8.3:1, close to the text, to 5.8:1, below
  the comments (6.8:1) and still readable on the current line.
- *Comments are a second voice*: dim and italic, between the punctuation and the code.
- *Few steps*: each green means one thing, written next to it in the palette. `special`, a syntax
  capture too (Rust's `?`), is plain text; a picker's fuzzy match is `ui.picker.match`.

`line` (3.1:1) for punctuation, Alabaster's own proportion, was tried and read worse: on pure
black a lone `}` and the braces inside strings all but vanished.

Markdown follows the same idea: headings go from bright to dim green as the level goes down, bold,
and levels 1 to 3 sit on a dark green band. Strikethrough is crossed out and dim. The render mode
scopes are `ui.markdown.border`, `ui.markdown.dim` and `ui.markdown.reading` (a faint band). The
contrast test checks them.

Its contrast is tested (WCAG ratios, `vortex-view/src/contrast_tests.rs`): text on the background at least 7:1,
comments and inactive text at least 4.5:1, text on the tinted backgrounds (the current line, the
selections, strings) at least 4.5:1, the selection and the cursor distinguishable from the text
and the background. Measured: text 11.7:1 on the background, comments and
inactive text 6.8:1, text on the primary selection 5.1:1 (its lowest pair), errors 5.9:1, the
selection 1.7:1 against the background and the cursor 16.7:1. The same rows run on the vortex
theme too, printed only (`cargo test -p vortex-view contrast -- --nocapture`). Its syntax keeps
Alabaster's order (punctuation below comments below the text below the functions, keywords at the
text's green, literals on the strings' shade), with punctuation and operators at least 4.5:1, on
the current line too, and literals 4.5:1 on their shade.

## The mono theme

`vortex_mono`, built in like the others: [Alabaster Mono](https://tonsky.me/blog/syntax-highlighting/)'s
sober greys in Vortex's colors. Its only hue is the vortex theme's red; there is no purple
anywhere.

```toml
theme = "vortex_mono"
```

**From Alabaster Mono, its design.** The syntax is almost all one grey. Strings and constants sit
on a faint background shade, escapes and special strings on a slightly stronger one. Comments are
a dimmer grey, punctuation and operators dimmer still. Definitions, types, keywords, variables
and calls are plain text. Only what is wrong or changed gets a color. No bold or italic in code:
Markdown's headings and bold text and errors are bold, Markdown's italic text is italic, and
nothing else.

**From the vortex theme, everything else.** It inherits `vortex`, so it keeps its backgrounds,
greys, bolds in the UI, effects and every scope of this fork's screens, and replaces only the
syntax, Markdown, and every scope whose color was one of the vortex theme's purples. Its greys are
the vortex theme's own steps, picked by contrast against its background to match Alabaster Mono's
steps against its own:

| Alabaster Mono's role | Alabaster Mono (on its background) | `vortex_mono` |
| --- | --- | --- |
| Text | `#cecece`, 11.8:1 | `n_10`, 11.3:1 (the palette's `text` moves up to it) |
| Comments | `#777777`, 4.2:1 | `n_7`, 4.7:1 |
| Punctuation, operators | `#555555`, 2.5:1 | `n_5`, 2.2:1 |
| Inlay hints, virtual text | `#555555`, 2.5:1 | `n_5`, 2.2:1 |
| The shade of strings and constants | `#2a2a2a`, 1.30:1 | `n_3`, 1.32:1 |
| The shade of escapes and special strings | `#333333`, 1.47:1 | `n_4`, 1.64:1 |

**Its colors, all the vortex theme's reds:**

| Meaning | Color |
| --- | --- |
| Errors (bold), deletions, the error diagnostic | `red` |
| Warnings, changes | `red_faded` |
| Conflicts | `red_light` |
| Additions, info | `n_11`, the brightest grey; hints stay the vortex theme's `n_8` |
| What a picker's fuzzy match found (`ui.picker.match`) | `red_light` |

In the gutter the three signs read white added, faded red changed, red removed. Where whole lines
show as added (the diff view, the previews of hunks in the change lists and the commit log), a
white line next to near-white code would barely differ, so added lines sit on a faint grey band:
the diff view blends the white of `diff.plus` into its background by itself, and the previews read
`diff.plus.line`. Removed lines keep their red. Untouched code is never dimmed to make room.

**No purple.** Every scope whose color came from the vortex theme's purples (`purple`,
`purple_mid`, `purple_light`, `purple_soft`, `purple_dark`, `cursor`, `cursor_dim`, `plum`,
`selection`, `selection_primary`, `codex_cursor`, `band_purple`, `mode_screen`) moves to a grey,
white or a red:

- **The modes**: normal is `red` with white text, insert a dark red fill (`red_fill`), select the
  vortex theme's `crimson`, in the statusline and the primary cursor (insert's cursor stays the
  vortex theme's light grey bar).
- **Selections** are dark red fills (`band_red`, the primary `red_shade`), never a grey a string's
  shade could be mistaken for; the cursor line, menus and popups keep their greys, and a menu's
  selected item is `red_fill`.
- **The dashboard**: the title and the spinner `red`, the title's shadow `red_fill`, the keys white
  on `red`; the vortex fades from the title's red at the eye into the black of the background at
  the rim (`ui.dashboard.vortex.1` and `.2`), so its outer arms all but vanish. Its languages take
  `ui.dashboard.language.1` to `.5`, reds and greys in turn, since the syntax they would come
  from is one grey.
- **Markdown**: headings 1 to 3 on a strong red band, a faint red band and a grey band; their
  text goes from white down one grey step a level (`white`, `n_11`, `n_10`, `n_9`, `n_8`, `n_7`).
- **Codex** (the cursor `red_shade`, the relations `red_light`, the tints of top folders greys and
  reds in turn), watch and debug mode (their screen a faint red, `red_screen`), the hex view, the
  terminals' and the debugger's statusline items, `:practice`, jump labels: greys, white and reds.

The palette adds four entries: `white`, `red_fill` (`#5a1a22`), `red_shade` (`#4a141c`) and
`red_screen` (`#1a1011`).

Its tests (`vortex-view/src/mono_tests.rs`) check that no style it resolves, its own or
inherited, uses a purple of the vortex theme, by value; that it sets every syntax and Markdown
scope the vortex theme sets; Alabaster Mono's weights; the reds by meaning; and that the three
modes differ. Its contrast minimums are in `vortex-view/src/contrast_tests.rs`: text 11.3:1,
comments 4.7:1 (no more than half the text's), punctuation 2.2:1, strings 8.5:1 on their shade,
the modes 5.1, 9.1 and 6.5:1.

Inspired by tonsky's [Alabaster](https://github.com/tonsky/sublime-scheme-alabaster) and its Mono
variant, and by Wolf's [wolf-alabaster](https://github.com/wolf/alabaster-for-helix) themes
(`wolf-alabaster-dark-mono` is in `runtime/themes/`); no file was copied.

## A theme per language

A language can have its own theme: the whole editor takes the theme of the focused buffer's
language, so you see at a glance which language (and which way of thinking) you are in. It is
opt-in, per language, in `languages.toml`, the built-in one or yours (yours wins, as for any
language setting):

```toml
[[language]]
name = "rust"
theme = "gruvbox"
```

- **Which theme.** The focused buffer's language's, when it names one; otherwise the main theme
  (the config's `theme`, or the last `:theme`). Focusing another split or switching buffers
  switches it, at the next frame.
- **`:theme` overrides it.** An explicit `:theme NAME` shows that theme everywhere, whatever the
  language, until `vx` quits or `:language-themes` turns the languages' themes back on. Previewing
  a theme while typing `:theme` starts from the main theme.
- **`:language-themes`** turns them back on after a `:theme`, or off when they are on (the main
  theme everywhere). It says which in the status line. Nothing is saved: the next run starts with
  them on.
- **Screens keep the main theme**: the dashboard and the side by side diff are not a language.
- **Effects come along.** A theme's `[effects]` are part of it (see [Theme effects](#theme-effects)):
  a language whose theme is `vortex_phosphor` glitches its error diagnostics, and the dashboard
  keeps the main theme's effects.
- **Loaded once.** Each language theme is loaded the first time it is needed and kept in memory
  for the run; nothing is written to disk. One that fails to load (a typo, no `ui.selection`) is
  a warning in the log, once, and the language uses the main theme.

### Limitations

- One theme for the whole screen: splits of different languages side by side show the focused
  one's theme in all of them.

## The debugger

Upstream's experimental debugger (DAP) with a real panel: variables, watch expressions, the call
stack, the breakpoints and a console below the splits, the line the program stopped at, and its
state in the statusline. Tested against `lldb-dap` (Rust, C) and `js-debug` (JavaScript,
TypeScript).

Vortex ships no debug adapter: like language servers, you install them, and `languages.toml`
says how to start them (see [Adapters](#adapters)).

The debugger is driven from [debug mode](#debug-mode), entered with `space G`: a mode with its own
keys and a three-row bar, whose spectator mode plays the program like a video.

### Debug mode

The debugger is driven from a mode, like [watch mode](#watch-mode): while it is on, its keys come
first, one key per command, and its state, the transport, the record of the run and the keys are on
the [mode bar](#the-mode-bar), in three rows. Playing, stepping, rewinding, breakpoints and
threads are all keys of the mode, so the debugger works like a video player: play, pause, one line
forward or back, jump to the next breakpoint, click on the timeline to seek.

**Entering and leaving.**

| Key or command | What it does |
| --- | --- |
| `space G`, `:debug-mode` | Enter debug mode (`:debug-mode` again leaves it) |
| `vx --debug [program] [-- args]` | Start in debug mode and launch the program (see [`vx --debug`](#vx---debug)) |
| `Esc` | Leave debug mode. The session keeps running, paused or playing, and the panel stays as it is. With the panel focused, its own `Esc` comes first (it hides), then this one |

One mode at a time: entering debug mode leaves [watch mode](#watch-mode) as its `Esc` does (its
session goes on recording, `:watch` comes back to it), and `:watch` or `vx --watch` leaves debug
mode. Without a session debug mode starts in view
mode (there is nothing to follow): set breakpoints, then `s` launches. When a session starts, the
mode follows it.

The keys are the layer `[keys.debug]` (see [Watch mode's keys](#watch-modes-keys) for how a layer
is remapped); `?` shows them as configured. A command that has no key is still in the command
palette (`space ?`).

#### Keys

| Key | Live | In rewind |
| --- | --- | --- |
| **Playback** | | |
| `Space` | Play or pause. A program running at full speed is paused (DAP `pause`) | Plays on, back to live |
| `l` | The next line: one playback step | One recorded stop forward; past the last, live |
| `h` | The previous line: into rewind, one recorded stop back | One more stop back |
| `L` | The next breakpoint: [continue](#engine) at full speed to your next breakpoint | The next breakpoint mark of the record, else live |
| `H` | The previous breakpoint: into rewind, at the stop nearest the previous breakpoint mark | The same, from where you are |
| `k`, `j` | Play faster, slower | The same |
| `p` | Nothing (only in rewind) | Back to live: the present |
| `f` | Fast forward to the first change of a watched value (`f` again cancels) | Goes back to live first |
| `r` | Run (or play) to the cursor's line | Goes back to live first |
| `e` | What playback follows: own, lib, std | The same |
| **Stepping** | | |
| `.`, `i`, `o` | Step over, into, out | Go back to live first |
| **Threads** | | |
| `>`, `<` | Spectate the next, previous thread | The same |
| `t`, `F` | Pick a thread, a stack frame | The same |
| `z` | Freeze or thaw the spectated thread | The same |
| `a` | Only the spectated thread runs during steps, or all do | The same |
| **View and breakpoints** | | |
| `v` | View mode, or follow again (see below) | The same |
| `b` | Add or remove a breakpoint on the cursor's line | The same |
| `B` | The type of the breakpoint on the line: any thread, main thread only, sub-threads only | The same |
| `C`, `M` | The condition, the log message (a logpoint) of the breakpoint on the line | The same |
| `E` | Stop on exceptions (the adapter's filters), or don't | The same |
| **Session** | | |
| `s` | Start: pick a template of the language, answer its prompts (the picker of every template when the file's language has no debugger) | |
| `S` | End the session: terminate a launched program, detach from an attached one | The same |
| `R` | Restart | The same |
| **Inspect** | | |
| `x` | Evaluate an expression in the selected frame; the console shows it and its value (`:debug-eval expr`) | Refused |
| `w` | Add a watch expression | The same |
| `V` | The panel's variables, focused | The same |
| `m` | The [memory](#memory) of the value under the panel's cursor (`:debug-memory [expr\|0xaddr]` for an expression or an address) | The same |
| `c` | The capture settings | The same |
| `X` | Clear the time labels | The same |
| **Panel** | | |
| `Tab`, `Ctrl-g` | Focus the panel; in the panel, `Tab` and `Ctrl-g` go back to the editor | The same |
| `P` | Show or hide the panel | The same |
| **Mode** | | |
| `?` | The key help box: every key above, in these groups, built from the keymap | The same |
| `Esc` | Leave debug mode | The same |

Keys that change a value (`x`, setting a variable in the panel) are refused in rewind, which is
history, never re-execution.

Where the keys of the old `space G` menu went (the menu is gone: `space G` enters the mode):

| Old | New | Old | New |
| --- | --- | --- | --- |
| `space G l` | `s` | `space G space`, `h` | `Space` |
| `space G r` | `R` | `space G n`, `i`, `o` | `.`, `i`, `o` |
| `space G t` | `S` | `space G v` | `V` |
| `space G p` | `P` | `space G M` | `m` |
| `space G b` | `b` | `space G s t`, `s f` | `t`, `F` |
| `space G C-c`, `C-l` | `C`, `M` | `space G .` | `l` |
| `space G e`, `E` | `E` (a toggle) | `space G +`, `-` | `k`, `j` |
| `space G c` | `L` | `space G g` | `r` |
| `space G m` | `e` | `space G [`, `]` | `h`, `l` |
| `space G L` | `p` | `space G R` | `c` |

`w`, `x`, `X`, `f`, `z`, `a` and `< >` are where they were, after `space G`. Every command is
still in the command palette.

#### The bar

Three rows, above the message area:

```text
 DEBUG ❚❚ paused · breakpoint   H |◀  h ◀◀  Space ▶  l ▶▶  L ▶|     j −  2 lines/s · own  k +
 ·░▒▓█▓▒░·░░▒▒▓███▒░  ✕  ┄full speed┄  ░▒▓█▓▒░░  ●  ░░▒▓▒·  ‖ ┃
  v view   b breakpoint   e own   f change   r cursor   > thread   S stop   main · src/main.rs:30
```

**Row 1, the transport.** On the left the state, then the badges `|◀` (`H`), `◀◀` (`h`), `▶` or
`❚❚` while playing (`Space`), `▶▶` (`l`) and `▶|` (`L`), in the middle; in rewind `p present` too.
On the right the speed and what playback follows (`8 lines/s · own`), between the badges of its
keys: `j −` slower, `k +` faster.

| State | When |
| --- | --- |
| `DEBUG ○ no session` | nothing is running |
| `DEBUG ◌ starting` | the session is starting |
| `DEBUG ▶ playing` | playback is on |
| `DEBUG ❚❚ paused` | the program is stopped, with `· <reason>` when a breakpoint, an exception or a pause stopped it |
| `DEBUG ▶ running at full speed` | a continue on the engine |
| `DEBUG ▶▶ fast forward · 12` | fast forward, with its count |
| `DEBUG ▶ blocked in f 1.2 s` | a step that doesn't stop |
| `DEBUG ◀◀ rewind 128/2,048` | rewinding: the stop and how many are kept |
| `DEBUG ○ exited 3`, `DEBUG ○ ended` | the program ended |
| `DEBUG ◜ ━━━─── installing breakpoints · 12/48 files` | the [engine](#engine)'s loading animation |

**Row 3, the keys.** `s start` without a session; `v view` or `v follow`; `b breakpoint`; in view
mode `B type`; with a session `e own` (what playback follows), `f change` (fast forward to a
change), `r cursor` (run to the cursor), `> thread`, `S stop`; then `Tab panel`, `? keys`,
`Esc leave`: every label fits a 120-column window. Each is a badge: a click runs it. On the right of
the row is the note, what the last key did or why it waited (`following: v looks around to move`),
else the spectated thread and its place: `main · src/main.rs:30`. The note gives way first (cut, then
gone) so that it never hides a label; then a narrow window drops the labels, then the last badges.

#### The lineline

Row 2 is the [record](#the-record) of the run drawn as one row of cells, as wide as the bar. It
reads like a video's timeline: the left end is the oldest hit kept, the last column is now.

- **Scale.** The range from the oldest hit kept to now is mapped evenly onto the columns, apart from
  the full-speed gaps. The last column is **now**: the live playhead `┃` (ASCII `|`); in rewind
  `▕` (`]`), the end of the record; `■` once the program ended. Marks recorded after the last hit
  go in the last column.
- **Density.** A span's cell shows how often the spectated thread ran in it, normalized to the densest
  cell, with the [dashboard](#dashboard)'s shades: ` ·░▒▓█` (ASCII ` .:=#&@`, as the theme's
  `charset` says).
- **The playhead.** In rewind, `┃` is drawn on the cell of the stop you are at, over everything.
- **Marks.** When several share a cell, the first of this list shows:

  | Mark | Glyph | ASCII |
  | --- | --- | --- |
  | an exception | `✕` | `!` |
  | a breakpoint hit (also one that didn't pause: a type that didn't match) | `●` | `*` |
  | a switch to another thread (the first thread followed is no switch) | `⇄` | `/` |
  | the program's end | `■` | `$` |
  | a pause | `‖` | `"` |
  | every covered file has its hidden breakpoints from here | `✓` | `+` |
  | the selected variable written, read here (reserved: not recorded yet) | `▾`, `▿` | `w`, `r` |

  Below the marks come the dead stretch and the density.
- **Dead stretches.** Cells before the spectated thread started and after it exited are `─` (ASCII
  `_`) in the error color: the thread wasn't there.
- **Full-speed gaps.** A run at full speed isn't counted line by line, so it takes columns of its own:
  `┄full speed┄` (12 columns) when every gap fits in a third of the width, else `┄┄┄`, else one `┄`
  (ASCII `~`).
- **Click** a cell to seek: the last column goes to the present; a span, to the recorded stop of
  the spectated thread nearest the middle of the cell; a gap, to the stop nearest its counter.

#### Following and view mode

With a session the mode **follows**: each stop moves the view to the spectated thread's line, and
rewind follows the recorded stop the same way. The line is kept in the middle third of the view: no
scroll while it stays there, centered when it leaves it; a stop in another file opens it centered.

While following, the movement and search keys of the editor do nothing (the bar's note says `v looks
around to move`), and neither do the keys that edit (`Esc leaves debug mode, then edit`). Moving the
focus to another window (`Ctrl-w h/j/k/l`, `Ctrl-w w`) works: the stops show in the window for
documents.

`v` is **view mode**: your own cursor, drawn as in select mode (`ui.cursor.select`), moves and
searches freely, and the stops don't move the view (playback goes on). `v` again follows, jumping to
the current stop. A click or a scroll with the mouse in the text enters view mode too. In view mode
the keys of the mode stay its own (`h j k l w b e f x`...): move with the arrows, `Ctrl-d` and
`Ctrl-u`, the page keys, the `g` menu, `/` and `n`/`N`.

`b`, `B`, `C`, `M` and `r` act on the cursor's line: while following, the line of the stop; in view
mode, where your cursor is.

Outside debug mode, with a session running, playback steps don't move the view (you are editing); a
pause (a breakpoint, an exception) still jumps there.

#### Breakpoints

Breakpoints are set in debug mode only: `b`, `C`, `M`, `B`, and a click in the gutter. Outside it
the commands say `breakpoints are set in debug mode`. They stay in memory across sessions and are
sent to the adapter whether or not debug mode is on.

A breakpoint has a type (`B` cycles it): **any thread** (the default), **main thread only**, or
**sub-threads only**. The main thread is the first one the adapter reported. Verified and
unverified glyphs:

| Type | Verified | Not verified |
| --- | --- | --- |
| any thread | `●` | `◯` |
| main thread only | `▲` | `△` |
| sub-threads only | `▼` | `▽` |

A turned-off breakpoint is `○` whatever its type. The panel's list shows the type (`main thread
only`, `sub-threads only`) after the line.

A hit on a thread the type doesn't match isn't a stop: it is recorded as a breakpoint hit (a `●`
on the lineline), continued at once, and the camera stays where it is.

**The gutter.** In debug mode the gutter's breakpoint column shows breakpoints only; outside it,
the bookmarks only (and breakpoints aren't drawn). The two never share the column.

#### `vx --debug`

`vx --debug [program] [-- args]` starts in debug mode and launches the program, without the
dashboard. A source file (a file of a language that has a debugger) is launched with that
language's templates; anything else is an executable, launched with the templates of every language.
A template fits when:

- it launches (`request = "launch"`) and one of its prompts is a filename prompt that fills
  `program`;
- its `takes` agrees with the program: `takes = "executable"` or `takes = "source"` in the debugger
  template in `languages.toml`; unset means either;
- its prompts are exactly the program, plus one that fills a list argument whole (`args = ["{1}"]`)
  when arguments were given;
- its adapter's command is installed (on `PATH`).

Of the templates of one adapter that fit, the first in the config's order is kept (`binary`, not
`binary (terminal)`). One template left: the program launches at once, with its arguments filled in
(quoted where they have spaces). Several: a picker of `adapter: template`, with the language. None:
an error, such as `no installed debugger of rust launches a source file`. `vx --debug` alone opens
the template picker.

#### The status line

While debug mode is on, the debugger's notes (what a key did, an expression's result, a step's
outcome) go to the bar's note, on the right of the third row, not the status line. Errors still
go to the status line, and outside debug mode the debugger's messages do too.

### The panel

Five sections: **Variables** (the scopes of the selected frame, a tree), **Watch** (your
expressions), **Call stack** (the threads; the current one open on its frames), **Breakpoints**
(all of them, by file) and **Console** (the program's output, the adapter's messages, and what you
evaluated). From 120 columns the console shows beside the data section; narrower, it is the fifth
tab. The tab bar shows the session's status and name, and the search of the section.

The panel is a [screen](#screens): a window of its own kind, opened at the bottom by default and
placed and sized by `[editor.debugger.panel]` `position` and `size`. `Esc` or `q` while it is
focused hides it; `Esc` in a text window doesn't. It is **one** screen with its five sections
because they share one stop, one cursor model and one layout (the console beside the data from 120
columns): splitting it into windows would duplicate that state for nothing. It opens when a session starts (the editor keeps the
keys) and hides when it ends; `P` in debug mode shows it again with the last console. By default it
opens along the bottom of the editor, `size` percent high; `position` puts it at the `top`, `left`
or `right` as the terminal's, and it shares no place with a terminal. `Tab` or `Ctrl-g` in debug
mode, or `Ctrl-g` outside it, focuses it. As any window it follows the window motions, resizing and
`:q`; in a wide window its own layout puts the console beside the data, not by splitting windows.

```toml
[editor.debugger.panel]
position = "bottom"   # "bottom", "top", "left" or "right"
size = 33             # percent of the editor in that direction; kept between 10 and 90
```

`Esc` or `q` on the focused panel hides its window (after a section's search, which takes the first
`Esc` to clear itself); `P` shows it again. `Ctrl-g` still goes back to the documents, leaving the
panel where it is. `Esc` in a text window no longer hides the panel while it is unfocused. In
debug mode (or watch mode) with the panel focused, the first `Esc` hides the panel and a second
one leaves the mode.

Its keys, when focused, are modal like the fork's pickers. The keys it doesn't take go to debug
mode while debug mode is on, so `Space`, `H`, `L`, `.` and the rest of the mode still work
with the panel focused:

| Key | What it does |
| --- | --- |
| `j` `k`, arrows, `gg` `G`, `Ctrl-d` `Ctrl-u` | Move |
| `Tab` `Shift-Tab`, `w` `b`, `1`-`5` | The next, previous, or a given section; in debug mode `Tab` goes back to the editor instead (`Shift-Tab`, `w`, `b` and `1`-`5` still switch) |
| `Enter` | Open or close a node; select a frame (or a thread: its top frame), which jumps to its code and shows its variables; go to a breakpoint; in the console, evaluate |
| `l` `h` | Open, close (on a closed node: to its parent) |
| `s` | Search the section as you type (`Esc` in the panel clears it) |
| `c` | Change: a variable's value (DAP `setVariable`, or `setExpression`), a watch expression, a breakpoint's condition |
| `m` | A breakpoint's log message |
| `a` | Add a watch expression; on a variable, watch it |
| `d` | Delete the watch or the breakpoint; in the console, clear it |
| `t` | Turn a breakpoint off or on (off: kept in the list and the gutter as `○`, not sent to the adapter) |
| `y` | Yank the value (the line, in the console) |
| `i` | Evaluate an expression (history in the `=` register) |
| `z`, `o`, `p` | Freeze or thaw the thread under the cursor (the spectated one outside the call stack); only the spectated thread runs; continue or pause the thread under the cursor |
| `u` | The step's unit (line, statement, instruction), when the adapter offers it |
| `*` | Mark a variable: fast forward stops when it changes |
| `{` `}` | Rewind ten stops back or forward |
| `M` | The [memory](#memory) of the value under the cursor (`▦` after it), in the hex view |
| `:`, `Ctrl-Space` | The command line; the scratch terminal |
| `q`, `Esc` | Hide the panel's window |
| `Ctrl-g` | Back to the editor (the panel stays) |

The panel has no row of hints: the keys are in debug mode's `?` box and on the bar. The loading
animation (a spinner, `installing breakpoints · 12/48 files`) shows in the panel's top row outside
debug mode, and in the bar's state in debug mode.

The mouse: a click focuses the panel and puts the cursor on the row (a second click acts like
`Enter`, a click on a tab switches to it), the wheel moves, a click elsewhere gives the keys back.

### At a stop

At every stop the panel loads, in the background: the threads, the stack of the thread that
stopped (and the editor jumps to its top frame), the scopes of that frame with the first cheap
scope open, every node you had opened (by its path of names: the adapter's references change at
each stop), and the watches. A value that differs from the previous stop in the same function is
marked. A node loads its children when you open it. A load that a newer stop or resume overtook is
dropped, so stepping fast never shows old values.

While debugging the editor marks the line the program stopped at (`ui.highlight.frameline`, and `▶`
in the gutter) in every split of its file, and the breakpoints in the gutter: `●` verified by the
adapter, `◯` not yet (or not at all: the console or the breakpoint's row says why), `○` turned off.

The statusline element `debug` (in the default layout, before `shell`) shows `DBG running`, `DBG
stopped: breakpoint`, then `DBG exited 3` (or `DBG ended`, when the adapter gave no exit code) until
the next session.

### Spectator mode

Watch the program like a video, or a game's spectator mode: it plays line by line at the speed you
choose, you follow one thread and cut to others as they come, pause anywhere to look or change a
value, and scrub back through what you already watched.

Spectator mode is driven from [debug mode](#debug-mode): `Space` plays and pauses, `l` and `h` are
the next and previous line, `L` and `H` the next and previous breakpoint, `k` and `j` the speed,
and the bar's [lineline](#the-lineline) is its timeline. Its old keys in the panel moved there:
`Space`, `+ -`, `n`, `< >`, `e`, `r`, `f`, `L`, `[ ]`, `R` and `x` became `Space`, `k j`, `l`,
`< >`, `e`, `r`, `f`, `p`, `h l`, `c` and `X` of debug mode (the panel keeps `{ }`, `z o p u * M`
and the data keys), and they work with the panel focused, since debug mode takes the keys the
panel doesn't.

**Playback** runs on the [engine](#engine): a hidden breakpoint on every line of your code, so
the program continues and stops at its next line, wherever it is; Vortex waits out the speed's
interval there, and continues it again. With `engine = "stepping"` it steps instead: step, wait for
the stop, draw it, wait out the interval, repeat. Speeds go from 0.5 to 25 lines per second (0.5,
1, 2, 3, 5, 8, 12, 18, 25; 2 by default). Your breakpoints, exceptions, a pause and the program's
end pause it; so does a stop at one of your breakpoints on another thread, and the camera cuts to
that thread. Values load at every stop like at any stop
(only the open nodes), changes marked; while playing the view scrolls only when the line leaves
it, instead of centering at every step. With `supportsSteppingGranularity` the step's unit can be
a statement or an instruction (`u`); line by default.

**What playback follows**, cycled with `e` (shown on the bar, `8 lines/s · own`): `own` (the default)
stays in your code, `lib` also goes into libraries, `std` into everything, the language's runtime
included. On the engine, that is which files get hidden breakpoints (`lib` and `std` are a work in
progress: see [Engine](#engine)). With `engine = "stepping"`, a playback step is a `stepIn`; when
the frame it lands in isn't one the mode follows, `stepOut`s until it is, all counted as one
step. Frames are classified by their source path:
**std** when they have no source, or their path (or source name) contains one of the runtime's
pieces: `/rustc/` and `/lib/rustlib/src/` (Rust's sysroot as rustc records it, and as rustup
installs it), `/usr/include/`, `/usr/lib/`, `/usr/src/` (C headers and system sources), `node:` and
`<node_internals>` (Node's internals); **lib** when it contains a library's piece
(`/.cargo/registry/`, `/.cargo/git/`, `/node_modules/`, `/vendor/`) or is outside your folders;
**own** inside the workspace, or the launch's `cwd` or program's folder when they are elsewhere
(or inside the folders `own-paths` names, when it is set). The lists can be set per language, in
its debugger:

```toml
[language.debugger]
std-paths = ["/rustc/", "/lib/rustlib/src/"]
lib-paths = ["/.cargo/registry/", "/third_party/"]
own-paths = ["/home/me/work/app/server"]   # instead of the workspace and the launch's folders
```

A step that doesn't stop (blocking I/O, a lock, a sleep) shows `blocked in <function>` and a
running timer after half a second, in the panel, the bar's state and the statusline; `Space` pauses it there (DAP
`pause`), so you see where it waits.

**Fast forward** (`f`) plays as fast as the adapter goes, without moving the view, and compares at
each of the spectated thread's stops the watch expressions and the variables you marked (`*`, `◆`
in the tree) with their values when it started; it stops at the first change and says `old -> new`
(status line and console). Your breakpoints and the program's end stop it too; `f` or `Space`
cancels it.

**Run to cursor** (`r`): paused, the program runs until the spectated thread reaches the cursor's
line: on the engine, its hits are checked against that line by their position alone (no frames are
loaded on the way); where the line has no hidden breakpoint (or with `engine = "stepping"`),
through a temporary breakpoint, removed at the next stop, whatever it is. Playing, playback goes on
until that line.

**Threads.** Playback follows one thread, `◉ spectating` in the call stack (where every thread of
every session is, under its session's name when there are several: js-debug runs each worker in a
session of its own) and `T2 name` in the statusline. `<` and `>` cut to the previous and next
thread; `Enter` on a thread spectates it. A thread starting or exiting shows in the call stack
(and the log), not in the status line. To force a suspected race by hand, schedule the threads
yourself: `z` freezes a thread (`❄ frozen`: it never runs during steps, continues or playback
until thawed, and a running thread is paused as it freezes), `a` makes steps and continues run only
the spectated thread (`o` in the panel), and `p` in the panel continues or pauses the thread under the cursor. For example: step
A to the check, freeze A, run B through, thaw A and continue it. This is DAP `singleThread`: the
adapter must say it supports it (`supportsSingleThreadExecutionRequests`); without it `z` and `a`
say that the adapter runs every thread on each step, and aren't offered (except between sessions,
which never run each other's threads). Adapters that stop every thread at a stop (lldb's
all-stop) can run one thread or all of them: with a thread frozen, steps of the others run them
alone. Adapters whose threads stop one by one (`allThreadsStopped: false`) also get a continue for
each thread that isn't frozen.

An adapter that honours `singleThread` without saying so can be told in its debugger config,
which assumes capabilities over the adapter's `initialize` answer:

```toml
[language.debugger]
capabilities = { supportsSingleThreadExecutionRequests = true }
```

lldb-dap (18, 20 and 21) doesn't advertise it: lldb-dap 18 ignores `singleThread`; lldb-dap 20
honours it for `next` and `stepIn` but not for `stepOut`, which runs every thread (so with it,
playback's step outs of library code let frozen threads run: force interleavings with
`.`); lldb-dap 21 answers a `continue` with `singleThread` (`allThreadsContinued: false`)
and then runs nothing at all, so with the capability forced on, playback on the engine (which
continues) stands still while a thread is frozen. An adapter that stops every thread may also report each of them in a `stopped` event
of its own (lldb-dap does, with the reason of their last stop); those marked `preserveFocusHint`
only update their thread's state, so they don't move the camera or pause playback.

**Time per line.** After each playback step, the line the program left gets a greyed label at its
end, like inline blame (`ui.virtual.step-time`): how long the step took, minus the cost of stepping
itself, e.g. `12 ms`, or `12 ms (3 cpu)` when the CPU time can be read, and `×4` when several steps
counted. On the engine a step is the time from the `continue` to the spectated thread's next hit,
minus the overhead of a hit (calibrated the same way, on plain continues: the next hit in the same
function at the same depth, no other thread's hit between them) and, with an adapter that stops
every thread at a hit, the overhead of each other thread's hit on the way. Each time is also kept
on the [lineline](#the-record) with the thread and the frame (function and depth) it ran in. Labels stay on the lines visited this session, adding up, so the code turns into a rough
flame graph; `X` clears them. The method:

- each request of a step (the step in, then any step out of library code) is timed from when it is
  sent to when the adapter's `stopped` event arrives, stamped as it comes off the connection, not
  when the editor gets to it (the editor may be drawing or loading values): that includes the round
  trip to the adapter and the debugger's own work;
- that overhead is measured continuously, per kind of request: for a step in, the median of the
  faster half of the last 32 plain steps (one request, the same function before and after); for a
  step out, the same over the last 32 step outs (most leave a cheap library call; lldb's step out
  costs several times its step in). A step's time is the time of its requests minus their
  overheads;
- a step under 1 ms after that (`[editor.debugger] time-threshold`), or under its own overhead (the
  overhead varies about as much as it is), counts as nothing, so cheap lines stay clean and the
  correction's noise doesn't pile up on them; nothing is labelled until 5 plain steps calibrated it;
- when the adapter says the debuggee is a local process (the DAP `process` event, its
  `systemProcessId`), on Linux the CPU time is the thread's (`/proc/<pid>/task/<tid>/stat`, when
  the adapter's thread ids are the OS's, as lldb's are), else the process's (`/proc/<pid>/stat`);
  on macOS the process's (`proc_pidinfo`); elsewhere wall time only. Busy is the CPU part, the rest
  waited.

It is a debugger's stopwatch, not a profiler: a step runs the line under the debugger (single
stepping and breakpoints cost far more than the code), so only times well above the overhead mean
something, and the CPU time of the process includes the threads that run during the step. Measured
with lldb-dap 20 on a debug build: plain steps cost 2-5 ms and step outs 2-25 ms; a line that sleeps
300 ms read `314 ms (0 cpu)`, a line summing 20 million numbers through an iterator `472 ms (260
cpu)`; a line calling a trivial library function (`total += n` through `AddAssign`) mostly stays
clean, with an occasional 5-10 ms of the debugger's jitter.

**Rewind.** Every stop is recorded whole, because a value missed at a stop can never be fetched
later: the thread, where it is, its call stack, and the variables of every frame of the thread (not
only what was open), and the watches. Caps keep it affordable: 3 levels of variables below each
scope, the first 100 children of a variable (and how many more there were), 2,000 stops (the oldest
go). Where a level costs much and says little, less is recorded: frames playback doesn't follow
(the runtime's, in `own` mode: a Rust stack has a dozen of them under `main`) keep their own
variables, not what is inside them; registers keep their groups; an expensive scope (js-debug's
global object) and a scope without a hint that every frame repeats (lldb's globals) are recorded in
the top frame only. Frames that can't have changed since the stop before aren't fetched again:
playing line by line, the frames under the top one are mostly the same calls, waiting at the same
lines, and those carry the variables recorded then. A frame is the same when it is on the same
thread, at the same depth counted from the bottom of the stack (the top changes, the bottom
doesn't), in the same function and source, at the same line (adapters give frames new ids at every
stop, so ids can't tell). The top frame is always fetched, and so is a frame whose line moved,
which is how a return into a carried frame fetches it again. Nothing is carried at the first stop
of a session, the first after a thread switch, after the capture settings or the follow mode
changed, after the thread ran lines that weren't recorded (a full-speed run, a run to the cursor),
or while hidden breakpoints are still going in. In rewind a carried frame says so above its
variables, `carried from step 128` (`ui.debug.carried`): the step that fetched them. A callee can
change a caller's locals through a pointer or a reference while the caller isn't on top, and a
frame that runs again at the same line between two stops (a loop on one line; library code that
isn't recorded calling back into yours) keeps the values it had: those changes show when the frame
is fetched again (its line moves, or it is the top). The requests of a stop go out together, a
level of the tree at a time, at most 16 at once. With lldb-dap and rustc's formatters a stop of the
example program costs about 15 requests (74 when every frame is fetched) and 50 KB. Recording runs
in the background, so the screen never waits on it; playback waits for it before its next step (a
stop's references are only valid until the program moves), which may lower the top speed. `c` opens the capture settings in the panel: depth, collection size and history length
(`unlimited` allowed, with a warning), with the cost measured over the last stops (requests per stop,
memory per stop and in all) or estimated before any. `h` and `l` (`{` `}` by ten, in the panel) scrub back and
forward: the editor and the panel show that stop, read-only, under an unmissable marker,
`REWIND · step 132/480 · nothing is executing` in the panel and `REWIND 132/480` in the statusline
(`ui.debug.rewind`), values greyed; `Enter` on a frame shows that frame's variables. Changing values
and evaluating are refused in rewind. `p`, `l` past the last stop, playing or stepping go back to
live.

The defaults are settings (read at startup and when the config is reloaded):

```toml
[editor.debugger]
speed = 2                  # lines per second (the nearest of the speeds)
follow = "own"             # std, lib or own
capture-depth = 3          # or "unlimited"
capture-collection = 100   # or "unlimited"
history = 2000             # stops; 0 records nothing; or "unlimited"
capture-memory = 4096      # bytes per memory view; 0 records none; or "unlimited"
time-labels = true
time-threshold = 1         # milliseconds
engine = "breakpoints"     # or "stepping"
line-record = 1000000      # hits of every thread kept on the lineline; or "unlimited"
```

### Engine

Playback's engine: **hidden breakpoints on every executable line** of the code the follow mode
covers. The program runs (`continue`), stops at each line, and Vortex decides at each hit whether
to pause there or to continue, and when. It replaces stepping (`stepIn`, then `stepOut`s) as the
way playback advances; `engine = "stepping"` keeps the old way, to compare both on the same program
or for an adapter that can't do breakpoints on lines (a session whose adapter verifies no line
breakpoint at all falls back to it by itself, and says so).

**Which files.** In `own` mode: every source file of the session's languages (the languages whose
debugger is the session's adapter; for an adapter no language names, the languages of the open
documents) in the folders of your code: the workspace, and the launch's `cwd` and program folder
when they are elsewhere, or `own-paths` when set (see [Spectator mode](#spectator-mode)). That is
git-tracked and untracked files that aren't ignored, at most 5,000 files. `lib` and `std` are a
**work in progress**: they add the sources the adapter lists (`loadedSources`, where it offers it:
js-debug does, lldb-dap doesn't) and, as the spectated thread's frames show them, the files of the
frames the mode follows; files that can't be enumerated upfront (all of lldb's libraries and
runtime until a stack reaches them; code without debug info, which can't have breakpoints) are
covered by stepping for the spectated thread, as before the engine. Switching to `lib` or `std`
warns first, in the status line and the panel's console: absurdly slow, and programs with timeouts
may fail.

**Which lines.** DAP `breakpointLocations` where the adapter offers it and answers with lines.
Otherwise (or when it answers nothing for a file) a breakpoint on every line, keeping only the ones
the adapter verifies on the line asked for: adapters move a breakpoint on a line without code to the
next line with code, and those duplicates are dropped by sending the file again with the kept lines.
A breakpoint the adapter can't resolve yet (verified false without a line: js-debug before the
script loads) is kept, and its `breakpoint` event decides later: moved, it becomes a stray (its hits
are ignored, and the file is sent again without it). What the adapters do:

| Adapter | `breakpointLocations` | Without it |
| --- | --- | --- |
| lldb-dap 21 (Rust) | offered, but answers no location for Rust sources (it looks the file up by compile unit, and rustc's units aren't named after files) | verify and drop: answers at once, moved lines verified on the next line with code, lines outside any function unverified |
| js-debug | offered; it answers only once the script is loaded, so before the launch it times out (after 1 s for all the files at once) | every breakpoint unverified, no line; `breakpoint` events verify them as the script loads, moved ones to their real line |

lldb-dap 18 and 20 weren't available to test. lldb-dap 21 ends the session on a request bigger than
64 KiB, so no `setBreakpoints` carries more than 4,000 breakpoints: a bigger file is probed in
chunks, and a file with more executable lines than that gets hidden breakpoints on its first 4,000
(the console says so). The lines found are remembered for the editor's session (in memory, by file
and modification time), so a restart sends them without finding them again.

**Merged with yours.** `setBreakpoints` replaces every breakpoint of a source, so each request for
a covered file carries your breakpoints first and the hidden ones after, and the answer is split the
same way: your breakpoints keep their ids, verification, conditions, hit counts and log messages
exactly as before. A line with one of your breakpoints gets no hidden one (lldb-dap merges two
breakpoints on a line into one). The engine knows its breakpoints by the ids the adapter gave them;
they never show in the gutter or the panel's breakpoints, and don't follow edits made while
debugging (like yours).

**Installing.** At the session's configuration, before `configurationDone`: the files are found on
a background thread, then sent four requests at a time, the files likely to run first ahead of the
rest: the open buffers, the launch's program when it is a source file, and the files with your
breakpoints. Once those are in, your breakpoints in other files and the exception filters follow,
then `configurationDone`, and the program starts while the rest go in behind it, with the loading
animation saying so (`installing breakpoints · 120/486 files: lines in the rest aren't counted
yet`): until a file is in, its lines aren't hit, so playback passes through them unseen and the
lineline doesn't count them (the spectated thread, when it stops in such a file, steps through it
as without the engine). When the last file is in, the lineline gets a `covered` mark: before it,
coverage was partial. When none of the files is one of those (nothing open, no breakpoint), the
program waits for all of them, as before. The program stops at the first line of your code that
runs, on whichever thread: that thread is spectated, playback paused (`Stopped at the first line of
your code that ran`). Switching the follow mode (`e`) sends the whole set again for the
new mode, and the restore after a full-speed run puts it back, both in the same order (the
spectated thread's file first) and both letting playback go on once those are in. `L` while
a set goes in (right after a stop, while the hidden breakpoints are put back) runs at full speed once
it is complete (the note says so). While breakpoints are installed, lifted or restored, the loading animation
shows in the bar's state (the panel's top row outside debug mode) (a spinner, a bar that fills as files are done with a glow running along
it, `installing breakpoints · 12/48 files · 3,410 lines`) and the statusline `DBG … · ◜ 12/48`; the
editor stays usable.

**At each hit.** Where a hit is comes from its breakpoint id, not from a `stackTrace`, so a hit of a
thread nobody watches costs the `stopped` event, a lookup and a `continue`: the DAP client itself
continues those as they come off the connection (`vortex-dap/src/hits.rs`), without waiting for the
editor, which only records them. Then:

- the spectated thread's hit is a stop, shown and recorded whole as rewind does; playing, it waits
  out the speed's interval and continues; paused, it stays;
- another thread's hit is recorded and continued at once, unpaced. With an adapter that stops every
  thread at a hit (lldb's all-stop) that continue runs them all, so while a thread is frozen (`z`)
  every continue goes alone, with `singleThread`, the other threads' hits too: the frozen thread
  never moves, and in an all-stop session only the thread you continue runs (`o` as before);
- a hit of one of your breakpoints goes through one decision (`breakpoint_pauses` in
  `vortex-view/src/debug/engine.rs`: the breakpoint, the thread, the main thread), which pauses for
  now; a stop at yours on another thread cuts the camera to it, as before. Exceptions, a pause and
  the program's end pause playback as before;
- `.`, `i`, `o` continue the thread and end at its next hit where the step would have: the
  next line anywhere for `i`, the next line not deeper for `.`, the next line above for `o`.

**Full-speed runs.** `L` lifts every hidden breakpoint (each covered file sent again with
yours alone), continues at full speed, and puts them back at the next stop, whatever it is,
behind the loading animation. The lines run at full speed aren't counted: the lineline gets one
`full speed` mark with how long it took.

#### The record

The **lineline** (`vortex-view/src/debug/lineline.rs`) is one counter of lines executed, shared by
every thread of every session: each hit (of any thread, and every other stop) advances it by one,
and everything is recorded against it:

- every hit, compactly: its counter is its place, its file and thread are indexes into small tables
  (`u16`), its line a `u32`, and why it stopped is a line unless a sparse list of reasons says
  otherwise. **8 bytes a hit: 800 KB per 100,000 hits** (measured in a unit test); capped at
  `line-record` hits (1,000,000 by default, about 8 MB), the oldest go first, with what was recorded
  against them;
- marks: your breakpoints, exceptions, pauses, switches of the spectated thread, full-speed gaps,
  threads starting and exiting, the program's end, the point where every covered file had its
  hidden breakpoints after the program ran on a partial set (`covered`) (room is left for the selected variable's reads
  and writes);
- each thread's lifetime: the counter when it started, its first and last hit, when it exited; and
  the main thread, the first one the adapter reported;
- the time of each line of the spectated thread, with its thread and frame (function and depth);
- rewind's snapshots carry the counter of their stop.

`where_at(thread, counter)` says where a thread was at any point.

#### Measured

Measured in a slow shared container (numbers are lower bounds), in a release build (a debug build
spends about 0.7 s drawing each stop, which hides everything else), with lldb-dap 21 on a small
Rust program and js-debug on a small TypeScript one, in `own`, rewind recording on. *Before* fetches
every frame at every stop; *after* carries the frames that can't have changed (see rewind in
[Spectator mode](#spectator-mode)). Requests and time are per stop, medians, from the `stopped` event to the last
answer:

| | Engine, before | Engine, after | Stepping, before | Stepping, after |
| --- | --- | --- | --- | --- |
| Rust, asked 2 / 8 / 25 lines/s | 1.9 / 1.9 / 1.9 | 2.0 / 7.6 / 12.8 | 1.8 / 2.1 / 2.2 | 2.0 / 7.8 / 11.1 |
| Rust, a stop | 74 requests, 460-560 ms | 14-16 requests, 72-81 ms | 67-71 requests, 360-380 ms | 14-16 requests, 71-75 ms |
| TypeScript, asked 2 / 8 / 25 lines/s | 0.53 / 0.53 / 0.53 | 0.66 / 0.66 / 0.66 | 0.53 / 0.53 / 0.53 | 0.73 / 0.66 / 0.66 |
| TypeScript, a stop | 184 requests, 1.7 s | 119 requests, 1.35-1.45 s | 183 requests, 1.4-1.5 s | 116 requests, 1.3-1.4 s |

- **Recording each stop sets the top speed.** lldb-dap answers one request at a time (about 6 ms
  each, however many are in flight), so what counts is how many a stop sends: carrying the
  unchanged frames takes a Rust stop from 74 to 14, and playback from under 2 lines/s to about 13
  (the engine) or 11 (stepping). With js-debug most of a stop is the top frame itself: its scopes
  (Local, the module, Global) and the objects in them, about 95 `variables` requests, which nothing
  can carry since that frame is the one that moved.
- **A line of another thread** (lldb-dap): 15-17 ms, about 460 hits/s, one thread or several,
  against about 25 ms a step for stepping; js-debug: 55-100 ms, about 22 hits/s.
- **Installing**: 41 hidden breakpoints in one Rust file in 44 ms; 32 in one TypeScript file (in
  both js-debug sessions). Debugging Vortex itself (`vx --health rust` with `vortex-term/src/main.rs`
  open; 487 files, about 180,000 lines): `configurationDone` went out 4.5 s after the launch, once
  that file was in (it was 13 minutes when every file went in first), and the program stopped at
  its first line 50 s after the launch, lldb-dap still indexing the debug info. The rest went in
  behind it in 20 minutes: 51,219 hidden breakpoints in the 283 files that have code in the
  program, lldb-dap growing to 2.1 GB. For those 20 minutes the lines of the files not yet in run
  unseen: playback passes through them and the lineline doesn't count them. Set in a running
  program, some files took lldb-dap over 20 s, so the install waits up to 5 minutes for each
  answer. On a program that big, set `own-paths` to the part you care about.
- **Memory**: 8 bytes a hit, 800 KB per 100,000 hits.

### Memory

A debugged program's memory shows in the [hex view](#hex-view), a [screen](#screens): it covers
the window it opens in, `Esc` closes it and the window shows what it held, `ga` does the same and
history keeps it, and the buffer picker lists it. It has the hex view's colors, hex and bin modes,
ASCII column, search, `v`/`y`, `G` to an address and statusline. Whether memory is offered depends
only on the adapter's capabilities and on each value, never on the language:

- An adapter that reads memory (`supportsReadMemoryRequest`) gives the values that live in memory a
  `memoryReference`: those get a `▦` after them in Variables and Watch (`ui.debug.memory`), and `M`
  in the panel (`m` in debug mode) opens their memory, covering the window for documents (the
  current window when that shows text), the cursor on their address in the middle. `M` on another value says `<name> has no memory to show`. Without the capability there
  is no `▦` anywhere, and `M` or `:debug-memory` say `this debugger (<name>) doesn't support viewing
  memory`. Messages only: no popup, nothing greyed out.
- `:debug-memory 0x7ffee3b4a010` opens at an address (read through the reference of a memory view
  of the session already open, else through the address itself, which is what lldb-dap's references
  are); `:debug-memory <expression>` evaluates it in the selected frame and opens the memory its
  value points to, or says `<expression> doesn't point to memory`. Without an argument it is `M`.
- The view's offsets are the addresses, `0x00007ffee3b4a010` with the grey `0x`; its name is
  `memory: <value>`, and the position element shows the address, the byte and where it is from the
  value (`buf+0x10`). The address space is huge: the view scrolls freely and reads only what it
  draws, a 1 KiB page at a time (`readMemory`, through the value's reference with an offset), and
  `gg`/`ge` say that memory has no first or last byte. Unreadable bytes (unmapped or freed memory,
  a read that failed) show as `??` (`ui.hex.unreadable`), never as an error.
- At every stop the pages on screen are read again, and the bytes the program changed since the
  stop before stay highlighted (`ui.hex.changed`) until the next one. An adapter's `memory` event
  reads them again too. While the program runs, the view keeps its last stop's bytes and the
  statusline says `running · the last stop's bytes`; after the session, `session ended · its last
  bytes`. A stop never replaces a memory view: the source moves in another window.
- During playback and fast forward the views are read at most at the screen's rate (about 30 times a
  second), not at every step; the highlight is then against the refresh before.
- **Overwrite**: `i` as in a file, only where the adapter writes memory (`supportsWriteMemoryRequest`;
  else `this debugger (<name>) can't write memory`), and only while the program is paused: refused,
  with a message, while it runs, plays, fast forwards, or in REWIND, and on `??`. `:w` sends the
  overwritten bytes with `writeMemory`, a request per run of bytes, and says
  `wrote 4 bytes to memory: the debugger wrote 4`, then reloads the panel's values. `u` after writing
  writes the old bytes back at once (`U` writes them again), so memory always holds what the view
  shows. Memory is never a file: `:w <path>` is refused.
- **Rewind**: at each recorded stop, every open memory view of the session records the bytes it
  shows and 512 bytes on each side, at most `capture-memory` bytes (4 KiB by default) around the
  middle of what it shows; the capture settings (`c`) have a `memory window` row and count the views
  in the cost estimate. In REWIND a memory view shows those bytes, the ones that changed since the
  recorded stop before highlighted, and anything outside them as `··` (`ui.hex.unrecorded`): never
  live memory. A memory view opened after a stop wasn't recorded at it.

The memory of a value stays the same document: `M` on it again focuses its view. A search (`/`)
looks through the bytes read so far (the pages around where the view has been), since the address
space can't be read through.

### Sessions

Apart from starting the adapter (and its `initialize` handshake), nothing waits on it: launches,
configuration, loads and edits run in the background and come back through the job queue. The
configuration (breakpoints, exception filters, `configurationDone`) is sent once per session, when
the adapter says it is ready, even if it says so twice. Every session gets every file's
breakpoints, and keeps its own ids and verification.

An adapter can ask for a child session (`startDebugging`), as js-debug does for the program it
runs: the child connects to the same socket (or starts the adapter again, for one on stdio), its
launch goes in the background, and the panel follows the session that last stopped. A child's end
gives the panel back to its parent; the root's end ends it all. `S` ends a launched
program (`terminate`, else `disconnect` with it) and detaches from an attached one, which keeps
running. When a session ends, the adapter process Vortex started is stopped if it doesn't exit by
itself (js-debug's server doesn't).

Templates fill `{0}`, `{1}`... with the answers to their prompts and `${workspaceFolder}` with the
workspace's root; in a list, an item that is exactly `{N}` becomes the answer's words (quotes group
words), so `args = ["{1}"]` takes a command line of arguments. A template's `cwd` wins over the
editor's working directory. As in a launch configuration of VS Code, the arguments also carry the
template's `request` and `name` (js-debug attaches only when `request` says so).

### Adapters

Install them from their official sources; Vortex finds them on `PATH` (`vx --health rust` says
whether it does).

**lldb-dap** (Rust, C, C++, Zig...): part of LLVM 18 and later (`lldb-dap`, called `lldb-vscode`
before 18). Linux: your distribution's `lldb` package (Debian and Ubuntu name it `lldb-dap-18`:
link it as `lldb-dap`, or set `command` in your `languages.toml`); macOS: `xcrun -f lldb-dap` with
the Xcode command line tools, or Homebrew's `llvm`; Windows: the LLVM installer. Templates:
`binary`, `binary with arguments`, `binary (terminal)` (`runInTerminal`, in the external terminal),
`attach` (a pid; on Linux, attaching to a process that isn't your child needs
`/proc/sys/kernel/yama/ptrace_scope` at 0, or root), `gdbserver attach`. Environment variables:
`env = ["NAME=value"]` in a template of your own.

For readable Rust values (`String`, `Vec`, `Option`...), load rustc's lldb formatters, which
`rust-lldb` loads, from `~/.lldbinit` (lldb-dap reads it):

```
command script import <sysroot>/lib/rustlib/etc/lldb_lookup.py
command source <sysroot>/lib/rustlib/etc/lldb_commands
```

with `<sysroot>` what `rustc --print sysroot` prints. Without them a `String` shows as a struct
you can open, down to its bytes.

**js-debug** (JavaScript, TypeScript, Node): VS Code's JavaScript debugger, as a standalone DAP
server: download `js-debug-dap-v<version>.tar.gz` from
[its releases](https://github.com/microsoft/vscode-js-debug/releases), extract it, and either put
a `js-debug-dap` script on your `PATH` that runs `node /path/to/js-debug/src/dapDebugServer.js "$@"`,
or set the command in your `languages.toml`:

```toml
[[language]]
name = "javascript"
[language.debugger]
name = "js-debug-dap"
transport = "tcp"
command = "node"
args = ["/path/to/js-debug/src/dapDebugServer.js"]
port-arg = "{} 127.0.0.1"
```

(the same for `typescript`; your `[language.debugger]` replaces the default one, templates
included, so copy them from the default `languages.toml`). Templates: `source` (a `.js` file; for
TypeScript the `.ts` file, which js-debug runs from the compiled file it finds for it, through its
source map, so `tsconfig.json` needs `"sourceMap": true`; without compiled files node 22.18 and
later runs the `.ts` itself) and `attach` (to `node --inspect`, port 9229 by default). The templates
set js-debug's `type = "pwa-node"` and its `__workspaceFolder` (without it js-debug drops its
default `outFiles`, and breakpoints in TypeScript sources land only after the code ran).

### Theme

| Scope | What | Fallback |
| --- | --- | --- |
| `ui.highlight.frameline` | the line the program stopped at | none |
| `ui.debug.active` | `▶` in the gutter, the current frame and thread in the panel | `ui.text.focus` |
| `ui.debug.breakpoint` | `●` | `error` |
| `ui.debug.breakpoint.unverified`, `.disabled` | `◯`, `○` | `ui.text.inactive` |
| `ui.debug.panel` | the panel | `ui.terminal`, then `ui.background` |
| `ui.debug.tab`, `ui.debug.tab.active` | the tab bar, the focused section's tab | `ui.statusline.inactive`, `ui.menu.selected` |
| `ui.debug.name`, `ui.debug.value`, `ui.debug.heading` | names, values, scopes | `variable`, `ui.text`, bold `ui.text` |
| `ui.debug.value.changed` | a value that changed since the last stop | bold `warning` |
| `ui.debug.console.input`, `.info`, `.error` | evaluated expressions, the adapter's messages, stderr and errors | `ui.text.focus`, `ui.text.info`, `error` |
| `ui.statusline.debug.running`, `.stopped`, `.exited`, `.failed`, `.playing` | `DBG ...` | yellow, red, green, red, cyan |
| `ui.debug.rewind` | the REWIND marker, in the panel and the statusline; `ui.modebar.state.rewind` falls back to it | bold reversed `warning`; black on yellow |
| `ui.debug.frozen` | `❄ frozen` | `info` |
| `ui.virtual.step-time` | the time per line | `ui.virtual.inline-blame`, then `ui.virtual.inlay-hint` |
| `ui.debug.memory` | `▦`, a value whose memory can be shown | `info` |
| `ui.debug.carried` | `carried from step 128`, a frame rewind reused from an earlier stop | `ui.text.inactive`, italic |
| `ui.debug.loading`, `.bar`, `.glow`, `.track` | the [engine](#engine)'s loading animation: its spinner and text, the bar's filled part, the glow running along it, the empty part | `ui.debug.active` (else `ui.text.focus`); its color; bold; `ui.text.inactive` |
| `ui.modebar.state.idle`, `.playing`, `.paused`, `.rewind`, `.loading` | debug mode's state on the [bar](#the-bar): no session, playing, paused, rewind, the loading animation | `ui.modebar.state` (`.rewind`: `ui.debug.rewind`) |
| `ui.modebar.lineline` | the lineline's density, and its base style | `ui.modebar.info` |
| `ui.modebar.lineline.playhead` | the rewind playhead `┃` | `ui.debug.active` |
| `ui.modebar.lineline.dead` | `─`, where the spectated thread didn't exist | `error` |
| `ui.modebar.lineline.gap` | a full-speed gap, `┄full speed┄` | `ui.text.inactive` |
| `ui.modebar.lineline.now` | the last column: the live playhead, the end of the record | `ui.text.inactive` |
| `ui.modebar.lineline.breakpoint` | `●` | `ui.debug.breakpoint`, then `error` |
| `ui.modebar.lineline.exception` | `✕` | `error` |
| `ui.modebar.lineline.pause` | `‖` | `ui.debug.active` |
| `ui.modebar.lineline.switch` | `⇄` | `info` |
| `ui.modebar.lineline.end` | `■` | `ui.text` |
| `ui.modebar.lineline.covered` | `✓` | `hint` |
| `ui.modebar.lineline.read`, `.write` | `▿`, `▾` | `info`, `warning` |
| `ui.hex.changed`, `ui.hex.unreadable`, `ui.hex.unrecorded` | in a [memory view](#memory): bytes the program changed since the stop before, `??`, `··` | bold `ui.debug.value.changed` (else `warning`); `ui.text.inactive`; `ui.virtual.whitespace` |

The vortex theme sets them all; the phosphor theme sets the debug mode ones.

### Practice

The debugger doesn't change text, so it has no `:practice` exercise; debug mode is in the tutor's
"THE DEBUGGER" section.

### Limitations

- No source without a path: frames whose code the adapter only has by `sourceReference` (js-debug's
  internal and evaluated code) show `no source` and don't open.
- js-debug reports no exit code (only a `Process exited with code N` line in the console), so the
  statusline says `ended`.
- One session (and its children) at a time, so one lineline.
- Debug mode: in view mode `h j k l w b e f x` are the mode's keys, not the editor's; move with the
  arrows, `Ctrl-d` and `Ctrl-u`, the `g` menu and search. While a session plays outside debug mode
  the camera doesn't follow (you are editing). The lineline's density is sampled (24 hits for each
  cell), so a cell is a good picture of a long run, not an exact count. The read and write marks
  are reserved for the variables' history and aren't recorded yet.
- Breakpoints don't follow edits made while debugging (upstream's behaviour).
- The console's results are text: an object evaluated there doesn't open (watch it to open it).
- Long values are cut at the panel's width (`y` yanks the whole value).
- `runInTerminal` uses the external terminal (`[editor.terminal] command`), not the terminal
  panel.
- No data breakpoints, function breakpoints, disassembly or modules list.
- Memory: a search looks through the bytes read so far only. Overwriting a variable's memory
  changes what the program reads only where its code reads that memory: an optimizer, and rustc
  even in debug builds, can keep a copy in another stack slot or a register (a `let limit = 3`
  compared through a copy kept its old value). Memory views are read through one reference each; an
  address opened by `:debug-memory` without a view of the session open needs an adapter whose
  references are addresses. lldb-dap writes memory from LLVM 21 (20 only reads it).
- Spectator mode: rewind is history, never re-execution (no `stepBack`); it records the spectated
  thread's frames, not the other threads' (the lineline records where every thread was). With
  `engine = "stepping"`, stepping out of library code skips any of your code it calls back (a
  closure given to a library function); the engine stops there. Fast forward compares values as
  text. An expensive scope (registers, globals, as the adapter marks them) records only its own
  variables.
- The engine: recording each stop whole sets the top speed of playback, not the hidden breakpoints
  (see [Measured](#measured)). A line with one of your breakpoints that doesn't stop (a condition
  that is false, a log message) isn't counted on the lineline. With an adapter that stops every
  thread at a hit, the spectated thread waits for every other thread's hit (each a round trip), and
  while it is paused at a line every thread is. `lib` and `std` are a work in progress. On a big
  program the files that aren't first in line take minutes to get their hidden breakpoints, and
  their lines aren't counted until then (they run at full speed, the lineline doesn't see them);
  the adapter grows by gigabytes (see [Measured](#measured)). Hidden breakpoints don't follow edits made while
  debugging. js-debug gets the hidden breakpoints in its
  parent session too (it can't be told upfront which session will run the program).

## Codex

Codex is the book of a repository. Its parts:

- the **Index**: three columns, the default view;
- the **Atlas**: the minimap beside the Index and the full-screen view on `e`;
- the **Bibliography**: what a file or a symbol cites and is cited by, as numbered sections in the
  Index's right column (and the middle one once you go into the node);
- **Folios**: pages where you investigate a few chosen files and symbols, with only the relations among them (see [Folios](#folios));
- the **Archive**: the repository's history (planned).

Codex is the book of a codebase: one screen that shows the repository, its folders, its files,
their types and their functions. Its default view is the **Index**, the way you find your way in
it: columns of what is where, numbered by weight, a file tree laid sideways. Its expanded view, the
**Atlas** (`e`), is the skim of the whole repository. The Atlas shows belonging
only (which folder holds which file, which file which function) and draws no import or call
lines; the Index lists a node's imports, importers, callers and callees, and its **minimap** draws
them as a small graph of the node under the cursor. Facts only,
never AI: everything on it comes from the language servers' answers and the tree-sitter queries in
`runtime/queries/`, chosen by what a server advertises and what a query captures, never by the
language's name. Nothing of it runs or loads until it is opened. Once open, it starts the language
servers of the code languages it found (`start-servers`, below).

### Usage

Opening it:

| Key or command | Opens |
| --- | --- |
| `V` (normal mode) | Codex at the file, the cursor on the function under the editor's cursor. On a Markdown buffer `V` stays the [render](#markdown-render-mode) toggle |
| `Space V` | The file's folder (the closest folder with at least two children), the cursor on the file |
| `:codex [path]` | The path (a file or a folder); with none, the buffer's repository, else the current directory's |
| `c` on the [dashboard](#dashboard) | The repository |
| `vx --codex [path]`, `vx -C [path]` | The same, at startup (`-c` stays `--config`) |

Codex opens over the window like the diff and the page (see [Screens](#screens)); the window comes
back as it was when it closes. It opens on the Index.

Keys in the Index:

| Key | What it does |
| --- | --- |
| `j` `k` | The cursor down / up the middle column, across its sections |
| `h` | Up a level |
| `l` | Into the item under the cursor (a package too): the right column becomes the middle |
| `Enter` | On an entry of a [Bibliography](#the-bibliography) section: see [Enter](#enter-on-an-entry). On a file or a symbol elsewhere: opens it in the editor at its line. On a folder: as `l` |
| `0`-`9` | An index number within the cursor's section: the cursor goes to that item on the last digit |
| `m` | Shows or hides the [minimap](#the-minimap) |
| `f` `b` `U` `C` `O` `I` `F` | The [Folio](#folios): send the item, both ends of a relation, a symbol's users, callers, callees or implementations; show it |
| `Esc` | Drops a partial number; else up a level; out of Codex at the top |

Keys in the Atlas:

| Key | What it does |
| --- | --- |
| `h` `j` `k` `l` | The cursor to the nearest drawn card in that direction. The view doesn't move: it scrolls only when the cursor reaches its edge |
| `H` `J` `K` `L` | The cursor to the next group in that direction |
| `Enter` | Focus the cursor's node: the view re-centers, re-weighs and goes one level in. On a function (or a file at the closest zoom) it opens the editor at its line |
| `Esc` | One level out; at the top, leaves Codex |
| `+` `-` (`=` too) | Closer or farther, around the focus |
| `t` | Tree lines on or off (on by default) |
| `c` | Tints per top folder on or off (on by default) |
| `f` `b` `U` `C` `O` `I` `F` | The [Folio](#folios), as in the Index |

Keys in both:

| Key | What it does |
| --- | --- |
| `e` | Switches between the Index and the Atlas |
| `s` | Find a node by name: a `codex:` prompt with completion |
| `ga` | Back to the last place; every change of focus is an entry |
| `V` | Leaves Codex |
| `?` | The keys |

The info line at the bottom describes the cursor's node: its name, path, lines of code, imports in
and out, callers and callees (in the Atlas), and `possibly incomplete (N sites)` when
tree-sitter found call or import sites that the language server didn't resolve. A card whose facts
may be incomplete is named with a ` ?` after it. While the facts stream in, the header counts how
many are done. The digits typed so far show on the right of Codex's status line, as `#1_`.

### The Index

**Columns.** Exactly three, left to right:

| Column | Holds | Width |
| --- | --- | --- |
| Breadcrumbs | Every ancestor from the repository's root down to the current level's parent, stacked, one line each with its full name; the parent (the focus) is highlighted | 14 to 32 cells |
| Current level | The focus's sections: a folder's folders and files; a file's Symbols and the Bibliography's file sections; a function's or a type's symbol sections (a type's Members first) | 26 to 40 cells each |
| Right | The same sections for the item under the cursor | 22 to 36 cells |

The focus is the node whose sections the middle column lists; the cursor is one of its items. `l`
and `h` move the focus down and up; `j` and `k` the cursor, from one section into the next.

**Sections.** A folder's children are one section without a heading. Every other section is part of
the [Bibliography](#the-bibliography): it has a heading with its count (`Imports (3)`) and its own
numbering. An empty section says why, then what to do (`loading...`, `no rust server running`, `no answer`, `none`...,
see [No server](#no-server)). An entry of a
relation says where it lives, trimmed to what the column shows (`login() - .../auth/login.rs`).

**Order and weight.** Folders first, then files, then symbols, each heaviest first (then the
largest on disk, then by name). An item's weight is its lines of code plus its import sites
(counted by tree-sitter) plus its importers (resolved by the language server). Calls don't weigh.

**Tiers.** Every item of a column has the same form, the richest that lets the whole column fit,
one tier per column:

- a **full card**: all its text. A folder's: its counts, its lines of code, its heaviest children.
  A file's: its lines, its symbols, its imports and importers. Each card is as tall as its own
  text, at most 6 lines. A file's imports and importers are counted like its Imports and Imported
  by sections list them, in distinct files (`3 imports, 1 importer`); until the imports are
  resolved it says the sites tree-sitter found (`6 import sites`). A symbol keeps the kind its
  language server or `tags.scm` gives it: a module says `module, 3 items`, a type with methods
  `4 methods`, a type without methods its detail or its kind and lines (`struct, 12 loc`), a
  constant or a field its type or its lines. `0 methods` never shows;
- a **compact card**: the name and one line (lines of code, or the size of a data file, plus a
  symbol's detail);
- a **block**: one line, `07 ■ auth.rs - 124 loc`.

There are no blips. Data and prose files count no lines of code (a language is code when its tags
query names functions or methods) and show their size, `14 KB`; binary files show it too.

**Overflow.** The middle column flows into sub-columns while there is width (taken from the
minimap, down to its least). Past that, every column scrolls, keeping the cursor visible, with
`^ N more` and `v N more` at the cut edges and the position (`12 / 214`).

**Index numbers.** Every section numbers its items in weight order, zero-padded to the section's
width (`1` to `4`, `01` to `45`, `001` to `250`), so `1` is always the heaviest of that section.
Sub-columns continue the numbering. Typing a number moves the cursor to that item of its own
section on its last digit: a hover, not an open. There is no timeout and no Enter. The digits typed so far show on the right of the status
line as `#1_`; `Esc` drops a partial number, and so does any other key. In the Index digits are
numbers, never counts.

**Settling.** The middle column's order follows the weights as they stream in, so the heaviest
rises to `01`. It holds, so that numbers don't shift under you, once the weights are in (every
file's import sites counted, every file's importers known, the focus file's symbols in, and a
Codex layout built since), or as soon as you move in the column (`j`, `k`, a number). It holds
until the focus changes.

**Colors.** The cursor is a background, the scope `ui.codex.cursor` (falling back to
`ui.selection`; `Theme::codex_cursor`), whose contrast with `ui.text` and `ui.text.directory` a
test checks in both built-in themes. The focus in the breadcrumbs is `ui.cursorline`; the
numbers are `ui.linenr`; folders `ui.text.directory`; names `ui.text`; borders and secondary text
`ui.text.inactive`. Nothing is colored by kind. The minimap's relations have a scope of their own,
`ui.codex.relation` (below).

**No connections in the columns.** The columns draw no edges, stubs or markers: relations are
entries of the Bibliography's sections, and the minimap draws them.

### The Bibliography

What a file or a symbol cites and is cited by, as numbered sections: each entry is one `Enter` away
from being the node you are looking at. Connections exist only at files and symbols, never at
folders (a folder shows its children and nothing else).

**Sections by kind of node**, in this order, each numbered on its own:

| Node | Sections |
| --- | --- |
| Folder, repository | its children (no heading) |
| Code file | Symbols, Imports, Imported by, Dependencies, Changes with |
| Data or prose file | Changes with |
| Type | Members, Callers, Callees, Implementations (a trait or an interface: the server's symbol kind `Interface`), Definition, Type definition, References |
| Function, method | Callers, Callees, Implementations (a method of a trait or interface), Definition, Type definition, References |
| Field, constant | Definition, Type definition, References |
| Package (a dependency) | Imported by, Used |
| Used part of a package | nothing below it (its detail is the file inside the package) |

Definition and Type definition show only when they point somewhere other than where you are (a
re-export, a type alias). A definition outside the repository becomes a used part of its package.
Sections go heaviest first unless stated below.

**Headings and empty sections.** A heading counts its entries (`Imports (3)`); References counts the
references, not the entries, and says `loading...` after the count while more arrive
(`References (12) loading...`). An empty section says why: `loading...`, `loading... (1250 commits)`
(the history walk), a note on why no server answers (see [No server](#no-server)), `no answer`,
`no git history`, `off (history-commits = 0)` or `none`.

**Labels after an entry**, joined to its place with `, ` (or a space before a parenthesis):

| Section | Label |
| --- | --- |
| Dependencies | `12 sites` or `1 site`: the import sites in the file that point into the package. A package is named after its nearest root marker folder |
| Changes with | `7 of 12 commits`: the commits shared, of this file's commits in the window |
| Imports, Imported by | `(cycle dependency)` when the other file is in an [import cycle](#cycle-marks) with this one |
| Imported by (of a package) | `N sites` |
| Used | `12 places`: every edge into the part (imports, calls, definitions...) |
| References | `line 42`, or `3 times, from line 42` (1-based lines) |

**Order.** Dependencies by sites, Changes with by shared commits, Used by places (ties keep the
Index's order). References are grouped by file, the files with the most references first (then by
path), and within a file by line. Each entry is the innermost symbol around its references (the file
itself before its symbols are known, or for references at the top level), once per symbol.

**Capability, on demand, cached.** The symbol sections come from the language servers, chosen by
what a server advertises, never by the language. They are asked only for the focus and the node under
the cursor (the middle and right columns), after the focus's symbols and before the callers, callees,
symbols and imports of other files. A section whose request no running server answers for that file
is left out (Implementations, References) and never asked. Servers are started once, when Codex
opens (see [Starting the servers](#starting-the-servers)). The requests
are `textDocument/implementation`, `textDocument/definition` (at the symbol's own name),
`textDocument/typeDefinition` and `textDocument/references` (without the declaration). Answers are
cached in the model until any file of the repository changes, like callers, and invalidated per file
(see the session cache).

**References are streamed.** The server's partial results (`partialResultToken` and `$/progress`,
routed to their request in `vortex-lsp`) arrive batch by batch and the heading counts them as they
come. One references request runs at a time, beside the other jobs; the request for a symbol that is
no longer shown is cancelled, its partial answer forgotten, and asked again when the symbol is shown
again.

#### Enter on an entry

| Entry | `Enter` |
| --- | --- |
| Imports, Imported by, Callers, Callees, Implementations, Definition, Type definition, Changes with | Goes to that node: it becomes the cursor among its siblings, its parent the focus. It is an entry for `ga` |
| Dependencies | Goes into the package (see [Dependencies as nodes](#dependencies-as-nodes)) |
| Used | Opens the part's documentation in a popup |
| References | Opens the editor at the first reference inside that entry |
| A file or a symbol, outside a section | Opens it in the editor at its line |
| A folder | As `l` |

`ga` goes back to where you were before the last `Enter` (every change of focus is an entry).

#### Change coupling

The files that change in the same commits as a file, under **Changes with**. The rules
(`vortex-codex/src/coupling.rs`):

- The **window** is the newest `history-commits` commits reachable from HEAD (5000 by default),
  newest first by commit time. Merge commits are skipped (their changes are their parents').
  Renames are not followed: a renamed file starts a new history.
- A commit that changes **more than 100 files** is ignored (format passes, mass renames and
  vendoring would couple everything). Vortex's own squash-merged PRs change 25 files at the median
  and 73 at the 90th percentile.
- File B is listed under file A when they share **at least 3 commits** and those are **at least 30%**
  of A's commits in the window. It is not symmetric: A can list B without B listing A.
- The history is walked **lazily**: only the first time a file's Bibliography shows (the focus or
  the cursor is a file), in the background, with progress every 250 commits (`loading... (N
  commits)`). Only counts are kept, in the session's memory (the pairs above the thresholds and the
  commits of each such file); nothing goes to disk. When Codex opens again after HEAD moved, it is
  walked again the next time a file's Bibliography shows, and the old counts show meanwhile.
- Outside a repository, or without git support compiled in: `no git history`. With
  `history-commits = 0`: `off (history-commits = 0)`.

```toml
[editor.codex]
history-commits = 5000   # the newest commits Changes with counts; 0 turns it off
start-servers = true     # start the language servers of the repository's code languages when Codex opens

[editor.codex.animations]
minimap = "auto"         # the minimap's camera glides and its picture cross-fades; "auto", true or false
atlas = "auto"           # the Atlas's camera glides; "auto" is on except under SSH or on the Linux console
```

#### Starting the servers

Codex asks language servers for imports, calls and relations. With `start-servers = true` (the
default), when Codex opens and its scan is in, it starts the servers of the code languages the scan
found, in the background, as opening a file of each would: the language's server configuration,
the roots found from the file nearest the repository's root, `lsp.enable` and the workspace trust
(an untrusted workspace starts nothing). It happens once per session, and only while a Codex screen
draws: nothing runs while Codex is closed. Data languages (JSON, TOML, Markdown) are not started:
Codex asks nothing of them. A server that becomes ready makes the screens ask again, so the
sections fill without reopening anything. A server that isn't installed or fails to start is
logged, as for a file, and its sections say why. With `start-servers = false`, Codex only uses
servers that already run (opening a file starts its language's).

#### No server

An empty section says why on its first line, then what to do, on lines of their own:

```
no rust server running
open a .rs file, or
see vx --health rust
```

| Note | When |
| --- | --- |
| `no <lang> server running`, `open a .<ext> file, or`, `see vx --health <lang>` | no server of the language runs yet |
| `no <lang> server running`, `see vx --health <lang>` | Codex already started the servers: opening a file wouldn't help |
| `no <lang> server configured`, `see vx --health <lang>` | the language has no server in its configuration |
| `starting <server>...` | the server is starting |
| `<server> doesn't answer calls` (or `imports`...) | the server runs and doesn't answer that request |
| `no <lang> server`, `the workspace isn't trusted`, `see :workspace-trust` | untrusted workspace |
| `no server for imports`, `language servers are off`, `(lsp.enable)` | `lsp.enable` is off |

Where the cards lack the room the note goes on one line, `why: what to do`. The documentation
error (`d` on a package part) says the same on one line, and the minimap's narrow sides say only
why.

#### Cycle marks

A file's Imports and Imported by mark an entry `(cycle dependency)` when it is in an import cycle
with the file. Cycles are the strongly connected components (Tarjan's algorithm,
`vortex-codex-layout/src/cycles.rs`) of the graph of files and their resolved imports. They are
computed again with every map of the graph, so the marks appear as the imports resolve.

#### Dependencies as nodes

A package outside the repository (named by its nearest root marker) is a node you can go into.
`Enter` on an entry of Dependencies goes into it (so does `l` when the cursor is on it; `ga` comes back); the middle column
then shows:

- **Imported by**: the files that import it, each with its sites;
- **Used**: the parts of the package the repository uses, each with how many places (the detail of a
  part is the file inside the package).

`Enter` on a used part opens its documentation: the server's hover at a place in the repository that
uses it, else at its definition in the package, opened as a temporary document. No network is used.
`:codex-browse <package>` opens Codex on a package directly.

### Folios

The Index can show everything. A Folio shows only what you chose, and only the relations among it:
five cards and the lines between them, where the Index would list a thousand connections. It is
the page where you investigate a few files and symbols side by side.

**What it is.** There is one Folio per session. It lives in memory and nothing of it is written to
disk: it is kept until you clear it, open Codex on another repository, or quit. Its model is a
plain list of items plus the relations among them with their slots on the page, tied to no screen.
To keep one, save it as a [Folio document](#folio-documents): a Markdown file with its diagram as
text, which the Folio window can show and edit.

**Opening it.** It is a window of its own: beside Codex's Index when Codex is open, alone when it
isn't.

| Key or command | What it does |
| --- | --- |
| `F` (in Codex) | Shows the Folio beside the Index |
| `:folio` | The same; without Codex, the Folio alone |
| `Esc`, `:q` | Close the window. The Folio stays and shows again as it was |

**Sending items.** Anything you send is added, and one that is already there is left as it is.

| Key or command | Sends |
| --- | --- |
| `f` (in Codex) | The item under the cursor, on any row: a file, a symbol, a Bibliography entry, a package or its used part |
| `:folio-add [path]` | A file, or a symbol by its path (`src/auth.rs > Session > open`). With none: Codex's cursor's item, else the buffer's symbol under the cursor |
| `b` (in Codex) | Both ends of the relation: on an entry of a relation section, the entry and the node whose section it is |
| `:folio-both` | The same as `b` |

**A symbol's story.** A symbol can come with the ones around it. The answers stream in and the
cards are added as they arrive, until the relation is answered.

| Key | Command | Brings |
| --- | --- | --- |
| `U` | `:folio-story users` | Its users: its references, grouped into the functions (or the files) that contain them |
| `C` | `:folio-story callers` | Its callers |
| `O` | `:folio-story callees` | Its callees |
| `I` | `:folio-story implementations` | An interface's implementations |

The keys work in Codex on the cursor's symbol and on the Folio on the card under its cursor.
`:folio-story` takes the story's name (it completes) and works on Codex's cursor, the Folio's card
or the buffer's symbol under the cursor. `:folio-remove [path]` and `:folio-clear` are `d` and `D`
as commands, and `:folio-restore` is `u`.

**Clearing is not final.** `D` (or `:folio-clear`) keeps the Folio it cleared, with its cursor and
scroll, and `u` (or `:folio-restore`) brings it back. A Folio that wasn't empty when it is brought
back takes the cleared one's place, so `u` again returns to it. The kept Folio lives in the
session, like the Folio itself: nothing is saved to disk.

**Cards.** All of one size, so that the page reads as a grid:

- a **file**: its name, its path trimmed at whole segments (`.../codex/screen.rs`, then the name
  alone), its lines of code;
- a **symbol**: its name and kind, its signature cut to the card, its file trimmed, its lines;
- a **package** or **part**: its name and its package.

With few cards (at most 6) that fit, they are **full**: the kind's name and more text. Otherwise
they are **compact**. Both tiers are one size across the page.

**Relations.** Only among the items on the Folio, found when asked and not before:

| Relation | Line | Meaning |
| --- | --- | --- |
| imports | `╌╌` | a file imports a file or a package (dashed: `╌` and `╎` on straight runs) |
| calls | `──` | a function calls a function (solid) |
| implements | `══` | a type implements an interface |
| uses | `┄┄` | any other reference: a file importing a symbol, a call made from a type |
| type of | `━━` | a field's or a constant's type |
| changes with | `┈┈` | files changed in the same commits (no arrow) |

The arrow points toward what is imported, called, implemented or used. A **legend** under the
drawing names the styles in use. An edge counts for the innermost item on the Folio that holds
each of its ends (a reference made in a function on the Folio is the function's, else its
file's). One line is drawn per pair: the most telling relation wins (a call is a reference too).

They are asked per item, for the items on the Folio only, and only when a language server answers
that request: an item's file's symbols, a file's imports, a function's calls (a type's methods'
too), a symbol's references, an interface's implementations, a field's or a constant's type. The
header says what is loading.

**Layout.** Columns follow the direction of the relations: callers and importers on the left, what
they use on the right, implementations to the left of what they implement. Rows put a card near
its neighbours; new cards take their rows heaviest first (the most relations on the Folio, and
among cards with none, the most lines). Cards never overlap and lines are routed around them. Each card's slot is kept in
the model, so that adding a card moves the fewest. A page larger than the window scrolls rather
than shrinking the cards, with `^ N more`, `v N more`, `< N more` and `> N more` at the cut edges.

**Marks.** An item on the Folio is marked in the Index and in the Atlas, in bold, in the theme
scope `ui.codex.folio` (falling back to `info`; `Theme::codex_folio`).

Keys on the Folio:

| Key | What it does |
| --- | --- |
| `h` `j` `k` `l` | The cursor to the nearest card that way |
| `Enter` | The card's file in the editor, at the item's line. A Codex that covers the window closes first (kept for `ga`); else it opens in the window for documents |
| `i` | The card in Codex's Index (`ga` there goes back) |
| `d` | Takes the card off the Folio |
| `D` | Clears the Folio; the cleared one is kept |
| `u` | Brings back the Folio `D` cleared: its cards, cursor and scroll |
| `U` `C` `O` `I` | The card's story, as above |
| `?` | The keys |
| `Esc` | Closes the window (the Folio stays) |

Codex's own keys for it are `f`, `b`, `U`, `C`, `O`, `I` and `F`, above.

**Limitations.**

- The session's Folio, and the one `D` cleared, end with the session: `:folio-save` keeps one as a
  [Folio document](#folio-documents).
- No gestures for moving cards or editing relations on the window: a document's diagram is edited
  as text.
- Calls, references, implementations and types need a language server that answers them; imports
  need one too.
- A type's calls are asked for at most 32 of its methods, and its fields' type definitions for at
  most 32 fields.
- References inside a file whose symbols aren't known yet wait for them.
- A symbol that a later edit removed stays as a dimmed card until it is back.

### Folio documents

A Folio document is a Folio you keep: a Markdown file in the repository, mixing your own text, live
snippets of the code and Folio diagrams, pinned to the commit it describes. It is plain Markdown
that any viewer shows; Vortex adds to it only in `.vortex/folios/` at the repository's root (a
```` ```codex ```` block elsewhere is just a code block, so that nothing else changes meaning).

Its principles: **facts only**: everything a diagram says comes from the language servers,
tree-sitter or git, or was written by you and is marked as yours; **pay only for what you use**: a
document that isn't drawn asks nothing, and opening one opens no Codex and starts no language
server; **nothing is written** but the document on `:w` and an export on `:folio-export` (no
autosave, no cache file, no index file; `.gitignore` is left alone); **a server's relation is never
silently changed**: changing one makes it yours.

#### The format

```markdown
# Auth flow
<!-- codex: commit 1f0c5e2a9b7d4c3e8f6a1b2c3d4e5f6a7b8c9d0e -->

Login starts in `src/main.rs:12-18` and checks the session in src/auth.rs > Session > open.

src/auth.rs:30-41

```codex
codex 1
fn 0,0 src/main.rs > main
type 1,0 src/auth.rs > Session
method 1,1 src/auth.rs > Session > open
rel calls src/main.rs > main -> src/auth.rs > Session > open
  label the entry point
mine uses src/main.rs > main -> src/auth.rs > Session
  note through the config callback
rel uses src/auth.rs > Session > open -> src/auth.rs > Session
  hidden
```
```

- **The title** is the first heading, else the file's name.
- **The pin** is the comment `<!-- codex: commit <id> -->`, the full commit id (shown by its first
  7 characters), with `+ uncommitted` before `-->` when it was saved with uncommitted changes in a
  file it names.
- **A reference** is `path:line` or `path:first-last` (from 1), or a symbol path as Codex names it
  (`src/auth.rs > Session > open`). Alone on a line it is a **snippet**, drawn highlighted; inside a
  sentence it is a plain reference, drawn as a link. A path is relative, has no spaces, and has a
  `/` or an extension, so that `note:12` in prose isn't one.
- **A captured snippet** is a snippet followed by a fence whose info string ends with `captured`
  (`` ```rust captured ``), an optional blank line between them: the text the snippet showed when
  the document was saved with its file uncommitted (see [the pin](#the-pin-and-its-marks)). It is
  plain Markdown: any viewer shows the snippet line and the code under it. A fence of `~~~~` is
  used when the code holds backticks.
- **A diagram** is a ```` ```codex ```` block, one per Folio; a document holds any number.

The block's grammar, line by line (`#` starts a comment line; blank lines are ignored):

```
block    = "codex 1" { line }
line     = item | relation | attr | comment
item     = kind [ slot ] path              (the path last: it may hold spaces and ">")
kind     = "file" | "type" | "interface" | "fn" | "method" | "member" | "package" | "part"
slot     = col "," row                     (its place on the page; none: laid out)
relation = ( "rel" | "mine" ) relkind from "->" to
relkind  = "imports" | "calls" | "implements" | "uses" | "type-of" | "changes-with"
attr     = indent ( "label" text | "note" text | "hidden" )    (under the relation above it)
```

`rel` is a relation a language server, tree-sitter or git found; `mine` is yours. A package is
written by its name (`package serde`), a part as `part serde > Serialize`.

- **Round trip**: Vortex writes items sorted by slot (row, then column; slotless last, by path) and
  relations by (yours last, from, to, kind), each attribute in the order label, note, hidden. A
  block it wrote reads back to the same text.
- **Tolerant**: a line it can't read is kept where it is (it moves with the line above it) and
  reported, in render mode as a dimmed line under the diagram (`line 7: frobs x -> y (unknown
  relation)`) and in the Folio window's header (`1 line not read`).
- **Versioned**: the first line says `codex 1`. Another version is read as well as it can be, and
  said.

#### Commands and keys

| Key or command | What it does |
| --- | --- |
| `:folio-save <name>` | Writes `.vortex/folios/<name>.md` from the Folio window's page: a `# <name>` heading, the pin, one diagram block. Opens it and binds the window to its block. An existing name is refused; `:folio-save!` replaces it |
| `:folio-new <name>` | A new document, not written until `:w`: the heading, the pin and an empty diagram block |
| `:folio-open [name]` | Opens a document; without a name, a picker of the repository's documents by title, with their counts |
| `space o`, `:folio-load` | The diagram block under the cursor in the Folio window, bound to it: in the editing view or in render mode (on the reading line) |
| `x` (on the Folio), `:folio-unbind` | Lets the block go: the session's Folio comes back |
| `:folio-repin` | The pin moves to HEAD and everything is written as if today (below) |
| `:folio-export [path]`, `:folio-export!` | Plain Markdown (below) |
| `Enter` (render mode) | On a snippet (its caption or a line of it) or a reference: the file today at the lines it names |
| `T` (render mode) | On a snippet: its lines as they are today, captioned `· today`, and back |

The session's Folio stays as it was: `F`, `:folio`, `D` and `u` work on it as before.

#### Binding

The document is the one source of truth. When the Folio window shows a block (`space o`), what you
do on the window (`f`, `b`, `U`, `C`, `O`, `I` from Codex, `d`, `D`, `u`, a story's cards as they
arrive) is written into the block's text at once, as an ordinary edit: it marks the buffer
modified, `u` in the document undoes it (a story's arrivals are one step), and only `:w` writes it.
A hand edit of the block, an undo or a reload shows in the window. There is one path: the window's
Folio is made from the block's text each time it changes, and what the window changes is merged
back into the text (yours, labels, notes, hidden relations and unread lines kept), so there are not
two copies to keep in step.

The session's Folio is set aside while the window is bound and comes back on `x`, `:folio-unbind`,
or when the document is closed. The header reads `auth-flow.md · diagram 2`. A document can hold
several diagrams; one is bound at a time.

When the window adds an item, the relations found today that touch it are written with it. When
the document's pin is HEAD (or it has none), every relation found today among its items is written
with the next change: it describes the code as it is.

#### The pin and its marks

`:w` on a document inside git pins it to HEAD when it has no pin; a plain save keeps it.
`:folio-repin` moves it to HEAD and writes everything as if written today: each snippet's and
reference's lines become where they are today, captured text is taken again, and each diagram whose
items' facts Codex has is rewritten as found today (a server's relations that are gone dropped, new
ones added, yours, labels and notes kept). It is one undoable edit, written with `:w`; diagrams
whose facts aren't in are kept as they are, and its result says how many.

**Snippets show the pin's lines.** A snippet's text is read through git at the pin's commit, and its
lines are mapped from the pin to today with the line history's mapping: through the file's diff at
each commit of HEAD's first-parent line since the pin, then through the buffer's diff against HEAD
(the gutter's). The document describes the pin, so the text shown is always the pin's:

- lines a diff touched: `src/auth.rs:12-30 @ a1b2c3d · changed since a1b2c3d` (`ui.codex.changed`,
  else `warning`);
- lines that are all gone: `gone since a1b2c3d` (`ui.codex.gone`, else `error`); `Enter` opens the
  nearest line today, or the file as it was at the pin (a past version) when the file is gone.

`T` on a snippet shows today's lines instead (a toggle per snippet): the place it maps to, in full,
rather than a diff, because the pin's text is already on the page beside it.

**Uncommitted changes.** Saved while a file it names has uncommitted changes (its buffer or the file
differs from HEAD), the pin reads `+ uncommitted`, and the snippets of those files keep their text
under them in a `captured` fence: git has no commit with that text. A captured snippet is found
today by its text (nearest the lines it names) and marked changed when it isn't there as it was.
`:folio-repin` captures again.

**Relations against today.** A diagram stores the relations found when it was written, since
servers can't answer for an old commit. When it is shown (render mode or the window) and Codex's
model has the facts of all of its items, the drawing marks what changed: a stored server relation
not found today is dimmed and labelled `gone`; a relation found today between two of its items
that it didn't store is drawn in its own style, labelled `new`; an item the code doesn't have is a
dimmed card. Only the server's relations are compared, never yours. Until the facts are in, a quiet
`not compared yet` sits under the diagram; `space o` loads it in the Folio window, which asks the
servers for its items' facts only. Opening a document never opens Codex.

**Outside git, or a document never saved:** no pin, files are read as they are, nothing is marked.

#### Provenance

Edited as text in the block (no gestures yet):

- `hidden` under a server's relation keeps it out of the drawing; the legend counts it (`2
  hidden`).
- `label <text>` writes the text on the relation's line, where a straight run has room.
- `note <text>` shows in the info line when the cursor is on either end, and goes into the export.
- Changing a server's relation makes it yours: add your `mine` line with the change and mark the
  original `hidden`, so what the server said stays.

Your relations are drawn in `ui.codex.mine` (else `hint`) with **rounded corners** (`╭╮╰╯`), so
they read as yours even without color, and the legend names them (`╭╯ mine`). They are never
compared with today.

#### Export

`:folio-export [path]` writes the document as plain Markdown, by default to `<name>.export.md`
beside it (an existing file only with `:folio-export!`; exports are never read as documents):

- each diagram becomes a ```` ```mermaid ```` `flowchart LR`, generated as text: a node per item
  with a readable label (`method open · src/auth.rs`, `package serde`), an edge per relation with
  its kind (and its label): the server's solid (`-->`, `---` for changes with), yours dotted
  (`-.->`) and marked `(mine)`; hidden ones left out; notes listed under the chart;
- each snippet becomes a fenced block in its file's language with the text it shows, under the
  caption `` `src/auth.rs:12-30 @ a1b2c3d` `` and ` (changed since)` or ` (gone since)` when marked;
- inline references stay as written; the pin becomes `Pinned at commit a1b2c3d.` (`, with uncommitted changes.`
  when it says so); everything else passes through.

No crate was added: the Mermaid is text, and the test that checks it reads it with `mermaid-text`,
already a dependency for Mermaid in render mode.

#### In the Index

With Codex open, the repository's documents are read as text (no render, no git) when the Index
first draws, and again after a document is saved or when Vortex looks at the disk again (coming
back from a terminal or another program: there is no file watcher). An open document is read as its
buffer has it:

- a **Folios** section at the repository's level, numbered, after its folders and files, lists the
  documents by title with their counts (`2 diagrams · 3 snippets`); the cursor goes onto them with
  `j` `k` and digits like any entry; `Enter` opens one, the right column shows its outline
  (headings, diagrams, snippets) and the minimap's room its first diagram;
- a file or symbol a document mentions says `in 2 folios`, on its row and in the info line;
- the Bibliography of a file or a symbol has a **Folios** section; `Enter` opens the document at its
  first mention.

Documents are matched by path: a renamed file's old path in a document doesn't match its new one
(`:folio-repin` doesn't rename either). The session Folio's marks (`ui.codex.folio`) are separate.

#### Running commands

A document can be a runbook: its shell blocks run under the cursor, by a key you press, each in a
terminal of its own, and the result is drawn beside the block. Facts only: a block ran and exited 0,
or it didn't. **You run what you read, and only that**: only the block (or the lines) under the
cursor runs, by an explicit key. There is no run-all: no command or key runs the whole document,
all blocks, the next block, or a checklist's blocks one after another, and nothing runs when a
document is opened, rendered or saved.

**Runnable blocks.** A fenced block whose info string starts with `sh`, `bash`, `zsh`, `fish`,
`shell` or `console`. In a `console` block only the lines starting with `$ ` run (without the `$ `);
the others are output, drawn dimmed. Other blocks (`rust`, `codex`, none) never run. What runs is
exactly the text shown: nothing is added before or after it, and nothing is set up but the working
directory.

- **The shell:** `bash`, `zsh` and `fish` blocks run in that shell; `sh`, `shell` and `console`
  blocks in `[editor] shell` (`sh -c` by default). A shell that isn't installed is an error that
  names it (`error: fish not found`), drawn as the block's result.
- **The working directory:** the root of the document's git repository, else the document's folder.

| Key or command | What it does |
| --- | --- |
| `space x` (editing view), `:folio-run` | Runs the block under the cursor; with lines of it selected, those lines only. A selection touching two blocks, or reaching outside the block, is refused; so is a second run of a block that is running |
| `r` (render mode) | Runs the block on the reading line, whole |
| `:folio-run-stop` | Stops the run of the focused run terminal, else of the block under the cursor: `SIGTERM` to its process group, `SIGKILL` a second later |
| `Esc`, `ga` (in the run's terminal, once it ended) | Back to the window it was run from |

None of them takes a count: `3 space x` runs the block once.

**The terminal.** A run opens a terminal in a horizontal split of the window it was run from, and
focuses it in insert mode, so the program can read what you type. The document's previous run
terminals that have ended are closed first: it takes their place. The terminal shows the exact
command first, as a shell echoes it (`$ ` before the first line, `> ` before the others), then
what the program prints, and stays open after it ends with how it ended: `[ok 1.2s · 12:03]`,
`[exit 101 · 3.4s · 12:03]`, `[stopped]`. `:q` closes it; closing it while the command runs stops
it.

The block runs as `<shell> -c <text>` on a pty of its own (a new session, so its process group is
its own and `:folio-run-stop` reaches everything it started), not typed at a shell's prompt. The
exit status is the one the editor reads when it waits for the process: a code, or the signal that
ended it. Nothing is written to disk to run it.

**The result** is drawn after the block's opening fence in the editing view (end-of-line virtual
text) and on the block's caption in render mode (`sh · ok 1.2s · 12:03`):

| State | Drawn | Scope (fallback) |
| --- | --- | --- |
| never run | nothing | |
| running | a spinner and the time so far (`⣾ 3.1s`) | `ui.folio.run.running` (`warning`) |
| passed | `ok 1.2s · 12:03` | `ui.folio.run.passed` (`diff.plus`) |
| failed | `exit 101 · 3.4s · 12:03` (or the signal) | `ui.folio.run.failed` (`error`) |
| stopped | `stopped` | `ui.folio.run.stopped` (`ui.text.inactive`) |
| couldn't start | `error: fish not found` | `ui.folio.run.failed` (`error`) |

A run of some lines says so (`lines 2-3: ok 0.4s · 12:05`); a whole run replaces it. A summary
sits under the title in render mode, at the end of the title line in the editing view:
`runs: 4 ok · 1 failed`.

- **Kept per block, in memory.** A result belongs to its block's text: edits elsewhere in the
  document keep it, an edit of the block clears it. Results are never written anywhere and are
  dropped when the document is closed.
- **Stale.** A result older than the last change to any file of the repository is dimmed and says
  `(stale)`. A change is a buffer of the repository modified, a save, or a file read again when
  Vortex looks at the disk (there is no file watcher); edits of Folio documents don't count.

**What you see is what runs.** Shell blocks always wrap: in render mode at the window's width, a
line that goes on starting with `↪ ` (other code blocks scroll sideways instead); in the editing
view whatever `soft-wrap` says, through a per-line rule in the editor's layout: with soft wrap on,
their lines are taken out of the lines that don't wrap (`soft-wrap.except`); with it off, they are
the only lines that wrap. Every character of a command is on the screen.

A command with any character that isn't plain ASCII, or an ASCII control other than tab and
newline, asks before it runs. The question lists each such character by code point, name and place,
with its line as it is drawn:

```
This command contains characters that may be invisible or look like others:

  U+202E right-to-left override at line 2, column 14
      echo safe <U+202E>txt.sh

Run it?
```

Cancel is the default; plain ASCII never asks. Zero-width characters, bidi controls and ASCII
controls are drawn as marks in `ui.folio.run.char` (`warning`): `<U+202E>`, `<ESC>`, in the editing
view (virtual text over the character) and in render mode. A visible character that isn't ASCII
(`é`, a Cyrillic `а`) is drawn as itself and still asks.

**Checklists that check themselves.** A task list item with shell blocks in it, its own or its
sub-items' at any depth, is decided after each run of one of them:

- all of its blocks have a result in this session, all of them exited 0: checked;
- one of their last results is a non-zero exit (or a signal): unchecked;
- otherwise (one never ran, was stopped or couldn't start): left as it is.

Runs of some lines don't count; stale results do. The box changes as an ordinary edit: one undo
step per run's outcome (a sub-item and its parent together), the buffer marked modified, written
only by `:w`. Nothing changes when the box already says it, and items without blocks are never
touched. The blocks must be inside the item, indented like its text:

````markdown
- [ ] build

  ```sh
  cargo build
  ```

- [ ] test
  - [ ] unit

    ```sh
    cargo test --lib
    ```
````

A fence indented further (six spaces under `- [ ]`) is not a fenced block in Markdown
(CommonMark): it is code text in the item's paragraph, and it never runs.

**Export, Index and the pin.** The export keeps the blocks and the boxes as they stand, with no
results. In Codex's Index a document's row adds its runs (`2 diagrams · 4 ok · 1 failed`) and its
outline lists its checklist items with their boxes and states (`[x] build · ok`, `[ ] deploy · not
run`); nothing in Codex runs anything. The pin doesn't apply to runs: a block runs on the working
tree as it is.

| Work | When | What it costs |
| --- | --- | --- |
| Finding the blocks | When a Folio document's text changes and it is drawn | One parse of its text (the same parser as render mode) |
| A run | When you press the key | A pty and the block's shell; a redraw every 100 ms while it goes |
| Staleness | On a change of a buffer, a save | A time kept per repository root |

Limitations:

- Runs are in Folio documents only (`.vortex/folios/`).
- A run's terminal is a terminal like `:sh`'s: its scrollback is the terminal's, and it goes when
  the terminal is closed.
- On Windows a block runs, but `:folio-run-stop` can't stop it: closing its terminal does.
- `zsh` and `fish` blocks need that shell installed; nothing falls back to another shell.

#### Cost

| Work | When | What it costs |
| --- | --- | --- |
| Reading a document | When render mode lays it out (the text, the width or Codex's facts changed) | One parse of its text; for each snippet, the file's versions from the pin to HEAD through git (one walk of the first-parent line, at most 100 000 commits, kept in memory per pin, HEAD and file) and two line diffs |
| Comparing a diagram | Only when it is drawn and Codex's model already has its items' facts | Nothing asked: it reads the model |
| Facts for a diagram | Only on `space o` | What the Folio asks for its items |
| The Index's documents | When the Index first draws, after a save of one, when the disk is looked at again | One read of each document's text; nothing while Codex is closed |
| `:w`, `:folio-repin`, `:folio-export` | When you run them | The same reads, and one write |

#### Limitations

- Additions are recognised under `.vortex/folios/` only, so that a ```` ```codex ```` block or a
  `path:12` line in other Markdown keeps its meaning.
- A pin must be a full commit id (the git library built here has no short-id lookup).
- A symbol snippet needs Codex's model to know where the symbol is: without it, it says so.
- Captured text is found today by its exact lines; an edit inside them marks the snippet changed.
- The mapping follows HEAD's first-parent line from the pin; a pin that isn't on it is compared
  with HEAD directly.
- Renamed files aren't followed (see the Index above).

### The minimap

The Atlas beside the three columns, a picture of where the cursor is. It is shown when at
least 40 columns are left after the three columns and a one-column separator (`│`), is on by
default, and `m` shows or hides it. It follows the cursor and never takes a key. The hovered item
is highlighted and centered; the zoom follows the depth: at the repository's root the whole
Atlas fits, deeper the current folder's cluster. It is drawn dimmed: only the hovered
card, its chain of parents and their tree lines are bright, and the cards its edges cut are left
out. A caption in the top left corner names the mode. It has two:

- **Structure**, on a folder (caption `structure`): the Atlas as the expanded view draws
  it, with its tree lines and a tint per top folder.
- **Relations**, on a file, a type or a function (caption `relations of <name>`): a small graph of
  the hovered node alone, starting on the row under the caption. The node is in a box in the middle. For a file, its importers are on
  the left and its imports on the right; for a function, its callers on the left and its callees
  on the right. Entries go in role, then weight, order; their paths drop whole leading folders
  (`.../auth/login.rs`), then show the name alone, and a function shows its trimmed file path. What
  doesn't fit says how many more (`+12 callers`). The lines are solid, end in `>` arrows and are
  drawn in the theme scope `ui.codex.relation` (falling back to the `keyword` color;
  `Theme::codex_relation`; the vortex theme sets it to its main purple and the phosphor theme to its brightest
  green, a contrast test checks it), a different hue from the dimmed structure. The nodes it shows are
  exactly the right column's entries of those sections.

Drawing it takes no debounce; see Cost, below.

**It glides.** When the cursor's item changes, the minimap doesn't snap to it: its camera glides
there in 200 ms, slowing to a stop (ease-out cubic), so your eye follows the move instead of
searching the picture again. Moving the cursor (`j` `k`, counts, `gg` `G`), going in and out of
levels (the zoom glides with the depth), `Enter` on a connection, `ga`, search and the info
line's jumps all glide. Only the camera moves: every frame is the same Atlas drawn by the same
painter, at the camera of the moment.

- **Zoom** goes in log scale, so zooming in and out by the same factor take the same time; the
  pan goes at an even speed on the screen, so the item you go to moves straight to the middle
  while the zoom changes, never out of view. An item beyond the view (a jump across the
  repository) is reached by zooming out on the way and in again, still in the same time.
- **Keys don't wait.** A key pressed mid-glide moves the cursor, the columns, the right column
  and the info line at once, as before; the camera glides on to the new place from where it is,
  nothing queued. Holding `j` glides continuously.
- **Forms hold.** While the camera moves, a card keeps the form it had (a box, a block, a blip)
  or loses room for it, never gains it back: no card flickers between box and block as the
  scale crosses what a form needs. The frame after the glide is the view at rest, exactly what
  snapping would have drawn.
- **Structure ↔ relations cross-fades.** These are two pictures, not a camera move: in 200 ms
  the old one dims out as the new one dims in, each cell toward the background color; where both
  draw a cell, the brighter shows (the old one until halfway). Moving between two files or
  functions (relations to relations) doesn't fade: the node stays in the middle, only its
  neighbours change. With colors that can't be mixed (a theme without true colors, or no
  background color), a cell shows dimmed while it is faint and plain after.
- **The toggle**: `codex.animations.minimap` (below). Off, the minimap snaps as it always did.

```toml
[editor.codex.animations]
minimap = "auto"   # "auto", true, false: the glide and the cross-fade
atlas = "auto"     # "auto", true, false: the Atlas's glide
```

`"auto"` (the default) is on, except under SSH (`SSH_CONNECTION`, `SSH_TTY` or `SSH_CLIENT` set
and not empty) or on the Linux console (`TERM=linux`), where every frame would cross the network
or flicker: the [dashboard](#dashboard)'s rule, one function for both
(`vortex_view::animations::fit`). `true` and `false` force it. The settings are read at every
frame, so `:set codex.animations.minimap false` and a config reload take effect at once. Every
animation of Vortex follows this rule: its own toggle, on by default but under SSH and on the
console.

The minimap's Relations mode follows the node: a file shows Imported by on the left and Imports on
the right; a function or a type shows Callers and Callees, except a trait or an interface (or a
method of one), which shows Callers on the left and Implementations on the right; a dependency
(a package) shows Imported by and Used; a used part shows its structure.

### The Atlas

`e` expands the Index to the whole repository as a spiral of cards. It is one view at every level:
you zoom, and the same places get more detail. It shows belonging only, with no import or call
lines.

**Layout.** The world is laid out as a spiral packing made from the hierarchy alone:
children largest first, then by name, a file's symbols in file order. It is deterministic (only
`+ - * /` and `sqrt` on `f64`, so it agrees across platforms), and positions never depend on
edges: nothing moves while edges stream in, or between zooms (a zoom is a scale of the same
world). It is made again, in the background, when nodes arrive (a file's symbols, a package
outside the repository, a created file, a scanned submodule); the screen draws the last one until
the new one is ready, and a node the last one doesn't have yet stands for its nearest ancestor
that it has (the cursor on it shows on that card, a card is neither drawn nor a cursor target
until placed). Children sit close to their parent, and a file reserves room for its symbols by its lines
of code (in steps of 1.25x), so a file never moves when its symbols arrive. Zoom is a camera over
that world (`zoom.rs`), not a new layout.

**Forms by weight.** Each drawn node gets the richest form its weight earns in the room it has:

- a **box**: a card with contents (a folder's counts and heaviest files; a file's lines, public
  functions, types and imports count; a function's signature and callers and callees counts);
- a **block**: a square and one line, `■ auth/ - 6 files`, `■ auth.rs - 124 loc`, `■ logo.png - 14 KB`.

With many nodes in a small room, the heaviest one or two stay boxes and the rest become blocks.
Cards never overlap.

**Belonging without nesting.** Nothing is drawn inside another card. Faint dashed tree lines
(`╌ ╎ ╱ ╲`, diagonal where the child lies off the axis) join a node to each of its children drawn,
under everything else, and each top folder has a tint. The tints are the theme scopes
`ui.codex.tint.1` to `ui.codex.tint.6`, each falling back to a syntax scope every theme has
(`type`, `string`, `function`, `constant`, `namespace`, `constant.numeric`; `CODEX_TINTS` in
`vortex-view/src/theme.rs`); a test checks their contrast in both built-in themes. The focus has a
heavy border and a bold title; the cursor is the same `ui.codex.cursor` background. `t` and `c`
toggle the lines and the tints, both on by default.

**The view.** The whole repository at the camera's scale, as far as the canvas goes (and a canvas
around it, for the cursor to reach), panning when the cursor reaches the edge. A folder's or
file's box lies on its descendants' points, sums them up, and they count as covered.

**It glides.** The camera glides where it used to jump, in 250 ms, slowing to a stop, exactly as
the [minimap's](#the-minimap) does (log-scale zoom, an even pan on screen, an out-and-in arc for a
jump beyond the view, keys acting at once, forms held): panning when the cursor reaches the edge,
the cursor going to a card off the screen (search, `Enter`, `Esc`, `ga`), and `+` `-`. Opening
the Atlas (`e`) starts from the minimap's view (its camera, on the whole screen) and glides to
the Atlas's own, so the minimap seems to open up; without a minimap shown it opens as before. A
resized terminal glides on: a camera is a center and a scale, whatever the canvas. A new layout
arriving in the background mid-glide changes nothing on the way: the camera is in world
coordinates and a placed node never moves (`symbols_and_dependencies_move_nothing_else`), so the
glide goes on to the same place; the one exception is a submodule scanned on focus, which moves
the cards once, as it does at rest. `codex.animations.atlas` turns it off (above).

**Drawing.** Characters are ASCII and the box-drawing and block characters the fork already draws:
light boxes (`┌─┐`; a folder's corners rounded `╭╮`), the focus's heavy (`┏━┓`), blocks led by
`■`. No heavy or double line, junction or arrow is drawn: there are no edges. The painter draws
tree lines first, then the cards over them, in a few milliseconds whatever the drawing.

### Behaviour

**Submodules.** A folder below the root holding a `.git` (a file, as `git submodule` writes, or a
folder, as a clone has) is another repository. It is a node, a folder whose card says `repository,
not scanned` (the info line says `repository, not scanned: Enter scans it`), and the scan does not
walk it: such folders are often most of a repository's folders, and their files are another
repository's, not this one's. Focusing it (`Enter` on it, or `l` in the Index) scans its
contents in the background: its files appear, the layout is made again, and the repositories
inside it are nodes again, unscanned. An import into a file of a repository not scanned
yet is an edge to its node. No language server is asked about a file of an unscanned repository.
The walk made when Codex opens again goes into the repositories already scanned, and finds new
ones.

**Background work.** The screen never waits for any of it: the first scan (a thread of its own),
the scan of a submodule, the counting of import sites, the layout (the graph, its layout and the
folders' facts, made from a copy of the model whenever something arrived, at most every 150 ms,
while the screen draws the last one) and the facts the servers answer. Keys, `Esc` and `V` are
handled while it fills (the header says `scanning` until the first scan is done).

### Facts

The first open scans the repository (files, lines, sizes, ignore files applied): the nodes show
as soon as the scan and the first layout are done, and the header counts progress while the facts
stream in. What is gathered:

- **Symbols** of what is shown: the focus file's first, then the drawn files'.
- **Callees**, from `callHierarchy/outgoingCalls`: in the Index on demand for the functions it
  shows, as callers below; in the Atlas for the focus file (the nearest functions first).
- **Callers**, from `callHierarchy/incomingCalls`, only when the server advertises call
  hierarchy, and only on demand for the functions the Index shows: the focus's, the cursor's, then
  the middle column's nearest the cursor, at most 64. They are cached in the model; an edit to a
  file drops them with its other facts.
- **Imports**, resolved across the repository in the background, at low priority, those nearest
  the cursor first. They give a file's importers (the minimap's left side for a file), which weigh
  in the Index.
- **Import sites**, found by tree-sitter in a separate background pass (see Cost, below), which
  weigh a file in the Index until the servers resolve its imports.

Capability decides, never the language: a job goes to a running, initialized language server
configured for the file's language that advertises the request: `documentSymbolProvider` for
symbols, `definitionProvider` for imports (the definition of each import site tree-sitter finds),
`callHierarchyProvider` for calls (outgoing and incoming), `implementationProvider`,
`definitionProvider` and `typeDefinitionProvider` and `referencesProvider` for the symbol sections of the
[Bibliography](#the-bibliography). With no such server, a file's symbols come from its `tags.scm`
query and it has no importers. Codex starts servers only as [Starting the servers](#starting-the-servers)
says. Open buffers' text is used as
it is; other files are opened on the server as temporary hidden documents for the time of the
request (their diagnostics are dropped).

Which functions are public (what a code file's card lists) comes from a `@public` capture in the
language's `tags.scm`: Rust, JavaScript and TypeScript (through `_javascript`), Go, C, Lua, Python
and Java have one. A language without it (TSX has none) lists the functions at the top of the file.

**The session cache.** One model per repository, in memory, kept while the editor runs: it
survives closing Codex, so opening it again is instant, and nothing is written to disk. While a
Codex screen is open it holds a lease on the gathering task; the task stops when the last Codex
screen closes, and what was asked and not answered is asked again next time. A file is invalidated
(its symbols, and the edges that leave it, are dropped and asked for again when shown) when its
buffer is edited, when the file system reports a change, and, on reopening, when its modification
time or size differ from the scan's. Other files are untouched: an edit costs one file's requests.
Memory on Vortex (2330 files, 476 of them Rust, 228k lines of code), measured with
`Model::memory` by the harness: 920 KB after the scan (2860 nodes), 3.7 MB with every file's
symbols (16062 nodes), 1.1 MB with every import resolved (4129 edges in the repository) and one
file's calls; about 4 MB with everything loaded, next to rust-analyzer's 2.3 to 2.5 GB.

### Cost

Nothing runs when Codex isn't open, and nothing is saved to disk or sent over the network. Codex
starts language servers only when it is open and `start-servers` is on, once per session, and no
crate was added.

| Work | When | What it costs |
| --- | --- | --- |
| Scan | When Codex first opens, and on reopening for what changed | One walk of the disk, in a thread of its own |
| Import sites | A separate background pass after the scan, and again for changed files | Counting ~600 files takes ~4.4 s single-threaded, so it runs on half the cores; the Index opens weighted by lines and import sites |
| Language servers | Once per session, when a Codex screen draws after its scan, for the code languages found (`start-servers`) | One server process per language, as opening a file of it would start |
| Imports (importers) | In the background across the repository, at low priority; the Index settles once they arrive | One definition request per import site, to the language server that already runs |
| Symbols | For the files shown | One document-symbols request per file |
| Calls | Callees: in the Index for the functions it shows (at most 64, nearest the cursor), in the Atlas for the focus file | One call-hierarchy request per function |
| Callers | On demand, for the functions the Index shows (at most 64, nearest the cursor), when the server advertises call hierarchy | One `incomingCalls` request per function |
| History walk | Only the first time a file's Bibliography shows (the focus or the cursor is a file), in the background, and again when HEAD moved | One pass over the newest `history-commits` commits (5000 by default); only counts are kept, in memory |
| Implementations, definitions, references | For the focus and the cursor's node only, only where a running server advertises the request | One request per symbol shown (references one at a time, streamed, cancelled when not shown) |
| Minimap | Each keystroke that moves the cursor or changes what it shows, no debounce | At most about 5 ms on a generated repository of 240 000 nodes (the columns alone about 1 ms there), well under 1 ms on Vortex |
| Animations | Only while the minimap or the Atlas glides or fades: 200 or 250 ms after a key, 60 frames a second | One frame of the camera of the moment (below); nothing at rest |

**Animations cost nothing at rest.** A frame is drawn only while something moves: after each
one, one redraw is asked for 1/60 s later (a sleeping task, the phosphor glitch's way); when the
glide or the fade ends, none is, and with the toggles off none ever is. Frames are timed against
the clock: a slow frame doesn't stretch the animation, the next frame draws the camera of its
moment. A frame places the cards of the canvas and a card's reach around it only (the view at
rest places a canvas around it, for the cursor's keys; the keys always work on the view at rest),
and the Atlas's weights are made once per glide. Measured in a release build
(`cargo run --release -p vortex-codex-layout --example frame`), one frame:

| Repository | Minimap (its room in a 200 by 50 Index) | Atlas (160 by 48) |
| --- | --- | --- |
| Vortex (2860 nodes) | median 0.4 ms, at most 0.6 ms | median 0.4 ms, at most 0.6 ms |
| Generated (241 041 nodes) | median 4.0 ms, at most 7.8 ms | median 4.1 ms, at most 8.7 ms |

So 60 frames a second hold on both: the slowest frame of the generated repository allows about
115 a second (about 75 in a run on a busy machine, at most 13.3 ms). Placing a frame's cards over
the whole region the view at rest uses took up to 56 ms there; the narrower region is what
brought it under 16.

**Yielding to the editor.** Before each imports job the task checks whether the editor sent the
same language server a request since the task's own last job (`Client::requests_sent`). If so, it
waits for 250 ms of quiet before going on, so your completions, hovers and definitions go first.

### Limitations

- Importers exist only for files whose language has a running, initialized server that advertises
  `definitionProvider`. With none, the Index weighs by lines and import sites, and symbols come
  from `tags.scm`.
- Imports and calls are the server's: tree-sitter finds the sites, the server resolves them, and
  what it can't resolve is counted on the node as `possibly incomplete`, not drawn. The
  [measurements](#measurements) show how often that is (8% to 43% of functions).
- The Index's order moves while the weights stream in, until it settles or you move in the column;
  a number typed before that may land on another item than the one it named a moment ago.
- Type hierarchy is not used (no measured server answers it); Implementations use
  `textDocument/implementation`, and a section is left out where no running server answers it.
- References can be slow on a large repository (see the [measurements](#measurements)); they are
  asked one symbol at a time, only for the focus and the cursor's node, and cancelled when the
  symbol is no longer shown.
- Change coupling counts the newest `history-commits` commits only, and does not follow renames.
- `@import` and `@reference.call` exist for Rust, TypeScript (TSX and JavaScript through it), Go, C
  and Lua; another language gets symbols and no import sites or importers until its `tags.scm` has
  them.
- `@public` is missing for TSX; Java interface methods show as not public.
- typescript-language-server is the weak server: its call hierarchy accounts for 22% of call
  sites on vscode, and one file's calls can take half a minute. A large repository's imports take
  minutes to resolve while the Index stays usable.
- The servers Codex asks take 0.1 to 7.8 GB and compete with your own requests while it is open
  (imports yield to yours, see Cost, below).
- Entering a submodule scans it and its contents take room: the Atlas is laid out again
  once, so the cards move that one time (the focus stays where it is).
- A repository inside the repository that appeared after the session's first scan (cloned while
  Codex was open) shows on the next reopen walk, not at once.
- A file inside a submodule is in the submodule's repository (the nearest `.git`): `:codex` on its
  path, `vx --codex` on it and `V` on it open Codex on the submodule as the repository, not
  the outer one focused on the submodule.

### Fixes made with the Index

- A mouse wheel over a Codex screen panicked (`ensure_cursor_in_view` on a screen's window, which
  has no text cursor). The wheel no longer asks a screen window to keep a cursor in view
  (`vortex-term/src/ui/editor/mouse.rs`), and the screens guard test sends mouse events (wheel, click,
  drag) over a text window and over the screen.
- Data and prose files (Markdown, JSON, images...) showed `0 B`: the fixture lacked their sizes.
  Cards now show their real size.

### `:codex-browse`

Opens Codex on a package outside the repository, a [dependency as a node](#dependencies-as-nodes):

| Command | Opens |
| --- | --- |
| `:codex-browse <package>` | The package: its Imported by and its Used parts. The argument completes over the packages Codex knows in this session |
| `:codex-browse` | The current file's Bibliography, the cursor in its Dependencies section |

A package Codex doesn't know yet shows the file's Dependencies until an answer points into it.

This replaces the picker `:codex-browse` used to be (a tree of the codebase, scope, packages and
standard library, from workspace symbols and completion probes). The picker is gone, and with it
its five `languages.toml` keys: `codex-roots`, `codex-separator`, `codex-probe` (in
`[[language]]`) and `codex-config`, `codex-params` (in `[language-server]`). **This is a breaking
config change**: a `languages.toml` that still sets one of them fails to load (unknown field).
Delete them.


### Measurements

These are the spike's measurements, made before the screen was built: they decided what it asks
and in which order. Measured with the harness ([below](#running-the-harness)) in December 2026, one run each, on a shared 4-core container
(load 0.4 to 3.2). Lua (telescope.nvim) is not measured: lua-language-server couldn't be
installed here (no release download, and building it from source was refused); its tags query
has the captures, so it is one harness run away. clangd came from PyPI.

| Repo | Language | Server | Files (of the language) | Lines | Scan cold / warm |
| --- | --- | --- | --- | --- | --- |
| Vortex | Rust | rust-analyzer 1.100.1 | 2303 (461) | 221k | 4954 / 25 ms |
| rust-analyzer | Rust | rust-analyzer 1.100.1 | 2355 (1518) | 549k | 487 / 44 ms |
| vscode | TypeScript | typescript-language-server 6.1.0 (tsc 5.9.3) | 21584 (16311) | 5.2M | 2667 / 472 ms |
| fzf | Go | gopls 0.24.0 | 145 (91) | 41k | 266 / 2 ms |
| Lua 5.4 (C) | C | clangd 22.1.1, with and without `compile_commands.json` | 111 (40) | 43k | 243 / 2 ms |

**The server**: ready is initialized, the first file's symbols answered, and 3 seconds without
progress; memory is the resident size of the server's process tree.

| Repo | Ready | Memory at ready / end | Call hierarchy | Type hierarchy |
| --- | --- | --- | --- | --- |
| Vortex | 26.0 s | 2145 / 3036 MB | yes | not advertised |
| rust-analyzer | 19.2 s | 2357 / 3331 MB | yes | not advertised |
| vscode | 33.8 s | 7093 / 7803 MB | yes | not advertised |
| fzf | 5.8 s | 567 / 600 MB | yes | advertised, every request failed |
| Lua (with / without the database) | 3.7 / 3.2 s | 120 / 322, 79 / 244 MB | yes | advertised, no items (C) |

**Requests**, median / p99 / max in ms (150 files sampled, 30 references in all):

| Repo | documentSymbol | definition of an import | outgoingCalls per function | references |
| --- | --- | --- | --- | --- |
| Vortex | 2.1 / 44.6 / 93.5 | 0.2 / 3.0 / 737 | 1.0 / 16.1 / 411 | 2.1 / 984 / 10154 |
| rust-analyzer | 0.8 / 7.7 / 34.9 | 0.2 / 2.8 / 56.4 | 1.0 / 28.8 / 517 | 0.7 / 1183 / 3204 |
| vscode | 5.5 / 60.7 / 121 | 0.2 / 6.5 / 3822 | 0.4 / 22.2 / 9958 | 5.9 / 434 / 434 |
| fzf | 3.1 / 138 / 141 | 0.6 / 224 / 286 | 0.8 / 10.0 / 121 | 0.8 / 92.0 / 92.0 |
| Lua | 30.3 / 155 / 155 | 0.1 / 0.9 / 1.2 | 0.5 / 0.9 / 1.4 | 0.5 / 1.5 / 1.5 |

**What the servers resolve**: the import sites tree-sitter's `@import` finds, and the call sites
its `@reference.call` finds, that the server's definition and call hierarchy account for.

| Repo | Import sites: in repo / outside / unresolved | Call sites resolved | Functions with unresolved calls |
| --- | --- | --- | --- |
| Vortex | 1234 / 665 / 376 of 2275 | 11975 of 15186 (79%) | 516 of 2139 |
| rust-analyzer | 1482 / 394 / 29 of 1905 | 8840 of 9648 (92%) | 119 of 1347 |
| vscode | 1929 / 0 / 84 of 2014 | 3882 of 17286 (22%) | 782 of 1803 |
| fzf | 46 / 323 / 0 of 386 (17 failed) | 3053 of 5027 (61%) | 338 of 699 |
| Lua | 330 / 127 / 18 of 475 | 2150 of 3596 (60%) | 365 of 663 |

(vscode's dependencies weren't installed, so nothing resolves outside it. Without
`compile_commands.json`, clangd leaves 24 includes unresolved instead of 18; the rest barely
moves.)

**Each level's totals**: the file level is the focus file's symbols and the outgoing calls of
every function in it; the folder level is the imports of the focus's folder; the repo level is
the imports of every file of the language (past 1500 files, extrapolated from the first 1500, or
from those done in 600 s).

| Repo | File level | Folder level | Repo level |
| --- | --- | --- | --- |
| Vortex | a file of 52 functions: 450 calls, 61 ms | a folder of 6 files: 117 imports, 51 ms | 461 files, 7219 imports, 77 packages: 7.6 s |
| rust-analyzer | `hir/src/lib.rs`: 597 functions, 2317 calls, 582 ms | `crates/hir/src`: 11 files, 934 imports, 303 ms | 1518 files, 19754 imports, 91 packages: 6.5 s |
| vscode | `textModel.ts`: 256 functions, 603 calls, 32457 ms | `editor/common/model`: 15 files, 129 imports, 148 ms | 16311 files: 484.5 s (1000 measured, 12582 imports) |
| fzf | `terminal.go`: 182 functions, 934 calls, 381 ms | `src`: 46 files, 235 imports, 1444 ms | 91 files, 386 imports, 9 packages: 3.1 s |
| Lua | `lvm.c`: 32 functions, 117 calls, 184 ms | the root: 35 files, 466 imports, 1527 ms | 40 files, 475 imports: 1.6 s |

**Layout and drawing**, of the spike's layout and painter (shelf packing, replaced since by the
spiral; the spiral's times are not measured, only tested for determinism and stability) (no server; `layout` places every folder and file, "with symbols" also
every symbol of the tags skeleton; a drawing is 200×60 cells):

| Repo | Nodes | Layout | With symbols | Drawing (repo / folder / neighbours / file) | Tags skeleton |
| --- | --- | --- | --- | --- | --- |
| Vortex | 2828 | 0.9 ms | 17539 nodes, 2.0 ms | 0.5 / 0.5 / 0.5 / 0.6 ms | 3.5 s |
| rust-analyzer | 2604 | 1.2 ms | 32897 nodes, 4.5 ms | 1.0 / 0.9 / 0.9 / 1.2 ms | 4.7 s |
| vscode | 26089 | 8.8 ms | 249686 nodes, 47.0 ms | 16.5 / 12.9 / 12.6 / 13.8 ms | 60.3 s |
| fzf | 161 | 0.1 ms | 1933 nodes, 0.2 ms | 0.1 ms each | 0.3 s |
| Lua | 116 | 0.0 ms | 1826 nodes, 0.1 ms | 0.1 ms each | 0.2 s |

**What answers badly or not at all**:

- **Type hierarchy**: nothing usable anywhere. rust-analyzer and typescript-language-server
  don't advertise it, gopls failed all 11 requests, clangd answers with no items for C.
- **typescript-language-server**: the call hierarchy accounts for 22% of the call sites, with tails of 10 s for one
  function and 32 s for a 256-function file. It needs 7 GB on vscode, and the first harness
  stalled on it (references up to the 20 s timeout each, unbounded: now capped and budgeted).
- **rust-analyzer**: 376 of 2275 import sites unresolved on Vortex (29 of 1905 on
  rust-analyzer's own repository; not investigated), 4 failed definitions in 7219;
  references take up to 10 s; 2 to 3.3 GB.
- **gopls**: 17 definitions of imports failed (not investigated); 61% of call sites resolved.
- **clangd**: 60% of call sites resolved; otherwise fast and small, and no request failed.
- **References** are slow at the tail on every large repository and give nothing Codex doesn't
  get from imports and calls in the other direction.


### Go or no-go, per level

The verdicts the spike reached, and what the screen did with them.

| Level | Data | Cost (Rust · Go · C · TypeScript) | Drawing | Verdict |
| --- | --- | --- | --- | --- |
| **Folder graph** (repo level) | the scan, then definition on every import | 0 ms for the boxes; edges in 6.5–7.6 s · 3.1 s · 1.6 s · 485 s (16k files) | unreadable in the spike | **Go**, streamed: the boxes at once, the edges filling nearest first, the header counting files done; past a few thousand files, the edges stay marked possibly incomplete until done. The screen answers with forms by weight: names inside cards, blocks and blips. |
| **File graph** (folder and neighbours levels) | definition on the imports of the focus's folder and its neighbours | 51–303 ms · 1.4 s · 1.5 s · 148 ms | neighbours: readable; folder (1/16): cluttered in the spike | **Go** for neighbours. The fixed 1/16 level: **no-go as drawn**; the screen has no fixed levels, the forms by weight (blocks) replace it. |
| **Function graph** (file level) | documentSymbol, then outgoingCalls per function | 61–582 ms · 381 ms · 184 ms · **32 s** | meaningful: functions with signatures, call edges, types folded to their field count | **Go**, lazily: symbols first (2–30 ms), calls only for the functions on screen, nearest the cursor first; every function whose calls tree-sitter sees but the server doesn't list is marked possibly incomplete (8% to 43% of functions). |
| **Dependencies** (packages outside) | free with the folder graph: where a definition outside the repository lands, named by its nearest root marker | none extra | a box per package at the end of its folder | **Go**, with a known hole: no dependency appears when they aren't installed (vscode), and that can't be told from "none". |
| **Implements** (type hierarchy) | typeHierarchy | — | — | **No-go**: no measured server answers it. The [Bibliography](#the-bibliography)'s Implementations use `textDocument/implementation` instead. |
| **References** as edges | references | p99 up to 1.2 s, max 10 s | — | **No-go** as edges of the graph (the spike's verdict). The [Bibliography](#the-bibliography) asks a symbol's references on demand, streamed, for the focus and the cursor's node only. |


### The data model

`vortex_codex::model::Model` is Codex's facts, with nothing about how they are drawn:

- **Nodes**: the repository, folders, files (language, whether it is code, lines of code),
  types and members (span, signature, whether callable) and dependencies (a package outside the
  repository, named by the nearest folder holding one of its language's `roots` markers, such as
  `Cargo.toml` or `package.json`). Files and folders come from one walk of the disk when Codex
  opens (ignore files applied; `scan.rs`), which does not enter folders holding another
  repository (`Nested::Unscanned` until `scan_folder` is run on them); a file's types and members come later, from its
  document symbols (or its tags skeleton until then).
- **Edges**: `imports`, `calls`, `references`, `implements`, each with a count (how many sites)
  and why it may be incomplete: `Unresolved { sites }` (tree-sitter saw sites the server
  resolved to nothing: an import its definition doesn't find, a call its call hierarchy doesn't
  list), `Failed`. `Unresolved` goes on the node the sites are in (the file for imports, the
  function for calls), not on its edges: an edge the server gave is a fact, what is missing is the
  node's, and edges dashed everywhere would say nothing. An edit of the file clears it. Each edge
  says which request gave it (`Source`). An edge into a file whose symbols aren't known yet goes
  to the file; an edge into a symbol keeps the symbol's path (`Type > method`), so that when the
  target's symbols are dropped (an edit) it falls back to the file, and is bound again when they
  come back.
- **Loads**: per file and per request (symbols, imports, calls), `NotAsked`, `Loading`,
  `Ready` (with how long it took) or `Failed`: Codex asks for what the view needs, never
  twice.
- **Streaming**: answers arrive as `Update`s (symbols, edges, a failure) from tasks that run
  while the map is drawn; `Model::apply` merges one and says whether nodes changed (symbols, or
  an edge that revealed a package outside the repository: the layout is made again) or only
  edges (the layout is kept and the map drawn again). The session keeps a layout only if it has
  as many nodes as the graph.
- **Invalidation, per file**: `Model::invalidate(path, why)`, for a buffer edited, a file
  changed on disk, created or deleted. It drops the file's symbols and the edges that leave it,
  counts its lines again, and bumps its generation: an answer asked before carries the old
  generation and is dropped when it arrives. Edges into its symbols fall back to the file until
  its symbols are asked again. Other files are untouched: an edit costs one file's requests.
- **The session cache** is the model itself: one per repository, in memory while the editor
  runs (`vortex-term/src/codex/session.rs`), invalidated as above, never on disk. The layout (graph,
  layout, facts) is made from a copy of it in the background and arrives as a message; the
  gathering task shares the plan by `Arc` and keeps its place in it.
- `Model::graph` gives the layout crate's `Graph`; the layout never sees the model. On the way
  it folds a type's fields (members that aren't callable and have no children) into a detail
  ("16 fields"), with edges to them going to the type, and puts a container named after a
  sibling type (`impl Ctx`, `impl From<Shape> for Circle`: the last word that names one) under
  that type: rust-analyzer lists `impl` blocks beside their type, and fields took the room of
  the functions at the closest zoom.

**What Codex took from the picker it replaced**: temporary documents
(`vortex-codex/src/documents.rs`) and hidden diagnostics, `Client::cancellable_call`, and the rule
"the editor's buffer as it is, other files from disk". The picker itself, its providers and its
`languages.toml` keys are gone (see [`:codex-browse`](#codex-browse)).

### Measurements and snapshots

The layout crate's drawings are committed in `vortex-codex-layout/tests/snapshots/*.txt` (10
files, `{load,editor,render}-{repo,folder,file,closest}-atlas.txt`, with `repo` only for
`load`, and the Index's `index-{docs,many,narrow,root,symbols}.txt`), made
from a graph of Vortex that the harness exported (`vortex-codex-layout/tests/fixtures/vortex.graph`).
`vortex-codex-layout/tests/snapshots.rs` compares them and also tests that the spiral is
deterministic, that places don't move with what streams in or between zooms, and that children
cluster around their parent, that no view draws an edge (the same cards painted for the graph with
and without its edges are the same cells), that the repository view draws diagonal tree lines and
that cells carry their top folder; `UPDATE_SNAPSHOTS=1 cargo test -p vortex-codex-layout` rewrites
them. Each header reads `focus ... | scale | N cards (covered, hidden)`. To look at a graph around
a focus (`--example index -- <graph> <focus path> <width> <height> [cursor path]` prints the Index
the same way):

```sh
cargo run -p vortex-codex-layout --example render -- <graph> <focus path> <width> <height> [zoom]
```

`zoom` is a factor (default 1) of the view that fits the focus's system; `0` is the closest.

`examples/frame.rs` times drawing a view (`render`) on Vortex's own graph at 160x48, over the ten
snapshot views:

```sh
cargo run --release -p vortex-codex-layout --example frame
```

A frame takes 0.6 ms median and 1.0 ms at most (release build). The harness also times the Index
and the minimap on a generated repository of 240 000 nodes: the minimap costs at most about 5 ms
per keystroke there (the columns alone about 1 ms). The Atlas's card weights are counted
once per map, so its full-screen frame at the root of that repository went from about 140 ms to
about 17 ms.

### Running the harness

It needs the language server on `PATH` and the repository on disk, and talks to the server
through the editor's own client:

```sh
CODEX_MEASURE_REPO=/path/to/repo CODEX_MEASURE_LANGUAGE=rust \
CODEX_MEASURE_FOCUS=src/main.rs CODEX_MEASURE_OUT=report.json \
  cargo test -p vortex-codex --release --test measure -- --ignored --nocapture
```

Options (all optional): `CODEX_MEASURE_FILES` (the sample for per-request times, 150),
`CODEX_MEASURE_ALL` (files whose imports are all resolved for the repository total, 1500; past
it the total is extrapolated), `CODEX_MEASURE_CONCURRENCY` (8), `CODEX_MEASURE_READY` (seconds
to wait for indexing, 900), `CODEX_MEASURE_REFERENCES` (references and type hierarchies asked,
30 each), `CODEX_MEASURE_BUDGET` (seconds per step before it stops, 600), `CODEX_MEASURE_CONFIG`
(TOML over `languages.toml`, such as a server's `config`), `CODEX_MEASURE_GRAPH` (writes the
graph in the layout crate's text format, with the symbols and calls of the files in
`CODEX_MEASURE_GRAPH_FOCUS`: the snapshots' fixture is made this way). The server is ready when
it has initialized, answered the first file's symbols, and sent no progress for 3 seconds; memory
is the resident size of its process tree. It is ignored in CI (it needs servers and minutes).


## Hex view

Binary files open in a hex view instead of as garbled text: offsets, the bytes in hex (or bits),
and the same bytes as ASCII. It is read-only until you ask to overwrite, it never inserts or
deletes a byte, and it never loads the file: a file of several GB opens at once. It is a
[screen](#screens): it covers the window it opens in, `Esc` closes it and the window shows what it
held, `ga` does the same and history keeps it, and the buffer picker lists it (`hex`).

```text
0x00000000  89 50 4e 47 0d 0a 1a 0a  00 00 00 0d 49 48 44 52  .PNG........IHDR
0x00000010  00 00 00 10 00 00 00 10  08 02 00 00 00 90 91 68  ...............h
0x00000020  36 00 00 01 62 49 44 41  54 78 9c 63 60 60 e7 13  6...bIDATx.c``..
```

### When it appears

- Opening a file that looks binary (Vortex's check: a NUL byte in its first KiB, or the signature of
  a PDF or a PNG) shows it in the hex view, from any picker, `:open`, `gf` or the command line.
- `:hex` shows the current file in the hex view, text files too, and `:hex` again shows it as text.
  It shows the file on disk, so a buffer with unsaved changes must be written (or reloaded) first,
  and going back to text is refused while overwritten bytes aren't written (`:w`, or `:reload` to
  drop them).
- The file pickers preview binary files in hex too (instead of `<Binary file>`), whatever their
  size.

### Layout

- **Offsets** on the left, after a grey `0x`, with 8 hex digits, more for files past 4 GiB.
- **Hex mode** (the default): 16 bytes per row in two groups of 8, or 8 bytes per row when the
  view is narrower than a 16-byte row (78 columns with 8-digit offsets).
- **Bin mode** (`~`): each byte as 8 bits, 8 bytes per row in two groups of 4, or 4, 2 or 1 when
  the view is narrower.
- **ASCII** on the right: printable bytes as themselves, the others as `.`. A short last row keeps
  the ASCII column in place.
- **Colors** by kind of byte, as in hexyl, the same in both columns: null, printable ASCII, ASCII
  whitespace, other ASCII control bytes, and the bytes past ASCII. See [Theme](#hex-view-theme).
- **The cursor** is on a byte: highlighted in the column it is in (where typing goes), and
  underlined in the other one.

### Keys

| Key or command | What it does |
| --- | --- |
| `h` `l`, `←` `→` | Previous, next byte |
| `j` `k`, `↓` `↑` | Next, previous row |
| `w` `b` | Next, previous word: 4 bytes, from a multiple of 4 |
| `gg` `ge` | First, last byte |
| `gh` `gl`, `Home` `End` | Start, end of the row |
| `Ctrl-d` `Ctrl-u` | Half a page down, up; `Ctrl-f` `Ctrl-b`, `PageDown` `PageUp`: a page |
| Mouse wheel, click, drag | Scroll; put the cursor on a byte (in the column clicked); select |
| `Tab` | Go between the hex (or bin) and the ASCII column |
| `~` | Hex mode ↔ bin mode |
| `G` | Go to an offset: `0x1a4` in hex, `420` in decimal |
| `:goto 0x1a4`, `:goto 420`, `:0x1a4`, `:420` | The same, from the command line |
| `/` `?` | Search forward, backward: hex bytes (`de ad be ef`, spaces optional) or text in double quotes (`"IHDR"`) |
| `n` `N` | Next, previous match, wrapping around the file. The matches on screen are highlighted |
| `v` | Select bytes from the cursor; `;` or `Esc` stops selecting |
| `y` | Yank the selection (or the byte under the cursor) as hex text, `de ad be ef`, to the default register (`"ay` to register `a`) |
| `i` | Overwrite mode (`OVR`), until `Esc` |
| `u` `U` | Undo, redo (one step per stay in overwrite mode) |
| `:w` | Write the overwritten bytes, in place |

`:`, `space` and the keys with `Ctrl` or `Alt` the view doesn't use go to the keymap as in any
buffer: `:q`, `:w`, the pickers, the windows (`Ctrl-w`), the bookmarks (`Tab`/`Shift-Tab`)... Any
other character is refused in read-only mode with `read-only` (`?` lists the keys: `i` overwrites).

### Overwrite mode

`i` starts overwriting, `Esc` stops; the statusline says `OVR` instead of `RO`. Typing overwrites
the byte under the cursor, in the column the cursor is in:

- **hex column**: a hex digit overwrites a nibble, the high one first, then the cursor goes to the
  next byte;
- **bin column**: `0` or `1` overwrites the bit under the cursor, then the next bit;
- **ASCII column**: a character overwrites a whole byte (a character past ASCII, as many bytes as
  its UTF-8 takes, refused when they don't fit before the end of the file).

The arrows move by digit in the hex and bin columns, `Backspace` goes back one without deleting,
and other keys say what the column takes. Bytes are never inserted or deleted, so the size of the
file never changes: at the last byte, the cursor stays there.

Overwritten bytes are drawn in the `diff.delta` color until written, and the buffer shows as
modified (`[+]`, `:q` refuses). `u` and `U` undo and redo, also after writing. `:w` writes only
the bytes that changed, in place (`'file' written, 4 bytes changed in place`), never a copy of the
whole file, after the same check as text buffers: if the file changed on disk since it was opened
or last written, the write is refused until `:reload` (or `:w!`).

### Statusline

The mode element says `HEX RO`, `HEX OVR`, `BIN RO` or `BIN OVR` (in the colors of normal, insert
and select mode). The position element says where the cursor is and what it is on, and the size of
the file:

```text
 HEX RO   image.png                          0x1A4 (420)  26 38 00100110 '&'  of 4.0 GiB
```

That is the offset in hex and decimal, the byte in hex, decimal and bits, the character (or `\0`,
`\t`, `\n`, `\r`), `[N B sel]` while selecting, and the size. The selection length element counts
bytes; the elements about text (line ending, indentation, encoding, total lines) are hidden.

### How it lives in the editor

The hex view is a [screen](#screens) (`HexScreen`, a `ScreenType` in `vortex-view/src/hex/view.rs`), not a mode
of a text document: a file in it never becomes a `Document`. Its state is a `HexView`
(`vortex-view/src/hex/view.rs`) that owns a `HexBuffer` and the file's state on disk; the keys are
routed by its `ScreenUi` (`vortex-term/src/commands/hex.rs`, through `vortex-term/src/screens.rs`). So it is a window like the others: it covers the window it
opens in, and the window motions, splits, `:q`, `:bc`, `:w`, history (`ga`, `gA`), the buffer picker
and the modified flag work on it. A view has its own cursor and hex or bin mode per window.

- **The bytes are read in windows**: a `HexBuffer` holds the open file and reads what it is asked
  for, through a 64 KiB window cache, with positioned reads. Drawing reads a screen of rows; a
  search reads 1 MiB chunks. Positioned reads rather than a memory map: a file that another program
  truncates can't crash the editor (reading past its new end only returns less).
- **Overwritten bytes** are a sparse map over the file (offset → byte), holding only the bytes that
  differ from the file, so the buffer is modified exactly when the map isn't empty. Undo steps
  record each byte's old and new values.
- **A debugged program's memory** is another source of bytes for the same buffer, with the
  addresses as offsets and pages read through the debug adapter as they are drawn: see the
  debugger's [Memory](#memory).
- **No text document**: the hex view has none, so text commands, language servers and saving never
  meet it. Going back to text (`:hex` again) opens the file as a document.
- **Files changed on disk**: the check compares the modification time and size only, since hashing
  the content (what text buffers do) would read the whole file.

### Hex view theme

| Scope | For | Falls back to |
| --- | --- | --- |
| `ui.hex.null` | `00` | `ui.text.inactive`, `comment` |
| `ui.hex.printable` | printable ASCII, `21`–`7e` | `function` |
| `ui.hex.whitespace` | tab, line feed, vertical tab, form feed, carriage return, space | `string` |
| `ui.hex.control` | the other ASCII control bytes, `01`–`1f` and `7f` | `constant` |
| `ui.hex.other` | `80`–`ff` | `ui.text` |
| `ui.hex.prefix` | the `0x` of the offsets | `ui.text.inactive`, `comment` |
| `ui.hex.offset` | the digits of the offsets | `ui.linenr` |
| `ui.hex.match` | search matches | `ui.highlight`, `ui.selection` |
| `ui.hex.changed` | in a [memory view](#memory), bytes the program changed since the stop before | `ui.debug.value.changed`, `warning` (bold) |
| `ui.hex.unreadable` | in a memory view, `??`: memory that can't be read | `ui.text.inactive`, `comment` |
| `ui.hex.unrecorded` | in a memory view in REWIND, `··`: bytes not recorded at that stop | `ui.virtual.whitespace`, `ui.text.inactive` |

Overwritten bytes use `diff.delta`, the selection `ui.selection` and the cursor `ui.cursor.primary`
(`ui.cursor`, else reversed colors). The default theme sets the `ui.hex.*` byte colors.

### Limitations

- The keys are built in, not in the keymap, so they can't be remapped, and there are no counts
  (`5j`): digits are refused like any other character in read-only mode.
- A search runs on the main thread: through a multi-GB file it can take seconds when the match is
  far or absent.
- History remembers buffers, not offsets: `ga` comes back to the hex view where its cursor is, not
  to the offset before a `G` or a search.
- `:w` writes to the file itself only: `:w other.bin` is refused.
- A file changed on disk counts as changed when its modification time does, even if `touch` left
  its bytes the same.

## Dashboard

`vx` and `vx <folder>` open on a dashboard instead of an empty buffer or the file picker: a main
menu with the title, the state of the project in a git repository, its languages, and a key for
each way to start, over a vortex that spins behind it. `vx <file>` opens the file as before, never
the dashboard.

The dashboard is an overlay, not a window: it is drawn over everything (every window and the
statuslines) and takes every key. Nothing underneath changes while it is up. It is not a
[screen](#screens), and not a place of history.

```text
░░······░░░░·░░░░▒▒▒▓▓▓▓▓▓▓▓▓████▓▒▒▒▒▓▓▓████████▓▒▒░░░·········░░▒▓███▓▒░░░·░░░░▒█▓▓█▓▒░········░▒█
·······░░░░░░▒▒▒▓▓▓███▓▓▓▓▓▒▒▒▒░░░░░░░░░▒▒▒▓▒▓▒▓████▓▓▓▓▓░░········░▒▓████▓░░░░░░░▒▓▓████▒········░▒
·····░░░▒▒▒▓███▓████▓▓▒▒▒░░░░░░░░░░░░░░░░░░░░░░░▒▒▒▓▒▓▓▓▓▓▓▓░░·······░▒█████▒░░░░░░░▒▓███▒░········░
··░░░▒▓▓▓▓█████▓▓▒░░░░░░·░░░░░░░░░▒░▒▒▒░░░░░░░░░░░░░░░░░░▒▒▓▓▓▓▒░░·····░▒████▓░░░░·░░░▓▓█▓░░·······░
░░▒▓█▓█▓▓▓▓▓▒░░░░·····░░░░░░▒▒▒▓▓███████▓█▓▓█████▓▓▒░░░░░░░▒▒▒▓██▓▒░····░░▓██▓▓▒░░░·░░░▒▒▒▒░░·······
▒▓██▓█▓▓▒▒░░░··                                                                      ░░░▒▒▒▒░·······
██▓▓██▒░░░·····  ▀█      █▀     ▄██▄     ██▀▀▄▄       ▄██▄     ██▀▀▀▀▀▀  ▀█▄    ▄█▀
 ▀█    █▀    ▄█▀  ▀█▄   ██   ▄█▀   ▄█▀██▀█▄    ▀█▄        ▀█▄▄█▀
  ██  ██    ██      ██  ██▄█▀▀    ▀▀  ██  ▀▀     ██         ██
   █▄▄█      ▀█▄  ▄█▀   ██  ▀█▄       ██       ▄█▀        ▄█▀▀█▄
    ██         ▀██▀     ██    ▀█      ██      ██▄▄▄▄▄▄  ▄█▀    ▀█▄
```

### Usage

| Key or command | What it does |
| --- | --- |
| `Esc` | Close it. On a bare start the empty buffer shows, in normal mode; after `:dashboard` everything is exactly as it was |
| `i` | Close it and start insert mode in the buffer under it |
| `f` | The file picker (`space f`) |
| `e` | The file tree (`space e`) |
| `l` | The commit log (`space l`), in a git repository |
| `t` | The [worktrees](#worktrees) (`:wt`), when the repository has other worktrees |
| `w` | [Watch mode](#watch-mode) (`:watch`), in a git repository: the dashboard closes and the mode bar opens |
| `c` | [Codex](#codex) (`:codex`) on the repository: the dashboard closes |
| `q` | Quit (`:q`) |
| `:` | The command line, over the dashboard; what the command opens or does closes it |
| `:dashboard` | Show the dashboard again, over what the editor shows (no new buffer), its animations from the start; `Esc` leaves everything exactly as it was |
| `:vortex` | Only the vortex and the logo on its panel, centered (no credit line, no stats, no actions; no logo with `dashboard-title = false`), moving as `dashboard-background` says (`off` shows it still); it goes like the dashboard. Handy for a screenshot |

Every other key does nothing: typing doesn't close the dashboard, and neither does the mouse
(clicks, the wheel and pastes are ignored). Only `Esc` and its own actions close it: `i`, `w`, `c` and
`q` (quit) close it, a picker opened with `f`, `e`, `l` or `t` is over it (`Esc` in the picker comes
back to it), and what the picker opens, a file say, closes it. The keys on the right are
the shortest ones the keymap has for the same commands, so a remapped key shows as remapped.
Nothing waits for the animations: every key works from the first frame.

`vx <folder>` also makes the folder the working directory, as before. The dashboard always shows
the working directory: after `:cd` (or a pick in `:worktrees`) it reads its stats again for the
new folder, its animations from the start.

### Configuration

```toml
[editor]
dashboard = false               # start as before: an empty buffer, or the file picker for vx <folder>
                                # (true: always; "auto", the default: where it fits, below)
dashboard-background = "grow-on" # "grow-on", "grow", "drain", "settle", "on", "static" or "off"
dashboard-title = false         # no title and no credit line: the stats and the actions only
```

| `dashboard-background` | The vortex |
| --- | --- |
| `grow-on` (default) | starts empty; once loading ends, grows from the eye behind the panels until it reaches the corners, then keeps spinning like `on` |
| `grow` | grows like `grow-on`, slowing down as it grows, and stops once it reaches the corners; no more frames after that |
| `drain` | starts full and spinning; once loading ends, no new cells light at the rim: the edge falls into the eye, faster and faster like the flow, and the background ends empty; no more frames after that |
| `settle` | spins like `on` while the dashboard loads, then slows down to a stop over about three seconds once the title is open; no more frames after that |
| `on` | full from the first frame, spins while the dashboard is up, at about 20 frames a second |
| `static` | one still frame, never animated |
| `off` | no vortex and no panels: the title, the stats and the actions on the background |

`load`, the name `settle` had before, still works. "Once loading ends" is when the title starts to
open or a second after the dashboard opened, whichever is first (`MOTION_DELAY`): a big repository
whose stats take seconds doesn't hold the vortex back. Since the title never opens sooner than a
second, with fast stats both are the same instant. Growing and draining take 1.6 s from the eye to
the corners or back (`REACH` in `timeline.rs`, the one constant for both), in any window.

`:dashboard` works with `dashboard = false` too.

**Where it fits.** `dashboard = "auto"`, the default, decides by the situation, never by a list of
terminal names: the dashboard opens in a local terminal, and not under SSH (any of
`SSH_CONNECTION`, `SSH_TTY` or `SSH_CLIENT` set: its frames would cross the network) nor on the
Linux console (`TERM=linux`: few colors, no block shades). This rule is shared by every animation
(`vortex_view::animations::fit`): the Codex [minimap and Atlas](#the-minimap) use it for their
`animations.minimap` and `animations.atlas` settings. An explicit `dashboard = true` or
`false` always wins. `vx --plain` (`vx -p`) starts without the dashboard for that run, whatever the
config says.

The gap: a tmux (or screen) server started over SSH keeps the SSH variables, so a `vx` started in
it after attaching locally still counts as remote. It fails safe: no dashboard (`:dashboard`
shows it). The other way round, a shell opened in a local tmux server before an SSH client
attached has no SSH variables, so a `vx` started from it shows the dashboard over SSH (tmux's
`update-environment` gives the variables to the windows opened after the attach, not before).

**Narrow windows.** The actions take one row in a narrow window, and two when one is too narrow
for them, before the stats are dropped.

### The title

The title is a runic, brush-stroke wordmark: a diamond O, an up-arrow T, Σ for E, a sharp R. Its
diagonals and the Σ's bars are drawn with half blocks (`▀▄`), like the R's, so every stroke is as
thick:

```text
▀█      █▀     ▄██▄     ██▀▀▄▄        ██      ████████  ▀█▄    ▄█▀
 ▀█    █▀    ▄█▀  ▀█▄   ██   ▄█▀    ██████     ▀█▄        ▀█▄▄█▀
  ██  ██    ██      ██  ██▄█▀▀    ██  ██  ██     ██         ██
   █▄▄█      ▀█▄  ▄█▀   ██  ▀█▄       ██       ▄█▀        ▄█▀▀█▄
    ██         ▀██▀     ██    ▀█      ██      ████████  ▄█▀    ▀█▄
```

A theme can bring back the block letters the dashboard had first with `dashboard-logo =
"classic"` in its [effects](#theme-effects).

The title is also the loading indicator: it reads `VX` while the stats load, and opens to `VORTEX`
once they are all in, `V` and `X` sliding apart from the center while `O`, `R`, `T` and `E`
condense in the room they leave through three shades, `░▒▓` (or `:=#` with the ASCII charset; the
inner letters first), in about 0.7 s. It never opens sooner than a second after the dashboard did: rows shimmer until their stat
is in, then type themselves in, in a cascade from the top spread over that second, and the
language bar fills in over it, so fast stats don't flash in and slow ones appear when they
arrive. The title comes in three sizes for the room there is: the large wordmark (66 columns, or
51 for the classic letters), medium box-drawing letters, and plain `v x` opening to `v o r t e x`. The credit line under it reads "fork of
helix-editor/helix, by vzio".

`dashboard-title = false` leaves out the title and its credit line, panel and all: the stats and
the actions take the rows they took, so a short window keeps more of them. The loading shows in
the rows, which shimmer and type in as before.

### The vortex

A whirlpool fills the whole dashboard, every cell lit, from a faint `·` through `░▒▓` to `█` (or
from `.` through `:=#&` to `@` with the ASCII charset, see [Theme effects](#theme-effects)). It
is a flow, not a turning picture, in two layers. The current: eight arms of logarithmic spirals
with the golden pitch (the radius grows by φ every quarter turn), crossed by five finer ones of
another pitch; a log spiral that turns looks the same as one that flows inwards, so the arms pour
into the eye, and as the two sets drift at their own speeds their crossings shift like ripples.
On it, particles ride the arms from beyond the corners towards the eye, faster and faster as they
near it, each leaving a short bright streak. A cell's light picks its character and dims its
color into the background; its distance to the eye picks the color, in two tones: the title's
color at the eye, held through the middle, fading into the color of the text at the rim.
`ui.dashboard.vortex` changes the eye's color, and `ui.dashboard.vortex.1`, `.2`, ... replace
the two tones with a gradient of your own.

Growing and draining are a reach over the same flow, not another simulation: cells farther from
the eye than the reach (distances count a row as two columns, the corners are 1) aren't drawn,
and the last 8% of it fades out. `grow` and `grow-on` widen the reach from 0 to the corners,
fast first and gently at the end; `drain` narrows it from the corners to 0, slowly first and
faster and faster. Cells and particles out of reach aren't computed at all, so an empty vortex
costs nothing and a growing one less than a full one.

The title, the stats and the actions each sit on a panel of the theme's background
(`ui.dashboard.panel`) with a margin of a row and two columns around their text; the vortex is
never drawn in a panel. The panel of the title widens as it opens. A window smaller than 48 × 16
gets no vortex.

A frame is a function of the time (glitches aside): the same time draws the same frame, which the
tests use. What it costs, measured on an optimized build (the `integration` profile) in this
repository:

| | 200 × 60 | 160 × 50 | 100 × 44 |
| --- | --- | --- | --- |
| the vortex alone, a frame | 1.3 ms | 0.9 ms | 0.5 ms |
| the whole dashboard, a frame | 1.8 ms | 1.3 ms | 0.9 ms |

The geometry of each cell (its angle on the arms and the ripples, its distance to the eye) is
kept in memory for the window's size, so a frame needs no trigonometry per cell: the arms are
`cos(a − t)` expanded with the cell's `cos a` and `sin a`. The editor draws a frame at most 33 ms
after asking for one, which keeps it under 30 a second.

The first frame, and the cost at rest, of each mode, with `vx` on the dashboard of this repository
in a pseudo-terminal at 160 × 50 (release build; at rest is from 8 to 18 seconds after it opened;
the CPU is the whole editor's):

| `dashboard-background` | First frame | At rest: frames a second | Written to the terminal | CPU |
| --- | --- | --- | --- | --- |
| `grow-on` | 0.37 ms (empty) | 20 | 590 KiB/s | 4.3% |
| `grow` | 0.37 ms (empty) | 0 | 0 | 0% |
| `drain` | 2.4 ms | 0 (empty) | 0 | 0% |
| `settle` | 2.2 ms | 0 | 0 | 0% |
| `on` | 2.1 ms | 20 | 600 KiB/s | 4.9% |
| `static` | 2.1 ms | 0 | 0 | 0% |
| `off` | 0.27 ms | 0 | 0 | 0% |

First frames vary by a few tenths of a millisecond from run to run. The first frame of a full
vortex also computes its geometry for the window (the rest of the 2 ms
over a frame's 1.3); starting empty skips both, and the vortex costs only what it reaches while it
grows. A spinning vortex writes about 30 KiB a frame, mostly colors (the shades of the gradient are
few so that neighbor cells share them). The modes that stop write nothing and draw no frames once
they have.

### What it shows

Only in a git repository (a folder outside one gets the title, the credit line and the actions,
without `l`):

- **branch** and **commit**: the branch (`detached at 8b83cad` when detached) and HEAD's short id
  and summary (`no commits yet` before the first);
- **upstream**: the upstream branch of the current one and how many commits it doesn't have
  (`3 unpushed`, `all pushed`). Without an upstream (none configured, or the configured one
  doesn't exist) it says `no upstream` and, as the commit log counts them, how many commits of
  HEAD aren't on the base branch (`no upstream  3 unpushed`; just `no upstream` when none; all the
  commits when there's no base branch); `none while detached`. There is no "behind": it would need
  a fetch;
- **remote**: the upstream's remote, else `origin`, else the first one, with its URL as
  configured, or `no remote`;
- **changes**: staged, unstaged and untracked files, like `git status`, or `clean`;
- an operation in progress (**merge**, **rebase**, **cherry-pick**, **revert**, **bisect**) and its
  conflicted files, when there is one (unmerged files without an operation, after a conflicting
  `git stash pop`, show as **conflicts**);
- **worktrees**: the other worktrees of the repository (the main one from a linked one), with
  their branch and, dimmed, when they were last modified (`2h ago`, see
  [Worktrees](#worktrees) for what counts), the most recently modified first, at most three rows.
  A worktree whose folder is gone says `missing`, last. `t` (`Worktrees`) opens the
  `:worktrees` picker; it is in the actions only when there are other worktrees (missing ones
  don't count), as soon as they are listed, before they are dated;
- **languages**: a thin bar of each language's share of the lines, the five largest named in a
  grid under it with their lines, and the total. Lines are newlines, counted in the files git
  tracks, skipping binary files (the hex view's check) and lockfiles (`[editor.changes]
  lockfiles`), grouped by the editor's own language detection (the file types of
  `languages.toml`). Files of no known language, and the languages too small for a segment (under
  a 200th of the lines, or past the fifth), are **other**, in grey, always last.

A value too long for its column goes on to a second row, under the value column, and ends with
`…` past two rows. Commit summaries and other values break between words, remote URLs also after
a `/` (or the `:` of an scp-style `git@host:path`).

Errors stay calm and in place: `no upstream`, `detached at 8b83cad`, `couldn't read` for a stat
git couldn't read, `3 unreadable` next to the total for files that couldn't be read. A
repository that can't be opened at all (a broken `.git`) shows no stats.

### Layout

Everything is centered. From 108 columns on, the project and its languages are side by side;
narrower, they are stacked. When the window is too short, the layout gives up room in steps:
smaller gaps, long values back on one row (with `…`), fewer rows of languages, the medium title,
one row of worktrees, the actions on one row, the plain-text title, no language names, no gaps,
and at last no stats (the actions back in a column when they fit). Long values give up their
second row first, before anything is dropped. The actions go on one row only when it fits the
width.

### Loading

The first frame draws at once: nothing is read before it but a look for `.git` in the folder and
its parents. Each stat is read in the background on its own. The language bar fills in as the
files are read (a few threads at once), with the counts so far, and the heading counts the files
read. Once nothing moves anymore (everything in, the title open, the vortex still or off), the
dashboard asks for no more frames and the editor is idle; in the `on` mode the vortex asks for
frames until the dashboard closes. Closing the dashboard stops the counting and the frames.

Nothing touches the network (`vortex-vcs` builds gix without any network feature) and nothing is
written: there is no cache and no list of recent files.

In a workspace that isn't trusted, gix can leave out the repository's own config; the remote and the
upstream are names and URLs, so they are read from `.git/config` directly as plain data.

### Dashboard theme

| Scope | For | Falls back to |
| --- | --- | --- |
| `ui.dashboard.logo` | the letters of the title, and its shades while it opens | `keyword` |
| `ui.dashboard.logo.shadow` | the shadow of the letters | `ui.text.inactive`, `comment` |
| `ui.dashboard.credit` | the line under the title | `ui.text.inactive`, `comment` |
| `ui.dashboard.heading` | `PROJECT`, `LANGUAGES` (bold) | `ui.text.focus`, `ui.text` |
| `ui.dashboard.label` | the labels of the rows, calm errors | `ui.text.inactive`, `comment` |
| `ui.dashboard.value` | the values | `ui.text` |
| `ui.dashboard.key` | the key badges of the actions | `ui.selection` with `ui.text.focus` (bold), else reversed |
| `ui.dashboard.action` | the actions | `ui.text` |
| `ui.dashboard.hint` | the keymap's keys next to the actions | `ui.text.inactive`, `comment` |
| `ui.dashboard.spinner` | the spinner of a heading while loading | `ui.dashboard.logo` |
| `ui.dashboard.panel` | the panels under the title, the stats and the actions | `ui.background` |
| `ui.dashboard.vortex` | the vortex's color at the eye, fading into the text's at the rim | `ui.dashboard.logo` |
| `ui.dashboard.vortex.1`, `.2`, ... | a gradient of your own for the vortex, from the eye out (as many as you like) | the two tones above |

Each scope is looked up exactly (a theme with only `ui.dashboard.logo` doesn't color the shadow
like the letters). `clean` and `all pushed` take the foreground of `diff.plus`, the unpushed
count, an operation in progress and conflicts that of `warning`. The language bar takes its
colors from the foregrounds of `function`, `string`, `keyword`, `type` and `constant`, in that
order (the largest language first), and `other` the foreground of `ui.text.inactive` (or
`comment`): scopes every theme has, so the bar works with any theme. The vortex mixes its
colors only when they are true colors (`#rrggbb`), and dims into the background only when that is
one; with named colors each band takes the nearest stop.

### Limitations

- The language counts read every tracked file, in the background; in a very large repository
  (hundreds of thousands of files) that takes a while and keeps a few threads busy until done or
  until the dashboard closes, and the title stays `VX` until then.
- Language detection is by file name only (no shebangs), like a file's language before its text
  is read.
- The stats aren't refreshed while the dashboard is up: `:dashboard` reads them again.
- `l` isn't offered when the repository couldn't be opened, even though the commit log might.
- The actions are keys only, not clickable.
- In the `on` mode the whole screen is redrawn about 20 times a second while the dashboard is up,
  under a picker too (and in `grow-on` once it has grown); over a slow connection (ssh) prefer
  `grow`, `settle` or `static`.
- The vortex's center is the window's, mostly under the panels; the eye shows only in windows
  much larger than the text.

## Worktrees

`:worktrees` (alias `:wt`, no key by default) opens a picker of the repository's worktrees:
the current one first, marked `●`, then the others by when they were last modified, the
most recently modified first. `Enter` goes to one the way `:cd <its path>` does. The dashboard
lists them in the same order and opens the picker with `t`.

```text
│     path       branch              changes                             unpushed    modified   │
│ > ● ~/main     main                clean                               all pushed  just now   │
│     ~/dirty    dirty               1 staged · 1 unstaged · 1 untracked no upstream just now   │
│     ~/ahead    ahead               clean                               2 unpushed  5h ago     │
│     ~/detached detached at fe847c0 clean                               no upstream 3d ago     │
│     ~/gone     missing                                                                        │
```

### Usage

| Key or command | What it does |
| --- | --- |
| `:worktrees`, `:wt` | Open the picker, in normal mode. Outside a git repository, or without other worktrees, there is no picker, only `no other worktrees` in the status line |
| `t` on the dashboard | The same, when the repository has other worktrees |
| `j`/`k`, `s`, `Esc`, `q` | The keys of the fork's other pickers: move, filter (by path and branch), back to normal mode or close |
| `Enter` | Exactly what `:cd <worktree>` does: the working directory changes, nothing else (no buffer is closed or opened). On the current worktree it only closes the picker; on a missing one the picker stays and the status line says it is missing |

The columns:

- **path**, from the home directory (`~/...`);
- **branch**, or `detached at <hash>`, or `missing`;
- **changes**: staged, unstaged and untracked files, like `git status`, or `clean`;
- **unpushed**: the commits the branch has that its upstream doesn't (`2 unpushed`, `all
  pushed`). Without an upstream: `3 unpushed · no upstream`, counted as in the dashboard, or just
  `no upstream` when there are none (and while detached). There is no "behind": it would need a
  fetch;
- **modified**: when it was last modified, `just now`, `5m ago`, `2h ago`, `3d ago`, `4mo ago`,
  `2y ago`.

### Last modified

A worktree was last modified at the newest of:

- the modification times of the files its status lists (changed, staged or untracked; a deleted
  file has none), from the same status that gives its counts;
- its index file (`git add`, `git reset`);
- its `HEAD` and `logs/HEAD` in its git dir (commits, checkouts, resets).

Every tracked file is never looked at: a file touched without being changed doesn't count, and a
worktree costs one status, like the dashboard's `changes`.

### Loading

The picker opens at once with the paths and branches (a few files read in `.git`), ordered by
the time of the git dir's files alone. The counts, upstreams and times fill in from a background
job per worktree, each row shimmering like the dashboard's while it loads; once they are all in,
the rows are ordered by their full times once (keeping the cursor on its row, and not while
filtering, so nothing moves under a query). The dashboard reads the statuses of the worktrees at
once, a thread each, and lists them when all are in. Only local git is read, never the network,
and nothing is written.

A worktree whose folder is gone (deleted without `git worktree remove`, what git calls prunable),
or that git lost track of (its `gitdir` file is gone, shown by its directory in `.git`), shows
`missing`, calmly, last, and can't be picked. `git worktree prune` forgets them.

### Limitations

- The list is read when the picker opens; it doesn't follow worktrees added or removed while it
  is open.
- A large repository with many worktrees costs one status per worktree, on the dashboard as in the
  picker.
- The current worktree is the one the working directory is in: picking it from a subfolder of
  it doesn't go to its root.

## Watch mode

Watch mode follows the changes made to the working tree as they happen, by an agent at work, a
formatter, a script or another editor: each change is opened, jumped to and flashed, its lines are
marked in the gutter, and `n`/`N` go through all of them in the order they happened. It is a mode:
while it is on, its keys come first, and its state and keys are on the [mode bar](#the-mode-bar).

```text
   28  line 28 of main
   29  line 29 of main
   30 ┃line 30 CHANGED by the agent        <- jumped to, centered, flashed
   31  line 31 of main
 NOR   src/main.rs                                                   1 sel  30:1
 WATCH ● following      src/main.rs · 3/12 changes · 2 files      followed src/main.rs:30
  v  look   n  next   N  previous   a  accept   x  reject   y  yank   c  changes   Esc  leave
```

### Usage

| Key or command | What it does |
| --- | --- |
| `:watch`, `vx --watch [folder]` | Start watch mode in the repository of the working directory (with a folder, in it). After `Esc`, `:watch` enters it again in the same session, where you were; while it is on, `:watch` leaves it like `Esc`. `:watch` is in the command palette (`space ?`), and `w` on the [dashboard](#dashboard) does the same |
| `:watch-stop` | Stop the session for good, watch mode on or left: the working tree is no longer watched. The session's changes stay: their markers, `n`/`N`, `:watch-changes`; the next `:watch` starts a new session |
| `:watch-clear` | Forget the session: the markers go, `n`/`N` search again |
| `:watch-changes` | The picker of the session's changes (below) |

While watch mode is on, these keys come first (`[keys.watch]`, below):

| Key | What it does |
| --- | --- |
| `v` | Look around: your own cursor, drawn as in select mode (`ui.cursor.select`), moves and searches freely while new changes are only counted. `v` again follows again, from the newest change |
| `n`, `N` | The next, previous change of the session, across files, in the order they happened (newest last). They stop at the newest and the oldest (the bar says `at the newest change`, `at the oldest change`; nothing wraps around). Reaching the newest with `n` follows again; going to an older one looks around |
| `a` | Accept the current change: stage it (see [Reviewing and yanking](#reviewing-and-yanking)) |
| `x` | Reject the current change: put its lines back to what they were when the watch started |
| `y` | Yank the current change's `file:lines` to the clipboard |
| `c` | The picker of the session's changes (`:watch-changes`) |
| `Esc` | Leave watch mode, to edit where you are. The session goes on recording; `:watch` comes back to it. On a focused [screen](#screens) the screen's own `Esc` comes first (it closes or hides), then this one |

**Following.** When a file changes on disk (changes are merged until 200ms pass without one, at
most a second, like the [live views](#uncommitted-changes-live)), its buffer is opened, or shown:
in the split that already shows it, else in the current one. The cursor goes to the first new
hunk of the file, which is centered and flashed (`ui.highlight.watch`, fading out over about a
second). When a batch touches several files, the most recently modified is followed; the others
are only marked.

**Keys don't stop it by accident.** While following, the movement and search keys (`hjkl`, words,
`gg`, `C-d`, `/`, ...) do nothing: the bar says that `v` looks around. While looking around they
work as usual, and `/`, `?`, `*` search (but `n`/`N` stay the changes'). Keys that would edit or
open something else (insert mode, `d`, `o`, a paste, a picker, `gf`, `gd`, a buffer switch,
[history](#history-and-bookmarks)'s `ga`/`gA`, `C-o`, the bookmarks' `C-i`/`S-tab`/`space j`, a split) do
nothing in either state: the bar says that `Esc` leaves watch mode first. The command line (`:`),
the palette, the [terminals](#terminals) (`C-space`: an agent can run in one while
its changes are followed in the window next to it), moving the focus between windows
(`Ctrl-w h/j/k/l`, `Ctrl-w w`) and setting a bookmark (`C-s`) work in both. A typed command
is meant: `:goto` looks around, the watch commands keep watch mode, any other command (`:w`,
`:open`, ...) leaves it first (as `Esc` does: the session goes on). The `space` and
other menus still open; a command picked in them is held like its key.

**The mouse.** While following, the mouse does nothing in the views: clicks, drags and the wheel.
The bar says that `v` looks around (`following: v looks around to move`), as for the movement keys.
A middle-click paste waits for `Esc` in both states (the bar says `Esc leaves watch mode, then
edit`). While looking around the mouse works as usual. The bar's badges and the statusline's
`watch` mark stay clickable.

**Other modes.** One mode at a time. Starting or entering watch mode (`:watch`, `vx --watch`)
leaves [debug mode](#debug-mode), and entering debug mode (`space G`) leaves watch mode as `Esc`
does: the session goes on recording. A [debugger](#the-debugger) session keeps running either way.

**Leaving and coming back.** `Esc` (or `:watch` while it is on, a typed command, debug mode)
leaves watch mode: its keys and its bar go, and you edit where you are. The session goes on: the
working tree is still watched and its changes recorded (their markers appear, `n`/`N` and
`:watch-changes` reach them), but nothing is followed. `:watch` (or `w` on the dashboard) enters
it again as it was: the change you were at, following or looking around as you were. The changes
made meanwhile are new: the bar counts them (`· 3 new`, and `back: 3 new changes meanwhile` on the
right) and `n` goes to them, from where you were. `:watch-stop` stops the session for good: the
working tree is no longer watched, and the markers, `n`/`N` and `:watch-changes` show the changes
up to then, until the next `:watch` (a new session) or `:watch-clear`.

**Catching up.** If you left it following, coming back follows the changes made meanwhile one
after another, oldest first, as if you had been watching (opened, jumped to, flashed), `watch-catch-up`
seconds each, and then goes on live. Changes that arrive during the catch-up wait their turn at its
end. The bar's state reads `WATCH ● catching up 2/5` (shown so far / total). `v` stops it and looks
around (the rest stay new); `n`/`N` take over from where it is; `Esc` leaves (the rest stay new,
and coming back catches up again from there). A buffer with unsaved edits of your own is skipped,
as following does. Left while looking around, coming back doesn't move: the changes are counted
new. `:watch-stop` still ends everything.

**While it is left**, the [statusline](#the-statusline) shows that the session is recording.

### Reviewing and yanking

A **change** is the hunks one write brought to one file together (usually one hunk). The review
keys work on the current change: the one followed, caught up to, or gone to with `n`/`N` or the
picker. `a`, `x` and `y` take all the hunks of the change; `n`/`N` still go hunk by hunk.

- `a` accepts it: stages its hunks (the index gets those lines of the file, as `s` in the [diff
  view](#side-by-side-git-diff)). The status line says `staged src/main.rs:12-14`. The change is
  marked accepted.
- `x` rejects it: its lines go back to what they were when the watch started (the baseline), as one
  edit of its buffer and a write (`u` in the buffer undoes it). Reverting's rules apply: not with
  unsaved edits of your own in the buffer (`write it first`), not once staged (`unstage it first`),
  not when the file changed since the session read it (`try again`). A file created this session
  whose whole content is the change asks `Delete src/x.rs, created this session? (y/n)` first. The
  status line says `rejected src/main.rs:12-14`. The change is no longer a hunk; its mark stays and
  `n` goes on from it.
- `y` yanks the change's `file:lines` to the clipboard, as `Space :` and `C-y` write them: one
  place per hunk (`src/main.rs:12-14`; a removed hunk is the line before it), the path relative to
  the workspace root. The status line says `yanked src/main.rs:12-14` or `yanked 2 places`. In
  watch mode `y` no longer yanks the selection while looking around: `Space y` still does.

Errors: `no change yet: n goes to one`, `that change is gone: its lines were changed again` (the
agent rewrote it: it is another change now), `that change was rejected`.

`x` goes back to the baseline and not to the index, as the diff view's `r` does: the baseline is
what the agent changed, and a file that was already dirty keeps your earlier uncommitted work.

**History and bookmarks.** Following and `n`/`N` through the session's changes are not
[history](#history-and-bookmarks)'s jumps: the session has its own order and its picker, and
following would otherwise fill the history with every change an agent makes. So `ga` after watch
mode goes back to where your own last jump left, not to the change followed before. A change
picked in `:watch-changes` is a jump, as in any picker. Bookmarks set while watching stay on their
lines while the files change under them (a reload maps them like any edit).

### Watch mode's keys

Watch mode's keys are a layer of their own, `[keys.watch]`, one key per command (no menus), looked
up before the keymap of normal mode while watch mode is on. Remap them there; the bar shows the
keys the layer has, and a command without a key has no badge:

```toml
[keys.watch]
l = "watch_look"        # look around on l (v still does too: add v = "no_op" to free it)
```

| Command | Default key |
| --- | --- |
| `watch_look` | `v` |
| `watch_next_change` | `n` |
| `watch_prev_change` | `N` |
| `watch_accept` | `a` |
| `watch_reject` | `x` |
| `watch_yank` | `y` |
| `watch_changes` | `c` |
| `watch_leave` | `Esc` |

The commands are also in the command palette.

### The bar

Watch mode's [mode bar](#the-mode-bar) has two rows:

- row 1: the state on the left, `WATCH ● following` (`ui.modebar.state.following`) or `WATCH ◌
  looking` (`ui.modebar.state.looking`, both falling back to `ui.modebar.state`); in the middle the
  current change, its number and the count (`src/main.rs · 3/12 changes · 2 files`, and `· 3 new`
  for the changes not seen yet: while looking around, or made while watch mode was left; while
  catching up, `WATCH ● catching up 2/5`); on the
  right the latest activity: what was just followed, a file skipped
  for its unsaved edits, a lockfile or binary file that changed (not followed), a held key, where
  watch mode started and how many files were already uncommitted, an end reached by `n`/`N`, and
  how many changes came while it was left. Nothing of this goes to the
  status line.
- row 2: the key badges, from `[keys.watch]`, clickable: `v look` (`v follow` while looking around),
  `n next`, `N previous`, `a accept`, `x reject`, `y yank`, `c changes`, `Esc leave`.

### The statusline

The statusline's `watch` element is in the default statusline, on the right after the diagnostics.
While a session was left with `Esc` and is still watching, it shows `●` and the count of the
changes made since leaving that weren't gone to with `n`/`N` (`● 3`; `●` with none). It is empty
without a session, after `:watch-stop`, and while watch mode is on (the bar shows the state).

When a change arrives it blinks like a recording light: lit for 1 second every 4, ten times (about
40 seconds), each new change starting the ten again; then it stays steady and nothing is redrawn.
`ui.statusline.watch` colors it steady and between blinks (it falls back to the statusline's
colors), `ui.statusline.watch.lit` while lit (it falls back to bold red). A click on it enters
watch mode. The vortex and phosphor themes have both scopes.

```toml
[editor.statusline]
left = ["mode", "watch", "spinner", "file-name"]
```

### What changed this session

A change of the session is a difference between a file now and its **baseline**, its content when
the watch started:

- a file clean in git: its committed version (the commit HEAD was then), read the first time the
  file changes, so starting costs nothing for clean files;
- a file already dirty (staged, unstaged or untracked, as `git status` lists them): its content at
  the start, read then; only those files are read. So uncommitted work from before never shows as
  a change of the session, and neither does a commit made during it;
- a file created during the session: all of it is a change (`++`). A deleted file is listed as
  deleted, and not followed.

Files git ignores are not watched. Lockfiles (`[editor.changes] lockfiles`) are listed, collapsed
to their line counts, but not followed nor counted nor gone through with `n`/`N`; binary files are
listed but not followed into. Everything is kept in memory, nothing is written: quitting drops the
session.

**Hunks are numbered as they appear.** A hunk that is still there with the same lines keeps its
place in the order when its file changes elsewhere; a new hunk, or one that grew, comes last. `n`
goes on from the hunk under the cursor, or else from the one followed or gone to last; with neither,
`n` goes to the oldest and `N` to the newest. From the newest, `n` stays; from the oldest, `N` stays.

### Markers

The session's hunks have their own marker in the `diff` gutter, over git's: `┃` where lines were
added or changed, `▔` where they were removed (git's are `▍` and `▔`). Their colors are
`diff.watch.plus`, `diff.watch.delta` and `diff.watch.minus`, which fall back to `diff.watch`, then
to git's gutter colors. A buffer's markers follow its edits, also after watch mode ended, as git's
do. Lines changed before the watch keep git's marker.

Reviewed changes are marked too: `✓` on the first line of an accepted change (`┃` on its other
lines), in `diff.watch.accepted` (falls back to git's `diff.plus.gutter`), and `✗` where a rejected
change was, in `diff.watch.rejected` (falls back to `diff.minus.gutter`).

**The flash** fades toward the background drawn under it: the mode's screen background
(`ui.background.mode`, else the popups' background) while watch mode is on, the buffer's
(`ui.background`) otherwise, so it ends without a flicker.

### The picker

`:watch-changes` lists the session's changes in the shape of the [lists of
changes](#lists-of-changes): one row per hunk under a divider per file, with the `+`/`-` marks, the
most recently changed file first and, in a file, its newest hunk first. Lockfiles are a divider
alone, deleted files are `(deleted)`, created ones `(new)`. A column shows `✓` for an accepted
change and `✗` for a rejected one; a rejected change has a row of its own where it was, with the
lines it had in the preview, and the preview's title says `accepted` or `rejected`. The prompt's row has the totals: `this
session: 6 changes in 4 files, +7 -4`.

```text
   edit change
── src/main.rs  3 hunks  +3 -3 ─────────────────────
 > -+   src/main.rs:12
   -+   src/main.rs:5
   -+   src/main.rs:30
── src/new.rs (new)  1 hunk  +2 ────────────────────
   ++   src/new.rs:1-2
── src/lib.rs  1 hunk  +1 -1 ───────────────────────
   -+   src/lib.rs:20
── Cargo.lock  +1 ──────────────────────────────────
```

Its keys are those of the lists of changes (`j`/`k`, `w`/`b` between files, `s` filters, `?` lists
them); `Enter` goes to the change (`n` goes on from there) and closes the picker, `C-s`/`C-v` open
it in a split. Opening the picker looks around but doesn't end watch mode.

### Configuration

```toml
[editor]
watch-catch-up = 1    # seconds per change while catching up; 0 to 3600, 0.5 works
```

`0` jumps straight to the newest change on return.

### Unsaved buffers

A buffer with unsaved edits of your own is never overwritten: the rule of [files changed on
disk](#files-changed-on-disk) applies (a warning, `:reload` or `:write!`), and following skips
that file; the others are still followed. Its markers compare the buffer with the baseline.

### Limitations

- `n`/`N` mean the session's changes in watch mode, and after it until a search: once watch mode
  ended, a search (`/`, `?`, `*`) gives them back to the search, and `:watch-clear` too. While
  watch mode is on, a search moves to the first match, but `n` goes to changes.
- The hunks `n`/`N` and the picker go to are those of the files on disk at their last change: in a
  buffer edited since (after watch mode ended), the line may have moved. The markers follow the
  edits.
- A change made in the instant between the start of the watch and the snapshot of a dirty file is
  part of the baseline.
- A rename is a deleted file and a created one.
- Watch mode and the commit log's live views each have a watcher on the working tree when both are
  on.
- A session left with `Esc` keeps its watcher until `:watch-stop`, `:watch-clear` or quitting.
- **The git gutter follows commits made meanwhile.** When the git directory changes under the
  watcher (also while a left session records, and in the commit log's live views), when the editor
  or a terminal window gives the focus back to the text, and when watch mode is left or stopped
  (`:watch-stop`), the open files' diff bases (their file at `HEAD`) are read again in the
  background and replaced when they differ. So a commit an agent makes while you watch takes its
  lines out of the gutter. (`vortex-term/src/handlers/diff_base.rs`)
- A rejected change's mark stays on its line number while the file changes later: it doesn't move
  with later edits.
- Accepting stages the git hunks that touch the change's lines: in a file already dirty with nearby
  uncommitted work of your own, more may be staged.
- Following shows changes one batch at a time: in a burst over several files, only the newest is
  jumped to (the others are marked, and `n`/`N` reach them).

## History and bookmarks

Upstream's jumplist mixes two things: an automatic "where I was" and the places marked by hand
with `Ctrl-s`. It records so much that `Ctrl-o` can't be trusted. This fork splits it in two:
**history**, automatic and invisible, on `ga` and `gA`; and **bookmarks**, set by hand, on
`Ctrl-s`, `Ctrl-i` (`Tab`)/`Shift-Tab` and `Space j`. `Ctrl-o` walks through the history.

### History

`ga` toggles, like alt-tab: it goes to the last place of the focused window's history and records
where you were in its stead, so the two most recent places swap, and `ga` again comes back. Pressed
repeatedly it alternates between the two; it never walks deeper. A count goes deeper: `3ga` goes to
the third most recent place, and the place left becomes the newest (like alt-tab pressed three
times). With places (newest first) 20, 10, 4 and you on 30, `2ga` goes to 10 and the list becomes
30, 20, 4. A count past the oldest goes to the oldest. After a new jump, `ga` toggles between the
new place and where the jump came from. `gA` opens the history picker.

`Ctrl-o` is the walk, for when the toggle is not enough: it goes one place back at a time, and
again goes to the one before; a count goes further (`2 Ctrl-o`). The first step records the present
as the newest place, so the walk can come back, and the present is kept in the list while the
walk lasts. `history_forward` walks forward again; it has no default key (`Ctrl-i` is the byte of
`Tab`, the next bookmark), find it in the command palette (`Space ?`) or bind it. The newest
place, where the walk started, ends the walk. Any other history operation ends the walk first and
puts the places back in the toggle's order, most recently left first: so after `Ctrl-o`, `ga`
goes to the place the last `Ctrl-o` came from, which fixes an overshoot, and a new jump during a
walk drops nothing. With no walk to go forward in, `history_forward` says `No jumps to go forward to`.

| Key | Does |
| --- | --- |
| `ga` | Toggle with the last place; a count goes to that place of the history, and the place left becomes the newest. With no place yet it says `No jumps to go back to`. Right after `Ctrl-o`, it goes to the place the last `Ctrl-o` came from |
| `Ctrl-o` | `history_back`: one place back, a count goes further; a count past the oldest goes to the oldest |
| (no key) | `history_forward`: one place forward during a walk |
| `gA` | The history picker: the present, then the places of this view, newest first |

**The history picker** lists the focused view's places in three columns: a mark, `file:line` (the
path relative to the working directory) and the text of the line. The first row is always the
present, where you are, marked `●`; then the places, newest first. A screen is listed by name (a
diff's, a page's: `README.md, rendered`). The preview shows the place's file at its line. It is
modal like the fork's other lists: it opens in normal mode on the first place, `j`/`k` move, `s`
filters, `?` lists the keys. `Enter` goes to the place, `Esc` closes it. `Enter` on the present
does nothing. With no places yet, `gA` says `No jumps yet` and opens nothing. The hex view's `ga`
and `gA` do the same as the editor's.

`Enter` on a place goes there as `ga` with a count would: the place is taken out of the list, the
place left becomes the newest, and no new jump is recorded. Opened over a screen that covers a
window (`gA` there), the screen is the present (first row, marked), then what it covers, then the
places; `Enter` on a place leaves the screen as `ga` does. Each split has its own history, as each
had its own jumplist (a new split of the same buffer starts with a copy): the places in one window
are what that window went through. A history keeps 30 places, the oldest go first; the place of a
closed buffer goes with it.

**What records a jump**: only teleports, through one function (`Editor::record_jump`, with the
rule in `vortex_view::history::records`):

- the goto family: `gd`, `gD`, `gy`, `gr`, `gi` and every location a language server gives (the
  pickers of several locations, symbols, diagnostics); `gf`;
- a search: `/` and `?` once validated, `n` and `N` (`*` and `Alt-*` only set the search: they
  don't move, the `n` after them does);
- `gg`, `ge`, a line by number (`12G`, `12gg`, `:12`);
- `g.`, the last modification;
- `[d`, `]d`, `[D`, `]D`, the diagnostics, and `[g`, `]g`, the changes: like `n`, they go
  anywhere in the file;
- the result picked in any picker (files, buffers, symbols, diagnostics, global search, the
  changed files, the commits and their changes, the file tree, the bookmarks...), but the command
  palette, whose commands record their own;
- another buffer, by any means: `gn`/`gp`, `gm`, `:open`, `:buffer`, `:new`, a picker, `vx file`
  from a terminal, `:tutor`, `:practice`...
- another screen that covers the window, once it closes (see [Screens](#screens)):
  - the side by side diff, every kind of it: `Space =` on a file, `Enter` or `Ctrl-g` in the
    changed files picker, a file of the uncommitted changes or of a commit from the commit log;
  - the Markdown page (`V`, a link followed from another page);
  - the hex view and a debugged program's memory: they are buffers, so they are places like any
    buffer;
- going to a bookmark (`Ctrl-i`, `Shift-Tab`, `Space j`).

**What never records**: the motions through the text around the cursor (`hjkl`, `w`/`b`/`e`,
`f`/`t`, `}`/`{`, `%`, `gh`/`gl`/`gs`, `gt`/`gc`/`gb`, `g|`, the syntax tree's `]f`, `]t`, `]a`...
and `Alt-o`/`Alt-i`, `gw` and its labels on the screen), scrolling, a mouse click in the same
buffer, selections (`s`, `S`, `K`... even though they use a regex prompt like `/`), edits, the
terminals (windows, not screens), history's own steps, the debugger's stops (stepping
through files would fill the history; spectator mode steps many times a second),
[watch mode](#watch-mode)'s following and its `n`/`N` (the session has its own order and picker)
and switching windows. A jump that lands on the line it left records nothing, and a place on the same buffer
and line as the last one recorded replaces it rather than adding a second one.

**Screens that cover a window are places.** A diff or a page opened over a window covers it, and
closing it (`Esc`, `q`, or `ga`) puts it in that window's history, as it was (its scroll, its hunk;
a diff is read again in case the file changed). The screen and what it covers toggle: `ga` from the
screen closes it and shows what the window held (the screen kept in history), `ga` again shows the
screen again, and so on. A screen shown again over the buffer it covers doesn't record that buffer:
the screen covers it, and it comes back when the screen closes. A page reached by following a link
from another page, or a screen `ga` brings back from another screen or from another buffer (a page
of another file), swaps with the place it came from instead: `ga` on the page reached by a link
goes to the page left, and `ga` again comes back to the linked page. `ga` from a file opened from a
diff (`Enter`) comes back to the diff the same way. `Esc` still shows a page's source. A screen in
a window of its own, a terminal or the debug panel, has no history: `A screen's window has no
history`. The dashboard is an overlay and no place. Pickers are not places either: the result
picked is the jump, and a picker, its query and its scroll are never brought back: leaving a diff
by history drops the pickers it was opened from.

The hex view takes `ga` and `gA` from its own `g` keys, and they do what the editor's do.

### Bookmarks

A bookmark is a line set by hand, a place to keep coming back to: a working set across files,
in the order it was built.

| Key | Does |
| --- | --- |
| `Ctrl-s` | Sets a bookmark on the cursor's line, or removes the one there; with several cursors, on each cursor's line. Normal and select mode (in insert mode it is still the undo checkpoint) |
| `Ctrl-i` (`Tab`) | The next bookmark, in the order they were set; past the last, the first |
| `Shift-Tab` | The previous bookmark; before the first, the last |
| `Space j` | The bookmark picker: number, file and line, the line's text, in the order they were set. It opens in normal mode like the fork's other lists (`s` filters, `?` lists the keys); `Enter` goes to one, `Ctrl-x` removes it |

- **The order is the order they were set**, not file and line: the ring goes the way the working
  set was built, across files. A bookmark's number is its rank, so removing one closes the gap
  (remove 2, and 3 becomes 2). `Tab`/`Shift-Tab` go on from the bookmark on the cursor's line, or
  else from the last one gone to or set (even if it was removed since: from where it was).
- Going to a bookmark puts the cursor on the line's first non-blank character and is a history
  jump: `ga` comes back.
- **They move with the text.** A buffer maps its bookmarks through every change, as it does its
  selections: a bookmark stays on its line when lines are inserted or deleted above it (a line
  opened right above it with `O` goes above it), and goes when its line is deleted. A file
  reloaded from disk applies the difference as a change, so its bookmarks follow it as well as
  that difference allows.
- **They outlive their buffer**: closing a file's buffer keeps its bookmarks by path and line, and
  opening the file again brings them back; `Ctrl-i` opens it. A buffer without a file takes its
  bookmarks with it when it closes.
- They are global, not per split: every window shows the same ones. They live in memory and are
  gone when `vx` quits: no file, no cache.
- `Ctrl-i` and `Tab` are bound together: terminals send the same key for both unless the kitty
  keyboard protocol is on.

**The gutter** shows bookmarks in the column of diagnostics and breakpoints: the number, `1` to
`9`, then `◆` from the tenth on, so the order is visible at a glance. With a diagnostic on the
same line the bookmark is drawn in the diagnostic's color, so the warning isn't lost. In
[debug mode](#debug-mode) the column is the breakpoints' and bookmarks aren't drawn; outside it
breakpoints aren't drawn. Theme
scope: `ui.gutter.bookmark` (falls back to `ui.linenr.selected`).

### Removed

- `Ctrl-o`, `Ctrl-i` and `Tab` as jumplist keys, and the commands `jump_backward`, `jump_forward`
  (`Ctrl-o` is now `history_back`, `Tab` and `Shift-Tab` the bookmarks);
- `Ctrl-s` `save_selection`, which put the selection on the jumplist;
- `Space j` `jumplist_picker`;
- `ga` as `goto_last_accessed_file`: a buffer switch is a jump, so `ga` goes back to the previous
  buffer anyway. The command is still there, in the command palette (`Space ?`), unbound.

`gk`/`gj` in the `g` menu are unchanged. The separate roadmap item "`ga` returns to the previous
screen" is this: screens are places.

### Decisions

- **`ga` toggles; the walk is `Ctrl-o`.** `ga ga ga` used to walk all the way to the start of the
  history, and getting back meant going forward again. The toggle replaced the walk, as alt-tab
  does for windows: `ga` swaps the two most recent places, a count goes deeper, and the command is
  `history_toggle`. The walk came back as `history_back` (`Ctrl-o`) and `history_forward` (no
  key), on top of the toggle: it records the present when it starts, and any other operation ends
  it and restores the toggle's order, so `ga` after `Ctrl-o` undoes an overshoot.
- **The picker's `Enter` records no jump.** Going to a place of the history is history's own step,
  like `ga` with a count: the place is taken out and the place left becomes the newest. The picker
  itself doesn't record the pick as other pickers do (`without_jumps`, as the command palette).
- **The present is always the first row**, marked, so that the list shows where you are against
  the places you left; `Enter` on it does nothing, as there is nowhere to go.
- **Screens are listed by name** (a diff's or a page's title), with no line text and no
  preview, as they have no line to show.
- **The recording rule is a kind per call site** (`Jump::Goto`, `Search`, `FileEdge`...), and
  `records` decides which kinds record: the call sites of the old `push_jump` stayed where they
  were, each now says what it is, and the motions that used to record (`]f`, `gw`, `g|`) say so
  and are filtered in that one place.
- **A jump records after it lands**, so it can tell that it landed on the line it left: the place
  is taken before the move and recorded after, with the same-line check.
- **The diagnostics and changes (`]d`, `]g`) record**, like `n`: they go anywhere in the file. The
  syntax tree's objects (`]f`...) don't: they move to what is around the cursor.
- **The debugger's stops don't record**; the debug panel is a screen in a window of its own, so it
  isn't a place.
- **Screens of their own aren't places**: terminals and the debug panel are windows toggled with
  one key; recording them would fill the history with them. The dashboard is an overlay.
- **Bookmarks of a closed file are kept** by path and line (the prompt only said a buffer
  without a file loses them).
- **A bookmark is a line**, stored as the start of the line: text typed at the very start of the
  line, or a line opened above it, leaves it on its line. Of two bookmarks joined onto one line
  (`J`), the older stays.
- **In watch mode**, `ga`, `gA`, `C-o`, `C-i`, `S-tab` and `space j` do nothing until
  `Esc` leaves watch mode, as opening a file yourself does (also from the keys that bypass the
  keymap: the hex view, a diff on top); `C-s` changes nothing.
- **`Ctrl-x` removes a bookmark** in the picker: no picker or prompt key uses it.
- **`◆`** marks the bookmarks past the ninth; numbers are drawn in `ui.gutter.bookmark`, bold
  purple in the vortex theme, bold honey in upstream's.

### Limitations

- Undo brings a deleted line back, not its bookmark.
- Moving a line with [move lines](#move-lines) (`j`/`k` in move mode, `M`; the `move_lines_down`
  and `move_lines_up` commands) deletes and inserts it: its bookmark goes.
- The hex view's history places are buffers, not offsets: `ga` comes back to the hex view where
  its cursor is now, not to the offset before a `G` or a search.
- A diff left by history is kept lightened, without its watch of the working tree, and read again
  when it comes back.
- The place of a closed buffer is dropped from the history; with no place left, `ga` says
  `No jumps to go back to`.

## The built-in themes

Vortex has a family of three dark themes, built into the binary, so they load without a runtime
directory:

| Theme | What it is | How it is built |
| --- | --- | --- |
| `vortex` | The default: greys with Vortex's reds and purples ([The vortex theme](#the-vortex-theme)) | `theme.toml` |
| `vortex_phosphor` | Phosphor green on black, with its effects; its syntax refined with Alabaster's restraint ([The phosphor theme](#the-phosphor-theme)) | `phosphor_theme.toml` |
| `vortex_mono` | Alabaster Mono's sober greys; its only hue is `vortex`'s red, no purple anywhere ([The mono theme](#the-mono-theme)) | `mono_theme.toml`, inherits `vortex` |

`:theme` lists them (with upstream's default theme, `helix`, and the 16-color `base16_default`).
Two older names still load their themes but aren't listed: `default` loads `vortex`, and `matrix`
(the phosphor theme's name before) loads `vortex_phosphor`, with its effects, in a config's
`theme`, a language's `theme`, `:theme` and a theme's `inherits`.

A theme that isn't loaded costs only its embedded bytes: each is parsed the first time it is
loaded or inherited.

## The vortex theme

The editor's default theme is the owner's own, `vortex`: near-black greys, reds for keywords,
strings and errors, purples for types, numbers and the modes, and colors for every screen of this
fork (the file tree, the terminals, the hex view, the dashboard and its vortex, `:practice`).
It is built into the binary, like the 16-color `base16_default`, so it works without a runtime
directory. Upstream's default theme is built in beside it as `helix`:

```toml
theme = "helix"
```

`default`, the name the built-in theme had before, still loads `vortex` (in `theme = "default"`
and in a theme's `inherits = "default"`), so older configs keep working; it is no longer listed by
`:theme`. A terminal without true color still starts with `base16_default`.

Markdown has a style for each part. Headings go by level in purples and reds, and levels 1 to 3 sit
on a dark band of their hue (purple, red, grey-purple). Strikethrough is crossed out and dimmer.
Inline code and code blocks have their own backgrounds. The Markdown render mode adds three scopes:
`ui.markdown.border` (table borders, quote bars, rules), `ui.markdown.dim` (images and raw HTML,
which a terminal can't show) and `ui.markdown.reading` (the reading line). The contrast test checks
all of them.

## Practice

A built-in trainer, Rustlings crossed with VimGolf: each exercise teaches a feature with a short
lesson, then counts your keystrokes, so you can come back later and solve it with fewer. There is
nothing else: no timers, no leaderboards, no extra modes.

### Usage

| Command | Action |
| --- | --- |
| `:practice` | Continue with the first exercise that is not solved yet |
| `:practice <chapter>` | The first unsolved exercise of a chapter (`Tab` completes them) |
| `:practice list` | Pick any exercise; shows its status, par and your best |
| `:practice daily` | The day's set of five exercises (the same picker) |
| `:practice hint` | Reveal the next hint (three per exercise, from vague to the keys) |
| `:practice reset` | Start the exercise again |
| `:practice next`, `:practice prev` | The next or previous exercise |
| `:practice lesson` | Hide or show the lesson panel |

`:practice daily` opens the picker with five exercises for today: the next five unsolved ones while
the curriculum isn't finished, then a daily kata drawn from the date (one exercise per chapter,
harder kinds more likely; everyone with the same exercises gets the same set on the same day). It
is computed from your progress and the local date, nothing is saved. Code: `practice/daily.rs`.

**Katas.** The exercises are katas: hard to work out the first few times, then repeated, faster
each time, until the keys are muscle memory. Typing text in insert mode builds no memory of keys,
so an exercise types as little as it can: the text its goal needs is already in the start (another
line, a nearby block, a comment, the other half of a pair), and the kata is getting it there with
yanks, pastes, many cursors, text objects, case changes, surround and repeats. Typing stays where it
is the point: the first chapter teaches inserting, `.` repeats what was typed, `<C-r>` and `<A-c>`
type around a register. Each exercise is also checked for a faster path that skips its feature
(like `%s` and one edit over lines that are all alike); the replay tests keep the ones that were
closed closed (`shortcuts_past_the_feature_do_not_beat_par`). The multi-cursor chapter teaches that a
register holds one value per selection ("Each cursor its own", "Fill the fields"): yank with three
cursors and paste with three, each gets its own; with fewer values than cursors, the cursors past
the last value get the last one; extra values are left out.

Typing metric: exercises should teach editing keys, not typing text. The attempt also counts the
characters typed in insert mode (`Attempt::typed`: characters, `Enter` and `Tab`; not deleting, a
key that is the argument of a command, or a paste) and the characters typed into prompts other than
the command line (`prompt_typed`: the regex of `/` and `s`, the command of `|`). The panel shows
` · typed N` after the keys while `typed` is above 0. Each chapter of `index.toml` has a `typing`
limit, the most characters the `teach` solution of its exercises may type in insert mode; an
exercise that needs more says why in its own `typing` field (one line, at most 80 characters). The
replay test checks both ways and prints the `typed` and `prompt` columns. The limits: 16 in the
first chapter (it teaches inserting), 12 in undo and repeat (`.` repeats an insert typed once), 8 in
macros (a recorded insert is typed once), 6 in motions, yank and paste, search, many selections,
text objects and the syntax tree, and 0 in lines and characters, surround and shell. Prompt input
has no limit: a regex is a skill, not boilerplate.

The exercise opens in a scratch buffer in the current view. A panel shows the exercise's number
and chapter in its border (`3. 2/10 · Words, lines and counts`), its title, then labelled
sections: the lesson, the goal set apart as a block, the hints you revealed, and the count of keys
against the par. On a terminal 100 columns wide or more it is a column at the top right; on
narrower ones it is a band at the bottom, below the lines of the buffer. It gives way to the
which-key popup.

Its styles come from theme scopes that fall back to existing ones (in order), so every theme
works: `ui.practice` (the panel: `ui.popup.info`, `ui.popup`), `ui.practice.lesson`
(`ui.text.info`, `ui.text`), `ui.practice.goal` (`markup.raw.block`, `markup.raw`, `ui.text`),
`ui.practice.hint` (`hint`, `ui.text.info`), `ui.practice.label` (`markup.heading`,
`ui.text.focus`), `ui.practice.key` (keys in backticks: `markup.raw.inline`, `markup.raw`),
`ui.practice.status` (`ui.text.info`), `ui.practice.solved` (`diff.plus`, `info`) and
`ui.practice.dim` (`ui.text.inactive`, `comment`).

The buffer is checked after every key: once its text is the goal and you are in normal mode, the
exercise is solved and the count stops. The statusline and the panel show the keys you used, the
par and your best, then the `teach` solution, how many keys the same edit takes without the
feature, and, once your best is at or under par, the shortest known (`gold`) solution if there is
one. Solve it again (`:practice reset`) to beat your best.

### Counting

- Every key event counts: `Esc`, counts, mode switches, undo, the keys typed into prompts
  (`s`, `|`, `/`, ...) and other commands (`:sort`). A paste counts one per character.
- `:practice` commands don't count, from the command line or from a key binding, and neither do
  the keys of the `:practice list` picker. Keys replayed by a macro don't count, the `q` does.
- The par is the number of keys of the exercise's `teach` solution.

### Chapters

89 exercises in 12 chapters, from the first keystroke to shell commands, described in
[runtime/practice/CURRICULUM.md](runtime/practice/CURRICULUM.md):

| # | Chapter | Exercises |
| --- | --- | --- |
| 1 | Modes and moving | 6 |
| 2 | Lines and characters | 10 |
| 3 | Words, lines and counts | 10 |
| 4 | Yank, paste and move | 9 |
| 5 | Undo, redo and repeat | 6 |
| 6 | Search and jump | 10 |
| 7 | Many selections | 14 |
| 8 | Text objects | 6 |
| 9 | The syntax tree | 5 |
| 10 | Surround | 4 |
| 11 | Macros | 5 |
| 12 | Shell and commands | 4 |

Each chapter introduces some keys, and an exercise only uses the keys of its chapter and of the
chapters before it. A chapter goes from learning the keys alone, to applying them to realistic
code, config and prose, to combining them with earlier chapters, and ends with a challenge. Every
exercise is made so that the taught feature wins: without it, the same edit takes at least twice
as many keys.

### Progress

Your best count per exercise is kept in `practice.toml` in Vortex's data directory
(`~/.local/share/vortex/practice.toml` on Linux, `~/Library/Application Support/vortex/` on macOS),
never in the repository. An exercise is unsolved (`·`), solved (`✓`) or at or under par (`★`). The
file is read when needed and written on every solve, so two Vortex instances don't overwrite each
other's results; if it can't be read, nothing is written to it and the statusline says why.

### Exercises

The exercises are TOML files in `runtime/practice/<chapter>/`, in the order of
`runtime/practice/index.toml`. [CLAUDE.md](CLAUDE.md) describes the format and the rules. The
replay test (`cargo integration-test -- practice`) checks every file and replays every solution
(`teach`, `gold`, and the brute-force `naive`) through the editor, so an exercise that a keymap
change breaks fails the tests. It also checks that the brute force takes at least twice the par,
and that every solution only uses keys that its chapter or an earlier one teaches.

### Limitations

- The fork's git features (diff view, commit log, staged files, file tree, inline blame) have no
  exercise: they don't change text, and exercises are checked by the text of the buffer. The
  [tutor](#tutor) explains them.
- Registers, the last search and macros you recorded before stay available in an exercise, which
  can make a solution shorter than it would be from a fresh start (the replay test uses one).
- The selection is not part of the goal, only the text is.
- Some keys are explained in the [tutor](#tutor) instead, because in a short text they save no keys
  over what the exercises teach, so no exercise can make them win: `G`, `<C-s>`, `<C-i>`, `g.`,
  `X`, `<A-x>`, `<A-;>`, `<A-minus>`, `<A-i>`, `<A-I>`, `<A-e>`, `<A-b>`, `]<space>`, and in
  insert mode `<C-u>`, `<C-k>` and `<A-d>`. So is the system clipboard (`<space>y`, `<space>p`): an
  exercise never overwrites yours.
- On a short terminal the panel cuts the lesson first (the last line shown ends with `…`), then the
  title, the hints and the goal; the count is always shown. `:practice lesson` hides it.
- Renaming an exercise file loses its progress, which is keyed by `<chapter>/<file name>`.

## Tutor

`:tutor` is rewritten to go with [`:practice`](#practice): it keeps upstream's header and says to
use `:practice` for editing, then covers only what doesn't fit an exercise checked by the text of
a buffer: opening, saving and quitting, buffers, pickers, the file tree, history and bookmarks, going
places (`gw`, `[`/`]`), the view, splits, the system clipboard, language servers, git (with this
fork's diff view, commit log and blame), the shell commands other than `|`, `:earlier`, settings,
the debugger, this fork's terminals and hex view (and the screens they share windows with), and a last section with the editing keys that have no exercise. Upstream's lessons
on editing are exercises now (the case keys, `<A-C>`, `n` in select mode, rotating and removing
selections were added for them).

Between them, `:practice` and `:tutor` teach every command of the default keymap. A unit test
(`every_command_of_the_default_keymap_is_taught`, in `vortex-term/src/practice/coverage.rs`) checks
it: each command of normal and insert mode must have a key in the `keys` of a chapter, or in one of
the tutor's key lists (a line that starts with two spaces and then the key, as the tutor writes it:
`space f`, `C-w v`, `A-;`). A command counts as taught when any of its keys is. A new binding
fails the test until it gets an exercise or a line in the tutor.

When a key gets an exercise, it leaves the last section of `runtime/tutor`.
