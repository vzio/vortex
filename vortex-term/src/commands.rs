pub(crate) mod blame;
mod change;
pub(crate) mod changes;
pub(crate) mod dap;
pub(crate) mod diff_view;
pub mod effect;
mod find_char;
pub(crate) mod git_log;
mod global_search;
mod goto;
mod goto_file;
pub(crate) mod hex;
pub(crate) mod hunks;
pub mod insert;
pub mod line_history;
mod lines;
pub(crate) mod lsp;
mod mode;
pub(crate) mod move_lines;
mod registers;
mod scroll;
mod selections;
pub(crate) mod syntax;
mod syntax_tree;
mod textobjects;
pub(crate) mod typed;
pub(crate) mod uncommitted;
pub(crate) mod worktrees;
mod yank_paste;

pub use blame::*;
use change::*;
pub use dap::*;
pub use effect::Effect;
use find_char::*;
use futures_util::FutureExt;
use global_search::*;
pub(crate) use goto::*;
use goto_file::*;
pub use lines::*;
pub use lsp::*;
pub use mode::*;
pub use move_lines::*;
use registers::*;
pub use scroll::*;
use selections::*;
pub use syntax::*;
pub use syntax_tree::*;
use textobjects::*;
use tui::{
    text::{Span, Spans},
    widgets::Cell,
};
pub use typed::*;
use vortex_event::status;
use vortex_stdx::{
    path::{self, find_paths},
    rope::{self, RopeSliceExt},
};
use vortex_vcs::{FileChange, Hunk};
pub(crate) use yank_paste::*;

use vortex_core::{
    char_idx_at_visual_offset,
    chars::{char_is_line_ending, char_is_word},
    command_line::{self, Args},
    comment,
    doc_formatter::TextFormat,
    encoding, find_workspace,
    graphemes::{self, next_grapheme_boundary},
    history::UndoKind,
    increment,
    indent::{self, IndentStyle},
    line_ending::{get_line_ending_of_str, line_end_char_index},
    match_brackets,
    movement::{self, move_vertically_visual, Direction},
    object, pos_at_coords,
    regex::{self, Regex},
    search::{self},
    selection, surround,
    syntax::config::{BlockCommentToken, LanguageServerFeature},
    text_annotations::{Overlay, TextAnnotations},
    textobject,
    unicode::width::UnicodeWidthChar,
    visual_offset_from_block, Assoc, Deletion, LineEnding, Position, Range, Rope, RopeReader,
    RopeSlice, Selection, SmallVec, Syntax, Tendril, Transaction,
};
use vortex_view::{
    document::{FormatterError, LineEndSpaces, Mode, SCRATCH_BUFFER_NAME},
    editor::{Action, Motion},
    expansion,
    history::{Jump, Place},
    info::Info,
    input::KeyEvent,
    keyboard::{KeyCode, KeyModifiers},
    theme::Style,
    tree,
    view::View,
    Document, DocumentId, Editor, ViewId,
};

use anyhow::{anyhow, bail, ensure, Context as _};
use arc_swap::access::DynAccess;
use insert::*;
use movement::Movement;

use crate::{
    compositor::{self, Component, Compositor},
    filter_picker_entry,
    job::Callback,
    ui::{self, overlay::overlaid, Picker, PickerColumn, Popup, Prompt, PromptEvent},
};

use crate::job::{self, Jobs};
use std::{
    char::{ToLowercase, ToUppercase},
    cmp::Ordering,
    collections::{HashMap, HashSet},
    error::Error,
    fmt,
    future::Future,
    io::Read,
    num::NonZeroUsize,
};

use std::{
    borrow::Cow,
    path::{Path, PathBuf},
};

use serde::de::{self, Deserialize, Deserializer};
use std::sync::LazyLock;
use vortex_stdx::Url;

use grep_regex::RegexMatcherBuilder;
use grep_searcher::{sinks, BinaryDetection, SearcherBuilder};
use ignore::{DirEntry, WalkBuilder, WalkState};

pub type OnKeyCallback = Box<dyn FnOnce(&mut Context, KeyEvent)>;
#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub enum OnKeyCallbackKind {
    PseudoPending,
    Fallback,
}

pub struct Context<'a> {
    pub register: Option<char>,
    pub count: Option<NonZeroUsize>,
    pub editor: &'a mut Editor,

    pub callback: Vec<crate::compositor::Callback>,
    pub on_next_key_callback: Option<(OnKeyCallback, OnKeyCallbackKind)>,
    pub jobs: &'a mut Jobs,
}

impl Context<'_> {
    /// Push a new component onto the compositor.
    pub fn push_layer(&mut self, component: Box<dyn Component>) {
        self.callback
            .push(Box::new(|compositor: &mut Compositor, _| {
                compositor.push(component)
            }));
    }

    /// Call `replace_or_push` on the Compositor
    pub fn replace_or_push_layer<T: Component>(&mut self, id: &'static str, component: T) {
        self.callback
            .push(Box::new(move |compositor: &mut Compositor, _| {
                compositor.replace_or_push(id, component);
            }));
    }

    #[inline]
    pub fn on_next_key(
        &mut self,
        on_next_key_callback: impl FnOnce(&mut Context, KeyEvent) + 'static,
    ) {
        self.on_next_key_callback = Some((
            Box::new(on_next_key_callback),
            OnKeyCallbackKind::PseudoPending,
        ));
    }

    #[inline]
    pub fn on_next_key_fallback(
        &mut self,
        on_next_key_callback: impl FnOnce(&mut Context, KeyEvent) + 'static,
    ) {
        self.on_next_key_callback =
            Some((Box::new(on_next_key_callback), OnKeyCallbackKind::Fallback));
    }

    #[inline]
    pub fn callback<T, F>(
        &mut self,
        call: impl Future<Output = vortex_lsp::Result<T>> + 'static + Send,
        callback: F,
    ) where
        T: Send + 'static,
        F: FnOnce(&mut Editor, &mut Compositor, T) + Send + 'static,
    {
        self.jobs.callback(make_job_callback(call, callback));
    }

    /// Returns 1 if no explicit count was provided
    #[inline]
    pub fn count(&self) -> usize {
        self.count.map_or(1, |v| v.get())
    }

    /// Waits on all pending jobs, and then tries to flush all pending write
    /// operations for all documents.
    pub fn block_try_flush_writes(&mut self) -> anyhow::Result<()> {
        compositor::Context {
            editor: self.editor,
            jobs: self.jobs,
            scroll: None,
        }
        .block_try_flush_writes()
    }
}

#[inline]
fn make_job_callback<T, F>(
    call: impl Future<Output = vortex_lsp::Result<T>> + 'static + Send,
    callback: F,
) -> std::pin::Pin<Box<impl Future<Output = Result<Callback, anyhow::Error>>>>
where
    T: Send + 'static,
    F: FnOnce(&mut Editor, &mut Compositor, T) + Send + 'static,
{
    Box::pin(async move {
        let response = call.await?;
        let call: job::Callback = Callback::EditorCompositor(Box::new(
            move |editor: &mut Editor, compositor: &mut Compositor| {
                callback(editor, compositor, response)
            },
        ));
        Ok(call)
    })
}

use vortex_view::{align_view, Align};

/// MappableCommands are commands that can be bound to keys, executable in
/// normal, insert or select mode.
///
/// There are three kinds:
///
/// * Static: commands usually bound to keys and used for editing, movement,
///   etc., for example `move_char_left`.
/// * Typable: commands executable from command mode, prefixed with a `:`,
///   for example `:write!`.
/// * Macro: a sequence of keys to execute, for example `@miw`.
#[derive(Clone)]
pub enum MappableCommand {
    Typable {
        name: String,
        args: String,
        doc: String,
    },
    Static {
        name: &'static str,
        fun: fn(cx: &mut Context),
        doc: &'static str,
        /// What it does: the modes and the screens go by it.
        effect: Effect,
    },
    Macro {
        name: String,
        keys: Vec<KeyEvent>,
    },
}

macro_rules! static_commands {
    ( $($name:ident, $effect:ident, $doc:literal,)* ) => {
        $(
            #[allow(non_upper_case_globals)]
            pub const $name: Self = Self::Static {
                name: stringify!($name),
                fun: $name,
                doc: $doc,
                effect: Effect::$effect,
            };
        )*

        pub const STATIC_COMMAND_LIST: &'static [Self] = &[
            $( Self::$name, )*
        ];
    }
}

impl MappableCommand {
    pub fn execute(&self, cx: &mut Context) {
        match &self {
            Self::Typable { name, args, doc: _ } => {
                if let Some(command) = typed::TYPABLE_COMMAND_MAP.get(name.as_str()) {
                    let mut cx = compositor::Context {
                        editor: cx.editor,
                        jobs: cx.jobs,
                        scroll: None,
                    };
                    if let Err(e) =
                        typed::execute_command(&mut cx, command, args, PromptEvent::Validate)
                    {
                        cx.editor.set_error(format!("{}", e));
                    }
                } else {
                    cx.editor.set_error(format!("no such command: '{name}'"));
                }
            }
            Self::Static {
                name, fun, effect, ..
            } => {
                // on a screen's window (this fork), only the commands about windows and the
                // editor run, and the screen's own: a text command has no text to act on there
                if !crate::screens::allows(cx.editor, *effect) {
                    return;
                }
                let mut before = crate::events::BeforeCommand {
                    name,
                    effect: *effect,
                    taken: false,
                    editor: cx.editor,
                };
                vortex_event::dispatch_mut(&mut before);
                if before.taken {
                    return;
                }
                // in watch mode and debug mode, moving waits until you look around, and editing
                // until you leave it; a command that walks a terminal's lines (this fork) is the
                // terminal's, not theirs, and one that changes text does nothing there; moving
                // the focus between windows is neither mode's, since they follow and play in the
                // window for documents
                let run = match crate::screens::before_command(cx.editor, *effect) {
                    crate::screens::Gate::Run => true,
                    crate::screens::Gate::Done => false,
                    crate::screens::Gate::Pass => crate::modes::before_command(cx.editor, *effect),
                };
                if run {
                    (fun)(cx)
                }
            }
            Self::Macro { keys, .. } => {
                // Protect against recursive macros.
                if cx.editor.macros.replaying.contains(&'@') {
                    cx.editor.set_error(
                        "Cannot execute macro because the [@] register is already playing a macro",
                    );
                    return;
                }
                cx.editor.macros.replaying.push('@');
                let keys = keys.clone();
                cx.callback.push(Box::new(move |compositor, cx| {
                    for key in keys.into_iter() {
                        compositor.handle_event(&compositor::Event::Key(key), cx);
                    }
                    cx.editor.macros.replaying.pop();
                }));
            }
        }
    }

    pub fn name(&self) -> &str {
        match &self {
            Self::Typable { name, .. } => name,
            Self::Static { name, .. } => name,
            Self::Macro { name, .. } => name,
        }
    }

    pub fn doc(&self) -> &str {
        match &self {
            Self::Typable { doc, .. } => doc,
            Self::Static { doc, .. } => doc,
            Self::Macro { name, .. } => name,
        }
    }

    /// What it does, for a static command: a typed command and a macro are what their own
    /// commands are.
    pub fn effect(&self) -> Option<Effect> {
        match self {
            Self::Static { effect, .. } => Some(*effect),
            Self::Typable { .. } | Self::Macro { .. } => None,
        }
    }

    #[rustfmt::skip]
    static_commands!(
        no_op, Nothing, "Do nothing",
        move_char_left, Moves, "Move left",
        move_char_right, Moves, "Move right",
        move_line_up, Moves, "Move up",
        move_line_down, Moves, "Move down",
        move_visual_line_up, Moves, "Move up",
        move_visual_line_down, Moves, "Move down",
        extend_char_left, Moves, "Extend left",
        extend_char_right, Moves, "Extend right",
        extend_line_up, Moves, "Extend up",
        extend_line_down, Moves, "Extend down",
        extend_visual_line_up, Moves, "Extend up",
        extend_visual_line_down, Moves, "Extend down",
        copy_selection_on_next_line, Moves, "Copy selection on next line",
        copy_selection_on_prev_line, Moves, "Copy selection on previous line",
        move_next_word_start, Moves, "Move to start of next word",
        move_prev_word_start, Moves, "Move to start of previous word",
        move_next_word_end, Moves, "Move to end of next word",
        move_prev_word_end, Moves, "Move to end of previous word",
        move_next_long_word_start, Moves, "Move to start of next long word",
        move_prev_long_word_start, Moves, "Move to start of previous long word",
        move_next_long_word_end, Moves, "Move to end of next long word",
        move_prev_long_word_end, Moves, "Move to end of previous long word",
        move_next_sub_word_start, Moves, "Move to start of next sub word",
        move_prev_sub_word_start, Moves, "Move to start of previous sub word",
        move_next_sub_word_end, Moves, "Move to end of next sub word",
        move_prev_sub_word_end, Moves, "Move to end of previous sub word",
        move_parent_node_end, Moves, "Move to end of the parent node",
        move_parent_node_start, Moves, "Move to beginning of the parent node",
        extend_next_word_start, Moves, "Extend to start of next word",
        extend_prev_word_start, Moves, "Extend to start of previous word",
        extend_next_word_end, Moves, "Extend to end of next word",
        extend_prev_word_end, Moves, "Extend to end of previous word",
        extend_next_long_word_start, Moves, "Extend to start of next long word",
        extend_prev_long_word_start, Moves, "Extend to start of previous long word",
        extend_next_long_word_end, Moves, "Extend to end of next long word",
        extend_prev_long_word_end, Moves, "Extend to end of prev long word",
        extend_next_sub_word_start, Moves, "Extend to start of next sub word",
        extend_prev_sub_word_start, Moves, "Extend to start of previous sub word",
        extend_next_sub_word_end, Moves, "Extend to end of next sub word",
        extend_prev_sub_word_end, Moves, "Extend to end of prev sub word",
        extend_parent_node_end, Moves, "Extend to end of the parent node",
        extend_parent_node_start, Moves, "Extend to beginning of the parent node",
        find_till_char, Moves, "Move till next occurrence of char",
        find_next_char, Moves, "Move to next occurrence of char",
        extend_till_char, Moves, "Extend till next occurrence of char",
        extend_next_char, Moves, "Extend to next occurrence of char",
        till_prev_char, Moves, "Move till previous occurrence of char",
        find_prev_char, Moves, "Move to previous occurrence of char",
        extend_till_prev_char, Moves, "Extend till previous occurrence of char",
        extend_prev_char, Moves, "Extend to previous occurrence of char",
        repeat_last_motion, Moves, "Repeat last motion",
        replace, Edits, "Replace with new char",
        switch_case, Edits, "Switch (toggle) case",
        switch_to_uppercase, Edits, "Switch to uppercase",
        switch_to_lowercase, Edits, "Switch to lowercase",
        page_up, Moves, "Move page up",
        page_down, Moves, "Move page down",
        half_page_up, Moves, "Move half page up",
        half_page_down, Moves, "Move half page down",
        page_cursor_up, Moves, "Move page and cursor up",
        page_cursor_down, Moves, "Move page and cursor down",
        page_cursor_half_up, Moves, "Move page and cursor half up",
        page_cursor_half_down, Moves, "Move page and cursor half down",
        select_all, Moves, "Select whole document",
        select_regex, Moves, "Select all regex matches inside selections",
        split_selection, Moves, "Split selections on regex matches",
        split_selection_on_newline, Moves, "Split selection on newlines",
        merge_selections, Moves, "Merge selections",
        merge_consecutive_selections, Moves, "Merge consecutive selections",
        search, Searches, "Search for regex pattern",
        rsearch, Searches, "Reverse search for regex pattern",
        search_next, NextMatch, "Select next search match",
        search_prev, NextMatch, "Select previous search match",
        extend_search_next, Searches, "Add next search match to selection",
        extend_search_prev, Searches, "Add previous search match to selection",
        search_selection, Searches, "Use current selection as search pattern",
        search_selection_detect_word_boundaries, Searches, "Use current selection as the search pattern, automatically wrapping with `\\b` on word boundaries",
        make_search_word_bounded, Searches, "Modify current search to make it word bounded",
        global_search, Opens, "Global search in workspace folder",
        extend_line, Moves, "Select current line, if already selected, extend to another line based on the anchor",
        extend_line_below, Moves, "Select current line, if already selected, extend to next line",
        extend_line_above, Moves, "Select current line, if already selected, extend to previous line",
        select_line_above, Moves, "Select current line, if already selected, extend or shrink line above based on the anchor",
        select_line_below, Moves, "Select current line, if already selected, extend or shrink line below based on the anchor",
        extend_to_line_bounds, Moves, "Extend selection to line bounds",
        shrink_to_line_bounds, Moves, "Shrink selection to line bounds",
        delete_selection, Edits, "Delete selection",
        delete_selection_noyank, Edits, "Delete selection without yanking",
        change_selection, Edits, "Change selection",
        change_selection_noyank, Edits, "Change selection without yanking",
        collapse_selection, Moves, "Collapse selection into single cursor",
        flip_selections, Moves, "Flip selection cursor and anchor",
        ensure_selections_forward, Moves, "Ensure all selections face forward",
        insert_mode, Inserts, "Insert before selection",
        append_mode, Inserts, "Append after selection",
        command_mode, Nothing, "Enter command mode",
        file_picker, Opens, "Open file picker",
        file_picker_in_current_buffer_directory, OpensHere, "Open file picker at current buffer's directory",
        file_picker_in_current_directory, Opens, "Open file picker at current working directory",
        file_explorer, OpensHere, "Open file explorer in workspace root",
        file_explorer_in_current_buffer_directory, Opens, "Open file explorer at current buffer's directory",
        file_explorer_in_current_directory, OpensHere, "Open file explorer at current working directory",
        code_action, OpensHere, "Pick an action: the language servers', Vortex's and your saved macros",
        buffer_picker, Opens, "Open buffer picker",
        bookmark_picker, Opens, "Open the bookmark picker",
        symbol_picker, OpensHere, "Open symbol picker",
        syntax_symbol_picker, OpensHere, "Open symbol picker from syntax information",
        lsp_or_syntax_symbol_picker, OpensHere, "Open symbol picker from LSP or syntax information",
        changed_file_picker, Opens, "Open changed file picker",
        select_references_to_symbol_under_cursor, OpensHere, "Select symbol references",
        workspace_symbol_picker, OpensHere, "Open workspace symbol picker",
        syntax_workspace_symbol_picker, OpensHere, "Open workspace symbol picker from syntax information",
        lsp_or_syntax_workspace_symbol_picker, Opens, "Open workspace symbol picker from LSP or syntax information",
        diagnostics_picker, OpensHere, "Open diagnostic picker",
        workspace_diagnostics_picker, Opens, "Open workspace diagnostic picker",
        last_picker, Opens, "Open last picker",
        insert_at_line_start, Inserts, "Insert at start of line",
        insert_at_line_end, Inserts, "Insert at end of line",
        open_below, Edits, "Open new line below selection",
        open_above, Edits, "Open new line above selection",
        normal_mode, Nothing, "Enter normal mode",
        select_mode, Moves, "Enter selection extend mode",
        exit_select_mode, Moves, "Exit selection mode",
        goto_definition, OpensHere, "Goto definition",
        goto_declaration, OpensHere, "Goto declaration",
        add_newline_above, Edits, "Add newline above",
        add_newline_below, Edits, "Add newline below",
        goto_type_definition, OpensHere, "Goto type definition",
        goto_implementation, OpensHere, "Goto implementation",
        goto_file_start, Moves, "Goto line number `<n>` else file start",
        goto_file_end, Moves, "Goto file end",
        extend_to_file_start, Moves, "Extend to line number `<n>` else file start",
        extend_to_file_end, Moves, "Extend to file end",
        goto_file, OpensPath, "Goto files/URLs in selections",
        goto_file_hsplit, OpensHere, "Goto files in selections (hsplit)",
        goto_file_vsplit, OpensHere, "Goto files in selections (vsplit)",
        goto_reference, OpensHere, "Goto references",
        goto_window_top, Moves, "Goto window top",
        goto_window_center, Moves, "Goto window center",
        goto_window_bottom, Moves, "Goto window bottom",
        goto_last_accessed_file, Opens, "Goto last accessed file",
        goto_last_modified_file, Opens, "Goto last modified file",
        goto_last_modification, Moves, "Goto last modification",
        goto_line, Moves, "Goto line",
        goto_last_line, Moves, "Goto last line",
        extend_to_last_line, Moves, "Extend to last line",
        goto_first_diag, Moves, "Goto first diagnostic",
        goto_last_diag, Moves, "Goto last diagnostic",
        goto_next_diag, Moves, "Goto next diagnostic",
        goto_prev_diag, Moves, "Goto previous diagnostic",
        goto_next_change, Moves, "Goto next change",
        goto_prev_change, Moves, "Goto previous change",
        goto_first_change, Moves, "Goto first change",
        goto_last_change, Moves, "Goto last change",
        goto_line_start, Moves, "Goto line start",
        goto_line_end, Moves, "Goto line end",
        goto_column, Moves, "Goto column",
        extend_to_column, Moves, "Extend to column",
        goto_next_buffer, Opens, "Goto next buffer",
        goto_previous_buffer, Opens, "Goto previous buffer",
        goto_line_end_newline, Moves, "Goto newline at line end",
        goto_first_nonwhitespace, Moves, "Goto first non-blank in line",
        trim_selections, Moves, "Trim whitespace from selections",
        extend_to_line_start, Moves, "Extend to line start",
        extend_to_first_nonwhitespace, Moves, "Extend to first non-blank in line",
        extend_to_line_end, Moves, "Extend to line end",
        extend_to_line_end_newline, Moves, "Extend to line end",
        signature_help, OpensHere, "Show signature help",
        smart_tab, Edits, "Insert tab if all cursors have all whitespace to their left; otherwise, run a separate command.",
        insert_tab, Edits, "Insert tab char",
        insert_newline, Edits, "Insert newline char",
        insert_char_interactive, Edits, "Insert an interactively-chosen char",
        append_char_interactive, Edits, "Append an interactively-chosen char",
        delete_char_backward, Edits, "Delete previous char",
        delete_char_forward, Edits, "Delete next char",
        delete_word_backward, Edits, "Delete previous word",
        delete_word_forward, Edits, "Delete next word",
        kill_to_line_start, Edits, "Delete till start of line",
        kill_to_line_end, Edits, "Delete till end of line",
        undo, Edits, "Undo change",
        redo, Edits, "Redo change",
        earlier, Edits, "Move backward in history",
        later, Edits, "Move forward in history",
        commit_undo_checkpoint, Edits, "Commit changes to new checkpoint",
        yank, Moves, "Yank selection",
        yank_to_clipboard, Moves, "Yank selections to clipboard",
        yank_place, Edits, "Yank the file and lines of the selections to the clipboard (src/main.rs:12-14)",
        yank_place_absolute, Edits, "Yank the absolute path and lines of the selections to the clipboard",
        yank_place_column, Edits, "Yank the file, line and column of the cursors to the clipboard (src/main.rs:42:7)",
        yank_to_primary_clipboard, Moves, "Yank selections to primary clipboard",
        yank_joined, Moves, "Join and yank selections",
        yank_joined_to_clipboard, Moves, "Join and yank selections to clipboard",
        yank_main_selection_to_clipboard, Moves, "Yank main selection to clipboard",
        yank_joined_to_primary_clipboard, Moves, "Join and yank selections to primary clipboard",
        yank_main_selection_to_primary_clipboard, Moves, "Yank main selection to primary clipboard",
        replace_with_yanked, Edits, "Replace with yanked text",
        replace_selections_with_clipboard, Edits, "Replace selections by clipboard content",
        replace_selections_with_primary_clipboard, Edits, "Replace selections by primary clipboard",
        paste_after, Edits, "Paste after selection",
        paste_before, Edits, "Paste before selection",
        paste_clipboard_after, Edits, "Paste clipboard after selections",
        paste_clipboard_before, Edits, "Paste clipboard before selections",
        paste_primary_clipboard_after, Edits, "Paste primary clipboard after selections",
        paste_primary_clipboard_before, Edits, "Paste primary clipboard before selections",
        indent, Edits, "Indent selection",
        unindent, Edits, "Unindent selection",
        format_selections, Edits, "Format selection",
        join_selections, Edits, "Join lines inside selection",
        join_selections_space, Edits, "Join lines inside selection and select spaces",
        keep_selections, Moves, "Keep selections matching regex",
        remove_selections, Moves, "Remove selections matching regex",
        align_selections, Edits, "Align selections in column",
        keep_primary_selection, Moves, "Keep primary selection",
        remove_primary_selection, Moves, "Remove primary selection",
        completion, Edits, "Invoke completion popup",
        hover, OpensHere, "Show docs for item under cursor",
        toggle_comments, Edits, "Comment/uncomment selections",
        toggle_line_comments, Edits, "Line comment/uncomment selections",
        toggle_block_comments, Edits, "Block comment/uncomment selections",
        rotate_selections_forward, Moves, "Rotate selections forward",
        rotate_selections_backward, Moves, "Rotate selections backward",
        rotate_selection_contents_forward, Edits, "Rotate selection contents forward",
        rotate_selection_contents_backward, Edits, "Rotate selections contents backward",
        reverse_selection_contents, Edits, "Reverse selections contents",
        expand_selection, Moves, "Expand selection to parent syntax node",
        shrink_selection, Moves, "Shrink selection to previously expanded syntax node",
        select_next_sibling, Moves, "Select next sibling in the syntax tree",
        select_prev_sibling, Moves, "Select previous sibling the in syntax tree",
        select_all_siblings, Moves, "Select all siblings of the current node",
        select_all_children, Moves, "Select all children of the current node",
        history_toggle, Opens, "Go to the last place in history, and back",
        history_back, Opens, "Go one place back in history, one at a time; a count goes further",
        history_forward, Opens, "Go one place forward in history, after going back; the newest ends the walk",
        backlinks_picker, OpensHere, "Open the files that link to this one",
        history_picker, Opens, "Open the history picker: the jumps, newest first",
        markdown_view, Opens, "Toggle the Markdown render mode: the buffer rendered, read-only",
        codex_view, OpensHere, "Codex at the buffer's file, the cursor on the symbol under the cursor (the Markdown render mode on a Markdown buffer)",
        codex_folder, OpensHere, "Codex at the buffer's file's folder",
        folio_load, Edits, "The diagram block under the cursor in the Folio window",
        folio_run, Edits, "Run the shell block under the cursor of a Folio document",
        markdown_view_vsplit, Opens, "The buffer rendered as a Markdown page, in a split beside it",
        toggle_bookmark, Marks, "Set or remove a bookmark on the cursor's line",
        next_bookmark, Opens, "Go to the next bookmark",
        prev_bookmark, Opens, "Go to the previous bookmark",
        jump_view_right, Focuses, "Jump to right split",
        jump_view_left, Focuses, "Jump to left split",
        jump_view_up, Focuses, "Jump to split above",
        jump_view_down, Focuses, "Jump to split below",
        swap_view_right, Opens, "Swap with right split",
        swap_view_left, Opens, "Swap with left split",
        swap_view_up, Opens, "Swap with split above",
        swap_view_down, Opens, "Swap with split below",
        transpose_view, Opens, "Transpose splits",
        toggle_terminal, Nothing, "Show and focus the scratch terminal, or hide it (its shell keeps running); in a terminal's normal mode, leave it",
        rerun_last_command, Nothing, "Rerun the scratch terminal's last command, the focus staying where it is",
        hsplit_terminal, Nothing, "New terminal in a horizontal split",
        vsplit_terminal, Nothing, "New terminal in a vertical split",
        terminal_edit_command, Terminal, "Terminal: edit the command line at the prompt in a buffer",
        terminal_next_prompt, Terminal, "Terminal: the next prompt",
        terminal_prev_prompt, Terminal, "Terminal: the previous prompt",
        terminal_select_output, Terminal, "Terminal: select the output of the command under the cursor",
        watch_look, Nothing, "Watch mode: look around, or follow the changes again",
        watch_next_change, Nothing, "Watch mode: the next change (the newest follows again)",
        watch_prev_change, Nothing, "Watch mode: the previous change",
        watch_changes, Nothing, "Watch mode: the picker of the session's changes",
        watch_leave, Nothing, "Leave watch mode, to edit where you are (the session goes on recording)",
        watch_accept, Nothing, "Watch mode: accept the current change (stage its hunks)",
        watch_reject, Nothing, "Watch mode: reject the current change (revert its lines to before the watch)",
        watch_yank, Nothing, "Watch mode: yank the current change's file:lines to the clipboard",
        rotate_view, Focuses, "Goto next window",
        rotate_view_reverse, Focuses, "Goto previous window",
        hsplit, Opens, "Horizontal bottom split",
        hsplit_new, Opens, "Horizontal bottom split scratch buffer",
        vsplit, Opens, "Vertical right split",
        vsplit_new, Opens, "Vertical right split scratch buffer",
        wclose, Opens, "Close window",
        wonly, Opens, "Close windows except current",
        select_register, Nothing, "Select register",
        insert_register, Edits, "Insert register",
        copy_between_registers, Edits, "Copy between two registers",
        align_view_middle, Moves, "Align view middle",
        align_view_top, Moves, "Align view top",
        align_view_center, Moves, "Align view center",
        align_view_bottom, Moves, "Align view bottom",
        scroll_up, Moves, "Scroll view up",
        scroll_down, Moves, "Scroll view down",
        match_brackets, Moves, "Goto matching bracket",
        surround_add, Edits, "Surround add",
        surround_replace, Edits, "Surround replace",
        surround_delete, Edits, "Surround delete",
        select_textobject_around, Moves, "Select around object",
        select_textobject_inner, Moves, "Select inside object",
        goto_next_function, Moves, "Goto next function",
        goto_prev_function, Moves, "Goto previous function",
        goto_next_class, Moves, "Goto next type definition",
        goto_prev_class, Moves, "Goto previous type definition",
        goto_next_parameter, Moves, "Goto next parameter",
        goto_prev_parameter, Moves, "Goto previous parameter",
        goto_next_comment, Moves, "Goto next comment",
        goto_prev_comment, Moves, "Goto previous comment",
        goto_next_test, Moves, "Goto next test",
        goto_prev_test, Moves, "Goto previous test",
        goto_next_xml_element, Moves, "Goto next (X)HTML element",
        goto_prev_xml_element, Moves, "Goto previous (X)HTML element",
        goto_next_entry, Moves, "Goto next pairing",
        goto_prev_entry, Moves, "Goto previous pairing",
        goto_next_paragraph, Moves, "Goto next paragraph",
        goto_prev_paragraph, Moves, "Goto previous paragraph",
        dap_launch, Debugs, "Launch debug target",
        dap_restart, Debugs, "Restart debugging session",
        dap_toggle_breakpoint, Debugs, "Toggle breakpoint",
        dap_continue, Debugs, "Continue program execution",
        dap_pause, Debugs, "Pause program execution",
        dap_step_in, Debugs, "Step in",
        dap_step_out, Debugs, "Step out",
        dap_next, Debugs, "Step to next",
        dap_variables, Debugs, "List variables",
        dap_terminate, Debugs, "End debug session",
        dap_edit_condition, Debugs, "Edit breakpoint condition on current line",
        dap_edit_log, Debugs, "Edit breakpoint log message on current line",
        dap_switch_thread, Debugs, "Switch current thread",
        dap_switch_stack_frame, Debugs, "Switch stack frame",
        dap_enable_exceptions, Debugs, "Enable exception breakpoints",
        dap_disable_exceptions, Debugs, "Disable exception breakpoints",
        debug_panel, Debugs, "Show or hide the debug panel",
        debug_panel_focus, Debugs, "Focus the debug panel, or go back to the editor",
        dap_watch, Debugs, "Add a watch expression",
        dap_play, Debugs, "Play or pause the program, line by line (spectator mode)",
        dap_play_step, Debugs, "One playback step (following std, lib or own code)",
        dap_faster, Debugs, "Play faster",
        dap_slower, Debugs, "Play slower",
        dap_fast_forward, Debugs, "Fast forward until a watched value changes",
        dap_run_to_cursor, Debugs, "Run (or play) to the cursor's line",
        dap_next_thread, Debugs, "Spectate the next thread",
        dap_previous_thread, Debugs, "Spectate the previous thread",
        dap_follow_mode, Debugs, "Cycle what playback steps into: std, lib, own",
        dap_freeze_thread, Debugs, "Freeze or thaw the spectated thread",
        dap_solo_thread, Debugs, "Only the spectated thread runs during steps (or all do)",
        dap_rewind_back, Debugs, "Rewind to the stop before",
        dap_rewind_forward, Debugs, "Rewind forward, to live at the end",
        dap_live, Debugs, "Back from rewind to the live position",
        dap_capture_settings, Debugs, "Open the debugger's capture settings",
        dap_clear_time_labels, Debugs, "Clear the time-per-line labels",
        dap_memory, Debugs, "Show the memory of the value under the debug panel's cursor",
        dap_evaluate, Debugs, "Evaluate an expression in the debug console",
        dap_toggle_exceptions, Debugs, "Stop on exceptions (the adapter's filters), or don't",
        debug_mode, Nothing, "Enter debug mode: the debugger as a video player",
        debug_leave, Debugs, "Leave debug mode (the session goes on)",
        debug_view, Debugs, "Debug mode: look around with your own cursor, or follow again",
        debug_play_pause, Debugs, "Debug mode: play or pause",
        debug_line_forward, Debugs, "Debug mode: the next line (in rewind, the next recorded stop)",
        debug_line_back, Debugs, "Debug mode: the previous line (a recorded stop back)",
        debug_breakpoint_forward, Debugs, "Debug mode: the next breakpoint (live, at full speed)",
        debug_breakpoint_back, Debugs, "Debug mode: the previous breakpoint hit",
        debug_breakpoint_kind, Debugs, "Debug mode: the breakpoint's type: any thread, main only, sub-threads only",
        debug_help, Debugs, "Debug mode: its keys",
        shell_pipe, Edits, "Pipe selections through shell command",
        shell_pipe_to, Edits, "Pipe selections into shell command ignoring output",
        shell_insert_output, Edits, "Insert shell command output before selections",
        shell_append_output, Edits, "Append shell command output after selections",
        shell_keep_pipe, Edits, "Filter selections with shell predicate",
        suspend, Opens, "Suspend and return to shell",
        git_diff_view, Opens, "Open a side by side git diff of the current file",
        git_diff_view_vsplit, Opens, "The git diff of the current file, in a split beside it",
        move_lines_up, Edits, "Move selected lines up",
        move_lines_down, Edits, "Move selected lines down",
        blame_line, OpensHere, "Show the git blame of the current line",
        toggle_inline_blame, OpensHere, "Toggle inline git blame",
        yank_diagnostic, OpensHere, "Yank the diagnostic under the cursor, or else the line's commit hash, to the clipboard",
        commit_picker, Opens, "Open the git commit log picker",
        line_history, Opens, "Open the commits that changed the selected lines",
        toggle_explorer, Opens, "Open the file tree at the workspace root, revealing the current file",
        toggle_explorer_root, Opens, "Open the file tree at the workspace root",
        rename_symbol, Edits, "Rename symbol",
        increment, Edits, "Increment item under cursor",
        decrement, Edits, "Decrement item under cursor",
        record_macro, Macros, "Record macro",
        replay_macro, Macros, "Replay macro",
        command_palette, Nothing, "Open command palette",
        goto_word, Moves, "Jump to a two-character label",
        extend_to_word, Moves, "Extend to a two-character label",
        goto_next_tabstop, Edits, "Goto next snippet placeholder",
        goto_prev_tabstop, Edits, "Goto next snippet placeholder",
        rotate_selections_first, Moves, "Make the first selection your primary one",
        rotate_selections_last, Moves, "Make the last selection your primary one",
    );
}

impl fmt::Debug for MappableCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MappableCommand::Static { name, .. } => {
                f.debug_tuple("MappableCommand").field(name).finish()
            }
            MappableCommand::Typable { name, args, .. } => f
                .debug_tuple("MappableCommand")
                .field(name)
                .field(args)
                .finish(),
            MappableCommand::Macro { name, keys, .. } => f
                .debug_tuple("MappableCommand")
                .field(name)
                .field(keys)
                .finish(),
        }
    }
}

impl fmt::Display for MappableCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl std::str::FromStr for MappableCommand {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if let Some(suffix) = s.strip_prefix(':') {
            let (name, args, _) = typed::split_command_line(suffix);
            ensure!(!name.is_empty(), "Expected typable command name");
            typed::TYPABLE_COMMAND_MAP
                .get(name)
                .map(|cmd| {
                    let doc = if args.is_empty() {
                        cmd.doc.to_string()
                    } else {
                        format!(":{} {:?}", cmd.name, args)
                    };
                    MappableCommand::Typable {
                        name: cmd.name.to_owned(),
                        doc,
                        args: args.to_string(),
                    }
                })
                .ok_or_else(|| anyhow!("No TypableCommand named '{}'", s))
        } else if let Some(suffix) = s.strip_prefix('@') {
            vortex_view::input::parse_macro(suffix).map(|keys| Self::Macro {
                name: s.to_string(),
                keys,
            })
        } else {
            MappableCommand::STATIC_COMMAND_LIST
                .iter()
                .find(|cmd| cmd.name() == s)
                .cloned()
                .ok_or_else(|| anyhow!("No command named '{}'", s))
        }
    }
}

impl<'de> Deserialize<'de> for MappableCommand {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(de::Error::custom)
    }
}

impl PartialEq for MappableCommand {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                MappableCommand::Typable {
                    name: first_name,
                    args: first_args,
                    ..
                },
                MappableCommand::Typable {
                    name: second_name,
                    args: second_args,
                    ..
                },
            ) => first_name == second_name && first_args == second_args,
            (
                MappableCommand::Static {
                    name: first_name, ..
                },
                MappableCommand::Static {
                    name: second_name, ..
                },
            ) => first_name == second_name,
            _ => false,
        }
    }
}

fn no_op(_cx: &mut Context) {}

type MoveFn =
    fn(RopeSlice, Range, Direction, usize, Movement, &TextFormat, &mut TextAnnotations) -> Range;

fn move_impl(cx: &mut Context, move_fn: MoveFn, dir: Direction, behaviour: Movement) {
    let count = cx.count();
    let (view, doc) = current!(cx.editor);
    let text = doc.text().slice(..);
    let text_fmt = doc.text_format(view.inner_area(doc).width, None);
    let mut annotations = view.text_annotations(doc, None);

    let selection = doc.selection(view.id).clone().transform(|range| {
        move_fn(
            text,
            range,
            dir,
            count,
            behaviour,
            &text_fmt,
            &mut annotations,
        )
    });
    drop(annotations);
    doc.set_selection(view.id, selection);
}

use vortex_core::movement::{move_horizontally, move_vertically};

fn move_char_left(cx: &mut Context) {
    move_impl(cx, move_horizontally, Direction::Backward, Movement::Move)
}

fn move_char_right(cx: &mut Context) {
    move_impl(cx, move_horizontally, Direction::Forward, Movement::Move)
}

fn move_line_up(cx: &mut Context) {
    move_impl(cx, move_vertically, Direction::Backward, Movement::Move)
}

fn move_line_down(cx: &mut Context) {
    move_impl(cx, move_vertically, Direction::Forward, Movement::Move)
}

fn move_visual_line_up(cx: &mut Context) {
    move_impl(
        cx,
        move_vertically_visual,
        Direction::Backward,
        Movement::Move,
    )
}

fn move_visual_line_down(cx: &mut Context) {
    move_impl(
        cx,
        move_vertically_visual,
        Direction::Forward,
        Movement::Move,
    )
}

fn extend_char_left(cx: &mut Context) {
    move_impl(cx, move_horizontally, Direction::Backward, Movement::Extend)
}

fn extend_char_right(cx: &mut Context) {
    move_impl(cx, move_horizontally, Direction::Forward, Movement::Extend)
}

fn extend_line_up(cx: &mut Context) {
    move_impl(cx, move_vertically, Direction::Backward, Movement::Extend)
}

fn extend_line_down(cx: &mut Context) {
    move_impl(cx, move_vertically, Direction::Forward, Movement::Extend)
}

fn extend_visual_line_up(cx: &mut Context) {
    move_impl(
        cx,
        move_vertically_visual,
        Direction::Backward,
        Movement::Extend,
    )
}

fn extend_visual_line_down(cx: &mut Context) {
    move_impl(
        cx,
        move_vertically_visual,
        Direction::Forward,
        Movement::Extend,
    )
}

fn goto_line_end_impl(view: &mut View, doc: &mut Document, movement: Movement) {
    let text = doc.text().slice(..);

    let selection = doc.selection(view.id).clone().transform(|range| {
        let line = range.cursor_line(text);
        let line_start = text.line_to_char(line);

        let pos = graphemes::prev_grapheme_boundary(text, line_end_char_index(&text, line))
            .max(line_start);

        range.put_cursor(text, pos, movement == Movement::Extend)
    });
    doc.set_selection(view.id, selection);
}

fn goto_line_end(cx: &mut Context) {
    let (view, doc) = current!(cx.editor);
    goto_line_end_impl(
        view,
        doc,
        if cx.editor.mode == Mode::Select {
            Movement::Extend
        } else {
            Movement::Move
        },
    )
}

fn extend_to_line_end(cx: &mut Context) {
    let (view, doc) = current!(cx.editor);
    goto_line_end_impl(view, doc, Movement::Extend)
}

fn goto_line_end_newline_impl(view: &mut View, doc: &mut Document, movement: Movement) {
    let text = doc.text().slice(..);

    let selection = doc.selection(view.id).clone().transform(|range| {
        let line = range.cursor_line(text);
        let pos = line_end_char_index(&text, line);

        range.put_cursor(text, pos, movement == Movement::Extend)
    });
    doc.set_selection(view.id, selection);
}

fn goto_line_end_newline(cx: &mut Context) {
    let (view, doc) = current!(cx.editor);
    goto_line_end_newline_impl(
        view,
        doc,
        if cx.editor.mode == Mode::Select {
            Movement::Extend
        } else {
            Movement::Move
        },
    )
}

fn extend_to_line_end_newline(cx: &mut Context) {
    let (view, doc) = current!(cx.editor);
    goto_line_end_newline_impl(view, doc, Movement::Extend)
}

fn goto_line_start_impl(view: &mut View, doc: &mut Document, movement: Movement) {
    let text = doc.text().slice(..);

    let selection = doc.selection(view.id).clone().transform(|range| {
        let line = range.cursor_line(text);

        // adjust to start of the line
        let pos = text.line_to_char(line);
        range.put_cursor(text, pos, movement == Movement::Extend)
    });
    doc.set_selection(view.id, selection);
}

fn goto_line_start(cx: &mut Context) {
    let (view, doc) = current!(cx.editor);
    goto_line_start_impl(
        view,
        doc,
        if cx.editor.mode == Mode::Select {
            Movement::Extend
        } else {
            Movement::Move
        },
    )
}

fn extend_to_line_start(cx: &mut Context) {
    let (view, doc) = current!(cx.editor);
    goto_line_start_impl(view, doc, Movement::Extend)
}

fn goto_first_nonwhitespace(cx: &mut Context) {
    let (view, doc) = current!(cx.editor);

    goto_first_nonwhitespace_impl(
        view,
        doc,
        if cx.editor.mode == Mode::Select {
            Movement::Extend
        } else {
            Movement::Move
        },
    )
}

fn extend_to_first_nonwhitespace(cx: &mut Context) {
    let (view, doc) = current!(cx.editor);
    goto_first_nonwhitespace_impl(view, doc, Movement::Extend)
}

fn goto_first_nonwhitespace_impl(view: &mut View, doc: &mut Document, movement: Movement) {
    let text = doc.text().slice(..);

    let selection = doc.selection(view.id).clone().transform(|range| {
        let line = range.cursor_line(text);

        if let Some(pos) = text.line(line).first_non_whitespace_char() {
            let pos = pos + text.line_to_char(line);
            range.put_cursor(text, pos, movement == Movement::Extend)
        } else {
            range
        }
    });
    doc.set_selection(view.id, selection);
}

fn move_word_impl<F>(cx: &mut Context, move_fn: F)
where
    F: Fn(RopeSlice, Range, usize) -> Range,
{
    let count = cx.count();
    let (view, doc) = current!(cx.editor);
    let text = doc.text().slice(..);

    let selection = doc
        .selection(view.id)
        .clone()
        .transform(|range| move_fn(text, range, count));
    doc.set_selection(view.id, selection);
}

fn move_next_word_start(cx: &mut Context) {
    move_word_impl(cx, movement::move_next_word_start)
}

fn move_prev_word_start(cx: &mut Context) {
    move_word_impl(cx, movement::move_prev_word_start)
}

fn move_prev_word_end(cx: &mut Context) {
    move_word_impl(cx, movement::move_prev_word_end)
}

fn move_next_word_end(cx: &mut Context) {
    move_word_impl(cx, movement::move_next_word_end)
}

fn move_next_long_word_start(cx: &mut Context) {
    move_word_impl(cx, movement::move_next_long_word_start)
}

fn move_prev_long_word_start(cx: &mut Context) {
    move_word_impl(cx, movement::move_prev_long_word_start)
}

fn move_prev_long_word_end(cx: &mut Context) {
    move_word_impl(cx, movement::move_prev_long_word_end)
}

fn move_next_long_word_end(cx: &mut Context) {
    move_word_impl(cx, movement::move_next_long_word_end)
}

fn move_next_sub_word_start(cx: &mut Context) {
    move_word_impl(cx, movement::move_next_sub_word_start)
}

fn move_prev_sub_word_start(cx: &mut Context) {
    move_word_impl(cx, movement::move_prev_sub_word_start)
}

fn move_prev_sub_word_end(cx: &mut Context) {
    move_word_impl(cx, movement::move_prev_sub_word_end)
}

fn move_next_sub_word_end(cx: &mut Context) {
    move_word_impl(cx, movement::move_next_sub_word_end)
}

fn goto_para_impl<F>(cx: &mut Context, move_fn: F)
where
    F: Fn(RopeSlice, Range, usize, Movement) -> Range + 'static,
{
    let count = cx.count();
    let motion = move |editor: &mut Editor| {
        let (view, doc) = current!(editor);
        let text = doc.text().slice(..);
        let behavior = if editor.mode == Mode::Select {
            Movement::Extend
        } else {
            Movement::Move
        };

        let selection = doc
            .selection(view.id)
            .clone()
            .transform(|range| move_fn(text, range, count, behavior));
        doc.set_selection(view.id, selection);
    };
    cx.editor.apply_motion(motion)
}

fn goto_prev_paragraph(cx: &mut Context) {
    goto_para_impl(cx, movement::move_prev_paragraph)
}

fn goto_next_paragraph(cx: &mut Context) {
    goto_para_impl(cx, movement::move_next_paragraph)
}

fn goto_file_start(cx: &mut Context) {
    goto_file_start_impl(cx, Movement::Move);
}

fn extend_to_file_start(cx: &mut Context) {
    goto_file_start_impl(cx, Movement::Extend);
}

fn goto_file_start_impl(cx: &mut Context, movement: Movement) {
    if cx.count.is_some() {
        goto_line_impl(cx, movement);
    } else {
        let (view, doc) = current!(cx.editor);
        let text = doc.text().slice(..);
        let selection = doc
            .selection(view.id)
            .clone()
            .transform(|range| range.put_cursor(text, 0, movement == Movement::Extend));
        let from = jump_from(view, doc);
        doc.set_selection(view.id, selection);
        cx.editor.record_jump(Jump::FileEdge, from);
    }
}

fn goto_file_end(cx: &mut Context) {
    goto_file_end_impl(cx, Movement::Move);
}

fn extend_to_file_end(cx: &mut Context) {
    goto_file_end_impl(cx, Movement::Extend)
}

fn goto_file_end_impl(cx: &mut Context, movement: Movement) {
    let (view, doc) = current!(cx.editor);
    let text = doc.text().slice(..);
    let pos = doc.text().len_chars();
    let selection = doc
        .selection(view.id)
        .clone()
        .transform(|range| range.put_cursor(text, pos, movement == Movement::Extend));
    let from = jump_from(view, doc);
    doc.set_selection(view.id, selection);
    cx.editor.record_jump(Jump::FileEdge, from);
}

fn extend_word_impl<F>(cx: &mut Context, extend_fn: F)
where
    F: Fn(RopeSlice, Range, usize) -> Range,
{
    let count = cx.count();
    let (view, doc) = current!(cx.editor);
    let text = doc.text().slice(..);

    let selection = doc.selection(view.id).clone().transform(|range| {
        let word = extend_fn(text, range, count);
        let pos = word.cursor(text);
        range.put_cursor(text, pos, true)
    });
    doc.set_selection(view.id, selection);
}

fn extend_next_word_start(cx: &mut Context) {
    extend_word_impl(cx, movement::move_next_word_start)
}

fn extend_prev_word_start(cx: &mut Context) {
    extend_word_impl(cx, movement::move_prev_word_start)
}

fn extend_next_word_end(cx: &mut Context) {
    extend_word_impl(cx, movement::move_next_word_end)
}

fn extend_prev_word_end(cx: &mut Context) {
    extend_word_impl(cx, movement::move_prev_word_end)
}

fn extend_next_long_word_start(cx: &mut Context) {
    extend_word_impl(cx, movement::move_next_long_word_start)
}

fn extend_prev_long_word_start(cx: &mut Context) {
    extend_word_impl(cx, movement::move_prev_long_word_start)
}

fn extend_prev_long_word_end(cx: &mut Context) {
    extend_word_impl(cx, movement::move_prev_long_word_end)
}

fn extend_next_long_word_end(cx: &mut Context) {
    extend_word_impl(cx, movement::move_next_long_word_end)
}

fn extend_next_sub_word_start(cx: &mut Context) {
    extend_word_impl(cx, movement::move_next_sub_word_start)
}

fn extend_prev_sub_word_start(cx: &mut Context) {
    extend_word_impl(cx, movement::move_prev_sub_word_start)
}

fn extend_prev_sub_word_end(cx: &mut Context) {
    extend_word_impl(cx, movement::move_prev_sub_word_end)
}

fn extend_next_sub_word_end(cx: &mut Context) {
    extend_word_impl(cx, movement::move_next_sub_word_end)
}

#[allow(clippy::too_many_arguments)]
fn search_impl(
    editor: &mut Editor,
    regex: &rope::Regex,
    movement: Movement,
    direction: Direction,
    scrolloff: usize,
    wrap_around: bool,
    show_warnings: bool,
) {
    let (view, doc) = current!(editor);
    let text = doc.text().slice(..);
    let selection = doc.selection(view.id);

    // Get the right side of the primary block cursor for forward search, or the
    // grapheme before the start of the selection for reverse search.
    let start = match direction {
        Direction::Forward => text.char_to_byte(graphemes::ensure_grapheme_boundary_next(
            text,
            selection.primary().to(),
        )),
        Direction::Backward => text.char_to_byte(graphemes::ensure_grapheme_boundary_prev(
            text,
            selection.primary().from(),
        )),
    };

    // A regex::Match returns byte-positions in the str. In the case where we
    // do a reverse search and wraparound to the end, we don't need to search
    // the text before the current cursor position for matches, but by slicing
    // it out, we need to add it back to the position of the selection.
    let doc = doc!(editor).text().slice(..);

    // use find_at to find the next match after the cursor, loop around the end
    // Careful, `Regex` uses `bytes` as offsets, not character indices!
    let mut mat = match direction {
        Direction::Forward => regex.find(doc.regex_input_at_bytes(start..)),
        Direction::Backward => regex.find_iter(doc.regex_input_at_bytes(..start)).last(),
    };

    if mat.is_none() {
        if wrap_around {
            mat = match direction {
                Direction::Forward => regex.find(doc.regex_input()),
                Direction::Backward => regex.find_iter(doc.regex_input_at_bytes(start..)).last(),
            };
        }
        if show_warnings {
            if wrap_around && mat.is_some() {
                editor.set_status("Wrapped around document");
            } else {
                editor.set_error("No more matches");
            }
        }
    }

    let (view, doc) = current!(editor);
    let text = doc.text().slice(..);
    let selection = doc.selection(view.id);

    if let Some(mat) = mat {
        let start = text.byte_to_char(mat.start());
        let end = text.byte_to_char(mat.end());

        if end == 0 {
            // skip empty matches that don't make sense
            return;
        }

        // Determine range direction based on the primary range
        let primary = selection.primary();
        let range = Range::new(start, end).with_direction(primary.direction());

        let selection = match movement {
            Movement::Extend => selection.clone().push(range),
            Movement::Move => selection.clone().replace(selection.primary_index(), range),
        };

        doc.set_selection(view.id, selection);
        view.ensure_cursor_in_view_center(doc, scrolloff);
    };
}

fn search_completions(cx: &mut Context, reg: Option<char>) -> Vec<String> {
    let mut items = reg
        .and_then(|reg| cx.editor.registers.read(reg, cx.editor))
        .map_or(Vec::new(), |reg| reg.take(200).collect());
    items.sort_unstable();
    items.dedup();
    items.into_iter().map(|value| value.to_string()).collect()
}

fn search(cx: &mut Context) {
    searcher(cx, Direction::Forward)
}

fn rsearch(cx: &mut Context) {
    searcher(cx, Direction::Backward)
}

fn searcher(cx: &mut Context, direction: Direction) {
    let reg = cx.register.unwrap_or('/');
    let config = cx.editor.config();
    let scrolloff = config.scrolloff;
    let wrap_around = config.search.wrap_around;
    let movement = if cx.editor.mode() == Mode::Select {
        Movement::Extend
    } else {
        Movement::Move
    };

    // TODO: could probably share with select_on_matches?
    let completions = search_completions(cx, Some(reg));

    ui::regex_prompt(
        cx,
        "search:".into(),
        Some(reg),
        move |_editor: &Editor, input: &str| {
            completions
                .iter()
                .filter(|comp| comp.starts_with(input))
                .map(|comp| (0.., comp.clone().into()))
                .collect()
        },
        Some(Jump::Search),
        move |cx, regex, event| {
            if event == PromptEvent::Validate {
                cx.editor.registers.last_search_register = reg;
            } else if event != PromptEvent::Update {
                return;
            }
            search_impl(
                cx.editor,
                &regex,
                movement,
                direction,
                scrolloff,
                wrap_around,
                false,
            );
        },
    );
}

fn search_next_or_prev_impl(cx: &mut Context, movement: Movement, direction: Direction) {
    // in watch mode, and after it until a search, `n`/`N` go through the session's changes
    if movement == Movement::Move
        && cx.register.is_none()
        && crate::watch::jump(cx.editor, direction == Direction::Forward)
    {
        return;
    }
    let count = cx.count();
    let register = cx
        .register
        .unwrap_or(cx.editor.registers.last_search_register);
    let config = cx.editor.config();
    let scrolloff = config.scrolloff;
    if let Some(query) = cx.editor.registers.first(register, cx.editor) {
        let search_config = &config.search;
        let case_insensitive = if search_config.smart_case {
            !query.chars().any(char::is_uppercase)
        } else {
            false
        };
        let wrap_around = search_config.wrap_around;
        let is_crlf = doc!(cx.editor).line_ending == LineEnding::Crlf;
        if let Ok(regex) = rope::RegexBuilder::new()
            .syntax(
                rope::Config::new()
                    .case_insensitive(case_insensitive)
                    .multi_line(true)
                    .crlf(is_crlf),
            )
            .build(&query)
        {
            let from = cx.editor.place();
            for _ in 0..count {
                search_impl(
                    cx.editor,
                    &regex,
                    movement,
                    direction,
                    scrolloff,
                    wrap_around,
                    true,
                );
            }
            cx.editor.record_jump(Jump::Search, from);
        } else {
            let error = format!("Invalid regex: {}", query);
            cx.editor.set_error(error);
        }
    }
}

fn search_next(cx: &mut Context) {
    search_next_or_prev_impl(cx, Movement::Move, Direction::Forward);
}

fn search_prev(cx: &mut Context) {
    search_next_or_prev_impl(cx, Movement::Move, Direction::Backward);
}
fn extend_search_next(cx: &mut Context) {
    search_next_or_prev_impl(cx, Movement::Extend, Direction::Forward);
}

fn extend_search_prev(cx: &mut Context) {
    search_next_or_prev_impl(cx, Movement::Extend, Direction::Backward);
}

fn search_selection(cx: &mut Context) {
    search_selection_impl(cx, false)
}

fn search_selection_detect_word_boundaries(cx: &mut Context) {
    search_selection_impl(cx, true)
}

fn search_selection_impl(cx: &mut Context, detect_word_boundaries: bool) {
    fn is_at_word_start(text: RopeSlice, index: usize) -> bool {
        // This can happen when the cursor is at the last character in
        // the document +1 (ge + j), in this case text.char(index) will panic as
        // it will index out of bounds. See https://github.com/helix-editor/helix/issues/12609
        if index == text.len_chars() {
            return false;
        }
        let ch = text.char(index);
        if index == 0 {
            return char_is_word(ch);
        }
        let prev_ch = text.char(index - 1);

        !char_is_word(prev_ch) && char_is_word(ch)
    }

    fn is_at_word_end(text: RopeSlice, index: usize) -> bool {
        if index == 0 || index == text.len_chars() {
            return false;
        }
        let ch = text.char(index);
        let prev_ch = text.char(index - 1);

        char_is_word(prev_ch) && !char_is_word(ch)
    }

    let register = cx.register.unwrap_or('/');
    let (view, doc) = current!(cx.editor);
    let text = doc.text().slice(..);

    let regex = doc
        .selection(view.id)
        .iter()
        .map(|selection| {
            let add_boundary_prefix =
                detect_word_boundaries && is_at_word_start(text, selection.from());
            let add_boundary_suffix =
                detect_word_boundaries && is_at_word_end(text, selection.to());

            let prefix = if add_boundary_prefix { "\\b" } else { "" };
            let suffix = if add_boundary_suffix { "\\b" } else { "" };

            let word = regex::escape(&selection.fragment(text));
            format!("{}{}{}", prefix, word, suffix)
        })
        .collect::<HashSet<_>>() // Collect into hashset to deduplicate identical regexes
        .into_iter()
        .collect::<Vec<_>>()
        .join("|");

    let msg = format!("register '{}' set to '{}'", register, regex);
    match cx.editor.registers.push(register, regex) {
        Ok(_) => {
            cx.editor.registers.last_search_register = register;
            cx.editor.set_status(msg)
        }
        Err(err) => cx.editor.set_error(err.to_string()),
    }
}

fn make_search_word_bounded(cx: &mut Context) {
    // Defaults to the active search register instead `/` to be more ergonomic assuming most people
    // would use this command following `search_selection`. This avoids selecting the register
    // twice.
    let register = cx
        .register
        .unwrap_or(cx.editor.registers.last_search_register);
    let regex = match cx.editor.registers.first(register, cx.editor) {
        Some(regex) => regex,
        None => return,
    };
    let start_anchored = regex.starts_with("\\b");
    let end_anchored = regex.ends_with("\\b");

    if start_anchored && end_anchored {
        return;
    }

    let mut new_regex = String::with_capacity(
        regex.len() + if start_anchored { 0 } else { 2 } + if end_anchored { 0 } else { 2 },
    );

    if !start_anchored {
        new_regex.push_str("\\b");
    }
    new_regex.push_str(&regex);
    if !end_anchored {
        new_regex.push_str("\\b");
    }

    let msg = format!("register '{}' set to '{}'", register, new_regex);
    match cx.editor.registers.push(register, new_regex) {
        Ok(_) => {
            cx.editor.registers.last_search_register = register;
            cx.editor.set_status(msg)
        }
        Err(err) => cx.editor.set_error(err.to_string()),
    }
}

fn file_picker(cx: &mut Context) {
    let root = find_workspace().0;
    if !root.exists() {
        cx.editor.set_error("Workspace directory does not exist");
        return;
    }
    let picker = ui::file_picker(cx.editor, root);
    cx.push_layer(Box::new(overlaid(picker)));
}

fn file_picker_in_current_buffer_directory(cx: &mut Context) {
    let doc_dir = doc!(cx.editor)
        .path()
        .and_then(|path| path.parent().map(|path| path.to_path_buf()));

    let path = match doc_dir {
        Some(path) => path,
        None => {
            let cwd = vortex_stdx::env::current_working_dir();
            if !cwd.exists() {
                cx.editor.set_error(
                    "Current buffer has no parent and current working directory does not exist",
                );
                return;
            }
            cx.editor.set_error(
                "Current buffer has no parent, opening file picker in current working directory",
            );
            cwd
        }
    };

    let picker = ui::file_picker(cx.editor, path);
    cx.push_layer(Box::new(overlaid(picker)));
}

fn file_picker_in_current_directory(cx: &mut Context) {
    let cwd = vortex_stdx::env::current_working_dir();
    if !cwd.exists() {
        cx.editor
            .set_error("Current working directory does not exist");
        return;
    }
    let picker = ui::file_picker(cx.editor, cwd);
    cx.push_layer(Box::new(overlaid(picker)));
}

fn file_explorer(cx: &mut Context) {
    let root = find_workspace().0;
    if !root.exists() {
        cx.editor.set_error("Workspace directory does not exist");
        return;
    }

    if let Ok(picker) = ui::file_explorer(root, cx.editor) {
        cx.push_layer(Box::new(overlaid(picker)));
    }
}

fn file_explorer_in_current_buffer_directory(cx: &mut Context) {
    let doc_dir = doc!(cx.editor)
        .path()
        .and_then(|path| path.parent().map(|path| path.to_path_buf()));

    let path = match doc_dir {
        Some(path) => path,
        None => {
            let cwd = vortex_stdx::env::current_working_dir();
            if !cwd.exists() {
                cx.editor.set_error(
                    "Current buffer has no parent and current working directory does not exist",
                );
                return;
            }
            cx.editor.set_error(
                "Current buffer has no parent, opening file explorer in current working directory",
            );
            cwd
        }
    };

    if let Ok(picker) = ui::file_explorer(path, cx.editor) {
        cx.push_layer(Box::new(overlaid(picker)));
    }
}

fn file_explorer_in_current_directory(cx: &mut Context) {
    let cwd = vortex_stdx::env::current_working_dir();
    if !cwd.exists() {
        cx.editor
            .set_error("Current working directory does not exist");
        return;
    }

    if let Ok(picker) = ui::file_explorer(cwd, cx.editor) {
        cx.push_layer(Box::new(overlaid(picker)));
    }
}

struct PathStyleConfig {
    directory_style: Style,
    number_style: Style,
    colon_style: Style,
}

impl PathStyleConfig {
    fn new(theme: &vortex_view::Theme) -> Self {
        Self {
            directory_style: theme.get("ui.text.directory"),
            number_style: theme.get("constant.numeric.integer"),
            colon_style: theme.get("punctuation"),
        }
    }

    fn stylize<'a>(&self, path: Option<&'a Path>, line: Option<usize>) -> Cell<'a> {
        let mut spans = Vec::new();
        if let Some(path) = path {
            let directories = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(|p| format!("{}{}", p.display(), std::path::MAIN_SEPARATOR))
                .unwrap_or_default();
            spans.push(Span::styled(directories, self.directory_style));
        }
        let filename = path.as_ref().map_or(SCRATCH_BUFFER_NAME.into(), |path| {
            path.file_name()
                .expect("all document names are normalized (can't end in `..`)")
                .to_string_lossy()
        });
        spans.push(Span::raw(filename));
        if let Some(line) = line {
            spans.extend([
                Span::styled(":", self.colon_style),
                Span::styled((line + 1).to_string(), self.number_style),
            ]);
        }

        Cell::from(Spans::from(spans))
    }
}

fn buffer_picker(cx: &mut Context) {
    let current = view!(cx.editor).doc;
    let focused_screen = cx.editor.tree.focused_screen();

    /// A buffer, or a screen open in a window (this fork: shown or hidden), named by its kind.
    enum Item {
        Text(DocumentId),
        Screen(vortex_view::screen::ScreenId),
    }

    struct BufferMeta<'a> {
        item: Item,
        /// The document's id, or the screen's kind.
        id: String,
        path: Option<Cow<'a, Path>>,
        /// A screen's name.
        name: Option<String>,
        is_modified: bool,
        is_current: bool,
        focused_at: Option<std::time::Instant>,
    }

    let new_meta = |doc: &Document| BufferMeta {
        item: Item::Text(doc.id()),
        id: doc.id().to_string(),
        path: doc
            .path()
            .map(ToOwned::to_owned)
            .map(vortex_stdx::path::get_relative_path),
        // a past version (this fork) has no path: its name, `src/main.rs @ a1b2c3d`
        name: doc.past().map(|past| past.name.clone()),
        is_modified: doc.is_modified(),
        is_current: doc.id() == current && focused_screen.is_none(),
        focused_at: Some(doc.focused_at),
    };

    // the buffers, not the lines of a screen (a terminal's in view mode)
    let mut items = cx
        .editor
        .documents
        .values()
        .filter(|doc| doc.lines_of().is_none())
        .map(new_meta)
        .collect::<Vec<BufferMeta>>();

    // mru
    items.sort_unstable_by_key(|item| std::cmp::Reverse(item.focused_at));
    // then the screens open in windows, by kind
    items.extend(cx.editor.screens.iter().map(|screen| BufferMeta {
        item: Item::Screen(screen.id()),
        id: screen.kind.label().to_string(),
        path: None,
        name: Some(screen.name.clone()),
        is_modified: false,
        is_current: Some(screen.id()) == focused_screen,
        focused_at: None,
    }));

    let columns = [
        PickerColumn::new("id", |meta: &BufferMeta, _| meta.id.as_str().into()),
        PickerColumn::new("flags", |meta: &BufferMeta, _| {
            let mut flags = String::new();
            if meta.is_modified {
                flags.push('+');
            }
            if meta.is_current {
                flags.push('*');
            }
            flags.into()
        }),
        PickerColumn::new(
            "path",
            |meta: &BufferMeta, config: &PathStyleConfig| match &meta.name {
                Some(name) => name.as_str().into(),
                None => config.stylize(meta.path.as_deref(), None),
            },
        ),
    ];

    let initial_cursor = if cx
        .editor
        .config()
        .buffer_picker
        .start_position
        .is_previous()
        && !items.is_empty()
    {
        1
    } else {
        0
    };

    let picker = Picker::new(
        columns,
        2,
        items,
        PathStyleConfig::new(&cx.editor.theme),
        |cx, meta, action| match meta.item {
            Item::Text(id) => cx.editor.switch(id, action),
            // a screen goes to its window, or back where it was
            Item::Screen(id) => {
                cx.editor.show_screen(id);
            }
        },
    )
    .with_initial_cursor(initial_cursor)
    .with_preview(|editor, meta| {
        let Item::Text(id) = meta.item else {
            return None;
        };
        let doc = &editor.documents.get(&id)?;
        let lines = doc.selections().values().next().map(|selection| {
            let cursor_line = selection.primary().cursor_line(doc.text().slice(..));
            (cursor_line, cursor_line)
        });
        Some((id.into(), lines))
    });
    cx.push_layer(Box::new(overlaid(picker)));
}

pub(crate) struct FileChangeData {
    cwd: PathBuf,
    style_untracked: Style,
    style_modified: Style,
    style_conflict: Style,
    style_deleted: Style,
    style_renamed: Style,
}

impl FileChangeData {
    pub(crate) fn new(editor: &Editor, cwd: PathBuf) -> Self {
        Self {
            cwd,
            style_untracked: editor.theme.get("diff.plus"),
            style_modified: editor.theme.get("diff.delta"),
            style_conflict: editor.theme.get("diff.delta.conflict"),
            style_deleted: editor.theme.get("diff.minus"),
            style_renamed: editor.theme.get("diff.delta.moved"),
        }
    }

    /// The text of the "change" column, and its style.
    pub(crate) fn label(&self, change: &FileChange) -> (&'static str, Style) {
        match change {
            FileChange::Untracked { .. } => ("+ untracked", self.style_untracked),
            FileChange::Added { .. } => ("+ added", self.style_untracked),
            FileChange::Modified { .. } => ("~ modified", self.style_modified),
            FileChange::Conflict { .. } => ("x conflict", self.style_conflict),
            FileChange::Deleted { .. } => ("- deleted", self.style_deleted),
            FileChange::Renamed { .. } => ("> renamed", self.style_renamed),
        }
    }

    /// The text of the "path" column: the path relative to the working directory, both paths
    /// of a rename.
    pub(crate) fn path(&self, change: &FileChange) -> String {
        let display_path = |path: &Path| {
            path.strip_prefix(&self.cwd)
                .unwrap_or(path)
                .display()
                .to_string()
        };
        match change {
            FileChange::Renamed { from_path, to_path } => {
                format!("{} -> {}", display_path(from_path), display_path(to_path))
            }
            change => display_path(change.path()),
        }
    }
}

/// The "change" and "path" columns of a picker of changed files, and their data.
pub(crate) fn file_change_columns(
    editor: &Editor,
    cwd: PathBuf,
) -> (
    [PickerColumn<FileChange, FileChangeData>; 2],
    FileChangeData,
) {
    let columns = [
        PickerColumn::new("change", |change: &FileChange, data: &FileChangeData| {
            let (label, style) = data.label(change);
            Span::styled(label, style).into()
        }),
        PickerColumn::new("path", |change: &FileChange, data: &FileChangeData| {
            data.path(change).into()
        }),
    ];
    (columns, FileChangeData::new(editor, cwd))
}

fn changed_file_picker(cx: &mut Context) {
    let cwd = vortex_stdx::env::current_working_dir();
    if !cwd.exists() {
        cx.editor
            .set_error("Current working directory does not exist");
        return;
    }

    let (columns, data) = file_change_columns(cx.editor, cwd.clone());
    let picker = Picker::new(
        columns,
        1, // path
        [],
        data,
        |cx, meta: &FileChange, action| {
            let path_to_open = meta.path();
            if let Err(e) = cx.editor.open(path_to_open, action) {
                let err = if let Some(err) = e.source() {
                    format!("{}", err)
                } else {
                    format!("unable to open \"{}\"", path_to_open.display())
                };
                cx.editor.set_error(err);
            }
        },
    )
    .with_preview(|_editor, meta| Some((meta.path().into(), None)))
    .with_stacked_key_handler(crate::ctrl!('g'), diff_view::open_from_picker);
    let injector = picker.injector();

    let trust_full = cx
        .editor
        .workspace_trust
        .query(
            &vortex_loader::find_workspace_in(&cwd).0,
            vortex_loader::workspace_trust::TrustQuery::Git,
        )
        .is_trusted();
    cx.editor
        .diff_providers
        .clone()
        .for_each_changed_file(cwd, trust_full, move |change| match change {
            Ok(change) => injector.push(change).is_ok(),
            Err(err) => {
                status::report_blocking(err);
                true
            }
        });
    cx.push_layer(Box::new(overlaid(picker)));
}

fn watch_look(cx: &mut Context) {
    crate::watch::look(cx.editor);
}

fn watch_next_change(cx: &mut Context) {
    if !crate::watch::jump(cx.editor, true) {
        cx.editor.set_error("no watch session");
    }
}

fn watch_prev_change(cx: &mut Context) {
    if !crate::watch::jump(cx.editor, false) {
        cx.editor.set_error("no watch session");
    }
}

fn watch_changes(cx: &mut Context) {
    cx.callback.push(Box::new(|compositor, cx| {
        crate::watch::open_changes(cx.editor, compositor);
    }));
}

fn watch_leave(cx: &mut Context) {
    crate::watch::leave(cx.editor);
}

fn watch_accept(cx: &mut Context) {
    crate::watch::accept(cx.editor);
}

fn watch_reject(cx: &mut Context) {
    match crate::watch::reject(cx.editor) {
        Ok(crate::watch::Rejection::Done(message)) => cx.editor.set_status(message),
        Ok(crate::watch::Rejection::ConfirmDelete(path)) => {
            let shown = crate::yank_place::shown_path(&path, false);
            // a question that waits for its answer
            cx.editor
                .set_warning(format!("Delete {shown}, created this session? (y/n)"));
            cx.on_next_key(move |cx, event| {
                if event.code != KeyCode::Char('y') || !event.modifiers.is_empty() {
                    cx.editor.set_status(format!("Kept {shown}"));
                    return;
                }
                match crate::watch::delete_created(cx.editor, &path) {
                    Ok(message) => cx.editor.set_status(message),
                    Err(err) => cx.editor.set_error(err.to_string()),
                }
            });
        }
        Err(err) => cx.editor.set_error(err.to_string()),
    }
}

fn watch_yank(cx: &mut Context) {
    crate::watch::yank(cx.editor);
}

fn debug_mode(cx: &mut Context) {
    crate::debug::mode::enter(cx.editor);
}

fn debug_leave(cx: &mut Context) {
    crate::debug::mode::leave(cx.editor);
}

fn debug_view(cx: &mut Context) {
    crate::debug::mode::toggle_view(cx.editor);
}

fn debug_play_pause(cx: &mut Context) {
    crate::debug::mode::play_pause(cx.editor, |editor| {
        // the spectated thread, else the one the panel shows, else the first
        let key = crate::debug::playback::spectated(editor).or_else(|| {
            let client = editor.debug.adapters.get_active_client()?;
            let thread = client
                .thread_id
                .or_else(|| editor.debug.threads_of(client.id()).first().map(|t| t.id))?;
            Some(crate::debug::spectator_key(client.id(), thread))
        });
        if let Some(key) = key {
            crate::debug::playback::pause_thread(editor, key);
        }
    });
}

fn debug_line_forward(cx: &mut Context) {
    crate::debug::mode::line_forward(cx.editor);
}

fn debug_line_back(cx: &mut Context) {
    crate::debug::mode::line_back(cx.editor);
}

fn debug_breakpoint_forward(cx: &mut Context) {
    if cx.editor.debug.is_rewinding() || !crate::debug::bar::has_session(cx.editor) {
        crate::debug::mode::breakpoint_forward(cx.editor, |_| {});
    } else {
        dap_continue(cx);
    }
}

fn debug_breakpoint_back(cx: &mut Context) {
    crate::debug::mode::breakpoint_back(cx.editor);
}

fn debug_breakpoint_kind(cx: &mut Context) {
    if crate::debug::breakpoints::outside_debug_mode(cx.editor) {
        return;
    }
    crate::debug::mode::cycle_breakpoint_kind(cx.editor);
}

fn debug_help(cx: &mut Context) {
    cx.callback.push(Box::new(|compositor, _cx| {
        let Some(view) = compositor.find::<ui::EditorView>() else {
            return;
        };
        let Some(mut info) = view
            .keymaps
            .layer_infobox(crate::keymap::Layer::Debug, " Debug mode · any key closes ")
        else {
            return;
        };
        // in its own box, "Debug mode: " goes without saying
        info.text = info.text.replace("Debug mode: ", "");
        info.width = info
            .text
            .lines()
            .filter(|line| !line.starts_with('─'))
            .map(|line| vortex_core::unicode::width::UnicodeWidthStr::width(line) as u16)
            .max()
            .unwrap_or(info.width);
        compositor.push(Box::new(ui::keyhelp::KeyHelp::from_info(info)));
    }));
}

/// The most recent commands kept for the palette.
pub const RECENT_COMMANDS: usize = 50;

/// The commands run from the command palette or the command line this session, the most recent
/// first: the palette lists them first. Kept in the editor's extensions, in memory only.
#[derive(Default)]
struct RecentCommands(Vec<String>);

/// The commands run from the command palette or the command line this session, the most recent
/// first.
pub fn recent_commands(editor: &Editor) -> &[String] {
    editor
        .extensions
        .get::<RecentCommands>()
        .map_or(&[], |recent| &recent.0)
}

/// Remembers that the command `name` ran from the palette or the command line (typed commands
/// as `:name`), for the palette to list it first.
pub fn remember_command(editor: &mut Editor, name: &str) {
    let recent = &mut editor.extensions.get_or_default::<RecentCommands>().0;
    recent.retain(|recent| recent != name);
    recent.insert(0, name.to_string());
    recent.truncate(RECENT_COMMANDS);
}

/// How the palette remembers a command it ran (this fork): `:name` for a typed command.
pub(crate) fn palette_key(command: &MappableCommand) -> String {
    match command {
        MappableCommand::Typable { name, .. } => format!(":{name}"),
        command => command.name().to_string(),
    }
}

pub fn command_palette(cx: &mut Context) {
    let register = cx.register;
    let count = cx.count;

    cx.callback.push(Box::new(
        move |compositor: &mut Compositor, cx: &mut compositor::Context| {
            let keymap = compositor.find::<ui::EditorView>().unwrap().keymaps.map()
                [&cx.editor.mode]
                .reverse_map();

            let commands = MappableCommand::STATIC_COMMAND_LIST.iter().cloned().chain(
                typed::TYPABLE_COMMAND_LIST
                    .iter()
                    .filter(|cmd| !typed::HIDDEN_COMMANDS.contains(&cmd.name))
                    .map(|cmd| MappableCommand::Typable {
                        name: cmd.name.to_owned(),
                        args: String::new(),
                        doc: cmd.doc.to_owned(),
                    }),
            );
            // the commands run this session first, the most recent first (this fork); with a
            // query, they win ties
            let recent: HashMap<String, u32> = recent_commands(cx.editor)
                .iter()
                .enumerate()
                .map(|(rank, name)| (name.clone(), rank as u32))
                .collect();
            let mut commands: Vec<MappableCommand> = commands.collect();
            commands.sort_by_key(|command| {
                recent
                    .get(&palette_key(command))
                    .copied()
                    .unwrap_or(u32::MAX)
            });

            let columns = [
                ui::PickerColumn::new("name", |item, _| match item {
                    MappableCommand::Typable { name, .. } => format!(":{name}").into(),
                    MappableCommand::Static { name, .. } => (*name).into(),
                    MappableCommand::Macro { .. } => {
                        unreachable!("macros aren't included in the command palette")
                    }
                }),
                ui::PickerColumn::new(
                    "bindings",
                    |item: &MappableCommand, keymap: &crate::keymap::ReverseKeymap| {
                        keymap
                            .get(item.name())
                            .map(|bindings| {
                                bindings.iter().fold(String::new(), |mut acc, bind| {
                                    if !acc.is_empty() {
                                        acc.push(' ');
                                    }
                                    for key in bind {
                                        acc.push_str(&key.key_sequence_format());
                                    }
                                    acc
                                })
                            })
                            .unwrap_or_default()
                            .into()
                    },
                ),
                ui::PickerColumn::new("doc", |item: &MappableCommand, _| item.doc().into()),
            ];

            // what the command asks of the compositor (a picker to open, a step through history)
            // runs once the palette has closed
            let pending: std::rc::Rc<std::cell::RefCell<Vec<compositor::Callback>>> =
                Default::default();
            let queue = pending.clone();
            let picker = Picker::new(columns, 0, commands, keymap, move |cx, command, _action| {
                let mut ctx = Context {
                    register,
                    count,
                    editor: cx.editor,
                    callback: Vec::new(),
                    on_next_key_callback: None,
                    jobs: cx.jobs,
                };
                let focus = view!(ctx.editor).id;

                remember_command(ctx.editor, &palette_key(command));
                command.execute(&mut ctx);
                queue.borrow_mut().append(&mut ctx.callback);

                if ctx.editor.tree.contains(focus) {
                    let config = ctx.editor.config();
                    let mode = ctx.editor.mode();
                    let view = view_mut!(ctx.editor, focus);
                    let doc = doc_mut!(ctx.editor, &view.doc);

                    view.ensure_cursor_in_view(doc, config.scrolloff);

                    if mode != Mode::Insert {
                        doc.append_changes_to_history(view);
                    }
                }
            })
            // its commands record their own jumps (this fork: history)
            .without_jumps()
            .with_after_close(pending)
            .with_tie_rank(move |command| {
                recent
                    .get(&palette_key(command))
                    .copied()
                    .unwrap_or(u32::MAX)
            });
            compositor.push(Box::new(overlaid(picker)));
        },
    ));
}

fn last_picker(cx: &mut Context) {
    // TODO: last picker does not seem to work well with buffer_picker
    cx.callback.push(Box::new(|compositor, cx| {
        if let Some(picker) = compositor.last_picker.take() {
            compositor.push(picker);
        } else {
            cx.editor.set_error("no last picker")
        }
    }));
}

/// `:yank-diagnostic` on a key (this fork): to the clipboard, or to the register typed before.
fn yank_diagnostic(cx: &mut Context) {
    let reg = cx.register.unwrap_or('+');
    if let Err(err) = typed::yank_diagnostic_impl(cx.editor, reg) {
        cx.editor.set_error(err.to_string());
    }
}

//

/// `V` (this fork): the Markdown render mode of the buffer, or back to its source (the render
/// mode takes this command over while it is up).
fn markdown_view(cx: &mut Context) {
    crate::markdown_view::toggle(cx.editor);
}

/// `V` (this fork): Codex at the buffer's file; the render mode on a Markdown buffer.
fn codex_view(cx: &mut Context) {
    if let Err(error) = crate::codex::view(cx.editor) {
        cx.editor.set_error(error.to_string());
    }
}

/// `Space V` (this fork): Codex at the buffer's file's folder.
fn codex_folder(cx: &mut Context) {
    if let Err(error) = crate::codex::folder(cx.editor) {
        cx.editor.set_error(error.to_string());
    }
}

/// `space o` (this fork): the diagram block of the Folio document under the cursor, shown in
/// the Folio window and bound to it (see FORK.md, "Folio documents").
fn folio_load(cx: &mut Context) {
    if let Err(error) = crate::folios::commands::load(cx.editor) {
        cx.editor.set_error(error.to_string());
    }
}

/// `space x` (this fork): runs the shell block under the cursor of a Folio document, or the
/// selected lines of it; never more than that one block.
fn folio_run(cx: &mut Context) {
    if let Some(ask) = crate::folios::runs::run_focused(cx.editor) {
        cx.push_layer(Box::new(crate::folios::runs::question(ask)));
    }
}

/// `C-w V` (this fork): the page of the Markdown buffer in a split beside its source.
fn markdown_view_vsplit(cx: &mut Context) {
    if !crate::markdown_view::is_markdown(doc!(cx.editor)) {
        cx.editor.set_error("Not a Markdown buffer");
        return;
    }
    split(cx.editor, Action::VerticalSplit);
    crate::markdown_view::open(cx.editor, crate::markdown_view::Start::Source);
}

fn history_toggle(cx: &mut Context) {
    crate::history::toggle(cx);
}

fn history_back(cx: &mut Context) {
    crate::history::back(cx);
}

fn history_forward(cx: &mut Context) {
    crate::history::forward(cx);
}

fn backlinks_picker(cx: &mut Context) {
    crate::markdown_links::scan::backlinks_picker(cx);
}

fn history_picker(cx: &mut Context) {
    crate::history::history_picker(cx);
}

fn toggle_bookmark(cx: &mut Context) {
    crate::history::toggle_bookmark(cx);
}

fn next_bookmark(cx: &mut Context) {
    crate::history::next_bookmark(cx);
}

fn prev_bookmark(cx: &mut Context) {
    crate::history::prev_bookmark(cx);
}

fn bookmark_picker(cx: &mut Context) {
    crate::history::bookmark_picker(cx);
}

fn rotate_view(cx: &mut Context) {
    cx.editor.focus_next()
}

fn rotate_view_reverse(cx: &mut Context) {
    cx.editor.focus_prev()
}

fn jump_view_right(cx: &mut Context) {
    cx.editor.focus_direction(tree::Direction::Right)
}

fn jump_view_left(cx: &mut Context) {
    cx.editor.focus_direction(tree::Direction::Left)
}

fn jump_view_up(cx: &mut Context) {
    cx.editor.focus_direction(tree::Direction::Up)
}

fn jump_view_down(cx: &mut Context) {
    cx.editor.focus_direction(tree::Direction::Down)
}

fn swap_view_right(cx: &mut Context) {
    cx.editor.swap_split_in_direction(tree::Direction::Right)
}

fn swap_view_left(cx: &mut Context) {
    cx.editor.swap_split_in_direction(tree::Direction::Left)
}

fn swap_view_up(cx: &mut Context) {
    cx.editor.swap_split_in_direction(tree::Direction::Up)
}

fn swap_view_down(cx: &mut Context) {
    cx.editor.swap_split_in_direction(tree::Direction::Down)
}

fn toggle_terminal(cx: &mut Context) {
    crate::terminal::window::toggle_scratch(cx.editor);
    // the popups belong to the window that was left
    cx.callback
        .push(Box::new(|compositor, _| compositor.close_popups()));
}

fn rerun_last_command(cx: &mut Context) {
    crate::terminal::window::rerun(cx.editor);
}

fn hsplit_terminal(cx: &mut Context) {
    crate::terminal::window::open_new(cx.editor, tree::Layout::Horizontal);
}

fn vsplit_terminal(cx: &mut Context) {
    crate::terminal::window::open_new(cx.editor, tree::Layout::Vertical);
}

fn terminal_edit_command(cx: &mut Context) {
    crate::terminal::edit::request(cx.editor);
}

fn terminal_next_prompt(cx: &mut Context) {
    crate::terminal::modes::goto_prompt(cx.editor, true, cx.count());
}

fn terminal_prev_prompt(cx: &mut Context) {
    crate::terminal::modes::goto_prompt(cx.editor, false, cx.count());
}

fn terminal_select_output(cx: &mut Context) {
    crate::terminal::modes::select_output(cx.editor);
}

fn transpose_view(cx: &mut Context) {
    cx.editor.transpose_view()
}

/// Open a new split in the given direction specified by the action.
///
/// Maintain the current view (both the cursor's position and view in document).
fn split(editor: &mut Editor, action: Action) {
    let (view, doc) = current!(editor);
    let id = doc.id();
    let selection = doc.selection(view.id).clone();
    let offset = doc.view_offset(view.id);

    editor.switch(id, action);

    // match the selection in the previous view
    let (view, doc) = current!(editor);
    doc.set_selection(view.id, selection);
    // match the view scroll offset (switch doesn't handle this fully
    // since the selection is only matched after the split)
    doc.set_view_offset(view.id, offset);
}

fn hsplit(cx: &mut Context) {
    if !crate::screens::split(cx.editor, tree::Layout::Horizontal) {
        split(cx.editor, Action::HorizontalSplit);
    }
}

fn hsplit_new(cx: &mut Context) {
    cx.editor.new_file(Action::HorizontalSplit);
}

fn vsplit(cx: &mut Context) {
    if !crate::screens::split(cx.editor, tree::Layout::Vertical) {
        split(cx.editor, Action::VerticalSplit);
    }
}

fn vsplit_new(cx: &mut Context) {
    cx.editor.new_file(Action::VerticalSplit);
}

fn wclose(cx: &mut Context) {
    // the last window (this fork: of either kind)
    if cx.editor.tree.windows().count() == 1 {
        if let Err(err) = typed::buffers_remaining_impl(cx.editor) {
            cx.editor.set_error(err.to_string());
            return;
        }
    }
    // close the focused window, a screen's too (this fork), with what it covers
    let focus = cx.editor.tree.focus;
    cx.editor.close(focus);
}

fn wonly(cx: &mut Context) {
    // every other window, of either kind (this fork)
    let windows = cx
        .editor
        .tree
        .windows()
        .map(|(window, focus)| (window.id(), focus))
        .collect::<Vec<_>>();
    for (id, focus) in windows {
        if !focus && cx.editor.tree.contains(id) {
            cx.editor.close(id);
        }
    }
}

#[derive(Eq, PartialEq)]
enum ShellBehavior {
    Replace,
    Ignore,
    Insert,
    Append,
}

fn shell_pipe(cx: &mut Context) {
    shell_prompt_for_behavior(cx, "pipe:".into(), ShellBehavior::Replace);
}

fn shell_pipe_to(cx: &mut Context) {
    shell_prompt_for_behavior(cx, "pipe-to:".into(), ShellBehavior::Ignore);
}

fn shell_insert_output(cx: &mut Context) {
    shell_prompt_for_behavior(cx, "insert-output:".into(), ShellBehavior::Insert);
}

fn shell_append_output(cx: &mut Context) {
    shell_prompt_for_behavior(cx, "append-output:".into(), ShellBehavior::Append);
}

fn shell_keep_pipe(cx: &mut Context) {
    shell_prompt(cx, "keep-pipe:".into(), |cx, args| {
        let shell = &cx.editor.config().shell;
        let (view, doc) = current!(cx.editor);
        let selection = doc.selection(view.id);

        let mut ranges = SmallVec::with_capacity(selection.len());
        let old_index = selection.primary_index();
        let mut index: Option<usize> = None;
        let text = doc.text().slice(..);

        for (i, range) in selection.ranges().iter().enumerate() {
            let fragment = range.slice(text);
            if let Err(err) = shell_impl(shell, args.join(" ").as_str(), Some(fragment.into())) {
                log::debug!("Shell command failed: {}", err);
            } else {
                ranges.push(*range);
                if i >= old_index && index.is_none() {
                    index = Some(ranges.len() - 1);
                }
            }
        }

        if ranges.is_empty() {
            cx.editor.set_error("No selections remaining");
            return;
        }

        let index = index.unwrap_or_else(|| ranges.len() - 1);
        doc.set_selection(view.id, Selection::new(ranges, index));
    });
}

fn shell_impl(shell: &[String], cmd: &str, input: Option<Rope>) -> anyhow::Result<Tendril> {
    tokio::task::block_in_place(|| vortex_lsp::block_on(shell_impl_async(shell, cmd, input)))
}

async fn shell_impl_async(
    shell: &[String],
    cmd: &str,
    input: Option<Rope>,
) -> anyhow::Result<Tendril> {
    use std::process::Stdio;
    use tokio::process::Command;
    ensure!(!shell.is_empty(), "No shell set");

    let mut process = Command::new(&shell[0]);
    process
        .args(&shell[1..])
        .arg(cmd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if input.is_some() {
        process.stdin(Stdio::piped());
    } else {
        process.stdin(Stdio::null());
    }

    let mut process = match process.spawn() {
        Ok(process) => process,
        Err(e) => {
            log::error!("Failed to start shell: {}", e);
            return Err(e.into());
        }
    };
    let output = if let Some(mut stdin) = process.stdin.take() {
        let input_task = tokio::spawn(async move {
            if let Some(input) = input {
                vortex_view::document::to_writer(&mut stdin, (encoding::UTF_8, false), &input)
                    .await?;
            }
            anyhow::Ok(())
        });
        let (output, _) = tokio::join! {
            process.wait_with_output(),
            input_task,
        };
        output?
    } else {
        // Process has no stdin, so we just take the output
        process.wait_with_output().await?
    };

    let output = if !output.status.success() {
        if output.stderr.is_empty() {
            match output.status.code() {
                Some(exit_code) => bail!("Shell command failed: status {}", exit_code),
                None => bail!("Shell command failed"),
            }
        }
        String::from_utf8_lossy(&output.stderr)
        // Prioritize `stderr` output over `stdout`
    } else if !output.stderr.is_empty() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        log::debug!("Command printed to stderr: {stderr}");
        stderr
    } else {
        String::from_utf8_lossy(&output.stdout)
    };

    Ok(Tendril::from(output))
}

fn shell(cx: &mut compositor::Context, cmd: &str, behavior: &ShellBehavior) {
    let pipe = match behavior {
        ShellBehavior::Replace | ShellBehavior::Ignore => true,
        ShellBehavior::Insert | ShellBehavior::Append => false,
    };

    let config = cx.editor.config();
    let shell = &config.shell;
    let (view, doc) = current!(cx.editor);
    let selection = doc.selection(view.id);

    let mut changes = Vec::with_capacity(selection.len());
    let mut ranges = SmallVec::with_capacity(selection.len());
    let text = doc.text().slice(..);

    let mut shell_output: Option<Tendril> = None;
    let mut offset = 0isize;
    for range in selection.ranges() {
        let output = if let Some(output) = shell_output.as_ref() {
            output.clone()
        } else {
            let input = range.slice(text);
            match shell_impl(shell, cmd, pipe.then(|| input.into())) {
                Ok(mut output) => {
                    if !input.ends_with("\n") && output.ends_with('\n') {
                        output.pop();
                        if output.ends_with('\r') {
                            output.pop();
                        }
                    }

                    if !pipe {
                        shell_output = Some(output.clone());
                    }
                    output
                }
                Err(err) => {
                    cx.editor.set_error(err.to_string());
                    return;
                }
            }
        };

        let output_len = output.chars().count();

        let (from, to, deleted_len) = match behavior {
            ShellBehavior::Replace => (range.from(), range.to(), range.len()),
            ShellBehavior::Insert => (range.from(), range.from(), 0),
            ShellBehavior::Append => (range.to(), range.to(), 0),
            _ => (range.from(), range.from(), 0),
        };

        // These `usize`s cannot underflow because selection ranges cannot overlap.
        let anchor = to
            .checked_add_signed(offset)
            .expect("Selection ranges cannot overlap")
            .checked_sub(deleted_len)
            .expect("Selection ranges cannot overlap");
        let new_range = Range::new(anchor, anchor + output_len).with_direction(range.direction());
        ranges.push(new_range);
        offset = offset
            .checked_add_unsigned(output_len)
            .expect("Selection ranges cannot overlap")
            .checked_sub_unsigned(deleted_len)
            .expect("Selection ranges cannot overlap");

        changes.push((from, to, Some(output)));
    }

    if behavior != &ShellBehavior::Ignore {
        let transaction = Transaction::change(doc.text(), changes.into_iter())
            .with_selection(Selection::new(ranges, selection.primary_index()));
        doc.apply(&transaction, view.id);
        doc.append_changes_to_history(view);
    }

    // after replace cursor may be out of bounds, do this to
    // make sure cursor is in view and update scroll as well
    view.ensure_cursor_in_view(doc, config.scrolloff);
}

fn shell_prompt<F>(cx: &mut Context, prompt: Cow<'static, str>, mut callback_fn: F)
where
    F: FnMut(&mut compositor::Context, Args) + 'static,
{
    ui::prompt(
        cx,
        prompt,
        Some('|'),
        |editor, input| complete_command_args(editor, SHELL_SIGNATURE, &SHELL_COMPLETER, input, 0),
        move |cx, input, event| {
            if event != PromptEvent::Validate || input.is_empty() {
                return;
            }
            match Args::parse(input, SHELL_SIGNATURE, true, |token| {
                expansion::expand(cx.editor, token).map_err(|err| err.into())
            }) {
                Ok(args) => callback_fn(cx, args),
                Err(err) => cx.editor.set_error(err.to_string()),
            }
        },
    );
}

fn shell_prompt_for_behavior(cx: &mut Context, prompt: Cow<'static, str>, behavior: ShellBehavior) {
    shell_prompt(cx, prompt, move |cx, args| {
        shell(cx, args.join(" ").as_str(), &behavior)
    })
}

fn git_diff_view(cx: &mut Context) {
    cx.callback.push(Box::new(|compositor, cx| {
        diff_view::open_current(cx.editor, compositor, false)
    }));
}

/// `C-w =` (this fork): the diff of the current file in a split beside it.
fn git_diff_view_vsplit(cx: &mut Context) {
    cx.callback.push(Box::new(|compositor, cx| {
        diff_view::open_current(cx.editor, compositor, true)
    }));
}

fn commit_picker(cx: &mut Context) {
    if let Some(picker) = git_log::commit_picker(cx.editor) {
        cx.push_layer(Box::new(overlaid(picker)));
    }
}

fn line_history(cx: &mut Context) {
    if let Some(picker) = line_history::open(cx.editor) {
        cx.push_layer(Box::new(overlaid(picker)));
    }
}

fn toggle_explorer(cx: &mut Context) {
    ui::explorer::open(cx, true);
}

fn toggle_explorer_root(cx: &mut Context) {
    ui::explorer::open(cx, false);
}

fn suspend(_cx: &mut Context) {
    {
        // SAFETY: These are calls to standard POSIX functions.
        // Unsafe is necessary since we are calling outside of Rust.
        let is_session_leader = unsafe { libc::getpid() == libc::getsid(0) };

        // If vortex is the session leader, there is nothing to suspend to, so skip
        if is_session_leader {
            return;
        }
        _cx.block_try_flush_writes().ok();
        signal_hook::low_level::raise(signal_hook::consts::signal::SIGTSTP).unwrap();
    }
}

fn goto_word(cx: &mut Context) {
    jump_to_word(cx, Movement::Move)
}

fn extend_to_word(cx: &mut Context) {
    jump_to_word(cx, Movement::Extend)
}

fn jump_to_label(cx: &mut Context, labels: Vec<Range>, behaviour: Movement) {
    let doc = doc!(cx.editor);
    let alphabet = &cx.editor.config().jump_label_alphabet;
    if labels.is_empty() {
        return;
    }
    let alphabet_char = |i| {
        let mut res = Tendril::new();
        res.push(alphabet[i]);
        res
    };

    // Add label for each jump candidate to the View as virtual text.
    let text = doc.text().slice(..);
    let mut overlays: Vec<_> = labels
        .iter()
        .enumerate()
        .flat_map(|(i, range)| {
            [
                Overlay::new(range.from(), alphabet_char(i / alphabet.len())),
                Overlay::new(
                    graphemes::next_grapheme_boundary(text, range.from()),
                    alphabet_char(i % alphabet.len()),
                ),
            ]
        })
        .collect();
    overlays.sort_unstable_by_key(|overlay| overlay.char_idx);
    let (view, doc) = current!(cx.editor);
    doc.set_jump_labels(view.id, overlays);

    // Accept two characters matching a visible label. Jump to the candidate
    // for that label if it exists. With a lowercase alphabet (this fork), the case of the
    // label adds options: an uppercase first letter puts the cursor at the start, an
    // uppercase second letter takes the WORD around the word (see `label_target`).
    let primary_selection = doc.selection(view.id).primary();
    let view_id = view.id;
    let doc = doc.id();
    cx.on_next_key(move |cx, event| {
        let alphabet = &cx.editor.config().jump_label_alphabet;
        let cased = !alphabet.iter().any(|c| c.is_uppercase());
        let Some((i, at_start)) = event
            .char()
            .filter(|_| event.modifiers.is_empty() || event.modifiers == KeyModifiers::SHIFT)
            .and_then(|ch| label_index(alphabet, ch, cased))
        else {
            doc_mut!(cx.editor, &doc).remove_jump_labels(view_id);
            return;
        };
        let outer = i * alphabet.len();
        // Bail if the given character cannot be a jump label.
        if outer > labels.len() {
            doc_mut!(cx.editor, &doc).remove_jump_labels(view_id);
            return;
        }
        cx.on_next_key(move |cx, event| {
            doc_mut!(cx.editor, &doc).remove_jump_labels(view_id);
            let alphabet = &cx.editor.config().jump_label_alphabet;
            let cased = !alphabet.iter().any(|c| c.is_uppercase());
            let Some((inner, whole)) = event
                .char()
                .filter(|_| event.modifiers.is_empty() || event.modifiers == KeyModifiers::SHIFT)
                .and_then(|ch| label_index(alphabet, ch, cased))
            else {
                return;
            };
            if let Some(range) = labels.get(outer + inner).copied() {
                let text = doc!(cx.editor, &doc).text().slice(..);
                let range = if cased {
                    label_target(text, range, primary_selection, behaviour, at_start, whole)
                } else if behaviour == Movement::Extend {
                    let anchor = if range.anchor < range.head {
                        let from = primary_selection.from();
                        if range.anchor < from {
                            range.anchor
                        } else {
                            from
                        }
                    } else {
                        let to = primary_selection.to();
                        if range.anchor > to {
                            range.anchor
                        } else {
                            to
                        }
                    };
                    Range::new(anchor, range.head)
                } else {
                    range.with_direction(Direction::Forward)
                };
                let doc = doc_mut!(cx.editor, &doc);
                let view = view_mut!(cx.editor, view_id);
                let from = jump_from(view, doc);
                doc.set_selection(view_id, range.into());
                cx.editor.record_jump(Jump::Label, from);
            }
        });
    });
}

/// The index in `alphabet` of a typed label character, and whether it was typed uppercase: with
/// a lowercase alphabet (`cased`), an uppercase letter is its lowercase one with an option (this
/// fork); an alphabet with uppercase letters takes characters as they are.
fn label_index(alphabet: &[char], ch: char, cased: bool) -> Option<(usize, bool)> {
    if let Some(i) = alphabet.iter().position(|&it| it == ch) {
        return Some((i, false));
    }
    if !cased || !ch.is_uppercase() {
        return None;
    }
    let mut lower = ch.to_lowercase();
    let (Some(lower), None) = (lower.next(), lower.next()) else {
        return None;
    };
    alphabet
        .iter()
        .position(|&it| it == lower)
        .map(|i| (i, true))
}

/// What a label of `gw` selects (this fork), with a lowercase alphabet: the labeled word, or the
/// WORD around it (`whole`: everything up to whitespace, as `W` is to `w`), with the cursor at
/// its end or at its start (`at_start`). Extending, the selection grows from the primary one's
/// far side to the cursor's place in the target.
fn label_target(
    text: RopeSlice,
    word: Range,
    primary: Range,
    behaviour: Movement,
    at_start: bool,
    whole: bool,
) -> Range {
    let (mut from, mut to) = (word.from(), word.to());
    if whole {
        let blank = |c: char| c.is_whitespace();
        while from > 0 && !blank(text.char(from - 1)) {
            from -= 1;
        }
        while to < text.len_chars() && !blank(text.char(to)) {
            to += 1;
        }
    }
    if behaviour != Movement::Extend {
        return if at_start {
            Range::new(to, from)
        } else {
            Range::new(from, to)
        };
    }
    if from >= primary.from() {
        // forward from the selection's start: the cursor on the target's last or first character
        let head = if at_start {
            graphemes::next_grapheme_boundary(text, from)
        } else {
            to
        };
        Range::new(primary.from(), head)
    } else {
        // backward from the selection's end
        let head = if at_start {
            from
        } else {
            graphemes::prev_grapheme_boundary(text, to)
        };
        Range::new(primary.to().max(to), head)
    }
}

fn jump_to_word(cx: &mut Context, behaviour: Movement) {
    // Calculate the jump candidates: ranges for any visible words with two or
    // more characters.
    let alphabet = &cx.editor.config().jump_label_alphabet;
    if alphabet.is_empty() {
        return;
    }

    let jump_label_limit = alphabet.len() * alphabet.len();
    let mut words = Vec::with_capacity(jump_label_limit);
    let (view, doc) = current_ref!(cx.editor);
    let text = doc.text().slice(..);

    // This is not necessarily exact if there is virtual text like soft wrap.
    // It's ok though because the extra jump labels will not be rendered.
    let start = text.line_to_char(text.char_to_line(doc.view_offset(view.id).anchor));
    let end = text.line_to_char(view.estimate_last_doc_line(doc) + 1);

    let primary_selection = doc.selection(view.id).primary();
    let cursor = primary_selection.cursor(text);
    let mut cursor_fwd = Range::point(cursor);
    let mut cursor_rev = Range::point(cursor);
    if text.get_char(cursor).is_some_and(|c| !c.is_whitespace()) {
        let cursor_word_end = movement::move_next_word_end(text, cursor_fwd, 1);
        //  single grapheme words need a special case
        if cursor_word_end.anchor == cursor {
            cursor_fwd = cursor_word_end;
        }
        let cursor_word_start = movement::move_prev_word_start(text, cursor_rev, 1);
        if cursor_word_start.anchor == next_grapheme_boundary(text, cursor) {
            cursor_rev = cursor_word_start;
        }
    }
    'outer: loop {
        let mut changed = false;
        while cursor_fwd.head < end {
            cursor_fwd = movement::move_next_word_end(text, cursor_fwd, 1);
            // The cursor is on a word that is atleast two graphemes long and
            // madeup of word characters. The latter condition is needed because
            // move_next_word_end simply treats a sequence of characters from
            // the same char class as a word so `=<` would also count as a word.
            let add_label = text
                .slice(..cursor_fwd.head)
                .graphemes_rev()
                .take(2)
                .take_while(|g| g.chars().all(char_is_word))
                .count()
                == 2;
            if !add_label {
                continue;
            }
            changed = true;
            // skip any leading whitespace
            cursor_fwd.anchor += text
                .chars_at(cursor_fwd.anchor)
                .take_while(|&c| !char_is_word(c))
                .count();
            words.push(cursor_fwd);
            if words.len() == jump_label_limit {
                break 'outer;
            }
            break;
        }
        while cursor_rev.head > start {
            cursor_rev = movement::move_prev_word_start(text, cursor_rev, 1);
            // The cursor is on a word that is atleast two graphemes long and
            // madeup of word characters. The latter condition is needed because
            // move_prev_word_start simply treats a sequence of characters from
            // the same char class as a word so `=<` would also count as a word.
            let add_label = text
                .slice(cursor_rev.head..)
                .graphemes()
                .take(2)
                .take_while(|g| g.chars().all(char_is_word))
                .count()
                == 2;
            if !add_label {
                continue;
            }
            changed = true;
            cursor_rev.anchor -= text
                .chars_at(cursor_rev.anchor)
                .reversed()
                .take_while(|&c| !char_is_word(c))
                .count();
            words.push(cursor_rev);
            if words.len() == jump_label_limit {
                break 'outer;
            }
            break;
        }
        if !changed {
            break;
        }
    }
    jump_to_label(cx, words, behaviour)
}

fn lsp_or_syntax_symbol_picker(cx: &mut Context) {
    let doc = doc!(cx.editor);

    if doc
        .language_servers_with_feature(LanguageServerFeature::DocumentSymbols)
        .next()
        .is_some()
    {
        lsp::symbol_picker(cx);
    } else if doc.syntax().is_some() {
        syntax_symbol_picker(cx);
    } else {
        cx.editor
            .set_error("No language server supporting document symbols or syntax info available");
    }
}

fn lsp_or_syntax_workspace_symbol_picker(cx: &mut Context) {
    let doc = doc!(cx.editor);

    if doc
        .language_servers_with_feature(LanguageServerFeature::WorkspaceSymbols)
        .next()
        .is_some()
    {
        lsp::workspace_symbol_picker(cx);
    } else {
        syntax_workspace_symbol_picker(cx);
    }
}
