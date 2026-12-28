# Modules

Where each feature and concern lives. Paths are from the root of the repository; a path that ends in
`/` is a folder. [Architecture](architecture.md) says how the pieces fit together and how to add
one. A feature has a module of its own, and most also touch a few core files, which are listed with
it.

## The core

| Feature or concern | Where it lives |
| --- | --- |
| The event loop and the application | `vortex-term/src/application.rs`, `vortex-term/src/application/`, `vortex-term/src/main.rs`, `vortex-term/src/args.rs`, `vortex-term/src/job.rs`, `vortex-term/src/compositor.rs` |
| What features do at each moment | `vortex-term/src/features.rs`, `vortex-term/src/events.rs`; `vortex-view/src/events.rs`; `vortex-event/` |
| Background tasks and hooks | `vortex-term/src/handlers.rs`, `vortex-term/src/handlers/`, `vortex-term/src/live.rs`; `vortex-term/tests/test/slow_disk.rs` |
| Commands and their effects | `vortex-term/src/commands.rs`, `vortex-term/src/commands/`, `vortex-term/src/commands/effect.rs`, `vortex-term/src/commands/typed.rs`, `vortex-term/src/commands/typed/` |
| Keymap | `vortex-term/src/keymap.rs`, `vortex-term/src/keymap/default.rs`, `vortex-term/src/keymap/macros.rs`, `vortex-term/src/config.rs` |
| Modes | `vortex-term/src/modes.rs`; `vortex-term/tests/test/modes.rs` |
| Screens | `vortex-view/src/screen.rs`, `vortex-view/src/tree.rs`; `vortex-term/src/screens.rs`; the screens of each kind: `vortex-term/src/terminal/screen.rs`, `vortex-term/src/ui/diff_view/screen.rs`, `vortex-term/src/markdown_view/screen.rs`, `vortex-term/src/debug/screen.rs`, `vortex-term/src/codex/kind.rs`, `vortex-term/src/codex/folio/screen.rs`, `vortex-term/src/commands/hex.rs`; `vortex-term/tests/test/counter_screen.rs`, `vortex-term/tests/test/screen_windows.rs`, `vortex-term/tests/test/screens_guard.rs` |
| The editor, documents and views | `vortex-view/src/editor.rs`, `vortex-view/src/editor/`, `vortex-view/src/document.rs`, `vortex-view/src/document/`, `vortex-view/src/view.rs`, `vortex-view/src/extensions.rs` |
| Settings | `vortex-view/src/editor/config.rs`, `vortex-view/src/editor/config/`; reading them: `vortex-term/src/config.rs`, `vortex-loader/src/config.rs` |
| Text, selections, transactions and undo | `vortex-core/src/selection.rs`, `vortex-core/src/transaction.rs`, `vortex-core/src/history.rs`, `vortex-core/src/movement.rs`, `vortex-core/src/textobject.rs`, `vortex-core/src/surround.rs`, `vortex-core/src/search.rs` |
| Syntax trees and their update | `vortex-tree-house/`; `vortex-core/src/syntax.rs`, `vortex-core/src/syntax/`; `vortex-term/src/handlers/parse.rs`; `vortex-core/tests/syntax_update.rs`; `vortex-term/tests/test/large_files.rs` |
| Languages, grammars and runtime files | `languages.toml`, `vortex-loader/`, `runtime/queries/` |
| Language servers | `vortex-lsp/`, `vortex-lsp-types/`; `vortex-term/src/commands/lsp.rs`, `vortex-term/src/commands/lsp/`, `vortex-term/src/handlers/completion.rs`, `vortex-term/src/handlers/diagnostics.rs`, `vortex-term/src/handlers/signature_help.rs` |
| Terminal interface: drawing and widgets | `vortex-tui/`; `vortex-term/src/ui/editor.rs`, `vortex-term/src/ui/editor/`, `vortex-term/src/ui/document.rs`, `vortex-term/src/ui/statusline.rs`, `vortex-term/src/ui/text_decorations/` |
| Pickers, prompts, popups and menus | `vortex-term/src/ui/picker.rs`, `vortex-term/src/ui/picker/`, `vortex-term/src/ui/prompt.rs`, `vortex-term/src/ui/popup.rs`, `vortex-term/src/ui/menu.rs`, `vortex-term/src/ui/select.rs`, `vortex-term/src/ui/path_completion.rs`, `vortex-term/src/ui/mod.rs` |
| Workspace trust | `vortex-loader/src/workspace_trust.rs`; `vortex-term/src/handlers/workspace_trust.rs` |
| Health check and logging | `vortex-term/src/health.rs`, `vortex-term/src/logging.rs` |
| Shape of the core, checked | `vortex-term/tests/core_guard.rs`, `vortex-term/tests/still.rs`, `vortex-term/tests/startup.rs` |

## The interface

| Feature or concern | Where it lives |
| --- | --- |
| Message area rule | `vortex-term/tests/status_line_guard.rs` |
| The mode bar | `vortex-term/src/ui/modebar.rs`, `vortex-term/src/modes.rs`, `vortex-term/src/keymap.rs`, `vortex-term/src/keymap/default.rs`, `vortex-term/src/config.rs`, `vortex-term/src/debug/bar.rs` |
| Menus and key help | `vortex-term/src/keymap/macros.rs`, `vortex-term/src/keymap.rs`, `vortex-term/src/ui/keyhelp.rs`, `vortex-term/src/ui/picker/options.rs`; `vortex-view/src/info.rs`; `vortex-term/tests/test/menus.rs` |
| Command palette and recent commands | `vortex-term/src/commands/palette.rs`, `vortex-term/src/ui/picker/options.rs`; `vortex-term/tests/test/palette.rs` |
| Dashboard | `vortex-term/src/dashboard.rs`, `vortex-term/src/dashboard/`; `vortex-vcs/src/git/summary.rs`; `vortex-term/tests/test/dashboard.rs` |
| Animations over SSH and on the console | `vortex-view/src/animations.rs` |
| The clock and the frames of animations | `vortex-term/src/animate.rs`; `vortex-event/src/redraw.rs` |
| Smooth scrolling | `vortex-term/src/ui/glide.rs`, `vortex-term/src/ui/editor/glide.rs`, `vortex-term/src/commands/scroll.rs`; `vortex-view/src/editor/config/animations.rs`; `vortex-term/tests/test/smooth_scrolling.rs` |

## Editing

| Feature or concern | Where it lives |
| --- | --- |
| `x` on an empty line | `vortex-term/src/handlers/line_select.rs`; `vortex-term/tests/test/x_empty_line.rs` |
| A line break is a space | `vortex-term/src/commands/mode.rs`, `vortex-term/src/commands/yank_paste.rs`, `vortex-term/src/commands/change.rs`, `vortex-term/src/commands/textobjects.rs`; `vortex-view/src/document.rs`, `vortex-view/src/document/edit.rs`, `vortex-view/src/editor/windows.rs`; `vortex-term/tests/test/paste_line_end.rs`, `vortex-term/tests/test/line_break_guard.rs` |
| Whitespace fixes on save | `vortex-term/src/whitespace_fixes.rs`, `vortex-term/src/features.rs`, `vortex-term/src/commands/typed/write.rs`; `vortex-vcs/src/diff.rs`; `vortex-view/src/editor/config/whitespace.rs`; `vortex-term/tests/test/whitespace_fixes.rs` |
| Visible whitespace | `vortex-core/src/graphemes.rs`, `vortex-core/src/doc_formatter.rs`; `vortex-view/src/document/format.rs`, `vortex-view/src/editor/config/whitespace.rs`; `vortex-term/src/ui/document.rs`; `vortex-term/tests/test/whitespace_render.rs` |
| Moving lines, and selections sideways | `vortex-term/src/commands/move_lines.rs`, `vortex-term/src/commands/move_selection.rs`; `vortex-term/tests/test/move_lines.rs` |
| Jumping to a word (`gw`) | `vortex-term/src/commands/labels.rs`; `vortex-term/tests/test/goto_word.rs` |
| Yanking `file:lines` | `vortex-term/src/yank_place.rs`, `vortex-term/src/commands/yank_paste.rs`, `vortex-term/src/commands/changes.rs`, `vortex-term/src/commands/git_log.rs`, `vortex-term/src/commands/line_history.rs`, `vortex-term/src/history.rs`, `vortex-term/src/ui/explorer.rs`; `vortex-term/tests/test/yank_place.rs` |
| Soft wrap for Markdown | `languages.toml`; `vortex-term/tests/test/soft_wrap.rs` |
| Selective soft wrap | `vortex-core/src/selective_wrap.rs`, `vortex-core/src/doc_formatter.rs`, `vortex-core/src/position.rs`; `vortex-view/src/document/wrapping.rs`, `vortex-view/src/document/format.rs`, `vortex-view/src/view.rs`, `vortex-view/src/annotations/diagnostics.rs`; `vortex-term/src/ui/text_decorations/rulers.rs`, `vortex-term/src/ui/document/drawing_cost.rs`, `vortex-term/src/commands/scroll.rs`; `vortex-term/tests/test/selective_wrap.rs` |
| Saved macros, literal register and playback | `vortex-view/src/key_macro.rs`; `vortex-term/src/macros/`, `vortex-term/src/commands/typed/macros.rs`, `vortex-term/src/builtin_actions.rs`; `vortex-core/src/history.rs`; `vortex-term/tests/test/macros.rs` |
| History and bookmarks | `vortex-view/src/history.rs`, `vortex-view/src/bookmarks.rs`, `vortex-view/src/document/edit.rs`, `vortex-view/src/gutter.rs`; `vortex-term/src/history.rs`; `vortex-term/tests/test/history.rs` |
| Conflict diagnostics | `vortex-vcs/src/conflict.rs`, `vortex-vcs/src/git.rs`; `vortex-core/src/diagnostic.rs`; `vortex-view/src/document/diagnostics.rs`; `vortex-term/src/handlers/conflicts.rs`; `vortex-term/tests/test/conflicts.rs` |

## Files

| Feature or concern | Where it lives |
| --- | --- |
| Opening, saving and closing | `vortex-view/src/editor/files.rs`, `vortex-view/src/editor/saving.rs`, `vortex-view/src/document/io.rs`, `vortex-view/src/document/encoding.rs`; `vortex-term/src/opening.rs`, `vortex-term/src/commands/typed/write.rs`, `vortex-term/src/commands/typed/buffers.rs` |
| Files changed on disk | `vortex-term/src/handlers/disk.rs`, `vortex-term/src/handlers/diff_base.rs`; `vortex-view/src/document/disk.rs`, `vortex-view/src/document/io.rs`, `vortex-view/src/watcher.rs`; `vortex-term/tests/test/stale_buffers.rs` |
| File tree | `vortex-term/src/ui/explorer.rs`, `vortex-term/src/ui/explorer/`; `vortex-term/benches/explorer.rs`; `vortex-term/tests/test/explorer.rs` |
| Hex view | `vortex-view/src/editor/config/hex.rs`, `vortex-view/src/hex/view.rs`, `vortex-view/src/hex/mod.rs`, `vortex-view/src/hex/memory.rs`, `vortex-view/src/hex/search.rs`; `vortex-term/src/ui/hex_view.rs`, `vortex-term/src/commands/hex.rs`, `vortex-term/src/commands/hex/bound.rs`, `vortex-term/src/commands/hex/search.rs`, `vortex-term/src/keymap/default.rs`, `vortex-term/src/commands/typed/buffers.rs`, `vortex-term/src/commands/typed/goto.rs`, `vortex-term/src/ui/picker/preview.rs`; `vortex-term/tests/test/hex_view.rs`, `vortex-term/tests/test/hex_keys.rs`, `vortex-term/tests/test/hex_search.rs` |

## Git

| Feature or concern | Where it lives |
| --- | --- |
| Git access | `vortex-vcs/`: `vortex-vcs/src/git.rs`, `vortex-vcs/src/git/`, `vortex-vcs/src/lib.rs`, `vortex-vcs/src/diff.rs`, `vortex-vcs/src/status.rs` |
| Diff view | `vortex-term/src/ui/diff_view.rs`, `vortex-term/src/ui/diff_view/`, `vortex-term/src/commands/diff_view.rs`; `vortex-view/src/editor/config/vcs.rs`; `vortex-term/tests/test/diff_layout.rs` |
| Search in the diff | `vortex-term/src/ui/diff_view/search.rs`; `vortex-term/tests/test/diff_search.rs` |
| Hunk actions, `n`/`N` across files | `vortex-term/src/commands/hunks.rs`; `vortex-vcs/src/staging.rs`, `vortex-vcs/src/git/stage.rs`; `vortex-term/tests/test/hunks.rs` |
| Staging lines | `vortex-term/src/ui/diff_view/select.rs`, `vortex-term/src/commands/hunks.rs`, `vortex-term/src/commands/hunks/versions.rs` (a file's versions as texts, in their encoding); `vortex-vcs/src/staging/change.rs`; `vortex-term/tests/test/stage_lines.rs`, `vortex-vcs/tests/random_git/lines.rs` |
| Staged files and commit diffs | `vortex-vcs/src/git.rs`, `vortex-vcs/src/status.rs`, `vortex-vcs/src/lib.rs` |
| Commit log | `vortex-term/src/commands/git_log.rs`; `vortex-vcs/src/commit.rs`, `vortex-vcs/src/git/log.rs`, `vortex-vcs/src/git.rs`; `vortex-term/tests/test/git_log.rs` |
| The log of a branch, tag or commit | `vortex-term/src/commands/git_log/rev.rs`; `vortex-vcs/src/git/log.rs`; `vortex-term/tests/test/git_log_rev.rs` |
| A merge against its other parents | `vortex-term/src/commands/git_log/parents.rs`; `vortex-vcs/src/git.rs`; `vortex-term/tests/test/merge_parents.rs` |
| A commit's message | `vortex-term/src/ui/commit_message.rs`; `vortex-vcs/src/git/details.rs`; `vortex-term/tests/test/commit_message.rs` |
| Line history and file history | `vortex-vcs/src/line_history.rs`, `vortex-vcs/src/git/line_history.rs`, `vortex-vcs/src/git/file_history.rs`, `vortex-vcs/src/git/line_history_test.rs`; `vortex-term/src/commands/line_history.rs`, `vortex-term/src/commands/git_log.rs`, `vortex-term/src/commands/typed/views.rs`, `vortex-term/src/ui/diff_view/scroll.rs`; `vortex-term/tests/test/line_history.rs`, `vortex-term/tests/test/file_history.rs`, `vortex-term/tests/test/repo_gen.rs` |
| Past versions of a file | `vortex-term/src/past.rs`, `vortex-term/src/features.rs`, `vortex-term/src/commands/mode.rs`, `vortex-term/src/commands/typed/buffers.rs`; `vortex-view/src/document/past.rs`, `vortex-view/src/document/edit.rs`, `vortex-view/src/gutter.rs`; `vortex-vcs/src/git.rs`; `vortex-term/tests/test/past_versions.rs`, `vortex-term/tests/test/past_closing.rs`, `vortex-term/tests/test/past_insert.rs`; `vortex-term/tests/insert_mode_guard.rs` |
| Uncommitted changes and live lists | `vortex-term/src/commands/uncommitted.rs`, `vortex-term/src/commands/changes.rs`, `vortex-term/src/ui/picker/options.rs`, `vortex-term/src/live.rs`; `vortex-view/src/watcher.rs`, `vortex-view/src/editor/config/vcs.rs`; `vortex-term/tests/test/uncommitted.rs`, `vortex-term/tests/test/change_lists.rs`, `vortex-term/tests/test/change_lists_live.rs` |
| Inline blame | `vortex-vcs/src/git/blame.rs`, `vortex-vcs/src/git/blame/ignore_revs.rs`, `vortex-vcs/src/blame_stub.rs`; `vortex-vcs/benches/blame.rs`; `vortex-stdx/src/time.rs`; `vortex-view/src/blame.rs`; `vortex-term/src/handlers/blame.rs`, `vortex-term/src/commands/blame.rs`, `vortex-term/src/ui/text_decorations/blame.rs`; `vortex-term/tests/test/inline_blame.rs`, `vortex-term/tests/test/blame_commit.rs` |
| Worktrees | `vortex-term/src/commands/worktrees.rs`, `vortex-term/src/dashboard/`; `vortex-vcs/src/git/summary.rs`; `vortex-term/tests/test/worktrees.rs` |
| Watch mode | `vortex-view/src/watch.rs`, `vortex-view/src/gutter.rs`, `vortex-view/src/document/diffs.rs`, `vortex-view/src/editor/config/statusline.rs`; `vortex-term/src/watch.rs`, `vortex-term/src/commands/watch.rs`, `vortex-term/src/live.rs`, `vortex-term/src/handlers/diff_base.rs`, `vortex-term/src/commands/search.rs`; `vortex-term/tests/test/watch.rs` |

## Markdown

| Feature or concern | Where it lives |
| --- | --- |
| Render mode | `vortex-term/src/markdown_view.rs`, `vortex-term/src/markdown_view/`, `vortex-term/src/commands/views.rs`, `vortex-term/src/commands/typed/views.rs`; `vortex-view/src/editor/config/startup.rs`; `vortex-term/tests/test/markdown_view.rs` |
| Mermaid and other diagrams | `vortex-term/src/diagram.rs` (styles, the drawings kept, diagram commands), `vortex-term/src/markdown_view/parse.rs`; `markdown_diagrams` in `vortex-view/src/editor/config.rs` |
| The Mermaid renderer | `vortex-mermaid/src/`: `source.rs`, `text.rs`, `canvas.rs`, `graph.rs`, `graph/` (layout: `layered`, `compound`, `channel`, `shape`), `kinds/` (a parser per kind; a new kind goes here); `vortex-mermaid/tests/`, `vortex-mermaid/examples/draw.rs` |
| Links, backlinks and broken links | `vortex-term/src/markdown_links.rs`, `vortex-term/src/markdown_links/`, `vortex-term/src/commands/lsp/locations.rs`, `vortex-term/src/commands/lsp/diagnostics.rs`; `vortex-core/src/diagnostic.rs`, `vortex-core/src/completion.rs`; `vortex-term/tests/test/markdown_links.rs` |
| Writing helpers | `vortex-term/src/markdown_writing.rs`, `vortex-term/src/markdown_writing/`, `vortex-term/src/builtin_actions.rs`, `vortex-term/src/commands/insert.rs`, `vortex-term/src/commands/lines.rs`, `vortex-term/src/commands/typed/text.rs`; `vortex-term/tests/test/markdown_writing.rs` |

## Terminals and debugger

| Feature or concern | Where it lives |
| --- | --- |
| Terminals | `vortex-terminal/`; `vortex-view/src/terminal.rs`, `vortex-view/src/screen.rs`, `vortex-view/src/tree.rs`; `vortex-term/src/terminal/`, `vortex-term/src/commands/terminal.rs`, `vortex-term/src/commands/typed/terminal.rs`; `vortex-term/tests/test/terminal.rs`, `vortex-term/tests/test/terminal_line.rs`, `vortex-term/tests/test/terminal_popup.rs` |
| Debugger | `vortex-term/src/debug/`, `vortex-term/src/commands/dap.rs`, `vortex-term/src/commands/debug.rs`, `vortex-term/src/ui/text_decorations/step_times.rs`; `vortex-view/src/debug/`, `vortex-view/src/gutter.rs`, `vortex-view/src/editor/breakpoints.rs`, `vortex-view/src/handlers/dap.rs`; `vortex-dap/`, `vortex-dap-types/`; `vortex-term/tests/test/debug/` |
| Debugger: thread cursors | `vortex-term/src/debug/cursors.rs`; `vortex-term/tests/test/debug/cursors.rs` |
| Debugger: the thread picker | `vortex-term/src/debug/thread_picker.rs`; `vortex-term/tests/test/debug/thread_picker.rs` |
| Debugger: the order of the stops | `vortex-view/src/debug/stops.rs`; `vortex-term/tests/test/debug/stops.rs` |
| Debugger: following a variable, and going to it from the code | `vortex-term/src/debug/follow.rs`, `vortex-term/src/debug/declarations.rs`, `vortex-term/src/debug/names.rs`, `vortex-term/src/debug/reveal.rs`; `vortex-term/tests/test/debug/variables.rs` |
| Debugger: overwriting | `vortex-term/src/debug/overwrite.rs`; `vortex-view/src/debug/by_hand.rs`; `vortex-term/tests/test/debug/variables.rs` |
| Debugger: time per line | `vortex-view/src/debug/timing.rs`; `vortex-term/src/debug/cpu.rs`, `vortex-term/src/debug/counters.rs`, `vortex-term/src/debug/lines.rs`, `vortex-term/src/ui/text_decorations/step_times.rs` |
| Debugger: the events of one stop | `vortex-dap/src/burst.rs` |

## Codex

| Feature or concern | Where it lives |
| --- | --- |
| Codex: the pictures and layouts | `vortex-codex-layout/`, with its `tests/` and `examples/` |
| Codex: what is a test | `@test` in `runtime/queries/`; `vortex-codex/tests/what_is_a_test.rs`, `vortex-term/tests/test/codex_aside.rs` |
| Codex: the model of a repository | `vortex-codex/`: scanning, syntax, language server requests; `vortex-codex/tests/measure.rs`; `vortex-vcs/src/git/history.rs`; `vortex-lsp/` |
| Codex: entry points | `@entry` in `runtime/queries/`; `vortex-codex/tests/entry_points.rs` |
| Codex: the screens | `vortex-term/src/codex/`, `vortex-term/src/commands/views.rs`, `vortex-term/src/commands/typed/views.rs`; `vortex-view/src/editor/config/startup.rs`, `vortex-view/src/theme.rs`; `vortex-term/tests/test/codex.rs`, `vortex-term/tests/test/codex_index.rs`, `vortex-term/tests/test/codex_folio.rs`, `vortex-term/tests/test/codex_list.rs`, `vortex-term/tests/test/codex_beside.rs`, `vortex-term/tests/test/codex_bibliography.rs`, `vortex-term/tests/test/codex_facts.rs`, `vortex-term/tests/test/codex_servers.rs`, `vortex-term/tests/test/codex_streaming.rs`, `vortex-term/tests/test/codex_submodules.rs`, `vortex-term/tests/test/codex_animations.rs`, `vortex-term/tests/test/codex_animation_settings.rs` |
| Codex: how it opens the first time | `vortex-term/src/codex/opening.rs`, `vortex-term/src/codex/opening/`: `book.rs` (the clock and which pages turn), `draw.rs` (the book), `paper.rs` (colours and turning leaves), `plain.rs` (the plain screen); `vortex-term/tests/test/codex_opening.rs` |
| Codex: keys typed before the Index | `vortex-term/src/codex/waiting.rs` |
| Codex: how far the first reading is | `vortex-term/src/codex/session/reading.rs` |
| Codex: what changes often | `vortex-codex/src/recent.rs`, `vortex-term/src/codex/session/history.rs`; `vortex-term/tests/test/codex_history.rs` |
| Codex: weights, and what stands aside | `vortex-codex-layout/src/standing.rs` (what each item weighs), `vortex-codex/src/rules.rs` (patterns of paths), `vortex-term/src/codex/session/aside.rs` (the settings' patterns) |
| Codex: the Archive, the screen | `vortex-term/src/archive.rs`, `vortex-term/src/archive/`: `kind.rs` (the screen's type and what windows ask), `screen.rs` (state, following the session, drawing), `keys.rs` (keys), `map.rs` (the map at a commit), `graph.rs` (the pane of the commit graph), `play.rs` (the pace of the play), `session.rs` (what is kept for the session), `load.rs` (the reading in the background); `vortex-term/tests/test/archive.rs` |
| Codex: the Atlas | `vortex-codex-layout/src/map.rs` and `map/` (places, cards, zoom, drawing, also of the Archive's map); `vortex-term/src/codex/session/atlas.rs` (what is made when it opens, and kept), `vortex-term/src/codex/screen/atlas.rs` (its keys, its colours, the way there and back), `vortex-term/src/codex/animate.rs` (the camera that glides, also the Archive's); `vortex-codex-layout/tests/atlas.rs`, `vortex-term/tests/test/codex_atlas.rs`, `vortex-term/tests/test/codex_animations.rs` |
| Codex: the branches of functions | `@branches` and `@branch` in `runtime/queries/`; `vortex-codex/tests/branches.rs` |
| Codex: the Archive, the history | `vortex-codex/src/archive.rs` (commits, paths, changes, the files at a commit); `vortex-codex-layout/src/commits.rs` (order and lanes of the graph), `vortex-codex-layout/src/map/layout/late.rs` (places for late nodes); reading: `vortex-vcs/src/archive.rs`, `vortex-vcs/src/git/archive.rs` |
| Codex: what is generated | `vortex-vcs/src/git/attributes.rs`; `vortex-term/tests/test/codex_left_out.rs` |
| Codex: what a package offers from outside | `vortex-codex/src/available.rs`, `vortex-codex/src/available/said.rs`, `vortex-codex/src/available/written.rs`, `vortex-codex/src/model/offers.rs`; `vortex-term/src/codex/session/available.rs`, `vortex-term/src/codex/screen/available.rs`; `vortex-term/tests/test/codex_available.rs` |
| Codex: before a file is read or a server has loaded | `vortex-term/src/codex/folio/lookup.rs`, `vortex-term/src/codex/session/early.rs`; `vortex-lsp/src/settling.rs`; `vortex-term/tests/test/codex_cold.rs` |
| Codex: what is beside the list | `vortex-term/src/codex/beside.rs` and `beside/read.rs` (reading in the background), `beside/words_only.rs` (a page without its HTML and badges), `vortex-term/src/codex/screen/beside.rs` (what to read, the band, drawing), `vortex-codex/src/source.rs` (a file parsed, its comments and where definitions end), `vortex-codex/src/words.rs` (what a folder, a file or a definition says it is for) |
| Codex: the search | `vortex-codex/src/search.rs` (what is looked in, the scores, the order), `search/words.rs` (a name as words), `search/message.rs` (a printed message and the text that writes it), `vortex-codex/examples/search.rs`; `vortex-term/src/codex/screen/search.rs` (the page); `vortex-term/tests/test/codex_search.rs` |
| Codex: calls by name | `vortex-codex/src/named.rs`, `vortex-term/src/codex/gather/named.rs` |
| Codex: the life of a type or a field | `vortex-codex/src/life.rs`, `life/`: `marks.rs` (the marks of a file), `place.rs` (what one place does), `of_type.rs`, `of_value.rs`, `known.rs` (what is known and still to be asked), `whose.rs` (members of types that are one of another), `written.rs` (names in the text); `@make`, `@assign` and the other captures of `lives.scm` in `runtime/queries/`; `vortex-term/src/codex/gather/life.rs`, `session/lives.rs`, `screen/index/life.rs`; `vortex-codex/tests/lives/`, `vortex-term/tests/test/codex_lives.rs` |
| Codex: what a function does | `vortex-codex/src/steps.rs`, `steps/`: `read.rs` (the steps of a file, from the marks of `steps.scm`), `quote.rs` (pieces of the source, cut to a width), `rows.rs` (the rows of a page, open and closed), `way.rs` (under what a place is reached); `runtime/queries/*/steps.scm`; `vortex-term/src/codex/gather/does.rs`, `session/does.rs`, `screen/index/does.rs`; `vortex-codex/tests/steps/`, `vortex-term/tests/test/codex_does.rs` |
| Codex: the files read for a page | `vortex-term/src/codex/gather/files.rs` |
| Codex: how the Index is painted | `vortex-term/src/codex/screen/index_paint.rs` |
| Codex: the marks of the Index | `vortex-term/src/codex/screen/marks.rs`; `vortex-term/src/ui/explorer/git_status.rs`; `vortex-term/tests/test/codex_tree.rs` |
| Folio documents | `vortex-term/src/folios.rs`, `vortex-term/src/folios/`, `vortex-term/src/commands/typed/folio.rs`, `vortex-term/src/codex/folio/document.rs`; `vortex-codex-layout/src/block.rs`; `vortex-vcs/src/git/trail.rs`, `vortex-vcs/src/line_history.rs`; `vortex-term/tests/test/folio_documents.rs`, `vortex-term/tests/test/codex_folios_index.rs` |
| Repinning Folio documents (`:folio-repin`) | `vortex-term/src/folios/repin.rs`; `vortex-term/tests/test/folio_repin.rs` |
| Running commands in Folio documents | `vortex-term/src/folios/runs.rs`, `vortex-term/src/folios/runs/`, `vortex-term/src/terminal/modes.rs`; `vortex-terminal/src/shell.rs`; `vortex-view/src/terminal.rs`, `vortex-view/src/document/decorations.rs`; `vortex-core/src/selective_wrap.rs`; `vortex-term/tests/test/folio_runs.rs` |

## Themes

| Feature or concern | Where it lives |
| --- | --- |
| Theme loading and built-in themes | `vortex-view/src/theme.rs`; `runtime/themes/`; the check in `xtask/src/main.rs` |
| The vortex theme and upstream's | `theme.toml`, `helix_theme.toml`, `base16_theme.toml` |
| The phosphor theme | `phosphor_theme.toml`; `vortex-view/src/theme.rs`, `vortex-view/src/contrast_tests.rs` |
| The mono theme | `mono_theme.toml`; `vortex-view/src/theme.rs`, `vortex-view/src/mono_tests.rs`, `vortex-view/src/contrast_tests.rs`; `vortex-term/src/ui/picker/render.rs`, `vortex-term/src/ui/explorer/row.rs`, `vortex-term/src/dashboard/render.rs`, `vortex-term/src/commands/changes.rs` |
| Theme effects | `vortex-view/src/effects.rs`; `vortex-term/src/ui/glitch.rs`, `vortex-term/src/ui/text_decorations/diagnostics.rs`, `vortex-term/src/dashboard/charset.rs`, `vortex-term/src/terminal/phosphor.rs`, `vortex-term/src/ui/editor.rs` |
| A theme for each language | `vortex-view/src/language_theme.rs`; `vortex-core/src/syntax/config.rs`; `vortex-term/src/commands/typed/config.rs`; `vortex-term/tests/test/language_theme.rs` |

## Practice, tutor and documentation

| Feature or concern | Where it lives |
| --- | --- |
| Practice | `vortex-term/src/practice.rs`, `vortex-term/src/practice/`; `runtime/practice/`; `vortex-term/tests/test/practice.rs`, `vortex-term/tests/test/practice_daily.rs`, `vortex-term/tests/test/practice_panel.rs` |
| Tutor | `runtime/tutor` |
| Generated reference tables and their checks | `xtask/src/docs.rs`, `vortex-term/tests/docs_guard.rs`, `docs/` |
