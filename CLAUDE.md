# Working on Vortex

This is [vzio/vortex](https://github.com/vzio/vortex): Vortex, a personal fork of
[Helix](https://github.com/helix-editor/helix). Read [`docs/README.md`](docs/README.md) and the
pages for the area you are changing: a page of `docs/guide/` says what a feature does,
[Modules](docs/development/modules.md) where its code lives, and
[Architecture](docs/development/architecture.md) where a new piece goes. What any contributor needs
is in [`docs/development/`](docs/development/contributing.md), and holds for you too.

- **README.md is the owner's.** Agents never edit it.
- **Never send Vortex issues or PRs upstream** (`helix-editor/helix`) or to any other fork.
- **Upstream keeps its name** where the text is about upstream: credits, links to upstream
  issues and PRs, license and copyright notices, `docs/getting-started/coming-from-helix.md`,
  CHANGELOG.md (upstream's history up to the fork point). Everything else says Vortex and `vx`; the
  guard test `vortex-term/tests/name_guard.rs` fails on any other mention of upstream's name or
  binary, and its allowlist says where they may appear.

## Every feature is taught

**Every feature, original or ported, ships with at least one `:practice` exercise**, in the same PR,
in the chapter where it fits. A feature that doesn't change text (a picker, a view, git) goes in
`runtime/tutor` instead, which covers only what the exercises can't. Read
[Practice exercises](docs/development/practice-exercises.md) and
[`runtime/practice/CURRICULUM.md`](runtime/practice/CURRICULUM.md) before you write one: the format,
the rules the replay test checks, how lessons and hints are written, and how to try a solution.
Replay rather than reason.

## Every change a user sees is documented

**A PR that changes what a user sees updates the page for it**, in the voice of the documentation:
formal, plain, in the present tense, saying what Vortex does and not how it came to be. Read
[Writing the documentation](docs/development/documentation.md). **The report about the work goes in
the PR description, never in `docs/`**: why, what was measured, what was rejected, what was found.

- A feature gets a guide page or a section of one, with its limitations; its settings go in
  `docs/reference/configuration.md`, its files in `docs/reference/files.md`, its theme scopes in
  `docs/reference/themes.md`, and its modules in `docs/development/modules.md`.
- The tables of keys and commands are generated from the code: `cargo xtask docs` after changing a
  key, a command or its description.
- A page never says "this fork", names a PR or tells what changed. Ported work is credited in
  `docs/credits.md`, with links to the original PR and its author.

The test `vortex-term/tests/docs_guard.rs` checks links, settings, keys and the history that doesn't
belong; it can't check the voice.

## The status line: errors and results only

The message area at the bottom (`set_status`, `set_error`, `set_warning`, `saving.say`) is for
errors and the **short** result of a command the user ran. **Keys and help go in the UI, never the
status line**: no key hints, no "how to use this", no progress chatter, no notes from features.
[The status line](docs/development/contributing.md#the-status-line) says where they go instead. The
test `vortex-term/tests/status_line_guard.rs` fails on the key hints it can see in messages; don't
widen its allowlist to get past it: move the text into the UI.

## The shape of the code

**The core names no feature, screen or mode.** Read
[Architecture](docs/development/architecture.md) before you add or move code; "Adding a feature"
there is the steps. In short:

- A feature is a module of its own in `vortex-term/src/` and lines in `features.rs`, the ordered
  list of who does what when: `when => what`, with a `when` that costs nothing. A moment the core
  doesn't offer yet is a new event in `events.rs`, not a call from the core.
- A screen answers for itself (`ScreenType`, `ScreenUi`, a line in `SCREENS`), and so does a mode
  (`EditorMode`, a line in `MODES`). Nothing else compares their kinds.
- A command says what it does (`Effect`, `InMode`) in its line of the table.
- State belongs to what it is about: a document, a screen, or the editor's session, for a feature
  in their `extensions`. Never a static or a thread-local: two editors share nothing. What really
  is the process's says why in a comment that starts with `Process-wide:`.
- A file is about one thing and has at most 1,500 lines of code. Code moves in a commit of its
  own, which changes nothing else.
- Nothing polls, no key waits for git or the disk, and an unused feature costs its `when`.

The guards `vortex-term/tests/core_guard.rs`, `tests/still.rs` and `tests/startup.rs` fail on
most of this; fix the code, don't widen their lists.

## Pull requests

- **PRs go to the fork only:** `vzio/vortex`, base `main`. Never open PRs against upstream
  (`helix-editor/helix`) or any other fork. The PR title and description are the squash commit
  message, so write them as one. One feature or fix per PR.
- **Checks** before pushing, all clean:

  ```sh
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo clippy --workspace --all-targets --features vortex-term/integration -- -D warnings
  cargo check -p vortex-term --no-default-features
  cargo test --workspace
  cargo integration-test
  ```

  (Four upstream `write` tests fail when run as root; that's not the fork's.)
- New behaviour comes with tests: unit tests next to the code, integration tests in
  `vortex-term/tests/test/` ([Testing](docs/development/testing.md)), and the `:practice` exercise.
