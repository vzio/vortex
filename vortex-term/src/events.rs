//! The events of the core: the moments the rest takes part in. Who does, in what order:
//! [`crate::features`] and [`crate::handlers::setup`].

use std::path::PathBuf;

use tui::buffer::Buffer as Surface;
use vortex_event::{events, register_event};
use vortex_view::document::{Document, Mode};
use vortex_view::events::{
    ConfigDidChange, DiagnosticsDidChange, DocumentDidChange, DocumentDidClose, DocumentDidOpen,
    DocumentFocusLost, DocumentPathDidChange, LanguageServerExited, LanguageServerInitialized,
    SelectionDidChange,
};
use vortex_view::graphics::Rect;
use vortex_view::input::Event as InputEvent;
use vortex_view::{DocumentId, Editor, View, ViewId};

use crate::args::Args;
use crate::commands::{self, Effect};
use crate::compositor::Compositor;
use crate::keymap::MappableCommand;
use crate::ui::text_decorations::DecorationManager;

events! {
    // `vx` started: its files are open, nothing was drawn yet. `args.files` were taken:
    // `files_named` says whether there were any, `over_files` whether what opens at the start
    // goes over them
    Started<'a> {
        args: &'a Args,
        files_named: bool,
        over_files: bool,
        compositor: &'a mut Compositor,
        editor: &'a mut Editor
    }

    // an event of the terminal, before anything had it: a hook that takes it says so, and it
    // goes no further
    BeforeInput<'a> {
        input: &'a InputEvent,
        taken: bool,
        compositor: &'a mut Compositor,
        editor: &'a mut Editor
    }
    // that event was handled
    AfterInput<'a> { compositor: &'a mut Compositor, editor: &'a mut Editor }
    // a macro finished playing
    PlaybackEnded<'a> { editor: &'a mut Editor }
    // a static command is about to run: a hook that takes it runs in its place
    BeforeCommand<'a> { name: &'a str, effect: Effect, taken: bool, editor: &'a mut Editor }
    // the terminal's window has the focus again
    TerminalFocusGained<'a> { editor: &'a mut Editor }

    // `:w` and its kin, before the formatter: `view` is a view of the document, `fix` is false
    // for `--no-format`
    BeforeSave<'a> { doc: DocumentId, view: ViewId, fix: bool, editor: &'a mut Editor }
    // the document formats on save and has no formatter that runs
    BeforeUnformattedSave<'a> { doc: DocumentId, view: ViewId, editor: &'a mut Editor }
    // a document was written, at its path now; `old_path` is the one it had
    DocumentDidSave<'a> {
        doc: DocumentId,
        old_path: Option<PathBuf>,
        editor: &'a mut Editor
    }

    // a file was read to be shown without being open: the pickers' preview
    PreviewDidOpen<'a> { doc: &'a mut Document }

    // a frame is about to be drawn
    BeforeFrame<'a> { compositor: &'a mut Compositor, editor: &'a mut Editor }
    // the windows are laid out, none is drawn
    BeforeWindows<'a> { editor: &'a mut Editor }
    // the text of a window, `area`: what is under it on some lines (`LineBackgrounds`), what
    // follows some lines (`LineEnds`)
    LineBackgrounds<'e, 'a> {
        editor: &'a Editor,
        doc: &'a Document,
        area: Rect,
        decorations: &'e mut DecorationManager<'a>
    }
    LineEnds<'e, 'a> {
        editor: &'a Editor,
        doc: &'a Document,
        view: &'a View,
        focused: bool,
        decorations: &'e mut DecorationManager<'a>
    }
    // the text window or the buffer with the focus isn't the last one drawn with it
    FocusMoved<'a> { editor: &'a mut Editor }
    // the windows are drawn, in `area`; what is over them isn't
    AfterWindows<'a> { area: Rect, surface: &'a mut Surface, editor: &'a mut Editor }

    OnModeSwitch<'a, 'cx> { old_mode: Mode, new_mode: Mode, cx: &'a mut commands::Context<'cx> }
    PostInsertChar<'a, 'cx> { c: char, cx: &'a mut commands::Context<'cx> }
    PostCommand<'a, 'cx> { command: & 'a MappableCommand, cx: &'a mut commands::Context<'cx> }
}

pub fn register() {
    register_event::<Started>();
    register_event::<BeforeInput>();
    register_event::<AfterInput>();
    register_event::<PlaybackEnded>();
    register_event::<BeforeCommand>();
    register_event::<TerminalFocusGained>();
    register_event::<BeforeSave>();
    register_event::<BeforeUnformattedSave>();
    register_event::<DocumentDidSave>();
    register_event::<PreviewDidOpen>();
    register_event::<BeforeFrame>();
    register_event::<BeforeWindows>();
    register_event::<LineBackgrounds>();
    register_event::<LineEnds>();
    register_event::<FocusMoved>();
    register_event::<AfterWindows>();
    register_event::<OnModeSwitch>();
    register_event::<PostInsertChar>();
    register_event::<PostCommand>();
    register_event::<DocumentDidOpen>();
    register_event::<DocumentDidChange>();
    register_event::<DocumentDidClose>();
    register_event::<DocumentFocusLost>();
    register_event::<DocumentPathDidChange>();
    register_event::<vortex_view::events::ScreenFocusLost>();
    register_event::<SelectionDidChange>();
    register_event::<DiagnosticsDidChange>();
    register_event::<LanguageServerInitialized>();
    register_event::<LanguageServerExited>();
    register_event::<ConfigDidChange>();
}
