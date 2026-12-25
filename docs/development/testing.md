# Testing

What kinds of tests Vortex has, how to write one, and what each guard test protects. The commands
that must pass before a push are in [Contributing](contributing.md#checks).

## The kinds of tests

| Kind | Where | Run by |
| --- | --- | --- |
| Unit tests | Next to the code, in every crate | `cargo test --workspace` |
| Guard tests | `vortex-term/tests/`, beside the integration harness | `cargo test --workspace` |
| Integration tests | `vortex-term/tests/test/` | `cargo integration-test` |
| Query, indent, highlight and theme checks | `cargo xtask` | The CI |
| Benches | `benches/` of some crates | `cargo bench` |

`cargo integration-test` is an alias for
`cargo test --features integration --profile integration --workspace --test integration`. The
integration tests and the checks of languages need the grammars built.

## Running one test

```sh
cargo test -p vortex-core selection                  # unit tests whose name holds "selection"
cargo test -p vortex-term --test name_guard          # one guard
cargo integration-test -- goto_word                  # integration tests whose name holds it
cargo integration-test -- practice_try --ignored --nocapture
```

The integration tests run on twice as many threads as the machine has cores, because they wait most
of the time. `RUST_TEST_THREADS` or `--test-threads` changes that.

## Writing an integration test

The harness is `vortex-term/tests/test/helpers.rs`. It drives a real `Application` with key events,
waits for it to be idle, and then looks at the editor. A test is a `tokio` test in a module of
`vortex-term/tests/test/`, listed in `vortex-term/tests/integration.rs`.

The shortest test gives a text, the keys and the expected result:

```rust
#[tokio::test(flavor = "multi_thread")]
async fn hello_world() -> anyhow::Result<()> {
    test(("#[\n|]#", "ihello world<esc>", "hello world#[|\n]#")).await?;
    Ok(())
}
```

**Markup.** The text before and after carries the selection:

| Markup | Selection |
| --- | --- |
| `#[text\|]#` | The primary selection, head at the end |
| `#[\|text]#` | The primary selection, head at the start |
| `#(text\|)#`, `#(\|text)#` | A secondary selection |

A newline at the end of the text is added when there is none.

**Keys** use the notation of macros: `<esc>`, `<ret>`, `<space>`, `<C-w>`, and `<lt>`, `<gt>` for
`<` and `>`.

For more than one step, or to open files:

| Helper | What it does |
| --- | --- |
| `AppBuilder` | Builds the application: `with_file`, `with_input_text`, `with_config`, `with_lang_loader`, `with_watch`, `with_debug`, `with_codex` |
| `test_key_sequence`, `test_key_sequences` | Send keys and run a check of yours after each step |
| `test_config`, `test_editor_config` | The configuration of the tests |
| `test_syntax_loader(overrides)` | The languages, with a TOML document merged over them |
| `temp_file_with_contents`, `new_readonly_tempfile` | Files for a test |

The configuration of the tests turns off language servers, word completion, the dashboard and
animations, plays macros at once, trusts every workspace and uses a short idle timeout. Turn on in
your test what it needs. `patient(&app)` gives back the default idle timeout for a test that waits
for something that appears a while after a key.

The integration log goes to standard output. `VORTEX_LOG_LEVEL` sets its level, `info` by default.

### Fake language server and debug adapter

A test that needs a language server uses `vortex-fake-lsp`, a scripted server
(`vortex-term/tests/fake_lsp/main.rs`, whose module documentation describes the script). Build the
script and read the server's log with `vortex-term/tests/test/fake_lsp.rs`.

A test of the debugger uses `FakeAdapter` in `vortex-term/tests/test/debug/fake_adapter.rs`, a
scripted debug adapter over TCP, and the harness in `debug/harness.rs`, which pumps the application
until a condition holds.

### Other helpers

`git_log.rs` and `folio_runs.rs` make git repositories for tests, `repo_gen.rs` makes big ones, and
`counter_screen.rs` is a whole screen that exists only in the tests.

### Slow disks and large files

`tests/test/slow_disk.rs` checks that no key waits for the disk. A named pipe stands for a disk that
does not answer: it takes the name of a file that is read on the way, such as `.gitignore` or
`.editorconfig`, and opening it waits until the test lets it go. A read on the main thread never
returns. `tests/test/large_files.rs` checks that the syntax tree of a large text is made after the
text is shown.

## Snapshot tests

Some drawings are compared with files in the repository. When a change to the drawing is intended,
write them again and read the difference before you commit it:

| Snapshots | Test | Folder |
| --- | --- | --- |
| Codex's pictures | `cargo test -p vortex-codex-layout` | `vortex-codex-layout/tests/snapshots/` |
| Markdown pages and diagrams | `cargo test -p vortex-term markdown_view` | `vortex-term/src/markdown_view/snapshots/` |
| The dashboard | `cargo test -p vortex-term dashboard` | `vortex-term/src/dashboard/snapshots/` |
| Codex's opening | `cargo test -p vortex-term codex::opening` | `vortex-term/src/codex/opening/snapshots/` |
| Mermaid diagrams | `cargo test -p vortex-mermaid` | `vortex-mermaid/tests/drawings/` |

```sh
UPDATE_SNAPSHOTS=1 cargo test -p vortex-codex-layout
UPDATE_SNAPSHOTS=1 cargo test -p vortex-mermaid
```

The Mermaid drawings are those of the diagrams in `vortex-mermaid/tests/corpus/`, one folder for each
kind. To add a diagram, put it there as a `.mmd` file, record where it comes from and its licence in
[`SOURCES.md`](../../vortex-mermaid/tests/corpus/SOURCES.md), write the drawings again and read the
new one. `vortex-mermaid/tests/properties.rs` checks what holds for any diagram, made at random and
from any text. `cargo run -p vortex-mermaid --example draw -- FILE.mmd` draws one diagram.

`PRINT_SNAPSHOTS=1` prints Codex's drawings. To look at the dashboard while you work on it,
`PREVIEW_DIR=/tmp/p cargo test -p vortex-term dashboard::render::tests::preview -- --ignored` writes
pictures of it there; `PREVIEW_THEME`, `PREVIEW_SIZE` (such as `160x50`), `PREVIEW_MODE` and
`PREVIEW_TIMES` change them.

To look at Codex's opening,
`PREVIEW_DIR=/tmp/p cargo test -p vortex-term opening::tests::preview -- --ignored` writes its frames
beside one another to `sheet.html`. `PREVIEW_THEME`, `PREVIEW_SIZE` and `PREVIEW_TIMES` change them,
`PREVIEW_READY` sets when the Index can be drawn, in milliseconds, and `PREVIEW_MODE=codex` shows the
opening without a dashboard.

The graph of Codex's snapshots, `vortex-codex-layout/tests/fixtures/vortex.graph`, comes from the
measurement harness `vortex-codex/tests/measure.rs`, which is ignored by default and needs a
language server on your `PATH`; its module documentation gives the variables.

## The practice exercises

The replay tests in `vortex-term/tests/test/practice.rs` check every exercise and replay its
solutions. See [Practice exercises](practice-exercises.md#testing-an-exercise).

## Tests of costs and behaviour

These count work instead of measuring time, so a busy machine does not change the result:

| Test | What it protects |
| --- | --- |
| `vortex-term/tests/still.rs` | A screen that nobody touches wakes nothing and draws nothing. Linux only |
| `vortex-term/tests/startup.rs` | Starting on a file reads that file, and starts no thread or program of a feature. Linux only |
| `vortex-term/tests/test/features.rs` | A feature that is not in use does nothing but ask whether it is, and features act in order |
| `vortex-term/tests/test/two_editors.rs` | Two editors in one process share nothing |
| `vortex-core/tests/syntax_update.rs` | Updating a syntax tree after an edit gives the same as parsing again, at a small part of the cost |
| `vortex-term/tests/test/editing_cost.rs` | The cost of editing in the whole editor. Ignored: run it by hand, before and after a change |

`still.rs` and `startup.rs` run the real `vx` in a pseudo terminal (`vortex-term/tests/vx/`).

Two integration tests guard behaviour across many commands. `screens_guard.rs` runs the commands
that walk documents and windows with every kind of screen open; add your screen to it.
`line_break_guard.rs` runs every command that inserts text at a line break, and nothing may land at
the start of the next line, except from `c` and `R`, which replace the break and join the lines.

## Random tests

Three tests type, edit and stage at random. Each run follows from a seed, so a failure can be
repeated, and says which rule broke:

| Test | What it does | What must hold |
| --- | --- | --- |
| `vortex-term/tests/test/random_keys.rs` | Types random keys and commands in the whole editor, with move mode, bookmarks and pages that glide, while another program creates and changes the file, on small files of many kinds: empty, without a last line break, with CRLF, tabs, wide and combining characters, very long lines | Nothing panics; the selections are in the text and on whole characters; undoing everything gives the original text and redoing it the last one with its bookmarks; a save writes the text, and without `!` never over what the other program wrote; the syntax trees highlight what a new parse does |
| `vortex-core/tests/random_edits.rs` | Edits the files of `tests/indent/` and `tests/query/highlights/`, and files with languages inside others | The updated syntax trees have the injections and the highlights of a new parse |
| `vortex-vcs/tests/random_git.rs` | Makes small repositories with renames, deletions, conflicts and staged files, then stages and unstages files and hunks | The list of changes is that of `git status`, and the index that git leaves in a copy of the repository |

`vortex-vcs/tests/random_git/lines.rs`, part of the last of these, stages, unstages and reverts
random lines of random diffs: the index is what `git apply --cached` makes of a patch with the same
lines, and unstaging them gives back the index from before.

A short run with fixed seeds is part of the suites. After a change to editing, selections, undo, the
syntax trees or staging, do a long one:

```sh
RANDOM_SEEDS=2000 cargo integration-test -- random_keys::long --ignored --nocapture
RANDOM_SEEDS=100 cargo test --release -p vortex-core --test random_edits -- --ignored --nocapture
RANDOM_SEEDS=1000 cargo test -p vortex-vcs --features git --test random_git -- --ignored --nocapture
```

`RANDOM_SEED=7` runs that seed alone, or the seeds from there on with `RANDOM_SEEDS`.
`RANDOM_STEPS` sets how much each run does. The first two tests shrink a failure to the shortest
keys or edits, and the shortest text, that still fail. Make an ordinary test of it with the fix: in
`random_keys.rs`, `replay` takes a failure as it is printed.

## Guard tests

A guard reads the sources or the tracked files and fails when a rule of the project is broken. When
one fails, fix the code. Do not widen an allow list to get past it unless the exception is real, and
then give the reason in the list.

| Guard | What it protects | When it fails |
| --- | --- | --- |
| `core_guard.rs` | No state in statics without a `Process-wide:` comment; no comparison of screen kinds outside their module; no file over 1,500 lines of code | Move the state to its owner, add a method to the screen's trait, or split the file. See [Architecture](architecture.md) |
| `insert_mode_guard.rs` | A text buffer enters insert mode in one place, which refuses it on a past version | Call `enter_insert_mode` and stop when it returns `false` |
| `status_line_guard.rs` | No key hints in the message area | Move the text into the UI. See [The status line](contributing.md#the-status-line) |
| `name_guard.rs` | The name and binary of upstream Helix appear only where the text is about it | Write Vortex and `vx` |
| `atlas_guard.rs` | The Atlas keeps its name in the text users read | Write "Atlas" |
| `docs_guard.rs` | The documentation is true (see below) | Fix the page, or the code |
| `every_command_of_the_default_keymap_is_taught` | Every bound command is in `:practice` or the tutor | [Teach it](practice-exercises.md#every-command-is-taught) |

The guards that read the tracked files need git and a repository; without them they are skipped.

`docs_guard.rs` and the tests of `cargo xtask` fail when:

- a relative link or an anchor in `docs/` leads nowhere, or a page is missing from the index;
- a generated table differs from the code;
- a setting is missing from the configuration reference, is unknown to the code, or has another
  default than the reference says;
- a default key or a command is missing from the reference;
- a page mentions a pull request number or the project's own history.

Write the generated tables again with `cargo xtask docs`. See [Writing the
documentation](documentation.md).

Theme colours are tested too: `vortex-view/src/contrast_tests.rs` requires the phosphor theme to be
readable and reports on the vortex theme (`cargo test -p vortex-view contrast -- --nocapture`), and
`mono_tests.rs` checks the mono theme.

## The checks of `cargo xtask`

| Command | What it checks |
| --- | --- |
| `cargo xtask query-check [LANGUAGE]...` | The tree-sitter queries of the languages compile |
| `cargo xtask indent-check [LANGUAGE]...` | Indentation on the files of `tests/indent/`, one for each language, named `<language-id>.<ext>` |
| `cargo xtask highlight-check [LANGUAGE]...` | The captures of the highlight queries, against the files of `tests/query/highlights/<language-id>/` |
| `cargo xtask theme-check [THEME]...` | The themes load without warnings |
| `cargo xtask docs` | Writes the generated tables of `docs/reference/` again |

A highlight test is a source file with comment lines under the code that say which capture wins at a
column:

```text
foo(bar)
// ^ @function
```

`cargo xtask highlight-check --dump LANGUAGE FILE` prints the winning capture of every span, which
helps you write one. A line of an indent file that is commented out is not checked.

## Benches

```sh
cargo bench -p vortex-term --features bench --bench explorer     # the file tree
cargo bench -p vortex-view --features bench --bench word_index   # the word index
cargo bench -p vortex-vcs --features git --bench blame           # git blame
```

The `bench` features expose internals and are for benchmarks only.

### How fast the editor answers

`cargo xtask bench-editor` runs the real `vx` in a pseudo terminal, sends it keys and prints a table
of how long each one takes to be answered. It is not one of the checks: run it before and after a
change that may cost time, on a machine that does nothing else.

```sh
cargo xtask bench-editor                                    # builds vx, and runs every case
cargo xtask bench-editor --list                             # the cases and their groups
cargo xtask bench-editor --only tree                        # one group, or one case by its name
cargo xtask bench-editor --vx OLD/vx --vx target/release/vx # two versions, side by side
```

| Option | What it does |
| --- | --- |
| `--vx PATH` | The binary to measure, instead of a release build of the working tree. Given twice, the versions are compared |
| `--only GROUP\|NAME` | Runs one group of cases, or one case |
| `--list` | Lists the cases |
| `--repeat N` | How often a case runs at most (5). The table has the medians |
| `--dir DIR` | Where the files of the cases are made (`target/bench-editor`), about 1.5 GB |
| `--markdown` | Prints the tables as Markdown |

The cases are the hard ones: 200,000 files and 1.1 million, 50,000 commits, 5,000 modified files, a
Rust file of 20,000 lines with everything on, a million lines, 100 MB of text, a line of 10 MB, 10,000
cursors, 5,000 diagnostics, and language servers that answer late or never. The start and the memory
that features leave behind have tables of their own.

| Column | What it is |
| --- | --- |
| `frame` | From the key to the first output |
| `held` | The longest time the next key would have waited: the main thread at work, or waiting for the disk or for a core. Linux only |
| `done` | Until the output rests, or shows what the step waits for |

A row marked `!` is above 16 ms, a frame at 60 Hz. One marked `?` did not show what the step expects,
and its times mean nothing.

A time is never a test: a busy machine would fail it. What keeps the editor fast is tested by
counting: the files read, the frames drawn, the threads started, or that a key is answered while a
disk is not.
