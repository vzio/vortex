//! The typable commands (`:write`, `:codex`...): the table of all of them, with their names, help,
//! flags and completion, and running one from the prompt or a key. What each does is in the
//! modules below.
//!
//! Long because the table is one list on purpose: a command is found, and its help written, in one
//! place.

use crate::commands::effect::InMode;
use std::fmt::Write;
use ui::completers::{self, Completer};
use vortex_core::command_line::{Args, Flag, Signature};
use vortex_view::expansion;

use super::*;

mod buffers;
mod clipboard;
mod complete;
mod config;
mod directories;
mod folio;
mod goto;
mod macros;
mod quit;
mod servers;
mod terminal;
mod text;
mod views;
mod watch;
mod write;

pub use buffers::*;
pub(super) use clipboard::*;
pub use complete::*;
pub(crate) use config::*;
pub(crate) use directories::*;
use folio::*;
pub(super) use goto::*;
use macros::*;
pub(super) use quit::*;
use servers::*;
use terminal::*;
use text::*;
use views::*;
use watch::*;
pub use write::*;

use buffers::{hsplit, hsplit_new, open, vsplit, vsplit_new};
use clipboard::{
    paste_clipboard_after, paste_clipboard_before, paste_primary_clipboard_after,
    paste_primary_clipboard_before, replace_selections_with_clipboard,
    replace_selections_with_primary_clipboard, yank_diagnostic, yank_joined,
    yank_joined_to_clipboard, yank_joined_to_primary_clipboard, yank_main_selection_to_clipboard,
    yank_main_selection_to_primary_clipboard,
};
use folio::{folio_load, folio_run};
use terminal::{
    terminal_edit_command, terminal_next_prompt, terminal_prev_prompt, terminal_select_output,
};
use text::{earlier, later, move_lines_down, move_lines_up};
use views::{line_history, markdown_view};
use watch::{debug_mode, watch_changes};

#[derive(Clone)]
pub struct TypableCommand {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub doc: &'static str,
    // params, flags, helper, completer
    pub fun: fn(&mut compositor::Context, Args, PromptEvent) -> anyhow::Result<()>,
    /// What completion methods, if any, does this command have?
    pub completer: CommandCompleter,
    pub signature: Signature,
    /// What it does to the mode that is on.
    pub in_mode: InMode,
}

#[derive(Clone)]
pub struct CommandCompleter {
    // Arguments with specific completion methods based on their position.
    positional_args: &'static [Completer],

    // All remaining arguments will use this completion method, if set.
    var_args: Completer,
}

impl CommandCompleter {
    const fn none() -> Self {
        Self {
            positional_args: &[],
            var_args: completers::none,
        }
    }

    const fn positional(completers: &'static [Completer]) -> Self {
        Self {
            positional_args: completers,
            var_args: completers::none,
        }
    }

    const fn all(completer: Completer) -> Self {
        Self {
            positional_args: &[],
            var_args: completer,
        }
    }

    fn for_argument_number(&self, n: usize) -> &Completer {
        match self.positional_args.get(n) {
            Some(completer) => completer,
            _ => &self.var_args,
        }
    }
}

/// This command accepts a single boolean --skip-visible flag and no positionals.
const BUFFER_CLOSE_OTHERS_SIGNATURE: Signature = Signature {
    positionals: (0, Some(0)),
    flags: &[Flag {
        name: "skip-visible",
        alias: Some('s'),
        doc: "don't close buffers that are visible",
        ..Flag::DEFAULT
    }],
    ..Signature::DEFAULT
};

// TODO: SHELL_SIGNATURE should specify var args for arguments, so that just completers::filename can be used,
// but Signature does not yet allow for var args.

/// This command handles all of its input as-is with no quoting or flags.
pub const SHELL_SIGNATURE: Signature = Signature {
    positionals: (1, Some(2)),
    raw_after: Some(1),
    ..Signature::DEFAULT
};

pub const SHELL_COMPLETER: CommandCompleter = CommandCompleter::positional(&[
    // Command name
    completers::program,
    // Shell argument(s)
    completers::repeating_filenames,
]);

const WRITE_NO_FORMAT_FLAG: Flag = Flag {
    name: "no-format",
    doc: "skip auto-formatting",
    ..Flag::DEFAULT
};

const WRITE_NO_CODE_ACTIONS_FLAG: Flag = Flag {
    name: "no-code-actions",
    doc: "skip code actions on save",
    ..Flag::DEFAULT
};

pub const TYPABLE_COMMAND_LIST: &[TypableCommand] = &[
    TypableCommand {
        name: "exit",
        aliases: &["x", "xit"],
        doc: "Write changes to disk if the buffer is modified and then quit. Accepts an optional path (:exit some/path.txt).",
        fun: exit,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (0, Some(1)),
            flags: &[WRITE_NO_FORMAT_FLAG, WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "exit!",
        aliases: &["x!", "xit!"],
        doc: "Force write changes to disk, creating necessary subdirectories, if the buffer is modified and then quit. Accepts an optional path (:exit! some/path.txt).",
        fun: force_exit,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (0, Some(1)),
            flags: &[WRITE_NO_FORMAT_FLAG, WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "quit",
        aliases: &["q"],
        doc: "Close the current window.",
        fun: quit,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "quit!",
        aliases: &["q!"],
        doc: "Force close the current window, ignoring unsaved changes.",
        fun: force_quit,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "open",
        aliases: &["o", "edit", "e"],
        doc: "Open a file from disk into the current view.",
        fun: open,
        completer: CommandCompleter::all(completers::filename),
        signature: Signature {
            positionals: (1, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "buffer-close",
        aliases: &["bc", "bclose"],
        doc: "Close the current buffer.",
        fun: buffer_close,
        completer: CommandCompleter::all(completers::buffer),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "buffer-close!",
        aliases: &["bc!", "bclose!"],
        doc: "Close the current buffer forcefully, ignoring unsaved changes.",
        fun: force_buffer_close,
        completer: CommandCompleter::all(completers::buffer),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "buffer-close-others",
        aliases: &["bco", "bcloseother"],
        doc: "Close all buffers but the currently focused one.",
        fun: buffer_close_others,
        completer: CommandCompleter::none(),
        signature: BUFFER_CLOSE_OTHERS_SIGNATURE,
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "buffer-close-others!",
        aliases: &["bco!", "bcloseother!"],
        doc: "Force close all buffers but the currently focused one.",
        fun: force_buffer_close_others,
        completer: CommandCompleter::none(),
        signature: BUFFER_CLOSE_OTHERS_SIGNATURE,
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "buffer-close-all",
        aliases: &["bca", "bcloseall"],
        doc: "Close all buffers without quitting.",
        fun: buffer_close_all,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "buffer-close-all!",
        aliases: &["bca!", "bcloseall!"],
        doc: "Force close all buffers ignoring unsaved changes without quitting.",
        fun: force_buffer_close_all,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "buffer-next",
        aliases: &["bn", "bnext"],
        doc: "Goto next buffer.",
        fun: buffer_next,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "buffer-previous",
        aliases: &["bp", "bprev"],
        doc: "Goto previous buffer.",
        fun: buffer_previous,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write",
        aliases: &["w"],
        doc: "Write changes to disk. Accepts an optional path (:write some/path.txt)",
        fun: write,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (0, Some(1)),
            flags: &[WRITE_NO_FORMAT_FLAG, WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write!",
        aliases: &["w!"],
        doc: "Force write changes to disk, over a file that exists or changed on disk too, creating necessary subdirectories. Accepts an optional path (:write! some/path.txt)",
        fun: force_write,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (0, Some(1)),
            flags: &[WRITE_NO_FORMAT_FLAG,WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write-buffer-close",
        aliases: &["wbc"],
        doc: "Write changes to disk and close the buffer. Accepts an optional path (:write-buffer-close some/path.txt)",
        fun: write_buffer_close,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (0, Some(1)),
            flags: &[WRITE_NO_FORMAT_FLAG,WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write-buffer-close!",
        aliases: &["wbc!"],
        doc: "Force write changes to disk, over a file that exists or changed on disk too, creating necessary subdirectories, and close the buffer. Accepts an optional path (:write-buffer-close! some/path.txt)",
        fun: force_write_buffer_close,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (0, Some(1)),
            flags: &[WRITE_NO_FORMAT_FLAG,WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "new",
        aliases: &["n"],
        doc: "Create a new scratch buffer.",
        fun: new_file,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "format",
        aliases: &["fmt"],
        doc: "Format the file using an external formatter or language server.",
        fun: format,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "indent-style",
        aliases: &[],
        doc: "Show or set the indentation style: t for tabs, or 1 to 16 for that many spaces.",
        fun: set_indent_style,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "line-ending",
        aliases: &[],
        #[cfg(not(feature = "unicode-lines"))]
        doc: "Show the line ending of the buffer, or convert the buffer to crlf or lf.",
        #[cfg(feature = "unicode-lines")]
        doc: "Set the document's default line ending. Options: crlf, lf, cr, ff, nel.",
        fun: set_line_ending,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "earlier",
        aliases: &["ear"],
        doc: "Jump back to an earlier point in edit history. Accepts a number of steps or a time span.",
        fun: earlier,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "later",
        aliases: &["lat"],
        doc: "Jump to a later point in edit history. Accepts a number of steps or a time span.",
        fun: later,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write-quit",
        aliases: &["wq"],
        doc: "Write changes to disk and close the current window. Accepts an optional path (:wq some/path.txt)",
        fun: write_quit,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (0, Some(1)),
            flags: &[WRITE_NO_FORMAT_FLAG, WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write-quit!",
        aliases: &["wq!"],
        doc: "Write changes to disk and close the current window forcefully. Accepts an optional path (:wq! some/path.txt)",
        fun: force_write_quit,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (0, Some(1)),
            flags: &[WRITE_NO_FORMAT_FLAG, WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write-all",
        aliases: &["wa"],
        doc: "Write changes from all buffers to disk.",
        fun: write_all,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            flags: &[WRITE_NO_FORMAT_FLAG, WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write-all!",
        aliases: &["wa!"],
        doc: "Forcefully write changes from all buffers to disk creating necessary subdirectories.",
        fun: force_write_all,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            flags: &[WRITE_NO_FORMAT_FLAG, WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write-quit-all",
        aliases: &["wqa", "xa"],
        doc: "Write changes from all buffers to disk and close all views.",
        fun: write_all_quit,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            flags: &[WRITE_NO_FORMAT_FLAG, WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "write-quit-all!",
        aliases: &["wqa!", "xa!"],
        doc: "Forcefully write changes from all buffers to disk, creating necessary subdirectories, and close all views (ignoring unsaved changes).",
        fun: force_write_all_quit,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            flags: &[WRITE_NO_FORMAT_FLAG, WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "quit-all",
        aliases: &["qa"],
        doc: "Close all views.",
        fun: quit_all,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "quit-all!",
        aliases: &["qa!"],
        doc: "Force close all views ignoring unsaved changes.",
        fun: force_quit_all,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "cquit",
        aliases: &["cq"],
        doc: "Quit with exit code (default 1). Accepts an optional integer exit code (:cq 2).",
        fun: cquit,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "cquit!",
        aliases: &["cq!"],
        doc: "Force quit with exit code (default 1) ignoring unsaved changes. Accepts an optional integer exit code (:cq! 2).",
        fun: force_cquit,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "language-themes",
        aliases: &[],
        doc: "Turn the themes of languages (`theme` in languages.toml) on or off.",
        fun: language_themes,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "theme",
        aliases: &[],
        doc: "Change the editor theme, or show its name without one. It overrides the themes of languages until :language-themes.",
        fun: theme,
        completer: CommandCompleter::positional(&[completers::theme]),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "yank-join",
        aliases: &[],
        doc: "Yank joined selections. A separator can be provided as first argument. Default value is newline.",
        fun: yank_joined,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "clipboard-yank",
        aliases: &[],
        doc: "Yank main selection into system clipboard.",
        fun: yank_main_selection_to_clipboard,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "clipboard-yank-join",
        aliases: &[],
        doc: "Yank joined selections into system clipboard. A separator can be provided as first argument. Default value is newline.", // FIXME: current UI can't display long doc.
        fun: yank_joined_to_clipboard,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "primary-clipboard-yank",
        aliases: &[],
        doc: "Yank main selection into system primary clipboard.",
        fun: yank_main_selection_to_primary_clipboard,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "primary-clipboard-yank-join",
        aliases: &[],
        doc: "Yank joined selections into system primary clipboard. A separator can be provided as first argument. Default value is newline.", // FIXME: current UI can't display long doc.
        fun: yank_joined_to_primary_clipboard,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "clipboard-paste-after",
        aliases: &[],
        doc: "Paste system clipboard after selections.",
        fun: paste_clipboard_after,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "clipboard-paste-before",
        aliases: &[],
        doc: "Paste system clipboard before selections.",
        fun: paste_clipboard_before,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "clipboard-paste-replace",
        aliases: &[],
        doc: "Replace selections with content of system clipboard.",
        fun: replace_selections_with_clipboard,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "primary-clipboard-paste-after",
        aliases: &[],
        doc: "Paste primary clipboard after selections.",
        fun: paste_primary_clipboard_after,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "primary-clipboard-paste-before",
        aliases: &[],
        doc: "Paste primary clipboard before selections.",
        fun: paste_primary_clipboard_before,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "primary-clipboard-paste-replace",
        aliases: &[],
        doc: "Replace selections with content of system primary clipboard.",
        fun: replace_selections_with_primary_clipboard,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "show-clipboard-provider",
        aliases: &[],
        doc: "Show the name of the clipboard provider.",
        fun: show_clipboard_provider,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "change-current-directory",
        aliases: &["cd"],
        doc: "Change the current working directory.",
        fun: change_current_directory,
        completer: CommandCompleter::positional(&[completers::directory]),
        signature: Signature {
            positionals: (1, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "show-directory-stack",
        aliases: &[],
        doc: "Show the directory stack.",
        fun: show_directory_stack,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "push-directory",
        aliases: &["pushd"],
        doc: "Remember the current directory on the directory stack and change to another.",
        fun: push_directory,
        completer: CommandCompleter::positional(&[completers::directory]),
        signature: Signature {
            positionals: (1, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "pop-directory",
        aliases: &["popd"],
        doc: "Change back to the directory remembered last, and take it off the directory stack.",
        fun: pop_directory,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "show-directory",
        aliases: &["pwd"],
        doc: "Show the current working directory.",
        fun: show_current_directory,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "encoding",
        aliases: &[],
        doc: "Set encoding. Based on `https://encoding.spec.whatwg.org`.",
        fun: set_encoding,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "character-info",
        aliases: &["char"],
        doc: "Get info about the character under the primary cursor.",
        fun: get_character_info,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "reload",
        aliases: &["rl"],
        doc: "Discard changes and reload from the source file.",
        fun: reload,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "hex",
        aliases: &[],
        doc: "Show the current file in the hex view, or back as text.",
        fun: hex_view,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "reload-all",
        aliases: &["rla"],
        doc: "Discard changes and reload all documents from the source files.",
        fun: reload_all,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "update",
        aliases: &["u"],
        doc: "Write changes only if the file has been modified.",
        fun: update,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            flags: &[WRITE_NO_FORMAT_FLAG, WRITE_NO_CODE_ACTIONS_FLAG],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "lsp-workspace-command",
        aliases: &[],
        doc: "Run a workspace command of the language server, or list them.",
        fun: lsp_workspace_command,
        completer: CommandCompleter::positional(&[completers::lsp_workspace_command]),
        signature: Signature {
            positionals: (0, None),
            raw_after: Some(1),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "lsp-restart",
        aliases: &[],
        doc: "Restarts the given language servers, or all language servers that are used by the current file if no arguments are supplied",
        fun: lsp_restart,
        completer: CommandCompleter::all(completers::configured_language_servers),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "lsp-stop",
        aliases: &[],
        doc: "Stops the given language servers, or all language servers that are used by the current file if no arguments are supplied",
        fun: lsp_stop,
        completer: CommandCompleter::all(completers::active_language_servers),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "tree-sitter-scopes",
        aliases: &[],
        doc: "Show the kinds of the syntax nodes around the cursor.",
        fun: tree_sitter_scopes,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "tree-sitter-highlight-name",
        aliases: &[],
        doc: "Display name of tree-sitter highlight scope under the cursor.",
        fun: tree_sitter_highlight_name,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "tree-sitter-layers",
        aliases: &[],
        doc: "Display language names of tree-sitter injection layers under the cursor.",
        fun: tree_sitter_layers,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "debug-start",
        aliases: &["dbg"],
        doc: "Start a debug session from a given template with given parameters.",
        fun: debug_start,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "debug-remote",
        aliases: &["dbg-tcp"],
        doc: "Connect to a debug adapter by TCP address and start a debugging session from a given template with given parameters.",
        fun: debug_remote,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "debug-eval",
        aliases: &[],
        doc: "Evaluate an expression in the selected frame of the debug session; the debug console shows the result.",
        fun: debug_eval,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (1, Some(1)),
            raw_after: Some(0),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "debug-memory",
        aliases: &[],
        doc: "Show memory of the debugged program in the hex view: at an address (0x7ffee3b4a010), or where an expression's value points; without one, the value under the debug panel's cursor.",
        fun: debug_memory,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, None),
            raw_after: Some(0),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "vsplit",
        aliases: &["vs"],
        doc: "Open the file in a vertical split.",
        fun: vsplit,
        completer: CommandCompleter::all(completers::filename),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "vsplit-new",
        aliases: &["vnew"],
        doc: "Open a scratch buffer in a vertical split.",
        fun: vsplit_new,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "hsplit",
        aliases: &["hs", "sp"],
        doc: "Open the file in a horizontal split.",
        fun: hsplit,
        completer: CommandCompleter::all(completers::filename),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "hsplit-new",
        aliases: &["hnew"],
        doc: "Open a scratch buffer in a horizontal split.",
        fun: hsplit_new,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "tutor",
        aliases: &[],
        doc: "Open the tutorial.",
        fun: tutor,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "dashboard",
        aliases: &[],
        doc: "Show the dashboard: the project, its languages and the keys to start with.",
        fun: dashboard,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "markdown-view",
        aliases: &[],
        doc: "Toggle the Markdown render mode: the buffer rendered as a read-only page, or its source.",
        fun: markdown_view,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "vortex",
        aliases: &[],
        doc: "Show only the dashboard's vortex, as dashboard-background moves it (off shows it still).",
        fun: vortex,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "goto",
        aliases: &["g"],
        doc: "Goto line number (an offset in the hex view: 0x1a4 in hex, 420 in decimal).",
        fun: goto_line_number,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (1, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Looks,
    },
    TypableCommand {
        name: "set-language",
        aliases: &["lang"],
        doc: "Set the language of current buffer (show current language if no value specified).",
        fun: language,
        completer: CommandCompleter::positional(&[completers::language]),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "set-option",
        aliases: &["set"],
        doc: "Set a config option at runtime.\nFor example to disable smart case search, use `:set search.smart-case false`.",
        fun: set_option,
        // TODO: Add support for completion of the options value(s), when appropriate.
        completer: CommandCompleter::positional(&[completers::setting]),
        signature: Signature {
            positionals: (2, Some(2)),
            raw_after: Some(1),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "toggle-option",
        aliases: &["toggle"],
        doc: "Toggle a config option at runtime.\nFor example to toggle smart case search, use `:toggle search.smart-case`.",
        fun: toggle_option,
        completer: CommandCompleter::positional(&[completers::setting]),
        signature: Signature {
            positionals: (1, None),
            raw_after: Some(1),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "toggle-inline-blame",
        aliases: &[],
        doc: "Toggle inline git blame, virtual text at the end of lines about the commit that last changed them.",
        fun: toggle_inline_blame_command,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "get-option",
        aliases: &["get"],
        doc: "Get the current value of a config option.",
        fun: get_option,
        completer: CommandCompleter::positional(&[completers::setting]),
        signature: Signature {
            positionals: (1, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "sort",
        aliases: &[],
        doc: "Sort the selections.",
        fun: sort,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            flags: &[
                Flag {
                    name: "insensitive",
                    alias: Some('i'),
                    doc: "sort the ranges case-insensitively",
                    ..Flag::DEFAULT
                },
                Flag {
                    name: "reverse",
                    alias: Some('r'),
                    doc: "sort ranges in reverse order",
                    ..Flag::DEFAULT
                },
            ],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "reflow",
        aliases: &[],
        doc: "Hard-wrap the current selection of lines to a given width.",
        fun: reflow,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "move-lines-up",
        aliases: &[],
        doc: "Move the lines of the selections up, by one line or by a given count.",
        fun: move_lines_up,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "move-lines-down",
        aliases: &[],
        doc: "Move the lines of the selections down, by one line or by a given count.",
        fun: move_lines_down,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "tree-sitter-subtree",
        aliases: &["ts-subtree"],
        doc: "Display the smallest tree-sitter subtree that spans the primary selection, primarily for debugging queries.",
        fun: tree_sitter_subtree,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "config-reload",
        aliases: &[],
        doc: "Reload the configuration, the languages and the theme.",
        fun: refresh_config,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "config-open",
        aliases: &[],
        doc: "Open the user config.toml file.",
        fun: open_config,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "config-open-workspace",
        aliases: &[],
        doc: "Open the workspace config.toml file.",
        fun: open_workspace_config,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "log-open",
        aliases: &[],
        doc: "Open the Vortex log file.",
        fun: open_log,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "insert-output",
        aliases: &[],
        doc: "Run shell command, inserting output before each selection.",
        fun: insert_output,
        completer: SHELL_COMPLETER,
        signature: SHELL_SIGNATURE,
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "append-output",
        aliases: &[],
        doc: "Run shell command, appending output after each selection.",
        fun: append_output,
        completer: SHELL_COMPLETER,
        signature: SHELL_SIGNATURE,
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "pipe",
        aliases: &["|"],
        doc: "Pipe each selection to the shell command.",
        fun: pipe,
        completer: SHELL_COMPLETER,
        signature: SHELL_SIGNATURE,
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "pipe-to",
        aliases: &[],
        doc: "Pipe each selection to the shell command, ignoring output.",
        fun: pipe_to,
        completer: SHELL_COMPLETER,
        signature: SHELL_SIGNATURE,
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "run-shell-command",
        aliases: &["sh"],
        doc: "Run a shell command in the scratch terminal's shell, as if typed, and focus it. Without a command, just show and focus the scratch terminal.",
        fun: run_shell_command,
        completer: SHELL_COMPLETER,
        signature: Signature {
            positionals: (0, None),
            ..SHELL_SIGNATURE
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "terminal",
        aliases: &["term"],
        doc: "Open a new terminal in a horizontal split.",
        fun: new_terminal,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "vterminal",
        aliases: &["vterm"],
        doc: "Open a new terminal in a vertical split.",
        fun: new_vterminal,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "save-macro",
        aliases: &[],
        doc: "Save the last recorded macro (or that of the selected register) for this file's language, or with --all for every language. It is then listed in space a.",
        fun: save_macro,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (1, None),
            flags: &[Flag {
                name: "all",
                doc: "save it for every language",
                ..Flag::DEFAULT
            }],
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "delete-macro",
        aliases: &[],
        doc: "Delete a saved macro: this file's language's, or else the one for every language.",
        fun: delete_macro,
        completer: CommandCompleter::all(completers::saved_macro),
        signature: Signature {
            positionals: (1, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "macro-watch",
        aliases: &[],
        doc: "Play the macro (of the selected register) step by step, even when macro-speed is 0. With a count, that many times.",
        fun: macro_watch,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "terminal-next-prompt",
        aliases: &[],
        doc: "In a terminal's normal mode: the next prompt (with a count, that many).",
        fun: terminal_next_prompt,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "terminal-prev-prompt",
        aliases: &[],
        doc: "In a terminal's normal mode: the previous prompt (with a count, that many).",
        fun: terminal_prev_prompt,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "terminal-select-output",
        aliases: &[],
        doc: "In a terminal's normal mode: select the output of the command under the cursor.",
        fun: terminal_select_output,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "terminal-edit-command",
        aliases: &[],
        doc: "In a terminal: edit the command line at the prompt in a buffer below it.",
        fun: terminal_edit_command,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "shell-popup",
        aliases: &["!"],
        doc: "Run a shell command and show its output in a popup",
        fun: shell_popup,
        completer: SHELL_COMPLETER,
        signature: SHELL_SIGNATURE,
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "line-history",
        aliases: &[],
        doc: "List the commits that changed the selected lines, or the cursor's line in normal mode, like `git log -L`.",
        fun: line_history,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "file-history",
        aliases: &[],
        doc: "List the commits that changed the current file, following renames, like `git log --follow`.",
        fun: file_history,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "git-log",
        aliases: &[],
        doc: "List the commits of HEAD, or of a branch, tag or commit.",
        fun: git_log,
        completer: CommandCompleter::positional(&[super::git_log::rev::complete]),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "worktrees",
        aliases: &["wt"],
        doc: "List the worktrees of the repository. Enter changes the working directory to one.",
        fun: worktrees,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "codex-browse",
        aliases: &[],
        doc: "Open Codex at a package outside the repository: who imports it, which parts of it are used, and all that it offers. Without a name, at the dependencies of the current file.",
        fun: codex_browse,
        completer: CommandCompleter::positional(&[completers::codex_package]),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "codex",
        aliases: &[],
        doc: "Open Codex, a map of the repository. With a path, at that folder or file.",
        fun: codex,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "flow",
        aliases: &[],
        doc: "ROUGH: read the function at the cursor by what it does. With a message the program printed: from where it is printed.",
        fun: flow,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, None),
            raw_after: Some(0),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "archive",
        aliases: &[],
        doc: "Open the Archive: the history of the repository, played from its first commit, then walked through.",
        fun: archive,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio",
        aliases: &[],
        doc: "Show the Folio: what was sent from Codex, with the relations among it. Beside Codex when it is open.",
        fun: folio,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-add",
        aliases: &[],
        doc: "Send to the Folio a file or a symbol (`src/auth.rs > Session > open`); without one, Codex's cursor's item, or the buffer's symbol under the cursor.",
        fun: folio_add,
        completer: CommandCompleter::all(completers::filename),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-both",
        aliases: &[],
        doc: "Send to the Folio both ends of the relation under Codex's cursor (an entry of the Bibliography and its node).",
        fun: folio_both,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-story",
        aliases: &[],
        doc: "Send to the Folio a symbol with its users, callers, callees or implementations: Codex's cursor's, the Folio's card's, or the buffer's under the cursor.",
        fun: folio_story,
        completer: CommandCompleter::positional(&[completers::folio_story]),
        signature: Signature {
            positionals: (1, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-remove",
        aliases: &[],
        doc: "Take a card off the Folio: the one under its cursor, or the one at a path.",
        fun: folio_remove,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-clear",
        aliases: &[],
        doc: "Clear the Folio.",
        fun: folio_clear,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-restore",
        aliases: &[],
        doc: "Bring back the Folio as it was before the last clear.",
        fun: folio_restore,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-save",
        aliases: &[],
        doc: "Save the Folio window's page as a Folio document `.vortex/folios/<name>.md` (a heading, the pin, the page's diagram block), open it and bind the window to its block.",
        fun: folio_save,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (1, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-save!",
        aliases: &[],
        doc: "Like folio-save, replacing an existing document of that name.",
        fun: force_folio_save,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (1, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-new",
        aliases: &[],
        doc: "A new Folio document `.vortex/folios/<name>.md`: a heading, the pin and an empty diagram block, written on :w.",
        fun: folio_new,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (1, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-open",
        aliases: &[],
        doc: "Open a Folio document by its name; without one, pick it from the repository's documents.",
        fun: folio_open,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-load",
        aliases: &[],
        doc: "Show the diagram block under the cursor of a Folio document in the Folio window, bound to it.",
        fun: folio_load,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-run",
        aliases: &[],
        doc: "Run the shell block under the cursor of a Folio document (or its selected lines) in a terminal. Never more than that one block.",
        fun: folio_run,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-run-stop",
        aliases: &[],
        doc: "Stop the Folio run of the focused run terminal, or of the block under the cursor: its whole process group.",
        fun: folio_run_stop,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-unbind",
        aliases: &[],
        doc: "Let the Folio window's document diagram go: the session's Folio comes back.",
        fun: folio_unbind,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-repin",
        aliases: &[],
        doc: "Pin the Folio document to HEAD and refresh its snippets, references and diagrams as if written today, once the facts of its diagrams are loaded; again to stop waiting (undoable, written with :w).",
        fun: folio_repin,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-export",
        aliases: &[],
        doc: "Export the Folio document as plain Markdown (diagrams as Mermaid): to a path, by default `<name>.export.md` beside it.",
        fun: folio_export,
        completer: CommandCompleter::all(completers::filename),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "folio-export!",
        aliases: &[],
        doc: "Like folio-export, replacing an existing file.",
        fun: force_folio_export,
        completer: CommandCompleter::all(completers::filename),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "watch",
        aliases: &[],
        doc: "Watch mode: follow the changes made to the working tree as they happen (an agent at work). Again (or Esc) leaves it and the session goes on recording; then it comes back to it where it was.",
        fun: watch,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Keeps,
    },
    TypableCommand {
        name: "debug-mode",
        aliases: &[],
        doc: "Enter debug mode (the debugger as a video player over the lineline), or leave it.",
        fun: debug_mode,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "watch-stop",
        aliases: &[],
        doc: "Stop the watch session. Its changes stay marked until :watch-clear.",
        fun: watch_stop,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Keeps,
    },
    TypableCommand {
        name: "watch-clear",
        aliases: &[],
        doc: "Forget the changes of the watch session, and stop it if it is running.",
        fun: watch_clear,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Keeps,
    },
    TypableCommand {
        name: "watch-changes",
        aliases: &[],
        doc: "Open the picker of the changes of the watch session, the newest first. Enter goes to the change.",
        fun: watch_changes,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Keeps,
    },
    TypableCommand {
        name: "reset-diff-change",
        aliases: &["diffget", "diffg"],
        doc: "Reset the diff change at the cursor position.",
        fun: reset_diff_change,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "clear-register",
        aliases: &[],
        doc: "Clear given register. If no argument is provided, clear all registers.",
        fun: clear_register,
        completer: CommandCompleter::all(completers::register),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "set-register",
        aliases: &[],
        doc: "Set contents of the given register.",
        fun: set_register,
        completer: CommandCompleter::positional(&[completers::register, completers::none]),
        signature: Signature {
            positionals: (2, Some(2)),
            raw_after: Some(1),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "redraw",
        aliases: &[],
        doc: "Clear and re-render the whole UI",
        fun: redraw,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, Some(0)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "move",
        aliases: &["mv"],
        doc: "Move the current buffer and its file to a different path.",
        fun: move_buffer,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (1, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "move!",
        aliases: &["mv!"],
        doc: "Move the current buffer and its file to a different path, over a file that exists too, creating necessary directories.",
        fun: force_move_buffer,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (1, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "yank-diagnostic",
        aliases: &[],
        doc: "Yank diagnostic(s) under primary cursor to register, or clipboard by default. Without one, and with inline blame on, yank the full hash of the line's commit",
        fun: yank_diagnostic,
        completer: CommandCompleter::all(completers::register),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "read",
        aliases: &["r"],
        doc: "Insert the contents of a file into the buffer.",
        fun: read,
        completer: CommandCompleter::positional(&[completers::filename]),
        signature: Signature {
            positionals: (1, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "echo",
        aliases: &[],
        doc: "Prints the given arguments to the statusline.",
        fun: echo,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (1, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "noop",
        aliases: &[],
        doc: "Does nothing.",
        fun: noop,
        completer: CommandCompleter::none(),
        signature: Signature {
            positionals: (0, None),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "workspace-trust",
        aliases: &[],
        doc: "Trust the current workspace: use its local configuration, language servers and git filters.",
        fun: trust_workspace,
        completer: CommandCompleter::none(),
        signature: Signature { positionals: (0, None), ..Signature::DEFAULT },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "workspace-untrust",
        aliases: &[],
        doc: "Revoke the current workspace's trust grant or exclusion.",
        fun: untrust_workspace,
        completer: CommandCompleter::none(),
        signature: Signature { positionals: (0, None), ..Signature::DEFAULT },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "workspace-exclude",
        aliases: &[],
        doc: "Never trust the current workspace, and never ask about it.",
        fun: exclude_workspace,
        completer: CommandCompleter::none(),
        signature: Signature { positionals: (0, None), ..Signature::DEFAULT },
        in_mode: InMode::Leaves,
    },
    TypableCommand {
        name: "practice",
        aliases: &[],
        doc: crate::practice::command::DOC,
        fun: crate::practice::command::practice,
        completer: CommandCompleter::positional(&[crate::practice::command::complete]),
        signature: Signature {
            positionals: (0, Some(1)),
            ..Signature::DEFAULT
        },
        in_mode: InMode::Leaves,
    },
];

/// Commands that run when typed in full but that neither the command palette nor the command
/// line's completion offer: unfinished work. None now.
pub const HIDDEN_COMMANDS: &[&str] = &[];

pub static TYPABLE_COMMAND_MAP: LazyLock<HashMap<&'static str, &'static TypableCommand>> =
    LazyLock::new(|| {
        TYPABLE_COMMAND_LIST
            .iter()
            .flat_map(|cmd| {
                std::iter::once((cmd.name, cmd))
                    .chain(cmd.aliases.iter().map(move |&alias| (alias, cmd)))
            })
            .collect()
    });

/// Splits a command line into the command and its arguments, as [`command_line::split`], with
/// `:!cmd` read as `:! cmd`, as in Vim.
pub(crate) fn split_command_line(input: &str) -> (&str, &str, bool) {
    match input.strip_prefix('!') {
        Some(rest) if !rest.is_empty() && !rest.starts_with([' ', '\t']) => ("!", rest, false),
        _ => command_line::split(input),
    }
}

fn execute_command_line(
    cx: &mut compositor::Context,
    input: &str,
    event: PromptEvent,
) -> anyhow::Result<()> {
    let (command, rest, _) = split_command_line(input);
    if command.is_empty() {
        return Ok(());
    }

    // If command is numeric, interpret as line number and go there (an offset in the hex view,
    // where `:0x1a4` goes to one in hex).
    let is_place = command.parse::<usize>().is_ok()
        || crate::screens::file(cx.editor).is_some_and(|(_, file)| file.is_place(command));
    if is_place && rest.trim().is_empty() {
        let cmd = TYPABLE_COMMAND_MAP.get("goto").unwrap();
        return execute_command(cx, cmd, command, event);
    }

    match typed::TYPABLE_COMMAND_MAP.get(command) {
        Some(cmd) => execute_command(cx, cmd, rest, event),
        None if event == PromptEvent::Validate => Err(anyhow!("no such command: '{command}'")),
        None => Ok(()),
    }
}

pub(super) fn execute_command(
    cx: &mut compositor::Context,
    cmd: &TypableCommand,
    args: &str,
    event: PromptEvent,
) -> anyhow::Result<()> {
    let args = if event == PromptEvent::Validate {
        Args::parse(args, cmd.signature, true, |token| {
            expansion::expand(cx.editor, token).map_err(|err| err.into())
        })
        .map_err(|err| anyhow!("'{}': {err}", cmd.name))?
    } else {
        Args::parse(args, cmd.signature, false, |token| Ok(token.content))
            .expect("arg parsing cannot fail when validation is turned off")
    };

    if event == PromptEvent::Validate {
        crate::modes::before_typed(cx.editor, cmd.in_mode);
        // the palette lists the commands run this session first
        super::remember_command(cx.editor, &format!(":{}", cmd.name));
    }
    (cmd.fun)(cx, args, event).map_err(|err| anyhow!("'{}': {err}", cmd.name))
}
