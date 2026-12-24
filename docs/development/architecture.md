# Architecture

How Vortex is built, and where a new piece goes. [Modules](modules.md) says which files each feature
lives in, the [guide](../README.md#guide) has the user's side of it, and `cargo doc --open` has the
API.

The rule behind everything below: **the core says when something happens and asks who it is about;
it never names a feature, a screen or a mode.** A new one is a module that registers itself.

## Crates

| Crate | What it is | Uses (of ours) |
| --- | --- | --- |
| `vortex-stdx` | Extensions to the standard library: paths, the environment, ropes, time | |
| `vortex-parsec` | Parser combinators, for snippets | |
| `vortex-event` | Events and their hooks, debounced background hooks, redraw requests | |
| `vortex-tree-house` | Syntax trees with injections, updated in place after an edit (a vendored tree-house) | |
| `vortex-loader` | Finding the configuration and the runtime files, building grammars | stdx |
| `vortex-core` | Text, functional: ropes, selections, transactions, syntax, movement, the undo tree | stdx, loader, parsec, tree-house |
| `vortex-lsp-types`, `vortex-lsp` | The language server protocol, its client | stdx, core, loader |
| `vortex-dap-types`, `vortex-dap` | The debug adapter protocol, its client | stdx, core |
| `vortex-vcs` | Git: diffs, blame, the log, the index, worktrees (a feature: `git`) | stdx, core, event |
| `vortex-terminal` | A shell behind a pseudo terminal: its grid, its scrollback, its input | |
| `vortex-mermaid` | Mermaid diagrams parsed, laid out and drawn as runs of text; no editor, no I/O | |
| `vortex-codex-layout` | Codex's pictures: layouts, the cameras, drawing into a grid of its own | |
| `vortex-codex` | Codex's model of a repository, from the language servers and tree-sitter | codex-layout, core, lsp |
| `vortex-view` | The editor without a user interface: documents, views, the tree of windows, screens, themes, the configuration | stdx, core, event, loader, lsp, dap, vcs, terminal |
| `vortex-tui` | Cells, buffers, widgets, the terminal's backend | view, core |
| `vortex-term` | The event loop, the keymap, the commands, the UI, the features, and `vx` itself | stdx, core, event, loader, lsp, dap, vcs, codex, codex-layout, mermaid, view, tui |

A crate uses only the ones above it. The view knows nothing of the UI, and the layouts and the model
of Codex nothing of the editor, so each can be tested alone.

`vortex-term` is one crate on purpose. Nine tenths of it are one cycle through the commands'
`Context`, and a leaf in a crate of its own hardly shortens a build after a change in `commands.rs`.
Measure before you split it.

## Text

The core is modelled on [CodeMirror 6](https://codemirror.net/6/docs/). Text is a
[ropey](https://github.com/cessen/ropey) `Rope`, cheap to clone. A `Selection` is one or more
`Range`s, each an immovable `anchor` and a moving `head`; a cursor is a range of one character.
Edits are `Transaction`s, applied to a rope and inverted for undo; selections, bookmarks and marks
are mapped through them.

`Document` (`vortex-view/src/document.rs`) ties a rope, its selections by view, its syntax, its undo
history and its language servers together with a file. All edits go through `Document::apply`, which
updates the syntax, maps what is attached to the text and dispatches `DocumentDidChange`.

`Syntax` holds the tree-sitter trees, one per injection. After an edit only the parts of the text
whose tree changed are asked for injections and locals again, and only the injections they touch are
parsed: a key costs a small part of the file's parse (`vortex-tree-house/src/incremental.rs`).
`vortex-core/tests/syntax_update.rs` compares what an update keeps with what a search of the whole
file finds, and what is highlighted with a new parse: run it after any change there.

## Windows and screens

`Editor::tree` holds the windows. A window shows a **text document** (`View`) or a **screen**
(`ScreenView`): a terminal, the hex view, a diff, a Markdown page, the debug panel, Codex, a Folio.
A screen opens in a window of its own or covers the window it was opened from; closing a cover shows
what was under it, and the window's history (`ga`) can bring a closed one back.

`Editor::screens` holds the open screens, each with its kind and a state of that kind
(`Box<dyn Any>`), taken out while the terminal UI draws or drives it.

What a kind of screen does is said by the kind, in two traits whose methods have a default:

- **`ScreenType`** (`vortex-view/src/screen.rs`), what the windows, history and the buffer picker
  ask: its label, whether it can be covered, where its window goes, whether closing only hides it,
  whether it holds changes.
- **`ScreenUi`** (`vortex-term/src/screens.rs`), what drawing and input ask: drawing, the cursor,
  the statusline, keys (its own handling, and the layer of the keymap that holds them: `layer`,
  `refuse`), the mouse, a paste, which commands are its own (`takes`, by their
  [effect](#commands-say-what-they-do)), what it does before a command and after a key, the file
  `:w` and `:goto` act on (`ScreenFile`), what history keeps of it.

`ScreenKind` is a value: `pub const KIND: ScreenKind = ScreenKind::of(&MyScreen);` in the module of
the screen. Nothing else compares kinds (but for Codex's two screens, which look for each other),
and the list `SCREENS` in `screens.rs` is the only place that knows them all.

## Commands say what they do

A static command's line in the table (`static_commands!` in `commands.rs`) has its **`Effect`**:
`Moves`, `Edits`, `Opens`, `Focuses`... (`commands/effect.rs`). Watch mode and debug mode hold the
commands that would edit, a screen lets through the ones about windows, a terminal's lines take the
ones that move: all by the effect, none by a name. A typed command says what it does to the mode
that is on (`InMode`). The table does not compile without them.

## Modes

Beside normal, select and insert, two modes stay on until they are left: watch mode and debug mode.
Each is an `EditorMode` (`vortex-term/src/modes.rs`): whether it is on, its layer of the keymap
(`[keys.watch]`, `[keys.debug]`), its bar, the commands it holds, what a click in the gutter does.
The list `MODES` has them in the order they are asked; one is on at a time.

A `Layer` (`vortex-term/src/keymap.rs`) is a table of keys over those of the modes, configured under
`[keys]`: `watch`, `debug` and `hex`. A mode's layer holds single keys, which count only while the
mode is on. A screen's layer, such as the hex view's, has menus and takes counts as normal mode
does.
The screen names it in `ScreenUi::layer`, which returns `None` while what is typed is data
(overwriting), and `ScreenUi::refuse` says whether a key that the layer does not have stops at the
screen or goes on to the keymap.

## Events, hooks and features

`vortex-event` has typed events, synchronous hooks on them (`register_hook!`, run in the order they
were registered) and `AsyncHook` for debounced background work. The events are the moments the core
offers:

- of the session, input, commands, saving and drawing: `vortex-term/src/events.rs`;
- of documents, selections, diagnostics, language servers, the configuration and a screen losing the
  focus: `vortex-view/src/events.rs`.

**`vortex-term/src/features.rs` is the one list of what the features do at each moment, in the order
they do it.** A line is `when => what`, or `always => what` where there is nothing to ask. `when` is
asked of the editor every time, so it is a flag, a setting or whether a list is empty; `what` runs
only then. A feature that is not in use costs its `when` and nothing else, which
`tests/test/features.rs` counts.

| Moment | Who, in order |
| --- | --- |
| `Started`: the files are open, nothing is drawn | the dashboard, rendered Markdown, conflicts, `--watch`, `--codex`, `--debug` |
| `BeforeInput`: an event of the terminal; a hook may take it | practice (counts the key), the debug panel (a click on it) |
| `AfterInput`, `PlaybackEnded` | practice |
| `BeforeCommand`: a static command is about to run; a hook may take it | past versions (`q`) |
| `TerminalFocusGained` | blame, the files on disk (Codex's too, while it is open) |
| `BeforeSave` | the pins of Folios, the whitespace fixes |
| `BeforeUnformattedSave` | Markdown's formatting |
| `DocumentDidSave` | the runs of Folios, blame |
| `DocumentPathDidChange`: saved under another name, or moved | Folio documents (marks, runs, their place in Codex) |
| `PreviewDidOpen` | the runs of Folios |
| `BeforeFrame` | past versions, Codex (the keys typed before its Index) |
| `BeforeWindows` | the debugger's memory and the variable it follows, `:folio-repin` while it waits |
| `LineBackgrounds`: the last is on top | the debugger's line, watch mode's flash |
| `LineEnds`: from the end of the line to the right | the debugger's step times, the results of runs, a waiting `:folio-repin`, inline blame |
| `FocusMoved` | rendered Markdown |
| `AfterWindows` | the debugger's memory, practice's panel |

The hooks on the view's events (documents, selections, diagnostics, the configuration) and on the
mode are registered by `handlers::setup` (`vortex-term/src/handlers.rs`), in the order written
there: most own a background task, which is made there with them.

## A key's path

1. The terminal's event arrives in `Application::event_loop_until_idle`, which hands it to
   `handle_terminal_events`.
2. A playing macro has it first: `Esc` stops the macro, any other key, click or paste is dropped.
3. `BeforeInput`. A hook that takes the event ends it here.
4. `Compositor::handle_event`: a macro being recorded keeps the key, then the layers have it from
   the top (pickers, prompts, popups) down to `EditorView`.
5. In `EditorView` (`ui/editor.rs`, `ui/editor/keys.rs`): the keys of the mode that is on, if the
   focused screen lets them go first (`ScreenUi::modes_first`); the focused screen's own
   (`handle_key`); its layer of the keymap (`ScreenUi::layer`), where a key of the layer goes to the
   keymap, past the mode's keys, and one that it does not have may stop (`ScreenUi::refuse`); the
   mode's; the pending `on_next_key`; the completion menu in insert mode; the keymap, which looks a
   key of the screen's layer up there instead of in the editor's mode.
6. A command of the keymap: the focused screen's own version of it (`before_keymap_command`), then
   `MappableCommand::execute`, which asks in this order: does the focused screen allow its effect
   (`screens::allows`)? does a hook take it (`BeforeCommand`)? what does the screen say
   (`before_command`: it runs, it does not, or the modes decide)? does a mode hold it
   (`modes::before_command`)? Then the command runs, and `PostCommand` and `OnModeSwitch` are
   dispatched.
7. After the key: the focused screen (`after_lent`, `after_key`), `AfterInput`, and a frame if
   anything consumed the event.

## A frame's path

`Application::render`: `BeforeFrame`, a full redraw if asked for, the terminal's size, the focused
buffer's language's theme, the compositor's layers from the bottom, the cursor, the terminal's
flush, which writes only the cells that changed.

`EditorView::render`: the background, the mode bar's room, the tree's size, the buffer line,
`BeforeWindows`, the text windows (`ui/editor/render.rs`), the screens' windows
(`ScreenUi::render`), the glitch over diagnostics, the background of a mode's screen, `FocusMoved`,
`AfterWindows`, the mode bar, the infobox, the status line and the pending keys, the completion
menu.

In a text window, the decorations over the text, in this order: rulers (selective wrap), the cursor
line, `LineBackgrounds`, the cursor's cache, inline diagnostics, `LineEnds`.

A frame is drawn after an event that asks for one and when something calls
`vortex_event::request_redraw` (at most every 33 ms), or `vortex_event::request_frame`, which an
animation asks for at each frame that still moves (`animate.rs`). After an edit it waits for the new diff of the
gutter, but not for more than 12 ms (`vortex_event::lock_frame`). Nothing polls: an editor on a file
nobody touches does not wake (`tests/still.rs`).

## Who owns which state

State lives as long as what it is about, and is found through it:

| State of | Lives in |
| --- | --- |
| the text of a file, and what is attached to it | `Document`: fields for the core's, `Document::extensions` for a feature's |
| an open screen | its state in `Editor::screens`, dropped when it closes |
| the session, for the core | `Editor` |
| the session, for a feature | `Editor::extensions`, one value per type |
| the UI: layers, pending keys, the completion menu | `Compositor`, `EditorView` |
| the terminal, the jobs, the configuration | `Application` |

`Extensions` (`vortex-view/src/extensions.rs`) keeps a value under its own type, private to the
module that declares it: `get`, `get_mut`, `get_or_default`, and `shared` for what is reached from
`&Editor` or held by something that outlives the borrow (a screen's hold on Codex's session). A hook
on an event without the editor (`DocumentDidChange`) gets its state when it is registered: the
feature makes a handle in `handlers::setup`, keeps one clone in the hook and gives the other to the
editor through `Handlers::extensions`.

**No state of a session is in a static or a thread-local**: two editors in one process share nothing
(`tests/test/two_editors.rs`). What does belong to the process (the way from any task to the event
loop, the working directory, caches of what their key alone says, seams for tests) is a static with
a comment that starts with `Process-wide:` and says why. `tests/core_guard.rs` checks it. (The hooks
themselves are the process's, and the runtime's in the integration tests: two editors that shared
them would hear each other's document events. `vx` makes one editor.)

## Work in the background

- A result that comes back to the editor: `jobs.callback` (`job.rs`), or `job::dispatch_blocking`
  from any thread.
- A view that reads something slow (git, a directory): `live::Pending` runs it on a blocking thread
  and redraws; the view takes the result when it next draws. A newer job drops an older one's
  result. With `Pending::glance` the view also waits for the result, at most `live::GLANCE`, so that
  what the disk answers at once is in the first frame.
- A large file: `Editor::opener` gives an `Opener`, which reads on any thread all that opening the
  file waits for the disk for, and `Editor::open_read` opens what it read (`opening.rs`).
- Debounced work after events: an `AsyncHook`.
- Changes of a work tree: `live::RepoWatch`. All who follow a repository (watch mode, the log, the
  lists of changes) share one watch on it, which ends with the last of them. A view that opens has
  the tree walked again, for what is no longer ignored since.
- Git statuses of worktrees: `vortex_vcs::Statuses`, two at a time. One asked for again while it
  waits for its turn is read once.

Lists stream: a picker shows the first rows while the rest is read, and no key waits for them.

## Adding a feature

1. **A module of its own** in `vortex-term/src/` (`my_feature.rs`, `my_feature/` when it grows),
   with a `//!` that says what it does and why it works the way it does. What it needs from the
   editor's model goes to `vortex-view`.
2. **Its state** is a private struct, in the extensions of the editor or the document.
3. **Its moments** are lines in `features.rs`, each with a cheap `when`. If the core has no event
   for the moment, add one to `events.rs`, about the moment and not about the feature, dispatched in
   one place.
4. **Its commands** are a line in `static_commands!` (with its `Effect`) or in the table of
   `commands/typed.rs` (with its `InMode`), and a function in `commands/`. Keys go in
   `keymap/default.rs`, settings in `vortex-view/src/editor/config/`.
5. **Its texts** follow the [rules of the status line](contributing.md#the-status-line): keys and
   help in the UI, never in the status line.
6. **Its [tests](testing.md)**: unit tests next to the code, integration tests in
   `vortex-term/tests/test/`.
7. **Its exercise** in [`:practice`](practice-exercises.md), or its part of the tutor.
8. **Its [documentation](documentation.md)**: the page of the guide that a user reads, the settings
   in the reference, `cargo xtask docs` for keys and commands, and its row in [Modules](modules.md).

A small one that is all of this: the **whitespace fixes** of a save
(`vortex-term/src/whitespace_fixes.rs`). The core knows a save is about to happen, not what is
fixed:

```rust
// vortex-term/src/whitespace_fixes.rs
pub(crate) fn before_save(event: &mut BeforeSave) {
    let config = event.editor.config();
    let doc = doc_mut!(event.editor, &event.doc);
    fix(doc, event.view, &config, event.fix);
}

// vortex-term/src/features.rs
hooks!(BeforeSave<'_>:
    // the pin of a Folio document, and the text of its uncommitted snippets
    always => folios::commands::before_save;
    always => whitespace_fixes::before_save;
);
```

One with a state and a `when`: practice keeps its attempt in `editor.extensions`
(`practice/session.rs`), `practice::is_open` asks whether there is one, and its four hooks run only
then.

### Adding a screen

A type for the kind, a type for its UI, a line in `SCREENS`.
`vortex-term/tests/test/counter_screen.rs` is a whole one, in about a hundred lines and their test,
that exists only in the tests:

```rust
struct CounterScreen;
const KIND: ScreenKind = ScreenKind::of(&CounterScreen);

impl ScreenType for CounterScreen {
    fn label(&self) -> &'static str {
        "counter"
    }
}

struct CounterUi;

impl ScreenUi for CounterUi {
    fn kind(&self) -> ScreenKind {
        KIND
    }
    fn render(&self, cx: &mut Context, view: &ScreenView, area: Rect, surface: &mut Surface, _: bool) {
        let count = cx.editor.screens.state::<Counter>(view.screen).unwrap().0;
        surface.set_string(area.x, area.y, &format!("counted to {count}"), Style::default());
    }
    fn handle_key(&self, cx: &mut Context, screen: ScreenId, key: Key) -> Option<EventResult> {
        // ...
    }
}

// opening it
let screen = editor.add_screen(Screen::new(KIND, "one").with_state(Counter(0)));
editor.open_screen(screen, Placement::Cover);
```

If it does something that no other screen does, the question is a new method of the trait, whose
default keeps the other screens as they are, never a comparison with its kind.

A screen whose keys can be changed also has a `Layer`: its default keys in `keymap::layers`, its
table in `config.rs`, and `ScreenUi::layer`.

### Adding a mode

An `EditorMode`, a `Layer` of the keymap for its keys, a line in `MODES`.

## Files

A file is about one thing and has at most 1,500 lines of code; a longer one is split into modules by
concern (`commands/`, `ui/editor/`, `ui/picker/`, `document/` show how). The exception is a table,
which says so at its top (`commands/typed.rs`). `tests/core_guard.rs` checks the size, the statics
and the comparisons of kinds.

## What must stay fast

These are tests, which count work instead of measuring time wherever they can:

- a key in a big file: a small part of the file's parse (`vortex-core/tests/syntax_update.rs`;
  `tests/test/editing_cost.rs` measures the whole editor, by hand);
- a still screen: no wake-ups, nothing drawn (`tests/still.rs`);
- a feature nobody uses: its `when` (`tests/test/features.rs`);
- starting on a file: that file is read, nothing of a feature's, and no thread or program started
  for one (`tests/startup.rs`).
