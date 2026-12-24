# Keymap

Every default key, by mode and by menu. [Changing keys](../guide/key-bindings.md) explains how to
bind others, and how the names of keys are written. The keys of [screens and
lists](#screens-and-lists), such as a diff or the file tree, are on their pages.

A key that opens a menu waits for the next key; the menu shows what can follow. In normal mode,
these keys open one:

| Key | Menu |
| --- | --- |
| `g` | [Goto](#goto) |
| `[`, `]` | [Previous and next](#previous-and-next) |
| `m` | [Match](#match) |
| `space` | [Space](#space) |
| `C-w`, `space w` | [Window](#window) |
| `z`, `Z` | [View](#view) |
| `M` | [Move lines](#move-lines) |

## Normal mode

<!-- generated: keys normal -->

**Moving**

| Key | What it does | Command |
| --- | --- | --- |
| `h`, `left` | Move left | `move_char_left` |
| `j`, `down` | Move down | `move_visual_line_down` |
| `k`, `up` | Move up | `move_visual_line_up` |
| `l`, `right` | Move right | `move_char_right` |
| `t` | Move till next occurrence of char | `find_till_char` |
| `f` | Move to next occurrence of char | `find_next_char` |
| `T` | Move till previous occurrence of char | `till_prev_char` |
| `F` | Move to previous occurrence of char | `find_prev_char` |
| `A-.` | Repeat last motion | `repeat_last_motion` |
| `home` | Goto line start | `goto_line_start` |
| `end` | Goto line end | `goto_line_end` |
| `w` | Move to start of next word | `move_next_word_start` |
| `b` | Move to start of previous word | `move_prev_word_start` |
| `e` | Move to end of next word | `move_next_word_end` |
| `W` | Move to start of next long word | `move_next_long_word_start` |
| `B` | Move to start of previous long word | `move_prev_long_word_start` |
| `E` | Move to end of next long word | `move_next_long_word_end` |
| `G` | Goto line number &lt;n>, given as a count | `goto_line` |
| `C-b`, `pageup` | Move page up | `page_up` |
| `C-f`, `pagedown` | Move page down | `page_down` |
| `C-u` | Move page and cursor half up | `page_cursor_half_up` |
| `C-d` | Move page and cursor half down | `page_cursor_half_down` |

**History and bookmarks**

| Key | What it does | Command |
| --- | --- | --- |
| `C-i`, `tab` | Go to the next bookmark | `next_bookmark` |
| `S-tab` | Go to the previous bookmark | `prev_bookmark` |
| `C-o` | Go one place back in history, one at a time; a count goes further | `history_back` |
| `C-s` | Set or remove a bookmark on the cursor's line | `toggle_bookmark` |

**Changing text**

| Key | What it does | Command |
| --- | --- | --- |
| `r` | Replace with new char | `replace` |
| `R` | Replace with yanked text | `replace_with_yanked` |
| `~` | Switch (toggle) case | `switch_case` |
| `` ` `` | Switch to lowercase | `switch_to_lowercase` |
| `` A-` `` | Switch to uppercase | `switch_to_uppercase` |
| `i` | Insert before selection | `insert_mode` |
| `I` | Insert at start of line | `insert_at_line_start` |
| `a` | Append after selection | `append_mode` |
| `A` | Insert at end of line | `insert_at_line_end` |
| `o` | Open new line below selection | `open_below` |
| `O` | Open new line above selection | `open_above` |
| `d` | Delete selection | `delete_selection` |
| `A-d` | Delete selection without yanking | `delete_selection_noyank` |
| `c` | Change selection | `change_selection` |
| `A-c` | Change selection without yanking | `change_selection_noyank` |
| `u` | Undo change | `undo` |
| `U` | Redo change | `redo` |
| `A-u` | Move backward in history | `earlier` |
| `A-U` | Move forward in history | `later` |
| `y` | Yank selection | `yank` |
| `p` | Paste after selection | `paste_after` |
| `P` | Paste before selection | `paste_before` |
| `Q` | Record macro | `record_macro` |
| `q` | Replay macro | `replay_macro` |
| `>` | Indent selection | `indent` |
| `<` | Unindent selection | `unindent` |
| `=` | Format selection | `format_selections` |
| `J` | Join lines inside selection | `join_selections` |
| `A-J` | Join lines inside selection and select the inserted spaces | `join_selections_space` |
| `C-c` | Comment/uncomment selections | `toggle_comments` |
| `"` | Select register | `select_register` |
| `C-a` | Increment item under cursor | `increment` |
| `C-x` | Decrement item under cursor | `decrement` |

**Selecting**

| Key | What it does | Command |
| --- | --- | --- |
| `v` | Enter selection extend mode | `select_mode` |
| `C` | Copy selection on next line | `copy_selection_on_next_line` |
| `A-C` | Copy selection on previous line | `copy_selection_on_prev_line` |
| `s` | Select all regex matches inside selections | `select_regex` |
| `A-s` | Split selection on newlines | `split_selection_on_newline` |
| `A-minus` | Merge selections | `merge_selections` |
| `A-_` | Merge consecutive selections | `merge_consecutive_selections` |
| `S` | Split selections on regex matches | `split_selection` |
| `;` | Collapse selection into single cursor | `collapse_selection` |
| `A-;` | Flip selection cursor and anchor | `flip_selections` |
| `%` | Select whole document | `select_all` |
| `x` | Select current line; if already selected, extend to next line | `extend_line_below` |
| `X` | Extend selection to line bounds | `extend_to_line_bounds` |
| `A-x` | Shrink selection to line bounds | `shrink_to_line_bounds` |
| `K` | Keep selections matching regex | `keep_selections` |
| `A-K` | Remove selections matching regex | `remove_selections` |
| `,` | Keep primary selection | `keep_primary_selection` |
| `A-,` | Remove primary selection | `remove_primary_selection` |
| `&` | Align selections in column | `align_selections` |
| `_` | Trim whitespace from selections | `trim_selections` |
| `(` | Rotate selections backward | `rotate_selections_backward` |
| `)` | Rotate selections forward | `rotate_selections_forward` |
| `A-(` | Rotate selection contents backward | `rotate_selection_contents_backward` |
| `A-)` | Rotate selection contents forward | `rotate_selection_contents_forward` |
| `A-:` | Ensure all selections face forward | `ensure_selections_forward` |

**The syntax tree**

| Key | What it does | Command |
| --- | --- | --- |
| `A-o`, `A-up` | Expand selection to parent syntax node | `expand_selection` |
| `A-i`, `A-down` | Shrink selection to previously expanded syntax node | `shrink_selection` |
| `A-I`, `S-A-down` | Select all children of the current node | `select_all_children` |
| `A-p`, `A-left` | Select previous sibling in the syntax tree | `select_prev_sibling` |
| `A-n`, `A-right` | Select next sibling in the syntax tree | `select_next_sibling` |
| `A-e` | Move to end of the parent node | `move_parent_node_end` |
| `A-b` | Move to beginning of the parent node | `move_parent_node_start` |
| `A-a` | Select all siblings of the current node | `select_all_siblings` |

**Searching**

| Key | What it does | Command |
| --- | --- | --- |
| `/` | Search for regex pattern | `search` |
| `?` | Reverse search for regex pattern | `rsearch` |
| `n` | Select next search match | `search_next` |
| `N` | Select previous search match | `search_prev` |
| `*` | Use current selection as the search pattern, matching whole words | `search_selection_detect_word_boundaries` |
| `A-*` | Use current selection as search pattern | `search_selection` |

**Shell commands**

| Key | What it does | Command |
| --- | --- | --- |
| `\|` | Pipe selections through shell command | `shell_pipe` |
| `A-\|` | Pipe selections into shell command ignoring output | `shell_pipe_to` |
| `!` | Insert shell command output before selections | `shell_insert_output` |
| `A-!` | Append shell command output after selections | `shell_append_output` |
| `$` | Filter selections with shell predicate | `shell_keep_pipe` |

**Everything else**

| Key | What it does | Command |
| --- | --- | --- |
| `V` | Open Codex at the symbol under the cursor (in a Markdown buffer, show the rendered page) | `codex_view` |
| `:` | Enter command mode | `command_mode` |
| `esc` | Enter normal mode | `normal_mode` |
| `C-z` | Suspend and return to shell | `suspend` |
| `C-space` | Show and focus the scratch terminal, or hide it (its shell keeps running); in a terminal's normal mode, leave it | `toggle_terminal` |
| `C-T` | Rerun the scratch terminal's last command, the focus staying where it is | `rerun_last_command` |
| `C-g` | Focus the debug panel, or go back to the editor | `debug_panel_focus` |

<!-- end -->

### Goto

<!-- generated: keys normal g -->

**In the file**

| Key | What it does | Command |
| --- | --- | --- |
| `gg` | Goto line number `<n>` else file start | `goto_file_start` |
| `ge` | Goto last line | `goto_last_line` |
| `g\|` | Goto column | `goto_column` |
| `gh` | Goto line start | `goto_line_start` |
| `gl` | Goto line end | `goto_line_end` |
| `gs` | Goto first non-blank in line | `goto_first_nonwhitespace` |
| `gk` | Move up | `move_line_up` |
| `gj` | Move down | `move_line_down` |
| `gw` | Jump to a two-character label | `goto_word` |

**On the screen**

| Key | What it does | Command |
| --- | --- | --- |
| `gt` | Goto window top | `goto_window_top` |
| `gc` | Goto window center | `goto_window_center` |
| `gb` | Goto window bottom | `goto_window_bottom` |

**LSP**

| Key | What it does | Command |
| --- | --- | --- |
| `gd` | Goto definition | `goto_definition` |
| `gD` | Goto declaration | `goto_declaration` |
| `gy` | Goto type definition | `goto_type_definition` |
| `gr` | Goto references | `goto_reference` |
| `gi` | Goto implementation | `goto_implementation` |

**Files**

| Key | What it does | Command |
| --- | --- | --- |
| `gf` | Goto files/URLs in selections | `goto_file` |
| `gm` | Goto last modified file | `goto_last_modified_file` |
| `gn` | Goto next buffer | `goto_next_buffer` |
| `gp` | Goto previous buffer | `goto_previous_buffer` |

**History**

| Key | What it does | Command |
| --- | --- | --- |
| `ga` | Go to the last place in history, and back | `history_toggle` |
| `gA` | Open the history picker: the jumps, newest first | `history_picker` |
| `g.` | Goto last modification | `goto_last_modification` |

<!-- end -->

### Previous and next

<!-- generated: keys normal [ -->

**Diagnostics and changes**

| Key | What it does | Command |
| --- | --- | --- |
| `[d` | Goto previous diagnostic | `goto_prev_diag` |
| `[D` | Goto first diagnostic | `goto_first_diag` |
| `[g` | Goto previous change | `goto_prev_change` |
| `[G` | Goto first change | `goto_first_change` |

**Syntax**

| Key | What it does | Command |
| --- | --- | --- |
| `[f` | Goto previous function | `goto_prev_function` |
| `[t` | Goto previous type definition | `goto_prev_class` |
| `[a` | Goto previous parameter | `goto_prev_parameter` |
| `[c` | Goto previous comment | `goto_prev_comment` |
| `[e` | Goto previous data structure entry | `goto_prev_entry` |
| `[T` | Goto previous test | `goto_prev_test` |
| `[p` | Goto previous paragraph | `goto_prev_paragraph` |
| `[x` | Goto previous (X)HTML element | `goto_prev_xml_element` |

**Terminal**

| Key | What it does | Command |
| --- | --- | --- |
| `[$` | Terminal: the previous prompt | `terminal_prev_prompt` |

**Lines**

| Key | What it does | Command |
| --- | --- | --- |
| `[ space` | Add newline above | `add_newline_above` |

<!-- end -->

<!-- generated: keys normal ] -->

**Diagnostics and changes**

| Key | What it does | Command |
| --- | --- | --- |
| `]d` | Goto next diagnostic | `goto_next_diag` |
| `]D` | Goto last diagnostic | `goto_last_diag` |
| `]g` | Goto next change | `goto_next_change` |
| `]G` | Goto last change | `goto_last_change` |

**Syntax**

| Key | What it does | Command |
| --- | --- | --- |
| `]f` | Goto next function | `goto_next_function` |
| `]t` | Goto next type definition | `goto_next_class` |
| `]a` | Goto next parameter | `goto_next_parameter` |
| `]c` | Goto next comment | `goto_next_comment` |
| `]e` | Goto next data structure entry | `goto_next_entry` |
| `]T` | Goto next test | `goto_next_test` |
| `]p` | Goto next paragraph | `goto_next_paragraph` |
| `]x` | Goto next (X)HTML element | `goto_next_xml_element` |

**Terminal**

| Key | What it does | Command |
| --- | --- | --- |
| `]$` | Terminal: the next prompt | `terminal_next_prompt` |

**Lines**

| Key | What it does | Command |
| --- | --- | --- |
| `] space` | Add newline below | `add_newline_below` |

<!-- end -->

### Match

<!-- generated: keys normal m -->

| Key | What it does | Command |
| --- | --- | --- |
| `mm` | Goto matching bracket | `match_brackets` |
| `ms` | Surround add | `surround_add` |
| `mr` | Surround replace | `surround_replace` |
| `md` | Surround delete | `surround_delete` |
| `ma` | Select around object | `select_textobject_around` |
| `mi` | Select inside object | `select_textobject_inner` |
| `mo` | Terminal: select the output of the command under the cursor | `terminal_select_output` |

<!-- end -->

### Space

The keys of `space w` are those of the [window menu](#window).

<!-- generated: keys normal space -->

**Files**

| Key | What it does | Command |
| --- | --- | --- |
| `space f` | Open file picker | `file_picker` |
| `space F` | Open file picker at current working directory | `file_picker_in_current_directory` |
| `space e` | Open the file tree at the workspace root | `toggle_explorer_root` |
| `space E` | Open the file tree at the workspace root, revealing the current file | `toggle_explorer` |
| `space V` | Open Codex at the folder of the buffer's file | `codex_folder` |
| `space o` | The diagram block under the cursor in the Folio window | `folio_load` |
| `space x` | Run the shell block under the cursor of a Folio document | `folio_run` |
| `space .` | Open file explorer at current buffer's directory | `file_explorer_in_current_buffer_directory` |
| `space b` | Open buffer picker | `buffer_picker` |
| `space j` | Open the bookmark picker | `bookmark_picker` |
| `space '` | Open last picker | `last_picker` |

**Search**

| Key | What it does | Command |
| --- | --- | --- |
| `space /` | Search all files of the working directory | `global_search` |
| `space s` | Open symbol picker from LSP or syntax information | `lsp_or_syntax_symbol_picker` |
| `space S` | Open workspace symbol picker from LSP or syntax information | `lsp_or_syntax_workspace_symbol_picker` |
| `space d` | Open diagnostic picker | `diagnostics_picker` |
| `space D` | Open workspace diagnostic picker | `workspace_diagnostics_picker` |
| `space m` | List the links to this file | `backlinks_picker` |

**Git**

| Key | What it does | Command |
| --- | --- | --- |
| `space g` | Open changed file picker | `changed_file_picker` |
| `space l` | Open the git commit log picker | `commit_picker` |
| `space L` | Open the commits that changed the selected lines | `line_history` |
| `space =` | Open a side by side git diff of the current file | `git_diff_view` |
| `space B` | Toggle inline git blame | `toggle_inline_blame` |
| `space O` | Open the diff of the commit that last changed the line | `line_commit_diff` |

**LSP**

| Key | What it does | Command |
| --- | --- | --- |
| `space a` | Pick an action: the language servers', Vortex's and your saved macros | `code_action` |
| `space k` | Show docs for item under cursor | `hover` |
| `space r` | Rename symbol | `rename_symbol` |
| `space h` | Select symbol references | `select_references_to_symbol_under_cursor` |
| `space H` | Toggle inlay hints | `toggle_inlay_hints` |
| `space i` | Yank the diagnostic under the cursor, or else the line's commit hash, to the clipboard | `yank_diagnostic` |

**Clipboard**

| Key | What it does | Command |
| --- | --- | --- |
| `space y` | Yank selections to clipboard | `yank_to_clipboard` |
| `space Y` | Yank main selection to clipboard | `yank_main_selection_to_clipboard` |
| `space :` | Yank the file and lines of the selections to the clipboard (src/main.rs:12-14) | `yank_place` |
| `space p` | Paste clipboard after selections | `paste_clipboard_after` |
| `space P` | Paste clipboard before selections | `paste_clipboard_before` |
| `space R` | Replace selections by clipboard content | `replace_selections_with_clipboard` |

**Comments**

| Key | What it does | Command |
| --- | --- | --- |
| `space c` | Comment/uncomment selections | `toggle_comments` |
| `space C` | Block comment/uncomment selections | `toggle_block_comments` |
| `space A-c` | Line comment/uncomment selections | `toggle_line_comments` |

**Windows and debug**

| Key | What it does | Command |
| --- | --- | --- |
| `space G` | Enter debug mode: the debugger as a video player | `debug_mode` |

**Commands**

| Key | What it does | Command |
| --- | --- | --- |
| `space ?` | Open command palette | `command_palette` |

<!-- end -->

### Window

`space w` opens this menu too.

<!-- generated: keys normal C-w -->

**Splits**

| Key | What it does | Command |
| --- | --- | --- |
| `C-w C-s`, `C-w s` | Split the window, the new one below | `hsplit` |
| `C-w C-v`, `C-w v` | Split the window, the new one to the right | `vsplit` |
| `C-w f` | Goto files in selections (hsplit) | `goto_file_hsplit` |
| `C-w F` | Goto files in selections (vsplit) | `goto_file_vsplit` |
| `C-w C-q`, `C-w q` | Close window | `wclose` |
| `C-w C-o`, `C-w o` | Close windows except current | `wonly` |
| `C-w n C-s`, `C-w n s` | Open an empty buffer in a split below | `hsplit_new` |
| `C-w n C-v`, `C-w n v` | Open an empty buffer in a split to the right | `vsplit_new` |
| `C-w T C-s`, `C-w T s` | New terminal in a horizontal split | `hsplit_terminal` |
| `C-w T C-v`, `C-w T v` | New terminal in a vertical split | `vsplit_terminal` |

**Screens**

| Key | What it does | Command |
| --- | --- | --- |
| `C-w V` | Show the rendered Markdown page in a split beside the buffer | `markdown_view_vsplit` |
| `C-w =` | Open a side by side git diff of the current file in a split | `git_diff_view_vsplit` |

**Focus**

| Key | What it does | Command |
| --- | --- | --- |
| `C-w C-w`, `C-w w` | Goto next window | `rotate_view` |
| `C-w C-h`, `C-w h`, `C-w left` | Jump to left split | `jump_view_left` |
| `C-w C-j`, `C-w j`, `C-w down` | Jump to split below | `jump_view_down` |
| `C-w C-k`, `C-w k`, `C-w up` | Jump to split above | `jump_view_up` |
| `C-w C-l`, `C-w l`, `C-w right` | Jump to right split | `jump_view_right` |

**Move**

| Key | What it does | Command |
| --- | --- | --- |
| `C-w C-t`, `C-w t` | Transpose splits | `transpose_view` |
| `C-w H` | Swap with left split | `swap_view_left` |
| `C-w J` | Swap with split below | `swap_view_down` |
| `C-w K` | Swap with split above | `swap_view_up` |
| `C-w L` | Swap with right split | `swap_view_right` |

<!-- end -->

### View

`Z` opens the same menu and keeps it open until `esc`.

<!-- generated: keys normal z -->

**Align**

| Key | What it does | Command |
| --- | --- | --- |
| `zz`, `zc` | Align view center | `align_view_center` |
| `zt` | Align view top | `align_view_top` |
| `zb` | Align view bottom | `align_view_bottom` |
| `zm` | Align view middle | `align_view_middle` |

**Scroll**

| Key | What it does | Command |
| --- | --- | --- |
| `zk`, `z up` | Scroll view up | `scroll_up` |
| `zj`, `z down` | Scroll view down | `scroll_down` |
| `z C-b`, `z pageup` | Move page up | `page_up` |
| `z C-f`, `z pagedown` | Move page down | `page_down` |
| `z C-u`, `z backspace` | Move page and cursor half up | `page_cursor_half_up` |
| `z C-d`, `z space` | Move page and cursor half down | `page_cursor_half_down` |

**Search**

| Key | What it does | Command |
| --- | --- | --- |
| `z/` | Search for regex pattern | `search` |
| `z?` | Reverse search for regex pattern | `rsearch` |
| `zn` | Select next search match | `search_next` |
| `zN` | Select previous search match | `search_prev` |

<!-- end -->

### Move lines

This menu stays open until `esc`.

<!-- generated: keys normal M -->

| Key | What it does | Command |
| --- | --- | --- |
| `Mj`, `M down` | Move selected lines down | `move_lines_down` |
| `Mk`, `M up` | Move selected lines up | `move_lines_up` |
| `Mh`, `M left` | Move selections left in the line | `move_selection_left` |
| `Ml`, `M right` | Move selections right in the line | `move_selection_right` |

<!-- end -->

## Select mode

Select mode has the keys of normal mode, and these do something else: they extend the selection
instead of moving it.

<!-- generated: keys select -->

| Key | What it does | Command |
| --- | --- | --- |
| `h`, `left` | Extend left | `extend_char_left` |
| `j`, `down` | Extend down | `extend_visual_line_down` |
| `k`, `up` | Extend up | `extend_visual_line_up` |
| `l`, `right` | Extend right | `extend_char_right` |
| `t` | Extend till next occurrence of char | `extend_till_char` |
| `f` | Extend to next occurrence of char | `extend_next_char` |
| `T` | Extend till previous occurrence of char | `extend_till_prev_char` |
| `F` | Extend to previous occurrence of char | `extend_prev_char` |
| `home` | Extend to line start | `extend_to_line_start` |
| `end` | Extend to line end | `extend_to_line_end` |
| `w` | Extend to start of next word | `extend_next_word_start` |
| `b` | Extend to start of previous word | `extend_prev_word_start` |
| `e` | Extend to end of next word | `extend_next_word_end` |
| `W` | Extend to start of next long word | `extend_next_long_word_start` |
| `B` | Extend to start of previous long word | `extend_prev_long_word_start` |
| `E` | Extend to end of next long word | `extend_next_long_word_end` |
| `v` | Enter normal mode | `normal_mode` |
| `gg` | Extend to line number `<n>` else file start | `extend_to_file_start` |
| `ge` | Extend to last line | `extend_to_last_line` |
| `g\|` | Extend to column | `extend_to_column` |
| `gk` | Extend up | `extend_line_up` |
| `gj` | Extend down | `extend_line_down` |
| `gw` | Extend to a two-character label | `extend_to_word` |
| `A-e` | Extend to end of the parent node | `extend_parent_node_end` |
| `A-b` | Extend to beginning of the parent node | `extend_parent_node_start` |
| `n` | Add next search match to selection | `extend_search_next` |
| `N` | Add previous search match to selection | `extend_search_prev` |
| `esc` | Exit selection mode | `exit_select_mode` |

<!-- end -->

## Insert mode

A character that is not in this table is inserted.

<!-- generated: keys insert -->

| Key | What it does | Command |
| --- | --- | --- |
| `esc` | Enter normal mode | `normal_mode` |
| `C-s` | Commit changes to new checkpoint | `commit_undo_checkpoint` |
| `C-T` | Rerun the scratch terminal's last command, the focus staying where it is | `rerun_last_command` |
| `C-x` | Invoke completion popup | `completion` |
| `C-r` | Insert register | `insert_register` |
| `C-w`, `A-backspace` | Delete previous word | `delete_word_backward` |
| `A-d`, `A-del` | Delete next word | `delete_word_forward` |
| `C-u` | Delete till start of line | `kill_to_line_start` |
| `C-k` | Delete till end of line | `kill_to_line_end` |
| `C-h`, `backspace`, `S-backspace` | Delete previous char | `delete_char_backward` |
| `C-d`, `del` | Delete next char | `delete_char_forward` |
| `C-j`, `ret` | Insert newline char | `insert_newline` |
| `tab` | Insert tab if there is only whitespace before every cursor; otherwise move past the syntax node | `smart_tab` |
| `S-tab` | Insert tab char | `insert_tab` |
| `up` | Move up | `move_visual_line_up` |
| `down` | Move down | `move_visual_line_down` |
| `left` | Move left | `move_char_left` |
| `right` | Move right | `move_char_right` |
| `pageup` | Move page up | `page_up` |
| `pagedown` | Move page down | `page_down` |
| `home` | Goto line start | `goto_line_start` |
| `end` | Goto newline at line end | `goto_line_end_newline` |

<!-- end -->

## Watch mode

These keys come before those of normal mode while [watch mode](../guide/watch-mode.md) is on.

<!-- generated: keys watch -->

| Key | What it does | Command |
| --- | --- | --- |
| `v` | Watch mode: look around, or follow the changes again | `watch_look` |
| `n` | Watch mode: the next change (the newest follows again) | `watch_next_change` |
| `N` | Watch mode: the previous change | `watch_prev_change` |
| `a` | Watch mode: accept the current change (stage its hunks) | `watch_accept` |
| `x` | Watch mode: reject the current change (revert its lines to before the watch) | `watch_reject` |
| `y` | Watch mode: yank the current change's file:lines to the clipboard | `watch_yank` |
| `c` | Watch mode: the picker of the session's changes | `watch_changes` |
| `esc` | Leave watch mode, to edit where you are (the session goes on recording) | `watch_leave` |

<!-- end -->

## Debug mode

These keys come before those of normal mode while [debug mode](../guide/debugging/debug-mode.md) is
on.

<!-- generated: keys debug -->

**Playback**

| Key | What it does | Command |
| --- | --- | --- |
| `space` | Debug mode: play or pause | `debug_play_pause` |
| `l` | Debug mode: the next line (in rewind, the next recorded stop) | `debug_line_forward` |
| `h` | Debug mode: the previous line (a recorded stop back) | `debug_line_back` |
| `L` | Debug mode: the next breakpoint (live, at full speed) | `debug_breakpoint_forward` |
| `H` | Debug mode: the previous breakpoint hit | `debug_breakpoint_back` |
| `k` | Play faster | `dap_faster` |
| `j` | Play slower | `dap_slower` |
| `p` | Back from rewind to the live position | `dap_live` |
| `f` | Fast forward until a watched value changes | `dap_fast_forward` |
| `r` | Run (or play) to the cursor's line | `dap_run_to_cursor` |
| `e` | Cycle what playback steps into: std, lib, own | `dap_follow_mode` |

**Stepping**

| Key | What it does | Command |
| --- | --- | --- |
| `.` | Step over | `dap_next` |
| `i` | Step in | `dap_step_in` |
| `o` | Step out | `dap_step_out` |

**Threads**

| Key | What it does | Command |
| --- | --- | --- |
| `>` | Spectate the next thread | `dap_next_thread` |
| `<` | Spectate the previous thread | `dap_previous_thread` |
| `t` | Switch current thread | `dap_switch_thread` |
| `F` | Switch stack frame | `dap_switch_stack_frame` |
| `z` | Freeze or thaw the spectated thread | `dap_freeze_thread` |
| `a` | Only the spectated thread runs during steps (or all do) | `dap_solo_thread` |

**View and breakpoints**

| Key | What it does | Command |
| --- | --- | --- |
| `v` | Debug mode: look around with your own cursor, or follow again | `debug_view` |
| `b` | Toggle breakpoint | `dap_toggle_breakpoint` |
| `B` | Debug mode: the breakpoint's type: any thread, main only, sub-threads only | `debug_breakpoint_kind` |
| `C` | Edit breakpoint condition on current line | `dap_edit_condition` |
| `M` | Edit breakpoint log message on current line | `dap_edit_log` |
| `E` | Stop on exceptions (the adapter's filters), or don't | `dap_toggle_exceptions` |

**Session**

| Key | What it does | Command |
| --- | --- | --- |
| `s` | Start a debug session | `dap_launch` |
| `S` | End debug session | `dap_terminate` |
| `R` | Restart debugging session | `dap_restart` |

**Variables**

| Key | What it does | Command |
| --- | --- | --- |
| `ret` | Debug mode: show the variable under the cursor in the debug panel (view mode) | `debug_variable` |
| `n` | Debug mode: the next change of the followed variable (or the next match) | `debug_next_change` |
| `N` | Debug mode: the previous change of the followed variable (or match) | `debug_previous_change` |
| `O` | Debug mode: overwrite the program's data, or stop overwriting | `debug_overwrite` |

**Inspect**

| Key | What it does | Command |
| --- | --- | --- |
| `x` | Evaluate an expression in the debug console | `dap_evaluate` |
| `w` | Add a watch expression | `dap_watch` |
| `V` | Focus the variables in the debug panel | `dap_variables` |
| `m` | Show the memory of the value under the debug panel's cursor | `dap_memory` |
| `c` | Open the debugger's capture settings | `dap_capture_settings` |
| `X` | Clear the time-per-line labels | `dap_clear_time_labels` |

**Panel**

| Key | What it does | Command |
| --- | --- | --- |
| `tab`, `C-g` | Focus the debug panel, or go back to the editor | `debug_panel_focus` |
| `P` | Show or hide the debug panel | `debug_panel` |

**Mode**

| Key | What it does | Command |
| --- | --- | --- |
| `?` | Debug mode: its keys | `debug_help` |
| `esc` | Leave debug mode (the session goes on) | `debug_leave` |

<!-- end -->

## Hex view

These are the keys of the [hex view](../guide/hex-view.md) and of the memory view while it has the
focus, outside overwrite mode. They take [counts](../guide/hex-view.md#counts), and `[keys.hex]`
[changes them](../guide/key-bindings.md#keys-of-the-hex-view).

<!-- generated: keys hex -->

**Move**

| Key | What it does | Command |
| --- | --- | --- |
| `h`, `left` | Hex view: the previous byte | `hex_prev_byte` |
| `l`, `right` | Hex view: the next byte | `hex_next_byte` |
| `j`, `down` | Hex view: the next row | `hex_next_row` |
| `k`, `up` | Hex view: the previous row | `hex_prev_row` |
| `w` | Hex view: the next 4 byte word | `hex_next_word` |
| `b` | Hex view: the previous 4 byte word | `hex_prev_word` |
| `home` | Hex view: the start of the row | `hex_row_start` |
| `end` | Hex view: the end of the row | `hex_row_end` |
| `C-d` | Hex view: half a page down | `hex_half_page_down` |
| `C-u` | Hex view: half a page up | `hex_half_page_up` |
| `C-f`, `pagedown` | Hex view: a page down | `hex_page_down` |
| `C-b`, `pageup` | Hex view: a page up | `hex_page_up` |
| `G` | Hex view: go to an offset (a count) | `hex_goto_offset` |

**Search and select**

| Key | What it does | Command |
| --- | --- | --- |
| `/` | Hex view: search hex bytes or "text" | `hex_search` |
| `n` | Hex view: the next match | `hex_next_match` |
| `N` | Hex view: the previous match | `hex_prev_match` |
| `v` | Hex view: select bytes, or stop | `hex_select` |
| `;` | Hex view: drop the selection | `hex_collapse_selection` |
| `y` | Hex view: yank as hex text | `hex_yank` |

**Overwrite**

| Key | What it does | Command |
| --- | --- | --- |
| `i` | Hex view: overwrite bytes | `hex_overwrite` |
| `u` | Hex view: undo | `hex_undo` |
| `U` | Hex view: redo | `hex_redo` |

**View**

| Key | What it does | Command |
| --- | --- | --- |
| `tab` | Hex view: the other column | `hex_switch_column` |
| `~` | Hex view: hex or bin | `hex_switch_bits` |
| `?` | Hex view: its keys | `hex_help` |
| `esc` | Hex view: stop, or close the view | `hex_close` |

<!-- end -->

After `g`:

<!-- generated: keys hex g -->

| Key | What it does | Command |
| --- | --- | --- |
| `gg` | Hex view: the first byte | `hex_first_byte` |
| `ge` | Hex view: the last byte | `hex_last_byte` |
| `gh` | Hex view: the start of the row | `hex_row_start` |
| `gl` | Hex view: the end of the row | `hex_row_end` |
| `ga` | Go to the last place in history, and back | `history_toggle` |
| `gA` | Open the history picker: the jumps, newest first | `history_picker` |

<!-- end -->

## Screens and lists

Apart from those of the hex view, the keys of a screen or of a list are fixed, and `?` shows them
there. They are listed on its page:

| Where | Page |
| --- | --- |
| Pickers, and the lists that open in normal mode | [Pickers](../guide/pickers.md) |
| Prompts and the command line | [Pickers](../guide/pickers.md#keys-in-a-prompt) |
| Menus, such as completion | [The interface](../guide/interface.md#popups) |
| The dashboard | [Dashboard](../guide/dashboard.md) |
| The file tree | [The file tree](../guide/file-tree.md) |
| History and bookmarks | [History and bookmarks](../guide/history-and-bookmarks.md) |
| A Markdown page | [Render mode](../guide/markdown/render-mode.md) |
| The files that a link can lead to, and backlinks | [Links](../guide/markdown/links.md) |
| A diff | [Diff view](../guide/git/diff-view.md) |
| The commit log, line history and file history | [Commit log](../guide/git/commit-log.md) |
| Lists of changes | [Uncommitted changes](../guide/git/uncommitted-changes.md) |
| Worktrees | [Worktrees](../guide/git/worktrees.md) |
| Terminals | [Terminals](../guide/terminals.md) |
| The debug panel | [The debug panel](../guide/debugging/panel.md) |
| Codex: the Index and the Atlas | [Codex](../guide/codex/README.md) |
| The Archive | [The Archive](../guide/codex/archive.md) |
| A Folio | [Folios](../guide/codex/folios.md) |
