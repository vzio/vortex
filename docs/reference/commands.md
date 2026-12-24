# Commands

There are two kinds of command. **Typed commands** are entered on the command line, which `:` opens;
some of them take arguments and flags. **Bindable commands** take no arguments: a key runs one. Both
can be run from the [command palette](../guide/pickers.md#the-command-palette) (`space ?`), and both
can be [bound to a key](../guide/key-bindings.md).

## Typed commands

A command that ends in `!` does the same as the one without it, and discards or overwrites what
that one would refuse to. `tab` completes names and arguments.

<!-- generated: typed-commands -->

| Command | Short forms | What it does |
| --- | --- | --- |
| `:append-output` |  | Run shell command, appending output after each selection. |
| `:archive` |  | Open the Archive: the history of the repository, played from its first commit, then walked through. |
| `:buffer-close` | `:bc`, `:bclose` | Close the current buffer. |
| `:buffer-close!` | `:bc!`, `:bclose!` | Close the current buffer forcefully, ignoring unsaved changes. |
| `:buffer-close-all` | `:bca`, `:bcloseall` | Close all buffers without quitting. |
| `:buffer-close-all!` | `:bca!`, `:bcloseall!` | Force close all buffers ignoring unsaved changes without quitting. |
| `:buffer-close-others` | `:bco`, `:bcloseother` | Close all buffers but the currently focused one.<br>`--skip-visible`, `-s`: don't close buffers that are visible |
| `:buffer-close-others!` | `:bco!`, `:bcloseother!` | Force close all buffers but the currently focused one.<br>`--skip-visible`, `-s`: don't close buffers that are visible |
| `:buffer-next` | `:bn`, `:bnext` | Goto next buffer. |
| `:buffer-previous` | `:bp`, `:bprev` | Goto previous buffer. |
| `:change-current-directory` | `:cd` | Change the current working directory. |
| `:character-info` | `:char` | Get info about the character under the primary cursor. |
| `:clear-register` |  | Clear given register. If no argument is provided, clear all registers. |
| `:clipboard-paste-after` |  | Paste system clipboard after selections. |
| `:clipboard-paste-before` |  | Paste system clipboard before selections. |
| `:clipboard-paste-replace` |  | Replace selections with content of system clipboard. |
| `:clipboard-yank` |  | Yank main selection into system clipboard. |
| `:clipboard-yank-join` |  | Yank joined selections into system clipboard. A separator can be provided as first argument. Default value is newline. |
| `:codex` |  | Open Codex, a map of the repository. With a path, at that folder or file. |
| `:codex-browse` |  | Open Codex at a package outside the repository: who imports it, which parts of it are used, and all that it offers. Without a name, at the dependencies of the current file. |
| `:config-open` |  | Open the user config.toml file. |
| `:config-open-workspace` |  | Open the workspace config.toml file. |
| `:config-reload` |  | Reload the configuration, the languages and the theme. |
| `:cquit` | `:cq` | Quit with exit code (default 1). Accepts an optional integer exit code (:cq 2). |
| `:cquit!` | `:cq!` | Force quit with exit code (default 1) ignoring unsaved changes. Accepts an optional integer exit code (:cq! 2). |
| `:dashboard` |  | Show the dashboard: the project, its languages and the keys to start with. |
| `:debug-eval` |  | Evaluate an expression in the selected frame of the debug session; the debug console shows the result. |
| `:debug-memory` |  | Show memory of the debugged program in the hex view: at an address (0x7ffee3b4a010), or where an expression's value points; without one, the value under the debug panel's cursor. |
| `:debug-mode` |  | Enter debug mode (the debugger as a video player over the lineline), or leave it. |
| `:debug-remote` | `:dbg-tcp` | Connect to a debug adapter by TCP address and start a debugging session from a given template with given parameters. |
| `:debug-start` | `:dbg` | Start a debug session from a given template with given parameters. |
| `:delete-macro` |  | Delete a saved macro: this file's language's, or else the one for every language. |
| `:earlier` | `:ear` | Jump back to an earlier point in edit history. Accepts a number of steps or a time span. |
| `:echo` |  | Prints the given arguments to the statusline. |
| `:encoding` |  | Set encoding. Based on `https://encoding.spec.whatwg.org`. |
| `:exit` | `:x`, `:xit` | Write changes to disk if the buffer is modified and then quit. Accepts an optional path (:exit some/path.txt).<br>`--no-format`: skip auto-formatting<br>`--no-code-actions`: skip code actions on save |
| `:exit!` | `:x!`, `:xit!` | Force write changes to disk, creating necessary subdirectories, if the buffer is modified and then quit. Accepts an optional path (:exit! some/path.txt).<br>`--no-format`: skip auto-formatting<br>`--no-code-actions`: skip code actions on save |
| `:file-history` |  | List the commits that changed the current file, following renames, like `git log --follow`. |
| `:folio` |  | Show the Folio: what was sent from Codex, with the relations among it. Beside Codex when it is open. |
| `:folio-add` |  | Send to the Folio a file or a symbol (`src/auth.rs > Session > open`); without one, Codex's cursor's item, or the buffer's symbol under the cursor. |
| `:folio-both` |  | Send to the Folio both ends of the relation under Codex's cursor (an entry of the Bibliography and its node). |
| `:folio-clear` |  | Clear the Folio. |
| `:folio-export` |  | Export the Folio document as plain Markdown (diagrams as Mermaid): to a path, by default `<name>.export.md` beside it. |
| `:folio-export!` |  | Like folio-export, replacing an existing file. |
| `:folio-load` |  | Show the diagram block under the cursor of a Folio document in the Folio window, bound to it. |
| `:folio-new` |  | A new Folio document `.vortex/folios/<name>.md`: a heading, the pin and an empty diagram block, written on :w. |
| `:folio-open` |  | Open a Folio document by its name; without one, pick it from the repository's documents. |
| `:folio-remove` |  | Take a card off the Folio: the one under its cursor, or the one at a path. |
| `:folio-repin` |  | Pin the Folio document to HEAD and refresh its snippets, references and diagrams as if written today, once the facts of its diagrams are loaded; again to stop waiting (undoable, written with :w). |
| `:folio-restore` |  | Bring back the Folio as it was before the last clear. |
| `:folio-run` |  | Run the shell block under the cursor of a Folio document (or its selected lines) in a terminal. Never more than that one block. |
| `:folio-run-stop` |  | Stop the Folio run of the focused run terminal, or of the block under the cursor: its whole process group. |
| `:folio-save` |  | Save the Folio window's page as a Folio document `.vortex/folios/<name>.md` (a heading, the pin, the page's diagram block), open it and bind the window to its block. |
| `:folio-save!` |  | Like folio-save, replacing an existing document of that name. |
| `:folio-story` |  | Send to the Folio a symbol with its users, callers, callees or implementations: Codex's cursor's, the Folio's card's, or the buffer's under the cursor. |
| `:folio-unbind` |  | Let the Folio window's document diagram go: the session's Folio comes back. |
| `:format` | `:fmt` | Format the file using an external formatter or language server. |
| `:get-option` | `:get` | Get the current value of a config option. |
| `:git-log` |  | List the commits of HEAD, or of a branch, tag or commit. |
| `:goto` | `:g` | Goto line number (an offset in the hex view: 0x1a4 in hex, 420 in decimal). |
| `:hex` |  | Show the current file in the hex view, or back as text. |
| `:hsplit` | `:hs`, `:sp` | Open the file in a horizontal split. |
| `:hsplit-new` | `:hnew` | Open a scratch buffer in a horizontal split. |
| `:indent-style` |  | Show or set the indentation style: t for tabs, or 1 to 16 for that many spaces. |
| `:insert-output` |  | Run shell command, inserting output before each selection. |
| `:language-themes` |  | Turn the themes of languages (`theme` in languages.toml) on or off. |
| `:later` | `:lat` | Jump to a later point in edit history. Accepts a number of steps or a time span. |
| `:line-ending` |  | Show the line ending of the buffer, or convert the buffer to crlf or lf. |
| `:line-history` |  | List the commits that changed the selected lines, or the cursor's line in normal mode, like `git log -L`. |
| `:log-open` |  | Open the Vortex log file. |
| `:lsp-restart` |  | Restarts the given language servers, or all language servers that are used by the current file if no arguments are supplied |
| `:lsp-stop` |  | Stops the given language servers, or all language servers that are used by the current file if no arguments are supplied |
| `:lsp-workspace-command` |  | Run a workspace command of the language server, or list them. |
| `:macro-watch` |  | Play the macro (of the selected register) step by step, even when macro-speed is 0. With a count, that many times. |
| `:markdown-view` |  | Toggle the Markdown render mode: the buffer rendered as a read-only page, or its source. |
| `:move` | `:mv` | Move the current buffer and its file to a different path. |
| `:move!` | `:mv!` | Move the current buffer and its file to a different path, over a file that exists too, creating necessary directories. |
| `:move-lines-down` |  | Move the lines of the selections down, by one line or by a given count. |
| `:move-lines-up` |  | Move the lines of the selections up, by one line or by a given count. |
| `:new` | `:n` | Create a new scratch buffer. |
| `:noop` |  | Does nothing. |
| `:open` | `:o`, `:edit`, `:e` | Open a file from disk into the current view. |
| `:pipe` | `:\|` | Pipe each selection to the shell command. |
| `:pipe-to` |  | Pipe each selection to the shell command, ignoring output. |
| `:pop-directory` | `:popd` | Change back to the directory remembered last, and take it off the directory stack. |
| `:practice` |  | Practice with exercises that count your keystrokes: each teaches a feature, then you can come back and solve it with fewer keys. Without an argument it continues with the first exercise that is not solved yet. Arguments: a chapter name (its first unsolved exercise), list (pick an exercise), daily (today's five exercises), hint (reveal the next hint), reset (start the exercise again), next, prev, lesson (show or hide the lesson panel). |
| `:primary-clipboard-paste-after` |  | Paste primary clipboard after selections. |
| `:primary-clipboard-paste-before` |  | Paste primary clipboard before selections. |
| `:primary-clipboard-paste-replace` |  | Replace selections with content of system primary clipboard. |
| `:primary-clipboard-yank` |  | Yank main selection into system primary clipboard. |
| `:primary-clipboard-yank-join` |  | Yank joined selections into system primary clipboard. A separator can be provided as first argument. Default value is newline. |
| `:push-directory` | `:pushd` | Remember the current directory on the directory stack and change to another. |
| `:quit` | `:q` | Close the current window. |
| `:quit!` | `:q!` | Force close the current window, ignoring unsaved changes. |
| `:quit-all` | `:qa` | Close all views. |
| `:quit-all!` | `:qa!` | Force close all views ignoring unsaved changes. |
| `:read` | `:r` | Insert the contents of a file into the buffer. |
| `:redraw` |  | Clear and re-render the whole UI |
| `:reflow` |  | Hard-wrap the current selection of lines to a given width. |
| `:reload` | `:rl` | Discard changes and reload from the source file. |
| `:reload-all` | `:rla` | Discard changes and reload all documents from the source files. |
| `:reset-diff-change` | `:diffget`, `:diffg` | Reset the diff change at the cursor position. |
| `:run-shell-command` | `:sh` | Run a shell command in the scratch terminal's shell, as if typed, and focus it. Without a command, just show and focus the scratch terminal. |
| `:save-macro` |  | Save the last recorded macro (or that of the selected register) for this file's language, or with --all for every language. It is then listed in space a.<br>`--all`: save it for every language |
| `:set-language` | `:lang` | Set the language of current buffer (show current language if no value specified). |
| `:set-option` | `:set` | Set a config option at runtime.<br>For example to disable smart case search, use `:set search.smart-case false`. |
| `:set-register` |  | Set contents of the given register. |
| `:shell-popup` | `:!` | Run a shell command and show its output in a popup |
| `:show-clipboard-provider` |  | Show the name of the clipboard provider. |
| `:show-directory` | `:pwd` | Show the current working directory. |
| `:show-directory-stack` |  | Show the directory stack. |
| `:sort` |  | Sort the selections.<br>`--insensitive`, `-i`: sort the ranges case-insensitively<br>`--reverse`, `-r`: sort ranges in reverse order |
| `:terminal` | `:term` | Open a new terminal in a horizontal split. |
| `:terminal-edit-command` |  | In a terminal: edit the command line at the prompt in a buffer below it. |
| `:terminal-next-prompt` |  | In a terminal's normal mode: the next prompt (with a count, that many). |
| `:terminal-prev-prompt` |  | In a terminal's normal mode: the previous prompt (with a count, that many). |
| `:terminal-select-output` |  | In a terminal's normal mode: select the output of the command under the cursor. |
| `:theme` |  | Change the editor theme, or show its name without one. It overrides the themes of languages until :language-themes. |
| `:toggle-inline-blame` |  | Toggle inline git blame, virtual text at the end of lines about the commit that last changed them. |
| `:toggle-option` | `:toggle` | Toggle a config option at runtime.<br>For example to toggle smart case search, use `:toggle search.smart-case`. |
| `:tree-sitter-highlight-name` |  | Display name of tree-sitter highlight scope under the cursor. |
| `:tree-sitter-layers` |  | Display language names of tree-sitter injection layers under the cursor. |
| `:tree-sitter-scopes` |  | Show the kinds of the syntax nodes around the cursor. |
| `:tree-sitter-subtree` | `:ts-subtree` | Display the smallest tree-sitter subtree that spans the primary selection, primarily for debugging queries. |
| `:tutor` |  | Open the tutorial. |
| `:update` | `:u` | Write changes only if the file has been modified.<br>`--no-format`: skip auto-formatting<br>`--no-code-actions`: skip code actions on save |
| `:vortex` |  | Show only the dashboard's vortex, as dashboard-background moves it (off shows it still). |
| `:vsplit` | `:vs` | Open the file in a vertical split. |
| `:vsplit-new` | `:vnew` | Open a scratch buffer in a vertical split. |
| `:vterminal` | `:vterm` | Open a new terminal in a vertical split. |
| `:watch` |  | Watch mode: follow the changes made to the working tree as they happen (an agent at work). Again (or Esc) leaves it and the session goes on recording; then it comes back to it where it was. |
| `:watch-changes` |  | Open the picker of the changes of the watch session, the newest first. Enter goes to the change. |
| `:watch-clear` |  | Forget the changes of the watch session, and stop it if it is running. |
| `:watch-stop` |  | Stop the watch session. Its changes stay marked until :watch-clear. |
| `:workspace-exclude` |  | Never trust the current workspace, and never ask about it. |
| `:workspace-trust` |  | Trust the current workspace: use its local configuration, language servers and git filters. |
| `:workspace-untrust` |  | Revoke the current workspace's trust grant or exclusion. |
| `:worktrees` | `:wt` | List the worktrees of the repository. Enter changes the working directory to one. |
| `:write` | `:w` | Write changes to disk. Accepts an optional path (:write some/path.txt)<br>`--no-format`: skip auto-formatting<br>`--no-code-actions`: skip code actions on save |
| `:write!` | `:w!` | Force write changes to disk, over a file that exists or changed on disk too, creating necessary subdirectories. Accepts an optional path (:write! some/path.txt)<br>`--no-format`: skip auto-formatting<br>`--no-code-actions`: skip code actions on save |
| `:write-all` | `:wa` | Write changes from all buffers to disk.<br>`--no-format`: skip auto-formatting<br>`--no-code-actions`: skip code actions on save |
| `:write-all!` | `:wa!` | Forcefully write changes from all buffers to disk creating necessary subdirectories.<br>`--no-format`: skip auto-formatting<br>`--no-code-actions`: skip code actions on save |
| `:write-buffer-close` | `:wbc` | Write changes to disk and close the buffer. Accepts an optional path (:write-buffer-close some/path.txt)<br>`--no-format`: skip auto-formatting<br>`--no-code-actions`: skip code actions on save |
| `:write-buffer-close!` | `:wbc!` | Force write changes to disk, over a file that exists or changed on disk too, creating necessary subdirectories, and close the buffer. Accepts an optional path (:write-buffer-close! some/path.txt)<br>`--no-format`: skip auto-formatting<br>`--no-code-actions`: skip code actions on save |
| `:write-quit` | `:wq` | Write changes to disk and close the current window. Accepts an optional path (:wq some/path.txt)<br>`--no-format`: skip auto-formatting<br>`--no-code-actions`: skip code actions on save |
| `:write-quit!` | `:wq!` | Write changes to disk and close the current window forcefully. Accepts an optional path (:wq! some/path.txt)<br>`--no-format`: skip auto-formatting<br>`--no-code-actions`: skip code actions on save |
| `:write-quit-all` | `:wqa`, `:xa` | Write changes from all buffers to disk and close all views.<br>`--no-format`: skip auto-formatting<br>`--no-code-actions`: skip code actions on save |
| `:write-quit-all!` | `:wqa!`, `:xa!` | Forcefully write changes from all buffers to disk, creating necessary subdirectories, and close all views (ignoring unsaved changes).<br>`--no-format`: skip auto-formatting<br>`--no-code-actions`: skip code actions on save |
| `:yank-diagnostic` |  | Yank diagnostic(s) under primary cursor to register, or clipboard by default. Without one, and with inline blame on, yank the full hash of the line's commit |
| `:yank-join` |  | Yank joined selections. A separator can be provided as first argument. Default value is newline. |

<!-- end -->

## Bindable commands

The keys are the default ones. Where no mode is named, a key works in normal and select mode.

<!-- generated: bindable-commands -->

| Command | What it does | Default keys |
| --- | --- | --- |
| `add_newline_above` | Add newline above | `[ space` |
| `add_newline_below` | Add newline below | `] space` |
| `align_selections` | Align selections in column | `&` |
| `align_view_bottom` | Align view bottom | `Zb`, `zb` |
| `align_view_center` | Align view center | `Zc`, `Zz`, `zc`, `zz` |
| `align_view_middle` | Align view middle | `Zm`, `zm` |
| `align_view_top` | Align view top | `Zt`, `zt` |
| `append_char_interactive` | Append an interactively-chosen char |  |
| `append_mode` | Append after selection | `a` |
| `backlinks_picker` | List the links to this file | `space m` |
| `blame_line` | Show the git blame of the current line |  |
| `bookmark_picker` | Open the bookmark picker | `space j` |
| `buffer_picker` | Open buffer picker | `space b` |
| `change_selection` | Change selection | `c` |
| `change_selection_noyank` | Change selection without yanking | `A-c` |
| `changed_file_picker` | Open changed file picker | `space g` |
| `code_action` | Pick an action: the language servers', Vortex's and your saved macros | `space a` |
| `codex_folder` | Open Codex at the folder of the buffer's file | `space V` |
| `codex_view` | Open Codex at the symbol under the cursor (in a Markdown buffer, show the rendered page) | `V` |
| `collapse_selection` | Collapse selection into single cursor | `;` |
| `command_mode` | Enter command mode | `:` |
| `command_palette` | Open command palette | `space ?` |
| `commit_picker` | Open the git commit log picker | `space l` |
| `commit_undo_checkpoint` | Commit changes to new checkpoint | insert: `C-s` |
| `completion` | Invoke completion popup | insert: `C-x` |
| `copy_between_registers` | Copy between two registers |  |
| `copy_selection_on_next_line` | Copy selection on next line | `C` |
| `copy_selection_on_prev_line` | Copy selection on previous line | `A-C` |
| `dap_capture_settings` | Open the debugger's capture settings | debug: `c` |
| `dap_clear_time_labels` | Clear the time-per-line labels | debug: `X` |
| `dap_continue` | Continue program execution |  |
| `dap_disable_exceptions` | Disable exception breakpoints |  |
| `dap_edit_condition` | Edit breakpoint condition on current line | debug: `C` |
| `dap_edit_log` | Edit breakpoint log message on current line | debug: `M` |
| `dap_enable_exceptions` | Enable exception breakpoints |  |
| `dap_evaluate` | Evaluate an expression in the debug console | debug: `x` |
| `dap_fast_forward` | Fast forward until a watched value changes | debug: `f` |
| `dap_faster` | Play faster | debug: `k` |
| `dap_follow_mode` | Cycle what playback steps into: std, lib, own | debug: `e` |
| `dap_freeze_thread` | Freeze or thaw the spectated thread | debug: `z` |
| `dap_launch` | Start a debug session | debug: `s` |
| `dap_live` | Back from rewind to the live position | debug: `p` |
| `dap_memory` | Show the memory of the value under the debug panel's cursor | debug: `m` |
| `dap_next` | Step over | debug: `.` |
| `dap_next_thread` | Spectate the next thread | debug: `>` |
| `dap_pause` | Pause program execution |  |
| `dap_play` | Play or pause the program, line by line (spectator mode) |  |
| `dap_play_step` | One playback step (following std, lib or own code) |  |
| `dap_previous_thread` | Spectate the previous thread | debug: `<` |
| `dap_restart` | Restart debugging session | debug: `R` |
| `dap_rewind_back` | Rewind to the stop before |  |
| `dap_rewind_forward` | Rewind forward, to live at the end |  |
| `dap_run_to_cursor` | Run (or play) to the cursor's line | debug: `r` |
| `dap_slower` | Play slower | debug: `j` |
| `dap_solo_thread` | Only the spectated thread runs during steps (or all do) | debug: `a` |
| `dap_step_in` | Step in | debug: `i` |
| `dap_step_out` | Step out | debug: `o` |
| `dap_switch_stack_frame` | Switch stack frame | debug: `F` |
| `dap_switch_thread` | Switch current thread | debug: `t` |
| `dap_terminate` | End debug session | debug: `S` |
| `dap_toggle_breakpoint` | Toggle breakpoint | debug: `b` |
| `dap_toggle_exceptions` | Stop on exceptions (the adapter's filters), or don't | debug: `E` |
| `dap_variables` | Focus the variables in the debug panel | debug: `V` |
| `dap_watch` | Add a watch expression | debug: `w` |
| `debug_breakpoint_back` | Debug mode: the previous breakpoint hit | debug: `H` |
| `debug_breakpoint_forward` | Debug mode: the next breakpoint (live, at full speed) | debug: `L` |
| `debug_breakpoint_kind` | Debug mode: the breakpoint's type: any thread, main only, sub-threads only | debug: `B` |
| `debug_help` | Debug mode: its keys | debug: `?` |
| `debug_leave` | Leave debug mode (the session goes on) | debug: `esc` |
| `debug_line_back` | Debug mode: the previous line (a recorded stop back) | debug: `h` |
| `debug_line_forward` | Debug mode: the next line (in rewind, the next recorded stop) | debug: `l` |
| `debug_mode` | Enter debug mode: the debugger as a video player | `space G` |
| `debug_next_change` | Debug mode: the next change of the followed variable (or the next match) | debug: `n` |
| `debug_overwrite` | Debug mode: overwrite the program's data, or stop overwriting | debug: `O` |
| `debug_panel` | Show or hide the debug panel | debug: `P` |
| `debug_panel_focus` | Focus the debug panel, or go back to the editor | `C-g`; debug: `C-g`, `tab` |
| `debug_play_pause` | Debug mode: play or pause | debug: `space` |
| `debug_previous_change` | Debug mode: the previous change of the followed variable (or match) | debug: `N` |
| `debug_variable` | Debug mode: show the variable under the cursor in the debug panel (view mode) | debug: `ret` |
| `debug_view` | Debug mode: look around with your own cursor, or follow again | debug: `v` |
| `decrement` | Decrement item under cursor | `C-x` |
| `delete_char_backward` | Delete previous char | insert: `C-h`, `backspace`, `S-backspace` |
| `delete_char_forward` | Delete next char | insert: `C-d`, `del` |
| `delete_selection` | Delete selection | `d` |
| `delete_selection_noyank` | Delete selection without yanking | `A-d` |
| `delete_word_backward` | Delete previous word | insert: `C-w`, `A-backspace` |
| `delete_word_forward` | Delete next word | insert: `A-d`, `A-del` |
| `diagnostics_picker` | Open diagnostic picker | `space d` |
| `earlier` | Move backward in history | `A-u` |
| `ensure_selections_forward` | Ensure all selections face forward | `A-:` |
| `exit_select_mode` | Exit selection mode | select: `esc` |
| `expand_selection` | Expand selection to parent syntax node | `A-o`, `A-up` |
| `extend_char_left` | Extend left | select: `h`, `left` |
| `extend_char_right` | Extend right | select: `l`, `right` |
| `extend_line` | Select current line; if already selected, extend to another line based on the anchor |  |
| `extend_line_above` | Select current line; if already selected, extend to previous line |  |
| `extend_line_below` | Select current line; if already selected, extend to next line | `x` |
| `extend_line_down` | Extend down | select: `gj` |
| `extend_line_up` | Extend up | select: `gk` |
| `extend_next_char` | Extend to next occurrence of char | select: `f` |
| `extend_next_long_word_end` | Extend to end of next long word | select: `E` |
| `extend_next_long_word_start` | Extend to start of next long word | select: `W` |
| `extend_next_sub_word_end` | Extend to end of next sub word |  |
| `extend_next_sub_word_start` | Extend to start of next sub word |  |
| `extend_next_word_end` | Extend to end of next word | select: `e` |
| `extend_next_word_start` | Extend to start of next word | select: `w` |
| `extend_parent_node_end` | Extend to end of the parent node | select: `A-e` |
| `extend_parent_node_start` | Extend to beginning of the parent node | select: `A-b` |
| `extend_prev_char` | Extend to previous occurrence of char | select: `F` |
| `extend_prev_long_word_end` | Extend to end of prev long word |  |
| `extend_prev_long_word_start` | Extend to start of previous long word | select: `B` |
| `extend_prev_sub_word_end` | Extend to end of prev sub word |  |
| `extend_prev_sub_word_start` | Extend to start of previous sub word |  |
| `extend_prev_word_end` | Extend to end of previous word |  |
| `extend_prev_word_start` | Extend to start of previous word | select: `b` |
| `extend_search_next` | Add next search match to selection | select: `n` |
| `extend_search_prev` | Add previous search match to selection | select: `N` |
| `extend_till_char` | Extend till next occurrence of char | select: `t` |
| `extend_till_prev_char` | Extend till previous occurrence of char | select: `T` |
| `extend_to_column` | Extend to column | select: `g\|` |
| `extend_to_file_end` | Extend to file end |  |
| `extend_to_file_start` | Extend to line number `<n>` else file start | select: `gg` |
| `extend_to_first_nonwhitespace` | Extend to first non-blank in line |  |
| `extend_to_last_line` | Extend to last line | select: `ge` |
| `extend_to_line_bounds` | Extend selection to line bounds | `X` |
| `extend_to_line_end` | Extend to line end | select: `end` |
| `extend_to_line_end_newline` | Extend to line end |  |
| `extend_to_line_start` | Extend to line start | select: `home` |
| `extend_to_word` | Extend to a two-character label | select: `gw` |
| `extend_visual_line_down` | Extend down | select: `j`, `down` |
| `extend_visual_line_up` | Extend up | select: `k`, `up` |
| `file_explorer` | Open file explorer in workspace root |  |
| `file_explorer_in_current_buffer_directory` | Open file explorer at current buffer's directory | `space .` |
| `file_explorer_in_current_directory` | Open file explorer at current working directory |  |
| `file_picker` | Open file picker | `space f` |
| `file_picker_in_current_buffer_directory` | Open file picker at current buffer's directory |  |
| `file_picker_in_current_directory` | Open file picker at current working directory | `space F` |
| `find_next_char` | Move to next occurrence of char | normal: `f` |
| `find_prev_char` | Move to previous occurrence of char | normal: `F` |
| `find_till_char` | Move till next occurrence of char | normal: `t` |
| `flip_selections` | Flip selection cursor and anchor | `A-;` |
| `folio_load` | The diagram block under the cursor in the Folio window | `space o` |
| `folio_run` | Run the shell block under the cursor of a Folio document | `space x` |
| `format_selections` | Format selection | `=` |
| `git_diff_view` | Open a side by side git diff of the current file | `space =` |
| `git_diff_view_vsplit` | Open a side by side git diff of the current file in a split | `C-w =`, `space w =` |
| `global_search` | Search all files of the working directory | `space /` |
| `goto_column` | Goto column | normal: `g\|` |
| `goto_declaration` | Goto declaration | `gD` |
| `goto_definition` | Goto definition | `gd` |
| `goto_file` | Goto files/URLs in selections | `gf` |
| `goto_file_end` | Goto file end |  |
| `goto_file_hsplit` | Goto files in selections (hsplit) | `C-w f`, `space w f` |
| `goto_file_start` | Goto line number `<n>` else file start | normal: `gg` |
| `goto_file_vsplit` | Goto files in selections (vsplit) | `C-w F`, `space w F` |
| `goto_first_change` | Goto first change | `[G` |
| `goto_first_diag` | Goto first diagnostic | `[D` |
| `goto_first_nonwhitespace` | Goto first non-blank in line | `gs` |
| `goto_implementation` | Goto implementation | `gi` |
| `goto_last_accessed_file` | Goto last accessed file |  |
| `goto_last_change` | Goto last change | `]G` |
| `goto_last_diag` | Goto last diagnostic | `]D` |
| `goto_last_line` | Goto last line | normal: `ge` |
| `goto_last_modification` | Goto last modification | `g.` |
| `goto_last_modified_file` | Goto last modified file | `gm` |
| `goto_line` | Goto line number &lt;n>, given as a count | `G` |
| `goto_line_end` | Goto line end | normal: `gl`, `end`; select: `gl` |
| `goto_line_end_newline` | Goto newline at line end | insert: `end` |
| `goto_line_start` | Goto line start | normal: `gh`, `home`; select: `gh`; insert: `home` |
| `goto_next_buffer` | Goto next buffer | `gn` |
| `goto_next_change` | Goto next change | `]g` |
| `goto_next_class` | Goto next type definition | `]t` |
| `goto_next_comment` | Goto next comment | `]c` |
| `goto_next_diag` | Goto next diagnostic | `]d` |
| `goto_next_entry` | Goto next data structure entry | `]e` |
| `goto_next_function` | Goto next function | `]f` |
| `goto_next_paragraph` | Goto next paragraph | `]p` |
| `goto_next_parameter` | Goto next parameter | `]a` |
| `goto_next_tabstop` | Goto next snippet placeholder |  |
| `goto_next_test` | Goto next test | `]T` |
| `goto_next_xml_element` | Goto next (X)HTML element | `]x` |
| `goto_prev_change` | Goto previous change | `[g` |
| `goto_prev_class` | Goto previous type definition | `[t` |
| `goto_prev_comment` | Goto previous comment | `[c` |
| `goto_prev_diag` | Goto previous diagnostic | `[d` |
| `goto_prev_entry` | Goto previous data structure entry | `[e` |
| `goto_prev_function` | Goto previous function | `[f` |
| `goto_prev_paragraph` | Goto previous paragraph | `[p` |
| `goto_prev_parameter` | Goto previous parameter | `[a` |
| `goto_prev_tabstop` | Goto previous snippet placeholder |  |
| `goto_prev_test` | Goto previous test | `[T` |
| `goto_prev_xml_element` | Goto previous (X)HTML element | `[x` |
| `goto_previous_buffer` | Goto previous buffer | `gp` |
| `goto_reference` | Goto references | `gr` |
| `goto_type_definition` | Goto type definition | `gy` |
| `goto_window_bottom` | Goto window bottom | `gb` |
| `goto_window_center` | Goto window center | `gc` |
| `goto_window_top` | Goto window top | `gt` |
| `goto_word` | Jump to a two-character label | normal: `gw` |
| `half_page_down` | Move half page down |  |
| `half_page_up` | Move half page up |  |
| `hex_close` | Hex view: stop, or close the view | hex: `esc` |
| `hex_collapse_selection` | Hex view: drop the selection | hex: `;` |
| `hex_first_byte` | Hex view: the first byte | hex: `gg` |
| `hex_goto_offset` | Hex view: go to an offset (a count) | hex: `G` |
| `hex_half_page_down` | Hex view: half a page down | hex: `C-d` |
| `hex_half_page_up` | Hex view: half a page up | hex: `C-u` |
| `hex_help` | Hex view: its keys | hex: `?` |
| `hex_last_byte` | Hex view: the last byte | hex: `ge` |
| `hex_next_byte` | Hex view: the next byte | hex: `l`, `right` |
| `hex_next_match` | Hex view: the next match | hex: `n` |
| `hex_next_row` | Hex view: the next row | hex: `j`, `down` |
| `hex_next_word` | Hex view: the next 4 byte word | hex: `w` |
| `hex_overwrite` | Hex view: overwrite bytes | hex: `i` |
| `hex_page_down` | Hex view: a page down | hex: `C-f`, `pagedown` |
| `hex_page_up` | Hex view: a page up | hex: `C-b`, `pageup` |
| `hex_prev_byte` | Hex view: the previous byte | hex: `h`, `left` |
| `hex_prev_match` | Hex view: the previous match | hex: `N` |
| `hex_prev_row` | Hex view: the previous row | hex: `k`, `up` |
| `hex_prev_word` | Hex view: the previous 4 byte word | hex: `b` |
| `hex_redo` | Hex view: redo | hex: `U` |
| `hex_row_end` | Hex view: the end of the row | hex: `gl`, `end` |
| `hex_row_start` | Hex view: the start of the row | hex: `gh`, `home` |
| `hex_search` | Hex view: search hex bytes or "text" | hex: `/` |
| `hex_select` | Hex view: select bytes, or stop | hex: `v` |
| `hex_switch_bits` | Hex view: hex or bin | hex: `~` |
| `hex_switch_column` | Hex view: the other column | hex: `tab` |
| `hex_undo` | Hex view: undo | hex: `u` |
| `hex_yank` | Hex view: yank as hex text | hex: `y` |
| `history_back` | Go one place back in history, one at a time; a count goes further | `C-o` |
| `history_forward` | Go one place forward in history, after going back; the newest ends the walk |  |
| `history_picker` | Open the history picker: the jumps, newest first | `gA`; hex: `gA` |
| `history_toggle` | Go to the last place in history, and back | `ga`; hex: `ga` |
| `hover` | Show docs for item under cursor | `space k` |
| `hsplit` | Split the window, the new one below | `C-w s`, `C-w C-s`, `space w s`, `space w C-s` |
| `hsplit_new` | Open an empty buffer in a split below | `C-w n s`, `C-w n C-s`, `space w n s`, `space w n C-s` |
| `hsplit_terminal` | New terminal in a horizontal split | `C-w T s`, `C-w T C-s`, `space w T s`, `space w T C-s` |
| `increment` | Increment item under cursor | `C-a` |
| `indent` | Indent selection | `>` |
| `insert_at_line_end` | Insert at end of line | `A` |
| `insert_at_line_start` | Insert at start of line | `I` |
| `insert_char_interactive` | Insert an interactively-chosen char |  |
| `insert_mode` | Insert before selection | `i` |
| `insert_newline` | Insert newline char | insert: `C-j`, `ret` |
| `insert_register` | Insert register | insert: `C-r` |
| `insert_tab` | Insert tab char | insert: `S-tab` |
| `join_selections` | Join lines inside selection | `J` |
| `join_selections_space` | Join lines inside selection and select the inserted spaces | `A-J` |
| `jump_view_down` | Jump to split below | `C-w j`, `C-w C-j`, `C-w down`, `space w j`, `space w C-j`, `space w down` |
| `jump_view_left` | Jump to left split | `C-w h`, `C-w C-h`, `C-w left`, `space w h`, `space w C-h`, `space w left` |
| `jump_view_right` | Jump to right split | `C-w l`, `C-w C-l`, `C-w right`, `space w l`, `space w C-l`, `space w right` |
| `jump_view_up` | Jump to split above | `C-w k`, `C-w up`, `C-w C-k`, `space w k`, `space w up`, `space w C-k` |
| `keep_primary_selection` | Keep primary selection | `,` |
| `keep_selections` | Keep selections matching regex | `K` |
| `kill_to_line_end` | Delete till end of line | insert: `C-k` |
| `kill_to_line_start` | Delete till start of line | insert: `C-u` |
| `last_picker` | Open last picker | `space '` |
| `later` | Move forward in history | `A-U` |
| `line_commit_diff` | Open the diff of the commit that last changed the line | `space O` |
| `line_history` | Open the commits that changed the selected lines | `space L` |
| `lsp_or_syntax_symbol_picker` | Open symbol picker from LSP or syntax information | `space s` |
| `lsp_or_syntax_workspace_symbol_picker` | Open workspace symbol picker from LSP or syntax information | `space S` |
| `make_search_word_bounded` | Make the current search match whole words only |  |
| `markdown_view` | Show the Markdown buffer as a rendered page, or its source again |  |
| `markdown_view_vsplit` | Show the rendered Markdown page in a split beside the buffer | `C-w V`, `space w V` |
| `match_brackets` | Goto matching bracket | `mm` |
| `merge_consecutive_selections` | Merge consecutive selections | `A-_` |
| `merge_selections` | Merge selections | `A-minus` |
| `move_char_left` | Move left | normal: `h`, `left`; insert: `left` |
| `move_char_right` | Move right | normal: `l`, `right`; insert: `right` |
| `move_line_down` | Move down | normal: `gj` |
| `move_line_up` | Move up | normal: `gk` |
| `move_lines_down` | Move selected lines down | `Mj`, `M down` |
| `move_lines_up` | Move selected lines up | `Mk`, `M up` |
| `move_next_long_word_end` | Move to end of next long word | normal: `E` |
| `move_next_long_word_start` | Move to start of next long word | normal: `W` |
| `move_next_sub_word_end` | Move to end of next sub word |  |
| `move_next_sub_word_start` | Move to start of next sub word |  |
| `move_next_word_end` | Move to end of next word | normal: `e` |
| `move_next_word_start` | Move to start of next word | normal: `w` |
| `move_parent_node_end` | Move to end of the parent node | normal: `A-e` |
| `move_parent_node_start` | Move to beginning of the parent node | normal: `A-b` |
| `move_prev_long_word_end` | Move to end of previous long word |  |
| `move_prev_long_word_start` | Move to start of previous long word | normal: `B` |
| `move_prev_sub_word_end` | Move to end of previous sub word |  |
| `move_prev_sub_word_start` | Move to start of previous sub word |  |
| `move_prev_word_end` | Move to end of previous word |  |
| `move_prev_word_start` | Move to start of previous word | normal: `b` |
| `move_selection_left` | Move selections left in the line | `Mh`, `M left` |
| `move_selection_right` | Move selections right in the line | `Ml`, `M right` |
| `move_visual_line_down` | Move down | normal: `j`, `down`; insert: `down` |
| `move_visual_line_up` | Move up | normal: `k`, `up`; insert: `up` |
| `next_bookmark` | Go to the next bookmark | `C-i`, `tab` |
| `no_op` | Do nothing |  |
| `normal_mode` | Enter normal mode | normal: `esc`; select: `v`; insert: `esc` |
| `open_above` | Open new line above selection | `O` |
| `open_below` | Open new line below selection | `o` |
| `page_cursor_down` | Move page and cursor down |  |
| `page_cursor_half_down` | Move page and cursor half down | `C-d`, `Z C-d`, `z C-d`, `Z space`, `z space` |
| `page_cursor_half_up` | Move page and cursor half up | `C-u`, `Z C-u`, `z C-u`, `Z backspace`, `z backspace` |
| `page_cursor_up` | Move page and cursor up |  |
| `page_down` | Move page down | `C-f`, `Z C-f`, `z C-f`, `pagedown`, `Z pagedown`, `z pagedown`; insert: `pagedown` |
| `page_up` | Move page up | `C-b`, `Z C-b`, `z C-b`, `pageup`, `Z pageup`, `z pageup`; insert: `pageup` |
| `paste_after` | Paste after selection | `p` |
| `paste_before` | Paste before selection | `P` |
| `paste_clipboard_after` | Paste clipboard after selections | `space p` |
| `paste_clipboard_before` | Paste clipboard before selections | `space P` |
| `paste_primary_clipboard_after` | Paste primary clipboard after selections |  |
| `paste_primary_clipboard_before` | Paste primary clipboard before selections |  |
| `prev_bookmark` | Go to the previous bookmark | `S-tab` |
| `record_macro` | Record macro | `Q` |
| `redo` | Redo change | `U` |
| `remove_primary_selection` | Remove primary selection | `A-,` |
| `remove_selections` | Remove selections matching regex | `A-K` |
| `rename_symbol` | Rename symbol | `space r` |
| `repeat_last_motion` | Repeat last motion | `A-.` |
| `replace` | Replace with new char | `r` |
| `replace_selections_with_clipboard` | Replace selections by clipboard content | `space R` |
| `replace_selections_with_primary_clipboard` | Replace selections by primary clipboard |  |
| `replace_with_yanked` | Replace with yanked text | `R` |
| `replay_macro` | Replay macro | `q` |
| `rerun_last_command` | Rerun the scratch terminal's last command, the focus staying where it is | `C-T`; insert: `C-T` |
| `reverse_selection_contents` | Reverse selection contents |  |
| `rotate_selection_contents_backward` | Rotate selection contents backward | `A-(` |
| `rotate_selection_contents_forward` | Rotate selection contents forward | `A-)` |
| `rotate_selections_backward` | Rotate selections backward | `(` |
| `rotate_selections_first` | Make the first selection your primary one |  |
| `rotate_selections_forward` | Rotate selections forward | `)` |
| `rotate_selections_last` | Make the last selection your primary one |  |
| `rotate_view` | Goto next window | `C-w w`, `C-w C-w`, `space w w`, `space w C-w` |
| `rotate_view_reverse` | Goto previous window |  |
| `rsearch` | Reverse search for regex pattern | `?`, `Z?`, `z?` |
| `scroll_down` | Scroll view down | `Zj`, `zj`, `Z down`, `z down` |
| `scroll_up` | Scroll view up | `Zk`, `zk`, `Z up`, `z up` |
| `search` | Search for regex pattern | `/`, `Z/`, `z/` |
| `search_next` | Select next search match | normal: `n`, `Zn`, `zn`; select: `Zn`, `zn` |
| `search_prev` | Select previous search match | normal: `N`, `ZN`, `zN`; select: `ZN`, `zN` |
| `search_selection` | Use current selection as search pattern | `A-*` |
| `search_selection_detect_word_boundaries` | Use current selection as the search pattern, matching whole words | `*` |
| `select_all` | Select whole document | `%` |
| `select_all_children` | Select all children of the current node | `A-I`, `S-A-down` |
| `select_all_siblings` | Select all siblings of the current node | `A-a` |
| `select_line_above` | Select current line; if already selected, extend or shrink line above based on the anchor |  |
| `select_line_below` | Select current line; if already selected, extend or shrink line below based on the anchor |  |
| `select_mode` | Enter selection extend mode | normal: `v` |
| `select_next_sibling` | Select next sibling in the syntax tree | `A-n`, `A-right` |
| `select_prev_sibling` | Select previous sibling in the syntax tree | `A-p`, `A-left` |
| `select_references_to_symbol_under_cursor` | Select symbol references | `space h` |
| `select_regex` | Select all regex matches inside selections | `s` |
| `select_register` | Select register | `"` |
| `select_textobject_around` | Select around object | `ma` |
| `select_textobject_inner` | Select inside object | `mi` |
| `shell_append_output` | Append shell command output after selections | `A-!` |
| `shell_insert_output` | Insert shell command output before selections | `!` |
| `shell_keep_pipe` | Filter selections with shell predicate | `$` |
| `shell_pipe` | Pipe selections through shell command | `\|` |
| `shell_pipe_to` | Pipe selections into shell command ignoring output | `A-\|` |
| `shrink_selection` | Shrink selection to previously expanded syntax node | `A-i`, `A-down` |
| `shrink_to_line_bounds` | Shrink selection to line bounds | `A-x` |
| `signature_help` | Show signature help |  |
| `smart_tab` | Insert tab if there is only whitespace before every cursor; otherwise move past the syntax node | insert: `tab` |
| `split_selection` | Split selections on regex matches | `S` |
| `split_selection_on_newline` | Split selection on newlines | `A-s` |
| `surround_add` | Surround add | `ms` |
| `surround_delete` | Surround delete | `md` |
| `surround_replace` | Surround replace | `mr` |
| `suspend` | Suspend and return to shell | `C-z` |
| `swap_view_down` | Swap with split below | `C-w J`, `space w J` |
| `swap_view_left` | Swap with left split | `C-w H`, `space w H` |
| `swap_view_right` | Swap with right split | `C-w L`, `space w L` |
| `swap_view_up` | Swap with split above | `C-w K`, `space w K` |
| `switch_case` | Switch (toggle) case | `~` |
| `switch_to_lowercase` | Switch to lowercase | `` ` `` |
| `switch_to_uppercase` | Switch to uppercase | `` A-` `` |
| `symbol_picker` | Open symbol picker |  |
| `syntax_symbol_picker` | Open symbol picker from syntax information |  |
| `syntax_workspace_symbol_picker` | Open workspace symbol picker from syntax information |  |
| `terminal_edit_command` | Terminal: edit the command line at the prompt in a buffer |  |
| `terminal_next_prompt` | Terminal: the next prompt | `]$` |
| `terminal_prev_prompt` | Terminal: the previous prompt | `[$` |
| `terminal_select_output` | Terminal: select the output of the command under the cursor | `mo` |
| `till_prev_char` | Move till previous occurrence of char | normal: `T` |
| `toggle_block_comments` | Block comment/uncomment selections | `space C` |
| `toggle_bookmark` | Set or remove a bookmark on the cursor's line | `C-s` |
| `toggle_comments` | Comment/uncomment selections | `C-c`, `space c` |
| `toggle_explorer` | Open the file tree at the workspace root, revealing the current file | `space E` |
| `toggle_explorer_root` | Open the file tree at the workspace root | `space e` |
| `toggle_inlay_hints` | Toggle inlay hints | `space H` |
| `toggle_inline_blame` | Toggle inline git blame | `space B` |
| `toggle_line_comments` | Line comment/uncomment selections | `space A-c` |
| `toggle_terminal` | Show and focus the scratch terminal, or hide it (its shell keeps running); in a terminal's normal mode, leave it | `C-space` |
| `transpose_view` | Transpose splits | `C-w t`, `C-w C-t`, `space w t`, `space w C-t` |
| `trim_selections` | Trim whitespace from selections | `_` |
| `undo` | Undo change | `u` |
| `unindent` | Unindent selection | `<` |
| `vsplit` | Split the window, the new one to the right | `C-w v`, `C-w C-v`, `space w v`, `space w C-v` |
| `vsplit_new` | Open an empty buffer in a split to the right | `C-w n v`, `C-w n C-v`, `space w n v`, `space w n C-v` |
| `vsplit_terminal` | New terminal in a vertical split | `C-w T v`, `C-w T C-v`, `space w T v`, `space w T C-v` |
| `watch_accept` | Watch mode: accept the current change (stage its hunks) | watch: `a` |
| `watch_changes` | Watch mode: the picker of the session's changes | watch: `c` |
| `watch_leave` | Leave watch mode, to edit where you are (the session goes on recording) | watch: `esc` |
| `watch_look` | Watch mode: look around, or follow the changes again | watch: `v` |
| `watch_next_change` | Watch mode: the next change (the newest follows again) | watch: `n` |
| `watch_prev_change` | Watch mode: the previous change | watch: `N` |
| `watch_reject` | Watch mode: reject the current change (revert its lines to before the watch) | watch: `x` |
| `watch_yank` | Watch mode: yank the current change's file:lines to the clipboard | watch: `y` |
| `wclose` | Close window | `C-w q`, `C-w C-q`, `space w q`, `space w C-q` |
| `wonly` | Close windows except current | `C-w o`, `C-w C-o`, `space w o`, `space w C-o` |
| `workspace_diagnostics_picker` | Open workspace diagnostic picker | `space D` |
| `workspace_symbol_picker` | Open workspace symbol picker |  |
| `yank` | Yank selection | `y` |
| `yank_diagnostic` | Yank the diagnostic under the cursor, or else the line's commit hash, to the clipboard | `space i` |
| `yank_joined` | Join and yank selections |  |
| `yank_joined_to_clipboard` | Join and yank selections to clipboard |  |
| `yank_joined_to_primary_clipboard` | Join and yank selections to primary clipboard |  |
| `yank_main_selection_to_clipboard` | Yank main selection to clipboard | `space Y` |
| `yank_main_selection_to_primary_clipboard` | Yank main selection to primary clipboard |  |
| `yank_place` | Yank the file and lines of the selections to the clipboard (src/main.rs:12-14) | `space :` |
| `yank_place_absolute` | Yank the absolute path and lines of the selections to the clipboard |  |
| `yank_place_column` | Yank the file, line and column of the cursors to the clipboard (src/main.rs:42:7) |  |
| `yank_to_clipboard` | Yank selections to clipboard | `space y` |
| `yank_to_primary_clipboard` | Yank selections to primary clipboard |  |

<!-- end -->
