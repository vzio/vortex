//! What a command does, declared with the command: watch mode and debug mode, which hold what
//! would edit, the screens, which have no text to act on, and a terminal's normal mode go by it.
//! None of them knows a command by its name, so a new one can't be forgotten in a list: the table
//! of commands doesn't compile without its answer.

/// What a static command does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Nothing to the text or the cursor: the command line, the palette, a register for the next
    /// command, the watch commands, entering debug mode, the terminals' windows.
    Nothing,
    /// Marks the place, and nothing else.
    Marks,
    /// Acts on the focused terminal's lines.
    Terminal,
    /// Acts on the bytes of the focused hex view.
    Bytes,
    /// Moves the cursor, the selections or the view, or copies: the text stays, and nothing opens.
    Moves,
    /// Moves the focus to another window.
    Focuses,
    /// Searches.
    Searches,
    /// Goes to the next or previous match, which are watch mode's next and previous changes.
    NextMatch,
    /// Enters insert mode where the cursor is.
    Inserts,
    /// Changes the text.
    Edits,
    /// Opens or shows something of the text in the window: a definition, its symbols, a popup
    /// about it.
    OpensHere,
    /// Opens the path under the cursor, which a terminal's lines have too.
    OpensPath,
    /// Opens something of the editor's (a buffer, a picker, a view), or arranges its windows.
    Opens,
    /// Records or plays a macro.
    Macros,
    /// Drives the debugger, or debug mode.
    Debugs,
}

impl Effect {
    /// Whether it is about the windows and the editor, not the text in a window: it runs on a
    /// screen's window too (a file picked opens in the window for documents).
    pub fn acts_on_windows(self) -> bool {
        match self {
            Self::Nothing | Self::Focuses | Self::Opens | Self::Debugs => true,
            Self::Marks
            | Self::Terminal
            | Self::Bytes
            | Self::Moves
            | Self::Searches
            | Self::NextMatch
            | Self::Inserts
            | Self::Edits
            | Self::OpensHere
            | Self::OpensPath
            | Self::Macros => false,
        }
    }
}

/// What a typed command (`:...`) does to the mode that is on. Typing one is meant, so none is
/// held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InMode {
    /// Watch mode ends first.
    Leaves,
    /// Watch mode stays on, and looks around: the command goes to a place.
    Looks,
    /// Watch mode stays as it is: the command is its own.
    Keeps,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::MappableCommand;

    /// The families of commands are named alike: one that says something else of itself than its
    /// name does is a mistake in the table, or badly named.
    #[test]
    fn a_command_does_what_its_name_says() {
        let families: &[(&[&str], Effect, &[&str])] = &[
            (
                &["move_", "extend_", "find_", "till_", "rotate_selections_"],
                Effect::Moves,
                &[
                    "move_lines_up",
                    "move_lines_down",
                    "move_selection_left",
                    "move_selection_right",
                    "extend_search_next",
                    "extend_search_prev",
                ],
            ),
            (&["jump_view_", "rotate_view"], Effect::Focuses, &[]),
            (&["swap_view_"], Effect::Opens, &[]),
            (&["dap_", "debug_"], Effect::Debugs, &["debug_mode"]),
            (&["terminal_"], Effect::Terminal, &[]),
            (&["hex_"], Effect::Bytes, &[]),
            (&["watch_"], Effect::Nothing, &[]),
        ];
        for command in MappableCommand::STATIC_COMMAND_LIST {
            let name = command.name();
            for (prefixes, effect, but) in families {
                if prefixes.iter().any(|prefix| name.starts_with(prefix)) && !but.contains(&name) {
                    assert_eq!(command.effect(), Some(*effect), "{name}");
                }
            }
        }
    }
}
