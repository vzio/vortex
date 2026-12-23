# Running commands

In a [Folio document](folio-documents.md), shell blocks can be run where they stand, each in a
terminal of its own. The result appears beside the block, and checklists tick themselves. Use it for
runbooks, setup steps and release checks.

Put the cursor in a shell block and press `space x`. When the command ends, the block says how it
went:

````text
   21  - [x] It builds
   22
   23    ```sh   ok 0.1s · 04:16
   24    cargo build --offline
   25    ```
````

Only the block under the cursor runs, and only when you press the key. Nothing runs when a document
is opened, shown or saved, and there is no command that runs several blocks.

## Keys and commands

| Key | Command | What it does |
| --- | --- | --- |
| `space x` | `:folio-run` | Runs the block under the cursor. With lines of it selected, runs those lines only |
| `r` on the [page](../markdown/render-mode.md) | | Runs the whole block on the reading line |
| | `:folio-run-stop` | Stops the run of the focused terminal, or else of the block under the cursor |
| `esc`, `ga` in the terminal, after the command ended | | Goes back to the window that you ran it from |

A selection that reaches outside the block is refused, and so is running a block that is running
already. A count does nothing.

## Which blocks run

Blocks whose language is `sh`, `bash`, `zsh`, `fish`, `shell` or `console`.

- `bash`, `zsh` and `fish` blocks run in that shell. The others run in the shell of the setting
  `editor.shell`. When the shell is not installed, the result is an error that names it.
- In a `console` block, only the lines that start with `$ ` run, without the `$ `. The others are
  output, and are dimmed.
- The command runs in the root of the repository, or in the folder of the document when there is no
  repository.

The text runs exactly as it is shown. Shell blocks always wrap, whatever `soft-wrap` says, so that
no part of a command is out of sight.

### Characters that you might not see

A command that holds a character outside ASCII, or a control character, asks before it runs:

```text
This command contains characters that may be invisible or look like others:

  U+202E right-to-left override at line 2, column 14
      echo safe <U+202E>txt.sh

Run it?
```

The default answer is to cancel. Invisible characters are also drawn as marks, such as `<U+202E>`,
in the source and on the page.

## The terminal

The command opens in a [terminal](../terminals.md) in a split below, in insert mode, so that you can
answer a program that asks something. It shows the command, then its output, then how it ended:

```text
$ cargo build --offline
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.13s

[ok 0.1s · 04:16]
```

The terminal stays until you close it with `:q`, or run another block of the document. Closing it
while the command runs stops the command. Stopping sends `SIGTERM` to the command and everything it
started, and `SIGKILL` a second later.

## Results

| Result | Meaning |
| --- | --- |
| `⣾ 3.1s` | It is running |
| `ok 1.2s · 12:03` | It ended with exit status 0, at that time |
| `exit 101 · 3.4s · 12:03` | It failed, with that exit status or signal |
| `stopped` | You stopped it |
| `error: fish not found` | It could not start |
| `lines 2-3: ok 0.4s · 12:05` | Only those lines ran |

The title of the document has a summary, such as `runs: 4 ok · 1 failed`.

A result belongs to the text of its block. It is cleared when you edit the block, and dimmed and
marked `(stale)` once a file of the repository has changed since. Results are kept in memory only,
until the document closes.

## Checklists

A task whose item holds shell blocks, its own or those of the tasks below it, is ticked by them:

````markdown
- [ ] build

  ```sh
  cargo build
  ```

- [ ] test
  - [ ] unit

    ```sh
    cargo test --lib
    ```
````

| Its blocks | The box |
| --- | --- |
| All ran in this session, and the last run of each ended with 0 | Checked |
| The last run of one failed | Unchecked |
| One has not run, was stopped or could not start | Left as it is |

The change is an edit of the document: `u` undoes it, and `:w` writes it. Runs of selected lines do
not count, and results marked `(stale)` do. Tasks without blocks are never changed.

The block must be indented like the text of its item. Indented further, it is not a code block in
Markdown and does not run.

## Limitations

- Blocks run only in Folio documents, not in other Markdown files.
- `space x`, `:folio-run` and `:folio-run-stop` work in the source. On the page, use `r`.
- A block always runs on the files as they are, whatever commit the document is pinned to.
