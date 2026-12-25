# Language servers

A language server is a separate program that knows a language. With one, Vortex completes what you
type, shows errors, goes to definitions, renames symbols and more.

Install the server of your language so that its program is in your `PATH`, and open a file. It
starts on its own. In a Python file, with `pyright` installed, typing `gre` shows:

```text
●   4  gre  "gre" is not defined
    ~      greet                     function
           GeneratorExit             class
           GeneratorType             class
           get_protocol_members      function
```

`vx --health python` says which servers a language is set up for and which are found:

```text
Configured language servers:
  ✘ ty: 'ty' not found in $PATH
  ✓ ruff: /home/you/.local/bin/ruff
```

Which servers a language uses, and their settings, are set in
[`languages.toml`](../reference/languages.md#choosing-servers). The built-in servers of each
language are listed in [Language support](../reference/language-support.md).

## Starting and stopping

A server starts when you open a file of its language. All files of one project share it: see
[Project roots](../reference/languages.md#project-roots). Buffers without a file have no server.

| Command | What it does |
| --- | --- |
| `:lsp-restart` | Restarts the servers of the current file, or the ones you name |
| `:lsp-stop` | Stops them. A stopped server stays stopped until you restart it |
| `:lsp-workspace-command` | Lists the commands that the servers offer, and runs the one you choose. With a name, runs it |
| `:log-open` | Opens the log, where a server that fails to start says why |

A program that is not installed is skipped without a message. If a server exits, the message area
says `Language server exited:` and its name. The `spinner` of the statusline turns while a server is
working.

`editor.lsp.enable = false` turns language servers off. In a workspace that is excluded from trust,
or when `editor.workspace-trust.level` is `none` and the workspace is not trusted, no server starts:
see [Workspace trust](workspace-trust.md).

## Keys

| Key | What it does |
| --- | --- |
| `gd`, `gD`, `gy`, `gi` | Goes to the definition, declaration, type definition or implementation |
| `gr` | Goes to the references |
| `space k` | Shows the documentation of the symbol under the cursor |
| `space h` | Selects every use of the symbol in the file |
| `space r` | Renames the symbol |
| `space a` | Lists the code actions |
| `space s`, `space S` | Lists the symbols of the file, or of the workspace |
| `space d`, `space D` | Lists the diagnostics of the file, or of the workspace |
| `]d`, `[d` | Goes to the next or previous diagnostic |
| `]D`, `[D` | Goes to the last or first diagnostic |
| `space i` | Copies the diagnostic under the cursor |
| `C-x` | Opens completion, in insert mode |
| `=` | Formats the selection |

All keys are in the [keymap](../reference/keymap.md).

## Completion

The menu opens by itself in insert mode after two letters of a word, after a character that the
server asks for, such as `.`, and after `/` in a path. `C-x` opens it at any time.

| Key in the menu | What it does |
| --- | --- |
| `tab`, `C-n`, `down` | Next item |
| `S-tab`, `C-p`, `up` | Previous item |
| `C-d`, `pagedown`, `C-u`, `pageup` | Half a page down or up |
| `ret` | Accepts the highlighted item. With none highlighted, starts a new line |
| `C-c` | Closes the menu and takes back the text that it inserted |
| `esc` | Closes the menu, keeps what it inserted and returns to normal mode |

The highlighted item is put into the text while you look at it. If you go on typing, it stays. Its
documentation is shown beside the menu.

Accepting an item can also change other places of the file, such as adding an import.

The menu holds more than what servers offer:

- **Paths.** When the text before the cursor is a path, files and folders are offered. Relative
  paths start at the folder of the file, and `~` and environment variables are expanded.
- **Words.** Words of the open buffers, but for a file over 4 MiB, marked `word`. By default they
  appear once you have typed seven letters of a word, or with `C-x`.
- **Links** in Markdown: see [Links](markdown/links.md#completion).

### Snippets

Some items are snippets, with places to fill in. `tab` in insert mode goes to the next place. See
[Editing](editing.md) for what `tab` does otherwise.

## Signature help

While you type the arguments of a call, a box above the cursor shows the signature, with the current
argument highlighted. It opens when you type a character that the server names, such as `(`, and
when you enter insert mode inside a call. It is taken from the first server that offers it.

```text
 (name: str, times: int = 1) -> str
```

When there are several signatures, `A-p` and `A-n` move between them.

## Documentation

`space k` shows what the servers say about the symbol under the cursor. `C-d` and `C-u` scroll it,
and `A-p` and `A-n` move between the answers of several servers. Any other key closes it.

## Going to definitions and references

With one result, Vortex goes there. With several, a [picker](pickers.md) lists them, with a preview
of each place. `C-o` goes back.

`gr` includes the declaration unless `editor.lsp.goto-reference-include-declaration` is off. In
Markdown, `gd` follows a [link](markdown/links.md).

`gf` and `C-w f` open the target of a document link that a server marks, and otherwise the file or
address under the cursor.

## Diagnostics

Errors and warnings are marked in the gutter and counted in the statusline. The message is drawn
below the line of the cursor, and at the end of the other lines:

```text
●   9  total: int = greet("a")
                    └─Type "str" is not assignable to declared type "int"
                        "str" is not assignable to "int"
●  10  gre  "gre" is not defined
```

Which severities are drawn where is set in
[`[editor.inline-diagnostics]`](../reference/configuration.md#editorinline-diagnostics). A window
that is too narrow draws none below the line.

`space d` lists them, the most severe first:

```text
│   severity source  code                    message
│ > ERROR    Pyright reportAssignmentType    Type "str" is not…
│   ERROR    Pyright reportUndefinedVariable "gre" is not defined
│   WARN     Pyright reportUnusedExpression  Expression value is unused
```

The pickers also list [merge conflicts](git/conflicts.md) and broken [Markdown
links](markdown/links.md). `]d` and `[d` stop at the last and first diagnostic of the file.
`space D` shows the files that the servers have reported on.

## Code actions

`space a` lists the changes that can be made where the cursor or selection is, such as fixes for a
diagnostic. The second column says who offers each one:

```text
Ruff: Fix all auto-fixable problems ruff
Ruff: Organize imports              ruff
```

`ret` applies one. The menu has the keys of the completion menu. Vortex's own actions are in the
same list, marked `built-in`: see [Writing Markdown](markdown/writing.md#actions). Saved
[macros](macros.md) are listed too, marked `macro`. These work without a server.

To see when actions are available, add `code-action-hint` to the
[gutters](../reference/configuration.md#editorgutters) or the
[statusline](../reference/configuration.md#editorstatusline). To run actions on every save, see
[Code actions on save](../reference/languages.md#code-actions-on-save).

## Renaming

`space r` asks for the new name, with the current one filled in, and renames the symbol everywhere
the server finds it.

## Symbols

`space s` lists the symbols of the file, with their kind. `space S` searches the symbols of the
workspace, and asks the server again as you type.

Without a server that offers symbols, both use the [tags queries](../reference/queries/tags.md) of
the language: `space s` reads the current file, and `space S` searches the files of the workspace.
Such a list holds fewer kinds of symbol than a server's.

## Formatting

`:format` formats the file, with the [formatter](../reference/languages.md#formatting) of the
language if it has one, and otherwise with a server. With `auto-format` set for the language, the
same happens when you save.

`=` asks a server to format the selection. It works with one selection at a time, and needs a server
that formats ranges.

## In the text

| What | Setting | By default |
| --- | --- | --- |
| Inlay hints, such as types and parameter names | `display-inlay-hints` | Off |
| Samples beside colour values | `display-color-swatches` | On |
| The other uses of the symbol under the cursor | `auto-document-highlight` | Off |

`space H` turns inlay hints on and off while Vortex runs, in every window. The setting in the
configuration file is not changed.

## Messages from servers

A server can show a message, which appears in the message area, or ask a question, which is shown
with its answers to choose from. It can also ask Vortex to open a file or an address. Reports of
progress are not shown unless `display-progress-messages` is on.

## More than one server

A language can have several servers. A feature that needs one answer, such as renaming, signature
help or formatting, is taken from the first server in the list that offers it. These combine the
answers of all servers:

- diagnostics;
- completion;
- code actions;
- hover, one tab for each;
- going to definitions, declarations, type definitions, implementations and references;
- symbols.

[`only-features` and `except-features`](../reference/languages.md#choosing-servers) say what each
server is used for.

## Settings

| Setting | What it is |
| --- | --- |
| [`[editor.lsp]`](../reference/configuration.md#editorlsp) | Turns servers and each feature on or off |
| [`[editor]`](../reference/configuration.md#editor) | `auto-completion`, `completion-trigger-len`, `preview-completion-insert`, `completion-replace`, `path-completion`, `auto-format` |
| [`[editor.word-completion]`](../reference/configuration.md#editorword-completion) | Completion of words |
| [`[editor.smart-tab]`](../reference/configuration.md#editorsmart-tab) | What `tab` does in insert mode |
| [`[editor.inline-diagnostics]`](../reference/configuration.md#editorinline-diagnostics) | Which diagnostics are drawn in the text |

## Limitations

- Signature help, inlay hints and renaming use one server.
- Code actions on save ask only the first server that offers code actions.
