# Contributing

This page is for anyone who changes Vortex: where the code is, how to build and check it, and what a
pull request needs. [Design principles](design-principles.md) says what Vortex is meant to be, and
[Architecture](architecture.md) how it is built.

Send issues and pull requests to [vzio/vortex](https://github.com/vzio/vortex) only, with `main` as
the base branch. Never send them to [helix-editor/helix](https://github.com/helix-editor/helix) or
to any other fork.

## Getting the source

```sh
git clone https://github.com/vzio/vortex
cd vortex
git config blame.ignoreRevsFile .git-blame-ignore-revs
```

The last command is needed once in each clone; see [History](#history).

You need [rustup](https://rustup.rs), a C++ compiler for the grammars, and git. The toolchain is
pinned in `rust-toolchain.toml`, and rustup installs it, with `rustfmt` and `clippy`, on the first
build. [Installation](../getting-started/installation.md) has the other details.

## Building and running

```sh
cargo build                  # a debug build, which also fetches and compiles the grammars
cargo run -- src/main.rs     # run it on a file
```

Under `cargo run` and `cargo test`, Vortex finds `runtime/` in the checkout by itself. To run the
binary directly, name the folder:

```sh
VORTEX_RUNTIME=$PWD/runtime ./target/debug/vx
```

A `runtime` folder or link in `~/.config/vortex` comes before `VORTEX_RUNTIME`. If you have an
installed Vortex linked to another checkout, remove the link while you test this one.

`VORTEX_DISABLE_AUTO_GRAMMAR_BUILD=1` skips the grammars. The dependencies that do the work of blame
and diffing are compiled with optimisations in debug builds too, so the editor stays usable.

To see the log, run with `-v` (up to three times) and read `~/.cache/vortex/vortex.log`, or give a
file with `--log FILE`.

## Checks

All of these must be clean before you push:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --features vortex-term/integration -- -D warnings
cargo check -p vortex-term --no-default-features
cargo test --workspace
cargo integration-test
```

The integration tests need the grammars built. Four tests of writing files (`test_write_quit_fail`,
`test_write_fail_mod_flag`, `test_write_fail_new_path` and `test_symlink_write_fail`) fail when the
tests run as root, because root may write a read-only file. They are expected to fail there.

The CI also runs `cargo doc` with warnings as errors, the query, indent, highlight and theme checks
of `cargo xtask`, and the tests on Linux and macOS. See [Testing](testing.md).

### Raising the toolchain

The version is written in three places, which change together: `rust-toolchain.toml`, `rust-version`
in `Cargo.toml`, and `MSRV` in `.github/workflows/build.yml`. The Nix flake reads
`rust-toolchain.toml`; its `rust-overlay` input must know the new version
(`nix flake update rust-overlay`). Fix new clippy lints; allow one only when the code cannot change.

## Commits and pull requests

Commit messages and pull request titles follow [Conventional
Commits](https://www.conventionalcommits.org): `feat(git): ...`, `fix(syntax): ...`, `docs: ...`,
`test(guard): ...`. A pull request is squashed when it is merged, and its title and description
become the commit message, so write them as one. One feature or fix per pull request.

The description is where the report about the work goes: why, how it was tried or measured, and what
was rejected. It never goes into `docs/`.

A comment in the code says why the code works the way it does, not how it came to be written.

## What a pull request needs

| Needed | Details |
| --- | --- |
| Tests | Unit tests next to the code; integration tests in `vortex-term/tests/test/`. See [Testing](testing.md) |
| A `:practice` exercise | For every feature that edits text, added or ported. See [Practice exercises](practice-exercises.md) |
| A line in the tutor | For a feature that does not change text, such as a picker, a view or a git command |
| The documentation | Update the page for what a user sees. See [Writing the documentation](documentation.md) |
| No key hints in the message area | See [The status line](#the-status-line) |

The tutor (`runtime/tutor`) covers only what the exercises cannot. When an editing key gets an
exercise, take it out of the tutor's last section. A test fails for a bound command that is in
neither; [Practice exercises](practice-exercises.md#every-command-is-taught) says how to write the
tutor's key.

Work that is ported from elsewhere is credited in [Credits](../credits.md), with links to the
original pull request and its author.

## The status line

The message area at the bottom of the screen, which `set_status`, `set_error`, `set_warning` and
`saving.say` write, is for two things:

- errors: a language server, I/O or git failure, a command that failed;
- the short result of a command the user ran, such as `:w`, `:cd` or a staged hunk.

Keys and help go in the UI, never in the message area. That rules out key hints ("n/N go
through...", "press p...", ":reload to load it"), "how to use this" text, progress chatter and
informational notes about a feature. Put them where they belong:

| What | Where |
| --- | --- |
| A mode's state and keys | The mode bar, `vortex-term/src/ui/modebar.rs` |
| The keys of a modal picker or view | Its `?` help: `Picker::with_help`, `vortex-term/src/ui/keyhelp.rs` |
| A list's totals, a range, what is loading | The picker's prompt row: `Picker::with_info`, `set_info` |
| Anything else | The panel the feature already has, or nowhere |

A confirmation question that waits for its answer (`Delete x? (y/n)`) may stay in the message area.

The test `vortex-term/tests/status_line_guard.rs` fails on key hints that it can see in messages. Do
not widen its allow list to get past it: move the text into the UI. It does not see a message that
is built elsewhere and passed in, so the rule holds for those too.

## History

The history starts with one commit that holds the tree of upstream Helix at the commit Vortex was
forked from, with the mechanical part of the rename already applied; every later commit is Vortex's
own. So a file whose history holds only that commit is unchanged upstream code.

The rename of what remained is one commit, listed in `.git-blame-ignore-revs`. Git, GitHub's blame
view and Vortex's inline blame pass over the commits in that file, once git is configured as above.
To see whether a file was changed since the fork:

```sh
git log --format='%H %s' -- FILE | grep -vFf <(grep -oE '^[0-9a-f]{40}' .git-blame-ignore-revs)
```

Upstream's history is in [helix-editor/helix](https://github.com/helix-editor/helix), and
`CHANGELOG.md` is upstream's up to the fork.
