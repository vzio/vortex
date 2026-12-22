use crate::{
    document::{DocumentSavedEventResult, Mode, SavePoint},
    events::DocumentFocusLost,
    graphics::{CursorKind, Rect},
    handlers::Handlers,
    info::Info,
    register::Registers,
    theme::{self, Theme},
    tree::Tree,
    Document, DocumentId, View, ViewId,
};
use vortex_event::dispatch;
use vortex_loader::workspace_trust::WorkspaceTrust;
use vortex_vcs::DiffProviderRegistry;

use vortex_lsp::{Call, LanguageServerId};

use std::{borrow::Cow, cell::Cell, collections::BTreeMap, path::Path, pin::Pin, sync::Arc};

use tokio::{
    sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender},
    time::{sleep, Duration, Sleep},
};

use anyhow::bail;

pub use vortex_core::diagnostic::Severity;
use vortex_core::{
    auto_pairs::AutoPairs,
    diagnostic::DiagnosticProvider,
    syntax::{self},
    Change, Position, Selection, Uri,
};
use vortex_dap::{self as dap, registry::DebugAdapterId};
use vortex_lsp::lsp;

use arc_swap::{
    access::{DynAccess, DynGuard},
    ArcSwap,
};

mod breakpoints;
mod config;
mod cwd;
mod events;
mod files;
mod saving;
mod servers;
mod status;
mod themes;
mod windows;
pub use breakpoints::*;
pub use config::*;
pub use cwd::{WorkingDir, DIR_STACK_CAP};
pub use saving::Saving;
pub use status::StatusLine;
pub use themes::Themes;

type Diagnostics = BTreeMap<Uri, Vec<(lsp::Diagnostic, DiagnosticProvider)>>;

pub struct Editor {
    /// Current editing mode.
    pub mode: Mode,
    /// The screens open (this fork, see `crate::screen`): what windows show when they don't
    /// show a text document. Empty, and costing nothing, until one opens.
    pub screens: crate::screen::Screens,
    /// What the features keep for this editor's session, each under its own type.
    pub extensions: crate::extensions::Extensions,
    /// The terminals, each a screen (fork feature, see `crate::terminal`).
    pub terminals: crate::terminal::Terminals,
    /// The debug panel and what it shows (fork feature).
    pub debug: crate::debug::DebugState,
    pub history: crate::history::HistoryState,
    pub tree: Tree,
    next_document_id: DocumentId,
    pub documents: BTreeMap<DocumentId, Document>,

    pub saving: Saving,

    pub count: Option<std::num::NonZeroUsize>,
    pub selected_register: Option<char>,
    pub registers: Registers,
    pub macros: crate::key_macro::Macros,
    pub language_servers: vortex_lsp::Registry,
    pub diagnostics: Diagnostics,
    /// Watch mode and the changes of its session (this fork).
    pub watch: crate::watch::WatchState,
    pub diff_providers: DiffProviderRegistry,

    pub syn_loader: Arc<ArcSwap<syntax::Loader>>,
    pub themes: Themes,
    /// The currently applied editor theme. While previewing a theme, the previewed theme
    /// is set here.
    pub theme: Theme,

    status: StatusLine,
    pub autoinfo: Option<Info>,

    pub config: Arc<dyn DynAccess<Config>>,
    pub auto_pairs: Option<AutoPairs>,

    idle_timer: Pin<Box<Sleep>>,
    redraw_timer: Pin<Box<Sleep>>,
    last_motion: Option<Motion>,
    pub last_completion: Option<CompleteAction>,
    pub cwd: WorkingDir,

    pub exit_code: i32,

    pub config_events: (UnboundedSender<ConfigEvent>, UnboundedReceiver<ConfigEvent>),
    pub needs_redraw: bool,
    /// Cached position of the cursor calculated during rendering.
    /// The content of `cursor_cache` is returned by `Editor::cursor` if
    /// set to `Some(_)`. The value will be cleared after it's used.
    /// If `cursor_cache` is `None` then the `Editor::cursor` function will
    /// calculate the cursor position.
    ///
    /// `Some(None)` represents a cursor position outside of the visible area.
    /// This will just cause `Editor::cursor` to return `None`.
    ///
    /// This cache is only a performance optimization to
    /// avoid calculating the cursor position multiple
    /// times during rendering and should not be set by other functions.
    pub handlers: Handlers,

    pub cursor_cache: CursorCache,
    pub workspace_trust: WorkspaceTrust,
}

pub type Motion = Box<dyn Fn(&mut Editor)>;

#[derive(Debug)]
pub enum EditorEvent {
    DocumentSaved(DocumentSavedEventResult),
    ConfigEvent(ConfigEvent),
    LanguageServerMessage((LanguageServerId, Call)),
    DebuggerEvent((DebugAdapterId, dap::Payload)),
    IdleTimer,
    Redraw,
}

#[derive(Debug, Clone)]
pub enum ConfigEvent {
    Refresh,
    Update(Box<Config>),
    ThemeChanged,
}

enum ThemeAction {
    Set,
    Preview,
}

#[derive(Debug, Clone)]
pub enum CompleteAction {
    Triggered,
    /// A savepoint of the currently selected completion. The savepoint
    /// MUST be restored before sending any event to the LSP
    Selected {
        savepoint: Arc<SavePoint>,
    },
    Applied {
        trigger_offset: usize,
        changes: Vec<Change>,
        placeholder: bool,
    },
}

#[derive(Debug, Copy, Clone)]
pub enum Action {
    Load,
    Replace,
    HorizontalSplit,
    VerticalSplit,
}

impl Action {
    /// Whether to align the view to the cursor after executing this action
    pub fn align_view(&self, view: &View, new_doc: DocumentId) -> bool {
        !matches!((self, view.doc == new_doc), (Action::Load, false))
    }
}

/// Error thrown on failed document closed
pub enum CloseError {
    /// Document doesn't exist
    DoesNotExist,
    /// Buffer is modified
    BufferModified(String),
    /// Document failed to save
    SaveError(anyhow::Error),
}

impl Editor {
    /// Where every document's history stands now (this fork: a macro begins).
    pub fn undo_bases(&self) -> Vec<crate::key_macro::UndoBase> {
        let focus = self.tree.text_focus();
        self.documents
            .values()
            .map(|doc| doc.undo_base(Some(focus)))
            .collect()
    }

    /// Folds what each document committed since `bases` into one revision (this fork: a macro
    /// is one undo step), the views brought up to date first so that none keeps a revision
    /// that goes.
    pub fn squash_undo(&mut self, bases: &[crate::key_macro::UndoBase]) {
        let focus = self.tree.text_focus();
        for base in bases {
            let Some(doc) = self.documents.get_mut(&base.doc) else {
                continue;
            };
            let view_ids: Vec<ViewId> = self.tree.views().map(|(view, _)| view.id).collect();
            for &view_id in &view_ids {
                let view = self.tree.get_mut(view_id);
                if view.doc == base.doc {
                    doc.append_changes_to_history(view);
                }
                view.sync_changes(doc);
            }
            let selection = doc.selections().get(&focus).cloned();
            if doc.squash_history(base, selection) {
                let revision = doc.get_current_revision();
                for view_id in view_ids {
                    self.tree
                        .get_mut(view_id)
                        .set_doc_revision(base.doc, revision);
                }
            }
        }
    }

    pub fn new(
        mut area: Rect,
        theme_loader: Arc<theme::Loader>,
        syn_loader: Arc<ArcSwap<syntax::Loader>>,
        config: Arc<dyn DynAccess<Config>>,
        mut handlers: Handlers,
        workspace_trust: WorkspaceTrust,
    ) -> Self {
        let language_servers = vortex_lsp::Registry::new(syn_loader.clone());
        let conf = config.load();
        let auto_pairs = (&conf.auto_pairs).into();

        // HAXX: offset the render area height by 1 to account for prompt/commandline
        area.height -= 1;

        Self {
            mode: Mode::Normal,
            screens: Default::default(),
            extensions: std::mem::take(&mut handlers.extensions),
            terminals: Default::default(),
            debug: {
                let mut debug = crate::debug::DebugState::default();
                debug.apply_config(&conf.debugger);
                debug
            },
            tree: Tree::new(area),
            next_document_id: DocumentId::default(),
            documents: BTreeMap::new(),
            saving: Saving::new(),
            count: None,
            selected_register: None,
            macros: Default::default(),
            theme: theme_loader.default(),
            language_servers,
            diagnostics: Diagnostics::new(),
            watch: Default::default(),
            diff_providers: DiffProviderRegistry::default(),
            syn_loader,
            themes: Themes::new(theme_loader),
            history: Default::default(),
            registers: Registers::new(Box::new(arc_swap::access::Map::new(
                Arc::clone(&config),
                |config: &Config| &config.clipboard_provider,
            ))),
            status: StatusLine::default(),
            autoinfo: None,
            idle_timer: Box::pin(sleep(conf.idle_timeout)),
            redraw_timer: Box::pin(sleep(Duration::MAX)),
            last_motion: None,
            last_completion: None,
            config,
            auto_pairs,
            exit_code: 0,
            config_events: unbounded_channel(),
            needs_redraw: false,
            handlers,
            cursor_cache: CursorCache::default(),
            cwd: WorkingDir::new(),
            workspace_trust,
        }
    }

    pub fn popup_border(&self) -> bool {
        self.config().popup_border == PopupBorderConfig::All
            || self.config().popup_border == PopupBorderConfig::Popup
    }

    pub fn menu_border(&self) -> bool {
        self.config().popup_border == PopupBorderConfig::All
            || self.config().popup_border == PopupBorderConfig::Menu
    }

    pub fn apply_motion<F: Fn(&mut Self) + 'static>(&mut self, motion: F) {
        motion(self);
        self.last_motion = Some(Box::new(motion));
    }

    pub fn repeat_last_motion(&mut self, count: usize) {
        if let Some(motion) = self.last_motion.take() {
            for _ in 0..count {
                motion(self);
            }
            self.last_motion = Some(motion);
        }
    }
    /// Current editing mode for the [`Editor`].
    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn config(&self) -> DynGuard<Config> {
        self.config.load()
    }

    /// Call if the config has changed to let the editor update all
    /// relevant members.
    pub fn refresh_config(&mut self, old_config: &Config) {
        let config = self.config();
        self.auto_pairs = (&config.auto_pairs).into();
        if config.debugger != old_config.debugger {
            self.debug.apply_config(&config.debugger);
        }
        self.reset_idle_timer();
        self._refresh();
        vortex_event::dispatch(crate::events::ConfigDidChange {
            editor: self,
            old: old_config,
            new: &config,
        })
    }

    pub fn clear_status(&mut self) {
        self.status.clear();
    }

    #[inline]
    pub fn set_status<T: Into<Cow<'static, str>>>(&mut self, status: T) {
        let status = status.into();
        log::debug!("editor status: {}", status);
        self.status.set(status, Severity::Info);
    }

    #[inline]
    pub fn set_error<T: Into<Cow<'static, str>>>(&mut self, error: T) {
        let error = error.into();
        log::debug!("editor error: {}", error);
        self.status.set(error, Severity::Error);
    }

    #[inline]
    pub fn set_warning<T: Into<Cow<'static, str>>>(&mut self, warning: T) {
        let warning = warning.into();
        log::warn!("editor warning: {}", warning);
        self.status.set(warning, Severity::Warning);
    }

    /// Shows `message` with `severity`, without logging it.
    #[inline]
    pub fn set_message(&mut self, message: Cow<'static, str>, severity: Severity) {
        self.status.set(message, severity);
    }

    #[inline]
    pub fn get_status(&self) -> Option<(&Cow<'static, str>, &Severity)> {
        self.status.get()
    }

    /// Returns true if the current status is an error
    #[inline]
    pub fn is_err(&self) -> bool {
        self.status.is_err()
    }

    pub fn unset_theme_preview(&mut self) -> anyhow::Result<()> {
        if let Some(last_theme) = self.themes.previewed_over.take() {
            self.set_theme(last_theme)?;
        }
        // None likely occurs when the user types ":theme" and then exits before previewing
        Ok(())
    }

    pub fn set_theme_preview(&mut self, theme: Theme) -> anyhow::Result<()> {
        self.set_theme_impl(theme, ThemeAction::Preview)
    }

    pub fn set_theme(&mut self, theme: Theme) -> anyhow::Result<()> {
        self.set_theme_impl(theme, ThemeAction::Set)
    }

    fn set_theme_impl(&mut self, theme: Theme, preview: ThemeAction) -> anyhow::Result<()> {
        // `ui.selection` is the only scope required to be able to render a theme.
        if theme.find_highlight_exact("ui.selection").is_none() {
            bail!("Invalid theme: `ui.selection` required");
        }

        let scopes = theme.scopes();
        (*self.syn_loader).load().set_scopes(scopes.to_vec());

        match preview {
            ThemeAction::Preview => {
                let last_theme = std::mem::replace(&mut self.theme, theme);
                // only insert on first preview: this will be the last theme the user has saved
                self.themes.previewed_over.get_or_insert(last_theme);
            }
            ThemeAction::Set => {
                self.themes.previewed_over = None;
                self.theme = theme;
                // the main theme now (this fork): a language's theme goes on top of it again
                self.themes.languages.main_set();
            }
        }

        self._refresh();
        self.config_events.0.send(ConfigEvent::ThemeChanged)?;

        Ok(())
    }

    /// The theme was swapped for a language's, or back (this fork): the same updates as
    /// [`Editor::set_theme`], without touching the main theme.
    pub(crate) fn theme_swapped(&mut self) {
        let scopes = self.theme.scopes();
        (*self.syn_loader).load().set_scopes(scopes.to_vec());
        self._refresh();
        let _ = self.config_events.0.send(ConfigEvent::ThemeChanged);
    }

    pub(crate) fn _refresh(&mut self) {
        let config = self.config();

        // Reset the inlay hints annotations *before* updating the views, that way we ensure they
        // will disappear during the `.sync_change(doc)` call below.
        //
        // We can't simply check this config when rendering because inlay hints are only parts of
        // the possible annotations, and others could still be active, so we need to selectively
        // drop the inlay hints.
        if !config.lsp.display_inlay_hints {
            for doc in self.documents_mut() {
                doc.reset_all_inlay_hints();
            }
        }

        // the last text window, kept parked while only screens were shown (this fork), goes
        // once a text window is shown again
        if self.tree.views().next().is_some() {
            for orphan in self.tree.orphans() {
                for doc in self.documents.values_mut() {
                    doc.remove_view(orphan);
                }
                self.tree.remove(orphan);
            }
        }

        for (view, _) in self.tree.views_mut() {
            let doc = doc_mut!(self, &view.doc);
            view.sync_changes(doc);
            view.gutters = config.gutters.clone();
            view.ensure_cursor_in_view(doc, config.scrolloff)
        }
        self.resize_terminals();
    }

    /// Gets the primary cursor position in screen coordinates,
    /// or `None` if the primary cursor is not visible on screen.
    pub fn cursor(&self) -> (Option<Position>, CursorKind) {
        let config = self.config();
        let (view, doc) = current_ref!(self);
        if let Some(mut pos) = self.cursor_cache.get(view, doc) {
            let inner = view.inner_area(doc);
            pos.col += inner.x as usize;
            pos.row += inner.y as usize;
            let cursorkind = config.cursor_shape.from_mode(self.mode);
            (Some(pos), cursorkind)
        } else {
            (None, CursorKind::default())
        }
    }

    /// The frame the editor shows the program at: the recorded one in rewind, else the
    /// current frame, or while a playback step runs the one it left.
    pub fn current_stack_frame(&self) -> Option<&dap::StackFrame> {
        let spectator = &self.debug.spectator;
        if let Some(snapshot) = spectator.history.current() {
            return snapshot.frames.get(spectator.history.frame);
        }
        self.debug.adapters.current_stack_frame().or_else(|| {
            spectator
                .shown_frame
                .as_ref()
                .filter(|_| spectator.step.is_some())
        })
    }

    /// Returns the id of a view that this doc contains a selection for,
    /// making sure it is synced with the current changes
    /// if possible or there are no selections returns current_view
    /// otherwise uses an arbitrary view
    pub fn get_synced_view_id(&mut self, id: DocumentId) -> ViewId {
        let current_view = view_mut!(self);
        let doc = self.documents.get_mut(&id).unwrap();
        if doc.selections().contains_key(&current_view.id) {
            // only need to sync current view if this is not the current doc
            if current_view.doc != id {
                current_view.sync_changes(doc);
            }
            current_view.id
        } else if let Some(view_id) = doc.selections().keys().next() {
            let view_id = *view_id;
            let view = self.tree.get_mut(view_id);
            view.sync_changes(doc);
            view_id
        } else {
            doc.ensure_view_init(current_view.id);
            current_view.id
        }
    }

    pub fn set_cwd(&mut self, path: &Path) -> std::io::Result<()> {
        self.cwd
            .set_last(vortex_stdx::env::set_current_working_dir(path)?);
        self.clear_doc_relative_paths();
        Ok(())
    }

    pub fn get_last_cwd(&mut self) -> Option<&Path> {
        self.cwd.last()
    }

    pub(crate) fn jump_to(
        &mut self,
        view_id: ViewId,
        dest_doc_id: DocumentId,
        mut selection: Selection,
    ) {
        let view = view_mut!(self, view_id);
        let old_doc_id = view.doc;
        if old_doc_id != dest_doc_id {
            let new_doc = doc_mut!(self, &dest_doc_id);
            if let Some(transaction) = view.changes_to_sync(new_doc) {
                let text = new_doc.text().slice(..);
                selection = selection.map(transaction.changes()).ensure_invariants(text);
            }
            self.replace_document_in_view(view_id, dest_doc_id);
            dispatch(DocumentFocusLost {
                editor: self,
                doc: old_doc_id,
            });
        }
        let (view, doc) = current!(self);
        doc.set_selection(view_id, selection);
        view.ensure_cursor_in_view_center(doc, self.config.load().scrolloff);
    }
}

#[derive(Default)]
pub struct CursorCache(Cell<Option<Option<Position>>>);

impl CursorCache {
    pub fn get(&self, view: &View, doc: &Document) -> Option<Position> {
        if let Some(pos) = self.0.get() {
            return pos;
        }

        let text = doc.text().slice(..);
        let cursor = doc.selection(view.id).primary().cursor(text);
        let res = view.screen_coords_at_pos(doc, text, cursor);
        self.set(res);
        res
    }

    pub fn set(&self, cursor_pos: Option<Position>) {
        self.0.set(Some(cursor_pos))
    }

    pub fn reset(&self) {
        self.0.set(None)
    }
}
