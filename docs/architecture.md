# Architecture

How Vortex is built. The user's side of every feature is in [FORK.md](../FORK.md), whose code
layout table says which files each one lives in. `cargo doc --open` has the API.

> This file describes the core as it is **before** the core round (at #80), and the shape the round
> is going to. The last part of the round rewrites it to what was built.

## Crates

| Crate | What it is | Uses (of ours) |
| --- | --- | --- |
| `vortex-stdx` | Extensions to the standard library: paths, the environment, ropes, time | |
| `vortex-parsec` | Parser combinators, for snippets | |
| `vortex-event` | Events and their hooks, debounced background hooks, redraw requests | |
| `vortex-loader` | Finding the configuration and the runtime files, building grammars | stdx |
| `vortex-core` | Text, functional: ropes, selections, transactions, syntax, movement, the undo tree | stdx, loader, parsec |
| `vortex-lsp-types`, `vortex-lsp` | The language server protocol, its client | stdx, core, loader |
| `vortex-dap-types`, `vortex-dap` | The debug adapter protocol, its client | stdx, core |
| `vortex-vcs` | Git: diffs, blame, the log, the index, worktrees (a feature: `git`) | stdx, core, event |
| `vortex-terminal` | A shell behind a pseudo terminal: its grid, its scrollback, its input | |
| `vortex-codex-layout` | Codex's pictures: layouts, the cameras, drawing into a grid of its own | |
| `vortex-codex` | Codex's model of a repository, from the language servers and tree-sitter | codex-layout, core, lsp |
| `vortex-view` | The editor without a user interface: documents, views, the tree of windows, screens, themes, the configuration | stdx, core, event, loader, lsp, dap, vcs, terminal |
| `vortex-tui` | Cells, buffers, widgets, the terminal's backend | view, core |
| `vortex-term` | Everything else, and `vx` itself: the event loop, the keymap, the commands, the UI and every feature | all of them |

`vortex-term` has half of the workspace's lines. A change anywhere in it compiles all of it again.

## Text

The core is modelled on [CodeMirror 6](https://codemirror.net/6/docs/). Text is a
[ropey](https://github.com/cessen/ropey) `Rope`, cheap to clone. A `Selection` is one or more
`Range`s, each an immovable `anchor` and a moving `head`; a cursor is a range of one character.
Edits are `Transaction`s, applied to a rope and inverted for undo; selections, bookmarks and marks
are mapped through them. `Syntax` holds the tree-sitter trees (tree-house), updated from the edits
of each transaction.

`Document` (`vortex-view`) ties a rope, its selections by view, its syntax, its undo history and
its language servers together with a file. All edits go through `Document::apply`, which updates
the syntax, maps what is attached to the text and dispatches `DocumentDidChange`.

## Windows and screens

`Editor::tree` holds the windows. A window shows a **text document** (`View`) or a **screen**
(`ScreenView`): a terminal, the hex view, a diff, a Markdown page, the debug panel, Codex, a Folio.
A screen opens in a window of its own or covers the window it was opened from; closing a cover
shows what was under it, and the window's history (`ga`) can bring a closed one back.

`Editor::screens` holds the open screens, each with a `ScreenKind` and a state of its kind
(`Box<dyn Any>`), taken out while the terminal UI draws or drives it.

**Today** `ScreenKind` is an enum, and what a screen does is decided by matching it:
`vortex-term/src/screens.rs` for drawing, keys, the mouse, the cursor, the statusline, closing,
history and which commands run (52 matches), `vortex-view/src/screen.rs` for the name, covering,
placing and hiding (14), and a handful in `history.rs`, `markdown_view.rs`, `codex/folio.rs` and
`application.rs`. A new screen edits all of them.

**Going to:** a screen's type is a value that answers those questions itself, behind a trait in
`vortex-view` (what the windows, history and the buffer picker ask) and one in `vortex-term` (what
drawing and input ask), registered in one list. See "The plan".

## A key's path

1. The terminal's event arrives in `Application::event_loop_until_idle`, which hands it to
   `handle_terminal_events`.
2. A playing macro has it first: `Esc` stops the macro, anything else is dropped.
3. `practice::before_event`; for the mouse, `debug::handle_mouse` (the bar and the minimap).
4. `Compositor::handle_event`: a macro being recorded keeps the key, then the layers have it from
   the top (pickers, prompts, popups) down to `EditorView`.
5. In `EditorView`, for a key: a command that begins is told to the recording; watch mode's or
   debug mode's keys if the focused screen lets them go first (`screens::modes_first`); the focused
   screen's own keys (`screens::handle_event`); watch mode's or debug mode's keys; the pending
   `on_next_key`; the completion menu in insert mode; the keymap.
6. A command of the keymap: the focused page's own version of it (`markdown_view::through`), then
   `MappableCommand::execute`, which asks in this order: does the focused screen allow it
   (`screens::allows`)? is it `q` on a past version? is it the screen's (`screens::before_command`)?
   does watch mode hold it, then debug mode (`before_command` of each)? Then the command runs, and
   `PostCommand` and `OnModeSwitch` are dispatched.
7. After the key: `markdown_view::after_commands`, `screens::after_key`, `practice::after_event`,
   and a frame if anything consumed the event.

## A frame's path

`Application::render`, in this order: `past::sync` (what closed past versions set aside), a full
redraw if asked for, the terminal's size, the focused buffer's language's theme, the compositor's
layers from the bottom, the cursor, the terminal's flush.

`EditorView::render`: the background, the mode bar's room (`modebar::current`), the tree's size,
the buffer line, `debug::memory::sync_rewind`, the text windows (`render_view`), the screens'
windows (`screens::render`), the glitch over diagnostics, the background of a mode's screen
(`modes::paint_screen`), `debug::memory::load_wanted`, `markdown-view = "always"` following the
focus, the practice panel, the mode bar, the infobox, the status line and the pending keys, the
completion menu.

In a text window, the decorations over the text, in this order: rulers (selective wrap), the
cursor line, the debugger's line, watch mode's flash, the cursor's cache, inline diagnostics, the
debugger's step times, the results of a Folio document's runs, inline blame.

A frame is drawn after an event that asks for one and when something calls
`vortex_event::request_redraw` (at most every 33 ms).

## Events and hooks

`vortex-event` has typed events (`events!`), synchronous hooks on them (`register_hook!`), run in
the order they were registered (`vortex-term/src/handlers.rs`, `setup`), and `AsyncHook` for
debounced background work. The events are about documents (opened, changed, closed, focus lost),
selections, diagnostics, language servers, the configuration, a screen losing the focus, switching
modes, typing a character and running a command.

**Today** most features don't use them: `Application`, `EditorView` and `commands.rs` call them by
name at the steps listed above. A feature that joins adds its line in the middle of them.

**Going to:** the steps above become events, features register for them in one list whose order is
the order they run in, and the core stops naming features.

## Modes

Beside normal, select and insert, two modes stay on until they are left: watch mode and debug mode
(`vortex-term/src/modes.rs`). While one is on, its keys (`[keys.watch]`, `[keys.debug]`) come before
the keymap, its bar is drawn, and it holds the commands that would edit. **Today** each sorts the
commands by lists of their names (`watch::effect`, `debug::mode::effect`), as the screens and the
terminal's normal mode do. **Going to:** every command says what it does where it is declared.

## Who owns which state

- `Application`: the terminal, the compositor, the jobs, the configuration.
- `Compositor`: the layers, the last picker, what past versions set aside.
- `EditorView`: the keymaps, what is pending, the last insert, the completion menu.
- `Editor` (53 fields): documents, windows, screens, terminals, the debugger, watch mode, macros,
  registers, saving, history and bookmarks, themes, language servers, the status message.
- `Document` (60 fields): the text and everything attached to it.
- **Statics and thread-locals:** Codex's session, the Folio runs and the pins' trails, practice's
  session and progress, the walks of the line history, the marker of `x`, the drawings of diagrams
  and the names of notes. Two editors in one process share them. `ALWAYS_WRAPPED` in `vortex-view`
  is a function that `vortex-term` fills in at the start.

**Going to:** everything that belongs to a session is owned by the editor, a screen, a document or
the application, and ends with it. What is truly the process's (compiled regexes, `LAYOUT_CACHE`)
stays, with a line saying why.

## The plan

Each part is a series of commits that build and pass the tests on their own. Code is moved and
changed in separate commits.

0. **Baseline**: this file, and the measurements in the pull request.
1. **Screens** describe themselves: the two traits, one registration line each, no matching on the
   kind anywhere else, and a screen that exists only in the tests.
2. **Features** plug in: events for the moments above, one ordered list of features, and commands
   that say what they do.
3. **State** gets an owner: no session statics, smaller `Editor` and `Document`, and a test that
   runs two editors at once.
4. **The giant files** (`commands.rs`, `typed.rs`, `ui/editor.rs`, `ui/picker.rs`, `editor.rs`,
   `document.rs`) become modules, by concern.
5. **Crates** come out of `vortex-term` where the dependency goes one way and the build gets faster.
6. **Performance**: typing in a big file first, then startup, idling, lists, git status, watchers,
   drawing and memory, with tests that fail when they get worse.
7. **The tests** get faster without testing less.
