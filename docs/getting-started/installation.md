# Installation

Vortex runs on Linux and macOS. There are no packages of Vortex in any package manager: you build it
from source with cargo, or with the [Nix flake](#nix).

## Requirements

| Requirement | What it is for |
| --- | --- |
| Rust, installed with [rustup](https://rustup.rs) | Building Vortex. The version is pinned in `rust-toolchain.toml`, and rustup installs it on the first build |
| A C++ compiler, such as GCC or Clang | Building the tree-sitter grammars |
| Git | Getting the source and fetching the grammars |
| A network connection | Fetching the dependencies and the grammars |

## Building from source

```sh
git clone https://github.com/vzio/vortex
cd vortex
cargo install --path vortex-term --locked
```

This installs the binary `vx` into `~/.cargo/bin`, which must be on your `PATH`. The build also
fetches the [grammars](#grammars) and compiles them into `runtime/grammars` in the checkout.

`vx` also needs the [runtime folder](#the-runtime-folder) of the checkout. Link it into your
configuration directory:

```sh
mkdir -p ~/.config/vortex
ln -s "$PWD/runtime" ~/.config/vortex/runtime
```

Keep the checkout: the link points into it. If `~/.config/vortex/runtime` already exists as a
folder, the second command creates the link inside it, so move that folder away first.

Then [check the result](#checking-the-result).

### A faster binary

The `opt` profile builds a smaller and more optimised binary. It takes longer to compile:

```sh
cargo install --profile opt --path vortex-term --locked
```

To optimise for the processor of the machine you build on, set `RUSTFLAGS`. `RUSTFLAGS` replaces the
flags in `.cargo/config.toml`, so keep `-C target-feature=-crt-static` on a system with musl, where
grammars cannot be loaded without it:

```sh
RUSTFLAGS="-C target-cpu=native -C target-feature=-crt-static" \
  cargo install --profile opt --path vortex-term --locked
```

### Features

| Feature | Default | What it does |
| --- | --- | --- |
| `git` | yes | The git features: diffs, blame, the log and worktrees |
| `unicode-lines` | no | Treats the Unicode line separators as line breaks too |

To build without git support, add `--no-default-features`.

## The runtime folder

The runtime folder holds the grammars, the queries, the themes, the tutor and the exercises of
`:practice`. Without it, files have no syntax highlighting, and the tutor and the exercises are
missing.

`vx` looks for each file in these places and takes the first that has it:

1. `runtime/` next to the crate that cargo is running (only under `cargo run` and `cargo test`).
2. `runtime/` in the configuration directory, `~/.config/vortex/runtime`.
3. The folder named by the environment variable `VORTEX_RUNTIME`.
4. The folder named by `VORTEX_DEFAULT_RUNTIME` when Vortex was built. This is for packagers, who
   install the runtime files in a fixed place.
5. `runtime/` next to the `vx` binary.

Instead of the link you can set the variable in the start-up file of your shell:

```sh
export VORTEX_RUNTIME=/path/to/vortex/runtime
```

`~/.config/vortex/runtime` comes before `VORTEX_RUNTIME`. If both exist, the files of the first win.

To package Vortex, set `VORTEX_DEFAULT_RUNTIME` when you build, and copy `runtime/` there:

```sh
VORTEX_DEFAULT_RUNTIME=/usr/lib/vortex/runtime cargo build --profile opt --locked
```

The binary is `target/opt/vx`.

## Grammars

Syntax highlighting and the syntax tree need a compiled tree-sitter grammar for each language. The
build fetches and compiles all the grammars that [`languages.toml`](../reference/languages.md)
lists, including your own in `~/.config/vortex/languages.toml`. If one grammar cannot be fetched or
compiled, the build fails.

To build Vortex without them, set `VORTEX_DISABLE_AUTO_GRAMMAR_BUILD`:

```sh
VORTEX_DISABLE_AUTO_GRAMMAR_BUILD=1 cargo install --path vortex-term --locked
```

Then, or later, fetch and compile them with `vx`:

```sh
vx --grammar fetch
vx --grammar build
```

These commands write to the first runtime folder, `~/.config/vortex/runtime`, or through the link
into your checkout. A workspace's own `.vortex/languages.toml` is used only if you have trusted the
workspace; see [Workspace trust](../guide/workspace-trust.md). To compile only some grammars, set
`use-grammars` in your `languages.toml`; see [Languages](../reference/languages.md).

## Nix

The repository is a flake. It builds `vx` with the pinned Rust toolchain, compiles the grammars and
sets up the runtime folder.

```sh
nix run github:vzio/vortex             # run without installing
nix profile install github:vzio/vortex # install into your profile
nix build                              # in a checkout: the result is in ./result
```

| Output | What it is |
| --- | --- |
| `packages.<system>.default`, `packages.<system>.vortex` | Vortex with its grammars |
| `devShells.<system>.default` | A shell for working on Vortex; `nix develop` enters it |
| `overlays.default`, `overlays.vortex` | An overlay that adds the package `vortex` |
| `checks.<system>.vortex` | The package, as a check |

The package installs the completions of bash, fish and zsh and the desktop file. The grammars come
from the `languages.toml` of the repository, not from yours. There is no binary cache, so Nix
compiles everything on your machine. Without flakes, `nix-shell` opens the development shell.

## Shell completions

The folder `contrib/completion` has completions for bash, Elvish, fish, Nushell and zsh. Copy the
file for your shell to the place your shell reads completions from:

| Shell | Command |
| --- | --- |
| bash | `cp contrib/completion/vx.bash ~/.local/share/bash-completion/completions/vx` |
| fish | `cp contrib/completion/vx.fish ~/.config/fish/completions/vx.fish` |
| zsh | Copy `contrib/completion/vx.zsh` as `_vx` into a folder of your `fpath` |
| Nushell | Add `use /path/to/vortex/contrib/completion/vx.nu *` to `config.nu` |
| Elvish | Copy `contrib/completion/vx.elv` to `~/.config/elvish/lib/vx.elv` |

The target folder must exist.

## Desktop entry

On Linux, `contrib/Vortex.desktop` puts Vortex in the application menu and opens text files with it,
in your desktop's terminal:

```sh
mkdir -p ~/.local/share/applications
cp contrib/Vortex.desktop ~/.local/share/applications/
```

The entry runs `vx`, which must be on the `PATH` of your desktop session. If it is not, put the full
path, such as `/home/you/.cargo/bin/vx`, in the `Exec` and `TryExec` lines. Vortex has no icon.

## Checking the result

```sh
vx --health
```

It prints the configuration file, the languages file, the log file and the runtime folders, the
clipboard provider, and a table of languages:

```text
Config file: default
Language file: default
Log file: /home/you/.cache/vortex/vortex.log
Runtime directories: /home/you/.config/vortex/runtime;/home/you/.cargo/bin/runtime
Runtime directory /home/you/.config/vortex/runtime is symlinked to: /home/you/vortex/runtime
Runtime directory does not exist: /home/you/.cargo/bin/runtime
System clipboard provider: termcode
```

A missing folder is not a problem as long as another one holds the files. Act on these:

| What it says | What to do |
| --- | --- |
| No folder that exists has your files, or a folder is empty | Link the [runtime folder](#the-runtime-folder), or set `VORTEX_RUNTIME` |
| `System clipboard provider: Not installed` | Install a clipboard tool, or set `clipboard-provider` in the [configuration](../reference/configuration.md#editor) |
| `✘` before a language server, formatter or debug adapter | Install the program and put it on your `PATH` |
| `✘` or `None` for `Highlight` and the other queries | Vortex has no query of that kind for the language |

The table lists the languages whose grammars your `languages.toml` selects. These are the arguments:

| Command | What it shows |
| --- | --- |
| `vx --health` | Everything above |
| `vx --health rust` | The programs, parser and queries of one language |
| `vx --health clipboard` | The clipboard provider |
| `vx --health languages` | The table of the selected languages |
| `vx --health all-languages` | The table of all languages |
| `vx --health all` | Everything, with all languages |

## Language servers

Vortex does not ship language servers, formatters or debug adapters. Install the ones for your
languages with their own instructions and make sure they are on your `PATH`. `vx --health LANGUAGE`
shows which programs a language expects and whether Vortex finds them:

```text
Configured language servers:
  ✓ rust-analyzer: /home/you/.cargo/bin/rust-analyzer
Configured debug adapter:
  ✘ 'lldb-dap' not found in $PATH
```

[Languages](../reference/languages.md) says how to choose servers, and [Language
servers](../guide/language-servers.md) what they do.

## Terminals and fonts

Vortex runs in any terminal. These things depend on it:

| Feature | What the terminal needs |
| --- | --- |
| The built-in themes and most others | True colour |
| Telling apart keys such as `C-i` and `tab`, and `C-S-t` | The kitty keyboard protocol |
| Box and block characters in the views | A font that has them |

**True colour.** Vortex asks the terminal whether it has it, and also looks at `COLORTERM`
(`truecolor` or `24bit`) and the terminfo entry. Without it, a theme that needs true colour is not
used and Vortex starts with the 16-colour theme `base16_default`. If your terminal has true colour
and Vortex does not detect it, set `true-color = true` under `[editor]`.

**Keyboard protocol.** Vortex asks for the kitty keyboard protocol and uses it when the terminal has
it. The setting `kitty-keyboard-protocol` under `[editor]` can force it on or off. Without it, the
terminal sends the same key for `C-i` and `tab`.

**tmux.** These settings in `~/.tmux.conf` give Vortex true colour, a short delay after `esc`, and
the focus events that make it look at the disk and the repository when you come back to it:

```text
set -sg escape-time 10
set -g focus-events on
set -g default-terminal "tmux-256color"
set -as terminal-features ",xterm*:RGB"
```

Replace `xterm*` with the `TERM` of the terminal that tmux runs in, if it is not an `xterm` one.

## Updating

```sh
cd /path/to/vortex
git pull
cargo install --path vortex-term --locked
```

The link to the runtime folder picks up the new themes, queries and exercises. If highlighting of a
language misbehaves after an update, run `vx --grammar fetch` and `vx --grammar build`.

With Nix, run `nix profile upgrade` for the entry that `nix profile list` shows.

## Uninstalling

```sh
cargo uninstall vortex-term
rm ~/.config/vortex/runtime          # the link, not the checkout
```

Vortex keeps your configuration in `~/.config/vortex`, and other files in your cache and data
directories. [Files](../reference/files.md) lists them all; remove them if you want nothing left.
Delete the checkout to remove the source and the grammars. With Nix, use `nix profile remove`.
