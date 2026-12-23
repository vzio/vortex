# Debug adapters

A debug adapter is a separate program that drives a debugger for Vortex. You install it from its own
project, and `languages.toml` says how to start it for each language.

## Configured adapters

| Language | Adapter | Command Vortex runs | Templates |
| --- | --- | --- | --- |
| Rust | `lldb-dap` | `lldb-dap` | `binary`, `binary with arguments`, `binary (terminal)`, `attach`, `gdbserver attach` |
| C, C++, C3, Zig, Odin | `lldb-dap` | `lldb-dap` | `binary`, `binary with arguments`, `attach`, `gdbserver attach` |
| Go | Delve | `dlv` | `source`, `binary`, `test`, `attach`, `core` |
| JavaScript, TypeScript | js-debug | `js-debug-dap` | `source`, `attach` |
| C# | netcoredbg | `netcoredbg` | `launch`, `attach` |

Vortex looks for the command on your `PATH`. To check what it finds for a language, run:

```sh
vx --health rust
```

The output has a `Configured debug adapter` entry with the path, or says that the command is not
found.

## Installing

### lldb-dap

`lldb-dap` is part of LLVM 18 and later (before 18 it is called `lldb-vscode`).

- On Linux, install your distribution's `lldb` package. Debian and Ubuntu name the program
  `lldb-dap-18`: link it under the name `lldb-dap` in a folder on your `PATH`.
- On macOS, the Xcode command line tools have it (`xcrun -f lldb-dap` prints where), as does
  Homebrew's `llvm`.

```sh
ln -s "$(command -v lldb-dap-18)" ~/.local/bin/lldb-dap
```

On Linux, attaching to a process that is not your child needs `/proc/sys/kernel/yama/ptrace_scope`
set to `0`, or root.

For readable Rust values (`String`, `Vec`, `Option`), load the formatters that `rust-lldb` loads
from `~/.lldbinit`, which `lldb-dap` reads. Replace `SYSROOT` with what `rustc --print sysroot`
prints:

```text
command script import SYSROOT/lib/rustlib/etc/lldb_lookup.py
command source SYSROOT/lib/rustlib/etc/lldb_commands
```

Without them a `String` shows as a structure that you can open down to its bytes.

### Delve

Install [Delve](https://github.com/go-delve/delve), which provides `dlv`:

```sh
go install github.com/go-delve/delve/cmd/dlv@latest
```

### js-debug

js-debug is the JavaScript debugger of VS Code. Download `js-debug-dap-vVERSION.tar.gz` from [its
releases](https://github.com/microsoft/vscode-js-debug/releases) and extract it. Then either put a
script named `js-debug-dap` on your `PATH`:

```sh
#!/bin/sh
exec node /path/to/js-debug/src/dapDebugServer.js "$@"
```

or point the command at `node` in your `languages.toml`, as in [Replacing a
configuration](#replacing-a-configuration).

For TypeScript, give the template the `.ts` file. js-debug runs the compiled file that it finds for
it in your workspace, through its source map, so `tsconfig.json` needs `"sourceMap": true`. Without
compiled files, Node 22.18 or later runs the `.ts` file itself. The `attach` template connects to
`node --inspect`, on port 9229 by default.

### netcoredbg

Install [netcoredbg](https://github.com/Samsung/netcoredbg) and put `netcoredbg` on your `PATH`. The
`launch` template takes the path of a `.dll`.

## Templates

A template is one way to start a session: what to ask you, and what to send the adapter. `s` in
[debug mode](debug-mode.md) lists them. `vx --debug` chooses one for you (see
[Debugging](README.md#vx---debug)).

The `binary (terminal)` template runs the program in an external terminal, set by
[`[editor.terminal]`](../../reference/configuration.md#editorterminal) `command`. By default it is a
tmux or WezTerm split when Vortex runs in one. Without a command, Vortex says
`No external terminal defined ([editor.terminal] command)`. The terminal panel of the editor is not
used.

Vortex does not read `launch.json`. Templates are its launch configurations.

## Replacing a configuration

A `[language.debugger]` table in your `languages.toml` (see
[Languages](../../reference/languages.md)) replaces the whole default configuration of that
language, templates included. Give `name`, `transport` and `templates`, and copy any template of the
default that you want to keep. This configuration runs js-debug through `node`:

```toml
[[language]]
name = "javascript"

[language.debugger]
name = "js-debug-dap"
transport = "tcp"
command = "node"
args = ["/path/to/js-debug/src/dapDebugServer.js"]
port-arg = "{} 127.0.0.1"

[[language.debugger.templates]]
name = "source"
request = "launch"
takes = "source"
completion = [{ name = "main", completion = "filename", default = "index.js" }]
args = { type = "pwa-node", program = "{0}", skipFiles = ["<node_internals>/**"], __workspaceFolder = "${workspaceFolder}" }

[[language.debugger.templates]]
name = "attach"
request = "attach"
completion = [{ name = "port of node --inspect", default = "9229" }]
args = { type = "pwa-node", port = "{0}", address = "127.0.0.1", skipFiles = ["<node_internals>/**"], __workspaceFolder = "${workspaceFolder}" }
```

Write the same for `typescript`. js-debug needs `type = "pwa-node"`, and without `__workspaceFolder`
breakpoints in TypeScript sources take effect only after the code has run.

A configuration in a project's `.vortex/languages.toml` is read only when you [trust the
workspace](../workspace-trust.md).

### Options

| Key | What it is |
| --- | --- |
| `name` | The adapter's name, shown in the picker |
| `transport` | `stdio`, or `tcp` |
| `command`, `args` | The program that runs the adapter |
| `port-arg` | For `tcp`: the arguments that give the adapter its port, with `{}` for the port Vortex picks. They are split at spaces |
| `templates` | The ways to start a session |
| `std-paths` | Parts of a source path that mark the language's runtime, for [playback](playback.md#what-playback-follows) |
| `lib-paths` | Parts of a source path that mark a library |
| `own-paths` | Absolute folders that hold your code, instead of the workspace and the program's folders |
| `capabilities` | DAP capabilities to assume, over what the adapter announces |
| `thread-commands` | How to [freeze a thread](playback.md#freezing-threads-and-running-one-alone) through the debugger's console: `freeze`, `thaw` and `done` |
| `quirks` | `{ absolute-paths = true }`: the adapter is sent `program`, `cwd` and the file and folder answers as absolute paths, taken from the working directory, even when they do not exist. An unknown quirk is refused |

```toml
[[language]]
name = "rust"

[language.debugger]
name = "lldb-dap"
transport = "stdio"
command = "lldb-dap"
own-paths = ["/home/me/work/app/server"]
thread-commands = { freeze = "`script print(lldb.debugger.GetSelectedTarget().GetProcess().GetThreadByID({thread}).Suspend())", thaw = "`script print(lldb.debugger.GetSelectedTarget().GetProcess().GetThreadByID({thread}).Resume())", done = "True" }

[[language.debugger.templates]]
name = "binary with environment"
request = "launch"
takes = "executable"
completion = [
  { name = "binary", completion = "filename" },
  { name = "greeting", default = "hello" },
]
args = { program = "{0}", env = ["GREETING={1}"] }
```

In `thread-commands`, `freeze` and `thaw` are commands of the debugger's console, with `{thread}`
for the thread's id. They are sent while the program is stopped, and only to an adapter that cannot
run one thread alone. `done` is a text that the answer holds when a command worked; without it any
answer does. The default `lldb-dap` configuration sets all three.

### Templates in detail

| Key | What it is |
| --- | --- |
| `name` | The template's name, shown in the picker and used by `:debug-start` |
| `request` | `launch` or `attach` |
| `completion` | The prompts, in order. Each is a label, or a table with `name`, `default`, and `completion = "filename"` or `"directory"` |
| `args` | The arguments of the `launch` or `attach` request |
| `takes` | `executable` or `source`: what the program is, for `vx --debug` |

In `args`:

- `{0}`, `{1}` and so on are the answers to the prompts, in order. A file or directory answer is
  made absolute. A value that is only digits is sent as a number.
- `${workspaceFolder}` is the root of the workspace.
- In a list, an item that is exactly `{N}` becomes the words of that answer, with quotes grouping
  words. So `args = ["{1}"]` takes a command line of arguments.

A template's `cwd` wins over the editor's working directory. The request and the name of the
template are sent with the arguments, as in a VS Code launch configuration.

## Limitations

- js-debug reports no exit code, so the statusline says `ended` and not `exited`.
- Adapters differ in what they support. Where an adapter lacks something, such as conditional
  breakpoints, exception breakpoints, restarting, running one thread, or reading memory, Vortex says
  so when you ask for it.
