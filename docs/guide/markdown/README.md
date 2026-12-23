# Markdown

Vortex can show a Markdown file as a formatted page, follow and check the links between your notes,
and help you write lists, tasks and tables. None of it needs a language server.

Open a file from the command line and it shows as a page:

```sh
vx README.md
```

Press `V` for the source and `V` again for the page. In the source, `gd` on a link opens what it
links to, and `ga` comes back.

| Feature | Keys and commands | Page |
| --- | --- | --- |
| The rendered page, with tables, code and diagrams | `V`, `C-w V`, `:markdown-view` | [Render mode](render-mode.md) |
| Following links | `gd`, `ret` on the page | [Links](links.md) |
| Backlinks: the files that link to this one | `space m` | [Links](links.md#backlinks) |
| Completion of note names, paths and headings | `[[`, `](`, `#` | [Links](links.md#completion) |
| Broken links as diagnostics | `]d`, `space d`, `space D` | [Links](links.md#broken-links) |
| Lists, quotes and tasks that continue themselves | `ret`, `o`, `O` | [Writing](writing.md#lists-and-quotes) |
| Toggling a task, making a link | `space a` | [Writing](writing.md#actions) |
| Formatting on save | `:write`, `:format` | [Writing](writing.md#formatting) |

A file is Markdown when its [language](../../reference/languages.md) is `markdown`.

In the source, prose wraps to the window while tables and code blocks keep their lines. See
[Soft wrap](../soft-wrap.md).

A Markdown file can also be a Folio document, which keeps pages of related code with your notes.
On its page you can follow its snippets and run its shell blocks. See
[Folio documents](../codex/folio-documents.md).
