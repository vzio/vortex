# Languages

`languages.toml` tells Vortex which files belong to which language, and what to use for each: the
tree-sitter grammar, the language servers, the formatter, the debugger and the indentation.
[Language support](language-support.md) lists the languages that are built in.

```toml
# ~/.config/vortex/languages.toml
[[language]]
name = "python"
language-servers = ["pyright", "ruff"]
formatter = { command = "ruff", args = ["format", "-"] }
auto-format = true
```

## Where the file goes

| File | For |
| --- | --- |
| The built-in `languages.toml` | Part of `vx`. You do not edit it |
| `~/.config/vortex/languages.toml` | Your own settings, for every workspace |
| `.vortex/languages.toml` in a workspace | That workspace |

The files are read in this order, and each changes the ones before it. The file of a workspace is
read only when you trust the workspace: see [Workspace trust](../guide/workspace-trust.md). The
workspace is the nearest folder, from the working directory upwards, that holds `.git`, `.svn`,
`.jj` or `.vortex`, or else the working directory itself.

`:config-reload` reads the files again and applies them to the open buffers. A mistake in a file,
such as an unknown key in a language, is reported when Vortex starts, and you can continue with the
built-in configuration by pressing `ret`.

## How your file is merged

Your file holds only what you change.

| Entry | How it is merged |
| --- | --- |
| `[[language]]` | Matched by `name`. Each key that you write replaces that key of the built-in entry, whole |
| `[[grammar]]` | Matched by `name`, in the same way |
| `[language-server.NAME]` | Matched by `NAME`. Each key that you write replaces that key, whole |
| `use-grammars` | The lists are added to the built-in lists |

A key whose value is a table or a list is not merged with the built-in value. If you set
`language-servers`, `file-types` or `indent`, write all of it. If you set `config` of a server that
has a built-in `config`, such as `rust-analyzer` or `gopls`, your table is the whole configuration.

A language entry that you write takes precedence over the built-in ones when both match a file.

## A language

Each language is a `[[language]]` entry.

| Key | Type | Default | What it does |
| --- | --- | --- | --- |
| `name` | string | required | The name of the language, used by `:set-language`, `--health` and the queries |
| `scope` | string | required | A unique name for the syntax, such as `source.rust` |
| `file-types` | list | required | The files of the language: see [File types](#file-types) |
| `shebangs` | list of strings | `[]` | Interpreter names that mark a file without a known file type |
| `roots` | list of globs | `[]` | Files that mark the root of a project: see [Project roots](#project-roots) |
| `language-id` | string | the name | The language identifier sent to language servers |
| `language-servers` | list | `[]` | The language servers: see [Choosing servers](#choosing-servers) |
| `grammar` | string | the name | The name of the tree-sitter grammar |
| `injection-regex` | string | none | Names by which other languages can embed this one: see [Injections](queries/injections.md) |
| `comment-token` or `comment-tokens` | string or list | none | The line comment markers. The first is used to comment a line |
| `block-comment-tokens` | table or list of tables | none | Block comment markers, each `{ start = "/*", end = "*/" }` |
| `indent` | table | 4 columns, tabs | The indentation: see [Indentation](#indentation) |
| `formatter` | table | none | An external formatter: see [Formatting](#formatting) |
| `auto-format` | boolean | `false` | Formats a buffer of the language when you save it |
| `code-actions-on-save` | list of strings | none | Code actions that run when you save: see [Code actions on save](#code-actions-on-save) |
| `debugger` | table | none | The [debug adapter](../guide/debugging/adapters.md) |
| `theme` | string | none | A [theme for this language](themes.md#a-theme-per-language) |
| `text-width` | integer | `editor.text-width` | The width that `:reflow` and soft wrap use |
| `rulers` | list of integers | `editor.rulers` | The columns where a ruler is drawn |
| `soft-wrap` | table | `editor.soft-wrap` | See [Soft wrap](#soft-wrap) |
| `auto-pairs` | boolean or table | `editor.auto-pairs` | Pairs such as `{ "(" = ")" }` |
| `rainbow-brackets` | boolean | `editor.rainbow-brackets` | Colours brackets by depth |
| `path-completion` | boolean | `editor.path-completion` | Completes file names in insert mode |
| `word-completion` | table | `editor.word-completion` | `enable` and `trigger-length` for completion of words |
| `diagnostic-severity` | string | `"hint"` | The lowest severity that is kept: `hint`, `info`, `warning`, `error` or `conflict` |
| `persistent-diagnostic-sources` | list of strings | `[]` | Diagnostic sources whose diagnostics stay while you edit, until the server sends new ones |
| `workspace-lsp-roots` | list of strings | `editor.workspace-lsp-roots` | Folders, relative to the workspace, that are roots of their own |

The settings named `editor.*` are in [Configuration](configuration.md#editor).

`editor.auto-pairs = false` turns auto pairs off for every language. A language cannot turn them
back on.

### File types

`file-types` is a list of two kinds of entry:

```toml
file-types = ["toml", { glob = "Cargo.lock" }, { glob = ".git/config" }]
```

A string is a file extension, without the dot. It does not match a file name that has no extension.
For a whole file name, use `glob`. A glob is matched against the full path, and one that does not
start with `/` or `*/` matches in any folder.

Vortex decides the language of a file in this order:

1. The globs. When several match, the longest glob wins.
2. The extension.
3. The shebang: the interpreter named by a `#!` line. A version number at the end is left out, so
   `python3` matches `python`.

When two languages claim the same extension or shebang, the one in your file wins.
`:set-language NAME` sets the language of the current buffer by hand.

### Project roots

`roots` names files or folders that mark the top of a project, such as `Cargo.toml`. A language
server is started with the outermost folder, between the file and the workspace, that holds one. The
search stops at a folder of `workspace-lsp-roots`. If no folder holds a marker, the workspace is the
root when it is marked by `.git`, `.svn`, `.jj` or `.vortex`.

### Indentation

```toml
indent = { tab-width = 2, unit = "  " }
```

| Key | Type | Default | What it does |
| --- | --- | --- | --- |
| `tab-width` | integer, 1 to 16 | required | The width of a tab character |
| `unit` | string | required | One level of indentation: spaces, or `"\t"` |

This is the value for a file that gives no other answer. An
[`.editorconfig`](configuration.md#settings-that-languages-override) file comes first. After it,
Vortex detects the indentation of the text that is in the file. How a new line is indented is set by
`editor.indent-heuristic` and the language's [indent query](queries/indents.md).

### Soft wrap

A language can set each key of [`[editor.soft-wrap]`](configuration.md#editorsoft-wrap). A key that
you leave out keeps the editor's value.

```toml
soft-wrap = { enable = true, wrap-at-text-width = true }
text-width = 72
```

### Code actions on save

`code-actions-on-save` lists kinds of code action, as language servers name them:

```toml
code-actions-on-save = ["source.organizeImports", "source.fixAll"]
```

The actions run in the order of the list, before formatting, whether or not `auto-format` is on. A
kind also matches the kinds below it, so `source.fixAll` matches `source.fixAll.eslint`. Only the
first server that offers code actions is asked. `:write --no-code-actions` saves without them.

## Choosing servers

`language-servers` is a list of names of [language servers](#a-language-server). The order matters:
a feature that needs one server uses the first in the list that offers it.

```toml
language-servers = [
  { name = "efm-lsp-prettier", only-features = ["format"] },
  "typescript-language-server",
]
```

An entry is a name, or a table with `name` and one of these:

| Key | What it does |
| --- | --- |
| `only-features` | The server is used for these features alone |
| `except-features` | The server is used for everything but these features |

The features are:

```text
format             goto-declaration      goto-definition     goto-type-definition
goto-reference     goto-implementation   signature-help      hover
document-highlight completion            code-action         workspace-command
document-symbols   workspace-symbols     diagnostics         pull-diagnostics
rename-symbol      inlay-hints           document-colors     document-links
call-hierarchy
```

Which features take answers from several servers is in [Language
servers](../guide/language-servers.md#more-than-one-server).

## A language server

Each server is a `[language-server.NAME]` table. Any number of languages can use it.

```toml
[language-server.rust-analyzer.config]
check.command = "clippy"
```

| Key | Type | Default | What it does |
| --- | --- | --- | --- |
| `command` | string | required | The program, a name found in `PATH` or a path |
| `args` | list of strings | `[]` | Its arguments |
| `environment` | table of strings | `{}` | Environment variables to set for it |
| `config` | table | none | The settings of the server: sent when it starts, and when it asks for them |
| `timeout` | integer | `20` | Seconds to wait for an answer to a request |
| `required-root-patterns` | list of globs | none | The server starts only if a file or folder of its root matches one |

A `format` table in `config` is sent with formatting requests as formatting options:

```toml
[language-server.typescript-language-server.config]
format = { semicolons = "insert" }
```

What `config` means is up to the server. See the documentation of the server.

A misspelled key in a server or formatter table is ignored without a message.

## Formatting

```toml
[[language]]
name = "python"
formatter = { command = "ruff", args = ["format", "--stdin-filename", "%{buffer_name}", "-"] }
auto-format = true
```

| Key | Type | Default | What it does |
| --- | --- | --- | --- |
| `command` | string | required | The program |
| `args` | list of strings | `[]` | Its arguments, which may use [expansions](../guide/pickers.md#expansions) |

The formatter reads the text of the buffer from its standard input and writes the result to its
standard output, in UTF-8. It runs in the folder of the file. If it exits with an error, the buffer
is not changed.

`:format` uses the formatter of the language if its program is found, and otherwise a language
server. With `auto-format = true` the same happens on every save, unless `editor.auto-format` is
off. `:write --no-format` saves without it. For Markdown, tables are aligned when there is no
formatter: see [Writing](../guide/markdown/writing.md).

`=` formats the selection with a language server alone. See [Language
servers](../guide/language-servers.md#formatting).

## Debuggers

The `debugger` table of a language describes its debug adapter. Its keys are in [Debug
adapters](../guide/debugging/adapters.md).

## Grammars

A grammar is a compiled tree-sitter parser. It gives highlighting, and everything that the
[queries](queries/README.md) build on it. Each is a `[[grammar]]` entry:

```toml
[[grammar]]
name = "rust"
source = { git = "https://github.com/tree-sitter/tree-sitter-rust", rev = "77a3747266f4d621d0757825e6b11edcbf991ca5" }
```

| Key | Type | What it does |
| --- | --- | --- |
| `name` | string | The name of the grammar, as the parser defines it |
| `source` | table | Where its source is |

`source` takes one of two forms:

| Keys | What it does |
| --- | --- |
| `git`, `rev`, and optionally `subpath` | Fetches the revision from a git repository. `subpath` is the folder of the grammar inside it |
| `path`, and optionally `subpath` | Uses the source in a folder of your machine |

### Fetching and building

```sh
vx --grammar fetch
vx --grammar build
```

`fetch` downloads the sources of the git grammars, and `build` compiles them, which needs a C and
C++ compiler. A grammar is built again only when its source has changed. Add `--strict` to stop with
an error when a grammar fails. `-g` is the short form of `--grammar`.

Both write to `runtime/grammars/` in the first [runtime folder](files.md), which is normally
`~/.config/vortex/runtime`. A workspace's `languages.toml` is used only after you have trusted the
workspace with `:workspace-trust`; a `trusted` pattern in the configuration does not count here.

### Choosing grammars

`use-grammars` limits which grammars are fetched and built, and which languages
`vx --health languages` lists. It goes at the top of the file, before the first `[[language]]`.

```toml
use-grammars = { only = ["rust", "toml"] }
```

```toml
use-grammars = { except = ["yaml"] }
```

The built-in file excludes `wren` and `gemini`, and your `except` adds to that list. Your `only`
replaces the exclusion.

## Adding a language

This adds a language called `myconf`, for files ending in `.myconf`, with the grammar of INI files.

1. Describe the language in `~/.config/vortex/languages.toml`:

   ```toml
   [[language]]
   name = "myconf"
   scope = "source.myconf"
   file-types = ["myconf", { glob = "myconfrc" }]
   comment-token = "#"
   indent = { tab-width = 4, unit = "    " }
   grammar = "ini"
   ```

2. If no built-in grammar fits, add a `[[grammar]]` entry with its `source` and name it in
   `grammar`. Then fetch and build it. To do this for your grammar alone, set
   `use-grammars = { only = ["ini"] }` while you work, with the name of your grammar.

   ```sh
   mkdir -p ~/.config/vortex/runtime/grammars
   vx --grammar fetch
   vx --grammar build
   ```

   The folder must exist before you build a grammar whose source is a `path`.

3. Write queries in `~/.config/vortex/runtime/queries/myconf/`. The folder is named after the
   language, not the grammar. A `highlights.scm` is enough to start:

   ```scheme
   (comment) @comment
   (section_name) @namespace
   (setting_name) @variable.other.member
   (setting_value) @string
   ```

   The names of the nodes come from the grammar. `:tree-sitter-subtree` shows them for the text
   under the cursor. See [Queries](queries/README.md).

4. To use a language server, add this line to the entry of step 1:

   ```toml
   language-servers = ["myconf-ls"]
   ```

   Then describe the server, after the entry:

   ```toml
   [language-server.myconf-ls]
   command = "myconf-language-server"
   args = ["--stdio"]
   ```

5. Check what Vortex finds:

   ```sh
   vx --health myconf
   ```

   The report says whether the servers, the formatter, the parser and the queries are there.

## Limitations

- A `file-types` string does not match a file name without an extension. Use a glob.
- Your `use-grammars` cannot remove a name from the built-in `except` list, except by setting
  `only`.
