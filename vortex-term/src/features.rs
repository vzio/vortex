//! What the features do, moment by moment.
//!
//! The core says when something happens, by dispatching an event ([`crate::events`]), and names
//! no feature. This is the list of who does something then, in the order they run. The order is
//! part of the behaviour: what is drawn last is on top, what comes first takes the key.
//!
//! A line is `when => what`: `when` is asked of the editor each time, so it is a flag, a setting
//! or whether a list is empty, never work; `what` runs only then. A feature nobody uses costs its
//! `when` and nothing else (`tests/test/features.rs` counts them).
//!
//! The hooks on documents (opened, changed, closed), on the selection and on diagnostics are
//! registered by [`crate::handlers::setup`], in the order written there: most own the task they
//! talk to.

use vortex_event::register_hook;
use vortex_view::events::DocumentPathDidChange;

use crate::{
    codex, dashboard, debug,
    events::{
        AfterInput, AfterWindows, BeforeCommand, BeforeFrame, BeforeInput, BeforeSave,
        BeforeUnformattedSave, BeforeWindows, DocumentDidSave, FocusMoved, LineBackgrounds,
        LineEnds, PlaybackEnded, PreviewDidOpen, Started, TerminalFocusGained,
    },
    folios,
    handlers::{blame, conflicts, disk, parse},
    markdown_view, markdown_writing, opening, past, practice, watch, whitespace_fixes,
};

macro_rules! hooks {
    ($event:ident<$($lt:lifetime),*>:) => {};
    ($event:ident<$($lt:lifetime),*>: always => $hook:path; $($rest:tt)*) => {
        register_hook!(move |event: &mut $event<$($lt),*>| {
            $hook(event);
            Ok(())
        });
        hooks!($event<$($lt),*>: $($rest)*);
    };
    ($event:ident<$($lt:lifetime),*>: $when:path => $hook:path; $($rest:tt)*) => {
        register_hook!(if $when(&*event.editor); move |event: &mut $event<$($lt),*>| {
            $hook(event);
            Ok(())
        });
        hooks!($event<$($lt),*>: $($rest)*);
    };
}

pub(crate) fn register_hooks() {
    hooks!(Started<'_>:
        // what opens over the files, or on them
        always => dashboard::started;
        always => markdown_view::started;
        // for `space D` and the statusline, before any file is opened
        always => conflicts::started;
        // `--watch`, `--codex`, `--debug`: one mode at a time, the last one wins
        always => watch::started;
        always => codex::started;
        always => debug::launch::started;
    );

    // The terminal's events
    hooks!(BeforeInput<'_>:
        // counts the key before anything takes it
        practice::is_open => practice::before_input;
        // a click on the panel, which is over the windows
        debug::panel::shown => debug::panel::before_input;
        // a click on a thread
        debug::rough::is_on => debug::rough::before_input;
        debug::cursors::is_on => debug::cursors::before_input;
    );
    hooks!(AfterInput<'_>:
        practice::is_open => practice::after_input;
    );
    hooks!(PlaybackEnded<'_>:
        practice::is_open => practice::playback_ended;
    );
    hooks!(BeforeCommand<'_>:
        past::is_focused => past::before_command;
    );
    hooks!(TerminalFocusGained<'_>:
        // other programs may have committed in the meantime
        blame::is_on => blame::focus_gained;
        // and written the files
        always => disk::focus_gained;
    );

    // Saving
    hooks!(BeforeSave<'_>:
        // the pin of a Folio document, and the text of its uncommitted snippets
        always => folios::commands::before_save;
        always => whitespace_fixes::before_save;
    );
    hooks!(BeforeUnformattedSave<'_>:
        always => markdown_writing::format::before_save;
    );
    hooks!(DocumentDidSave<'_>:
        // the results of the repository's runs are stale
        folios::runs::any => folios::runs::saved;
        // the file is what the blame is about: cheap unless `HEAD` changed
        blame::is_on => blame::saved;
    );

    hooks!(DocumentPathDidChange<'_>:
        // it may be a Folio document now, or no longer one
        always => folios::path_changed;
    );

    hooks!(PreviewDidOpen<'_>:
        always => folios::runs::preview;
    );

    // A frame
    hooks!(BeforeFrame<'_>:
        parse::any => parse::before_frame;
        past::any => past::before_frame;
        // the keys typed before there was an Index
        codex::waiting::any => codex::waiting::before_frame;
    );
    hooks!(BeforeWindows<'_>:
        debug::memory::any => debug::memory::before_windows;
        debug::cursors::is_on => debug::cursors::before_windows;
        debug::follow::is_on => debug::follow::before_windows;
        folios::repin::any => folios::repin::before_windows;
    );
    // the last one is on top
    hooks!(LineBackgrounds<'_, '_>:
        debug::lines::has_frame => debug::lines::frame_line;
        watch::is_flashing => watch::flash_lines;
    );
    // from the end of the line to the right, after its diagnostics
    hooks!(LineEnds<'_, '_>:
        debug::rough::is_on => debug::rough::line_ends;
        debug::lines::has_times => debug::lines::times;
        folios::runs::any => folios::runs::draw::results;
        folios::repin::any => folios::repin::line_end;
        blame::is_on => blame::line_ends;
        // over the text
        debug::follow::is_on => debug::follow::draw;
        debug::cursors::is_on => debug::cursors::draw;
    );
    hooks!(FocusMoved<'_>:
        markdown_view::follows_focus => markdown_view::focus_moved;
    );
    hooks!(AfterWindows<'_>:
        debug::memory::any => debug::memory::after_windows;
        practice::is_open => practice::draw_panel;
        opening::any => opening::after_windows;
    );
}
