use crate::{
    document::{DocumentOpenError, DocumentSavedEventResult, Mode, SavePoint},
    events::{DocumentDidClose, DocumentDidOpen, DocumentFocusLost},
    graphics::{CursorKind, Rect},
    handlers::Handlers,
    info::Info,
    register::Registers,
    theme::{self, Theme},
    tree::{self, Tree},
    Document, DocumentId, View, ViewId,
};
use vortex_event::dispatch;
use vortex_loader::workspace_trust::{TrustQuery, WorkspaceTrust};
use vortex_vcs::DiffProviderRegistry;

use futures_util::StreamExt;
use vortex_lsp::{Call, LanguageServerId};

use std::{
    borrow::Cow,
    cell::Cell,
    collections::{BTreeMap, HashMap},
    fs,
    io::{self, stdin},
    num::NonZeroUsize,
    path::{Path, PathBuf},
    pin::Pin,
    sync::Arc,
};

use tokio::{
    sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender},
    time::{sleep, Duration, Instant, Sleep},
};

use anyhow::{bail, Error};

pub use vortex_core::diagnostic::Severity;
use vortex_core::{
    auto_pairs::AutoPairs,
    diagnostic::DiagnosticProvider,
    syntax::{self, config::LanguageServerFeature},
    Change, Position, Range, Selection, Uri,
};
use vortex_dap::{self as dap, registry::DebugAdapterId};
use vortex_lsp::lsp;
use vortex_stdx::path::canonicalize;

use arc_swap::{
    access::{DynAccess, DynGuard},
    ArcSwap,
};

#[derive(Debug, Clone, Default)]
pub struct Breakpoint {
    pub id: Option<usize>,
    pub verified: bool,
    pub message: Option<String>,

    pub line: usize,
    pub column: Option<usize>,
    pub condition: Option<String>,
    pub hit_condition: Option<String>,
    pub log_message: Option<String>,
    /// Kept in the list and the gutter, but not sent to the debug adapter (fork feature).
    pub disabled: bool,
    /// What each debug session made of it: a session's events name its own ids (fork feature).
    pub sessions: Vec<SessionBreakpoint>,
    /// Which threads it pauses (fork feature, debug mode): a hit of another thread is recorded
    /// and continued.
    pub kind: BreakpointKind,
}

/// Which threads a breakpoint pauses (fork feature, debug mode `B`). The adapter knows nothing
/// of it: the engine continues the hits that don't match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BreakpointKind {
    /// Any thread.
    #[default]
    Any,
    /// Only the program's main thread (the first thread the adapter reported).
    Main,
    /// Only the other threads.
    Sub,
}

impl BreakpointKind {
    /// any -> main -> sub -> any.
    pub fn next(self) -> Self {
        match self {
            Self::Any => Self::Main,
            Self::Main => Self::Sub,
            Self::Sub => Self::Any,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "any thread",
            Self::Main => "main thread only",
            Self::Sub => "sub-threads only",
        }
    }

    /// Whether a hit of `thread` pauses, `main` being the program's main thread. Without a main
    /// thread known yet, every hit counts as the main thread's.
    pub fn matches(self, is_main: bool) -> bool {
        match self {
            Self::Any => true,
            Self::Main => is_main,
            Self::Sub => !is_main,
        }
    }

    /// The gutter's (and the panel's) glyph: verified, or not (yet).
    pub fn glyph(self, verified: bool) -> &'static str {
        match (self, verified) {
            (Self::Any, true) => "●",
            (Self::Any, false) => "◯",
            (Self::Main, true) => "▲",
            (Self::Main, false) => "△",
            (Self::Sub, true) => "▼",
            (Self::Sub, false) => "▽",
        }
    }
}

/// A breakpoint as one debug session knows it.
#[derive(Debug, Clone)]
pub struct SessionBreakpoint {
    pub session: dap::registry::DebugAdapterId,
    pub id: Option<usize>,
    pub verified: bool,
}

impl Breakpoint {
    /// Verified when any session verified it.
    pub fn refresh_verified(&mut self) {
        self.verified = self.sessions.iter().any(|session| session.verified);
    }
}

mod config;
mod cwd;
mod saving;
mod status;
mod themes;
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

    pub fn clear_idle_timer(&mut self) {
        // equivalent to internal Instant::far_future() (30 years)
        self.idle_timer
            .as_mut()
            .reset(Instant::now() + Duration::from_secs(86400 * 365 * 30));
    }

    pub fn reset_idle_timer(&mut self) {
        let config = self.config();
        self.idle_timer
            .as_mut()
            .reset(Instant::now() + config.idle_timeout);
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

    #[inline]
    pub fn language_server_by_id(
        &self,
        language_server_id: LanguageServerId,
    ) -> Option<&vortex_lsp::Client> {
        self.language_servers
            .get_by_id(language_server_id)
            .map(|client| &**client)
    }

    /// Refreshes the language server for a given document
    pub fn refresh_language_servers(&mut self, doc_id: DocumentId) {
        self.launch_language_servers(doc_id)
    }

    /// moves/renames a path, invoking any event handlers (currently only lsp)
    /// and calling `set_doc_path` if the file is open in the editor
    pub fn move_path(&mut self, old_path: &Path, new_path: &Path) -> io::Result<()> {
        let new_path = canonicalize(new_path);
        // sanity check
        if old_path == new_path {
            return Ok(());
        }
        let is_dir = old_path.is_dir();
        let language_servers: Vec<_> = self
            .language_servers
            .iter_clients()
            .filter(|client| client.is_initialized())
            .cloned()
            .collect();
        for language_server in language_servers {
            let Some(request) = language_server.will_rename(old_path, &new_path, is_dir) else {
                continue;
            };
            let edit = match vortex_lsp::block_on(request) {
                Ok(edit) => edit.unwrap_or_default(),
                Err(err) => {
                    log::error!("invalid willRename response: {err:?}");
                    continue;
                }
            };
            if let Err(err) = self.apply_workspace_edit(language_server.offset_encoding(), &edit) {
                log::error!("failed to apply workspace edit: {err:?}")
            }
        }

        if old_path.exists() {
            fs::rename(old_path, &new_path)?;
        }

        if let Some(doc) = self.document_by_path(old_path) {
            self.set_doc_path(doc.id(), &new_path);
        }
        let is_dir = new_path.is_dir();
        for ls in self.language_servers.iter_clients() {
            // A new language server might have been started in `set_doc_path` and won't
            // be initialized yet. Skip the `did_rename` notification for this server.
            if !ls.is_initialized() {
                continue;
            }
            ls.did_rename(old_path, &new_path, is_dir);
        }
        self.language_servers
            .file_event_handler
            .file_changed(old_path.to_owned());
        self.language_servers
            .file_event_handler
            .file_changed(new_path);
        Ok(())
    }

    pub fn create_path(&mut self, path: &Path, is_dir: bool) -> io::Result<()> {
        let path = canonicalize(path);
        let language_servers: Vec<_> = self
            .language_servers
            .iter_clients()
            .filter(|client| client.is_initialized())
            .cloned()
            .collect();
        for language_server in language_servers {
            let Some(request) = language_server.will_create(&path, is_dir) else {
                continue;
            };
            let edit = match vortex_lsp::block_on(request) {
                Ok(edit) => edit.unwrap_or_default(),
                Err(err) => {
                    log::error!("invalid willCreate response: {err:?}");
                    continue;
                }
            };
            if let Err(err) = self.apply_workspace_edit(language_server.offset_encoding(), &edit) {
                log::error!("failed to apply workspace edit: {err:?}")
            }
        }

        if let Some(dir) = path.parent() {
            if !dir.is_dir() {
                fs::create_dir_all(dir)?;
            }
        }
        if is_dir {
            fs::create_dir(&path)?;
        } else {
            fs::write(&path, [])?;
        }

        for ls in self.language_servers.iter_clients() {
            if !ls.is_initialized() {
                continue;
            }
            ls.did_create(&path, is_dir);
        }
        self.language_servers.file_event_handler.file_changed(path);
        Ok(())
    }

    pub fn delete_path(&mut self, path: &Path, recursive: bool) -> io::Result<()> {
        let path = canonicalize(path);
        let is_dir = path.is_dir();
        let language_servers: Vec<_> = self
            .language_servers
            .iter_clients()
            .filter(|client| client.is_initialized())
            .cloned()
            .collect();
        for language_server in language_servers {
            let Some(request) = language_server.will_delete(&path, is_dir) else {
                continue;
            };
            let edit = match vortex_lsp::block_on(request) {
                Ok(edit) => edit.unwrap_or_default(),
                Err(err) => {
                    log::error!("invalid willDelete response: {err:?}");
                    continue;
                }
            };
            if let Err(err) = self.apply_workspace_edit(language_server.offset_encoding(), &edit) {
                log::error!("failed to apply workspace edit: {err:?}")
            }
        }

        if is_dir {
            if recursive {
                fs::remove_dir_all(&path)?;
            } else {
                fs::remove_dir(&path)?;
            }
        } else {
            fs::remove_file(&path)?;
        }

        for ls in self.language_servers.iter_clients() {
            if !ls.is_initialized() {
                continue;
            }
            ls.did_delete(&path, is_dir);
        }
        self.language_servers.file_event_handler.file_changed(path);
        Ok(())
    }

    pub fn set_doc_path(&mut self, doc_id: DocumentId, path: &Path) {
        let doc = doc_mut!(self, &doc_id);
        let old_path = doc.path();

        if let Some(old_path) = old_path {
            // sanity check, should not occur but some callers (like an LSP) may
            // create bogus calls
            if old_path == path {
                return;
            }
            // if we are open in LSPs send did_close notification
            for language_server in doc.language_servers() {
                language_server.text_document_did_close(doc.identifier());
            }
        }
        // we need to clear the list of language servers here so that
        // refresh_doc_language/refresh_language_servers doesn't resend
        // text_document_did_close. Since we called `text_document_did_close`
        // we have fully unregistered this document from its LS
        doc.language_servers.clear();
        doc.set_path(Some(path));
        doc.detect_editor_config();
        self.refresh_doc_language(doc_id)
    }

    pub fn refresh_doc_language(&mut self, doc_id: DocumentId) {
        let loader = self.syn_loader.load();
        let doc = doc_mut!(self, &doc_id);
        doc.detect_language(&loader);
        doc.detect_editor_config();
        doc.detect_indent_and_line_ending();
        self.refresh_language_servers(doc_id);
        let doc = doc_mut!(self, &doc_id);
        let diagnostics = Editor::doc_diagnostics(&self.language_servers, &self.diagnostics, doc);
        doc.replace_diagnostics(diagnostics, &[], None);
        doc.reset_all_inlay_hints();
    }

    /// Launch a language server for a given document
    pub fn launch_language_servers(&mut self, doc_id: DocumentId) {
        if !self.config().lsp.enable {
            return;
        }
        // if doc doesn't have a URL it's a scratch buffer, ignore it
        let Some(doc) = self.documents.get_mut(&doc_id) else {
            return;
        };
        let Some(doc_url) = doc.url() else {
            return;
        };
        let (lang, path) = (doc.language.clone(), doc.path());
        let config = doc.config.load();
        let root_dirs = &config.workspace_lsp_roots;

        let workspace = doc.workspace_root();
        let trust = self.workspace_trust.query(workspace, TrustQuery::Lsp);
        if !trust.is_trusted() {
            return;
        }

        // store only successfully started language servers
        let language_servers = lang.as_ref().map_or_else(HashMap::default, |language| {
            self.language_servers
                .get(language, path, root_dirs, config.lsp.snippets)
                .filter_map(|(lang, client)| match client {
                    Ok(client) => Some((lang, client)),
                    Err(err) => {
                        if let vortex_lsp::Error::ExecutableNotFound(err) = err {
                            // Silence by default since some language servers might just not be installed
                            log::debug!(
                                "Language server not found for `{}` {} {}", language.scope, lang, err,
                            );
                        } else {
                            log::error!(
                                "Failed to initialize the language servers for `{}` - `{}` {{ {} }}",
                                language.scope,
                                lang,
                                err
                            );
                        }
                        None
                    }
                })
                .collect::<HashMap<_, _>>()
        });

        if language_servers.is_empty() && doc.language_servers.is_empty() {
            return;
        }

        let language_id = doc.language_id().map(ToOwned::to_owned).unwrap_or_default();

        // only spawn new language servers if the servers aren't the same
        let doc_language_servers_not_in_registry =
            doc.language_servers.iter().filter(|(name, doc_ls)| {
                language_servers
                    .get(*name)
                    .is_none_or(|ls| ls.id() != doc_ls.id())
            });

        for (_, language_server) in doc_language_servers_not_in_registry {
            language_server.text_document_did_close(doc.identifier());
        }

        let language_servers_not_in_doc = language_servers.iter().filter(|(name, ls)| {
            doc.language_servers
                .get(*name)
                .is_none_or(|doc_ls| ls.id() != doc_ls.id())
        });

        for (_, language_server) in language_servers_not_in_doc {
            // TODO: this now races with on_init code if the init happens too quickly
            language_server.text_document_did_open(
                doc_url.clone(),
                doc.version(),
                doc.text(),
                language_id.clone(),
            );
        }

        doc.language_servers = language_servers;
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

    /// Tells each terminal shown (this fork) the size of its window.
    pub fn resize_terminals(&self) {
        for (window, _) in self.tree.windows() {
            let crate::tree::Window::Screen(view) = window else {
                continue;
            };
            if let Some(terminal) = self.terminals.get(view.screen) {
                let area = view.inner_area();
                terminal.shell.resize(crate::terminal::Size {
                    rows: area.height,
                    cols: area.width,
                });
            }
        }
    }

    fn replace_document_in_view(&mut self, current_view: ViewId, doc_id: DocumentId) {
        let scrolloff = self.config().scrolloff;
        let view = self.tree.get_mut(current_view);

        view.doc = doc_id;
        let doc = doc_mut!(self, &doc_id);

        doc.ensure_view_init(view.id);
        view.sync_changes(doc);
        doc.mark_as_focused();

        view.ensure_cursor_in_view(doc, scrolloff)
    }

    /// From a screen's window (this fork), a document opens in the window for documents; else
    /// in the window of the screen, when the screen covers a text window (it closes); else in a
    /// new split (`action` becomes a split). Does nothing for the split actions, for
    /// `Action::Load` (it loads a buffer in the background: reverting a hunk from the diff, LSP
    /// edits, watch), or from a text window. Leaves the focus on the text window the document
    /// opens in.
    pub(crate) fn leave_screen_for_text(&mut self, action: &mut Action) {
        // a terminal's lines (its normal mode, this fork) are the terminal's, as its window is
        let on_lines = self
            .tree
            .try_get(self.tree.focus)
            .and_then(|view| self.documents.get(&view.doc))
            .is_some_and(|doc| doc.lines_of().is_some());
        if matches!(*action, Action::Replace) && on_lines {
            match self.document_view() {
                Some(view) => self.focus(view),
                None => *action = Action::VerticalSplit,
            }
            return;
        }
        if on_lines && matches!(*action, Action::HorizontalSplit | Action::VerticalSplit) {
            // a split splits the terminal's own window, its lines gone first: they are only ever
            // in the one window over it
            let screen = self
                .tree
                .try_get(self.tree.focus)
                .and_then(|view| self.documents.get(&view.doc))
                .and_then(|doc| doc.lines_of());
            if let Some(screen) = screen {
                self.drop_terminal_lines(screen);
            }
            return;
        }
        if matches!(*action, Action::Replace) && self.is_screen_view(self.tree.focus) {
            let focus = self.tree.focus;
            match self.document_view() {
                Some(view) => self.focus(view),
                None if self
                    .tree
                    .chain(focus)
                    .iter()
                    .any(|&id| self.tree.try_get(id).is_some()) =>
                {
                    // the covers go, down to the text window
                    while self.tree.try_get(self.tree.focus).is_none() {
                        let top = self.tree.focus;
                        let Some(screen) = self.tree.screen_view(top).map(|view| view.screen)
                        else {
                            break;
                        };
                        self.close_screen(screen);
                        if self.tree.focus == top {
                            break;
                        }
                    }
                }
                None => *action = Action::VerticalSplit,
            }
        }
    }

    pub fn switch(&mut self, id: DocumentId, mut action: Action) {
        use crate::tree::Layout;

        if !self.documents.contains_key(&id) {
            log::error!("cannot switch to document that does not exist (anymore)");
            return;
        }

        self.leave_screen_for_text(&mut action);

        if !matches!(action, Action::Load) {
            self.enter_normal_mode();
        }

        let focust_lost = match action {
            Action::Replace => {
                // another buffer is a jump (this fork: history)
                let from = self.place();
                let (view, doc) = current_ref!(self);
                // If the current view is an empty scratch buffer and is not displayed in any other views, delete it.
                // Boolean value is determined before the call to `view_mut` because the operation requires a borrow
                // of `self.tree`, which is mutably borrowed when `view_mut` is called.
                let remove_empty_scratch = !doc.is_modified()
                    // If the buffer has no path and is not modified, it is an empty scratch buffer.
                    && doc.path().is_none()
                    // a past version (this fork) stays until it is closed
                    && doc.past().is_none()
                    // If the buffer we are changing to is not this buffer
                    && id != doc.id
                    // Ensure the buffer is not displayed in any other splits.
                    && !self
                        .tree
                        .all_views()
                        .any(|v| v.doc == doc.id && v.id != view.id);

                let (view, doc) = current!(self);
                let view_id = view.id;

                // Append any outstanding changes to history in the old document.
                doc.append_changes_to_history(view);

                if remove_empty_scratch {
                    // Copy `doc.id` into a variable before calling `self.documents.remove`, which requires a mutable
                    // borrow, invalidating direct access to `doc.id`.
                    let id = doc.id;
                    self.documents.remove(&id);

                    // Remove the scratch buffer from any history
                    for view in self.tree.all_views_mut() {
                        view.remove_document(&id);
                    }
                } else {
                    // Set last accessed doc if it is a different document
                    if doc.id != id {
                        view.add_to_history(view.doc);
                        // Set last modified doc if modified and last modified doc is different
                        if std::mem::take(&mut doc.modified_since_accessed)
                            && view.last_modified_docs[0] != Some(view.doc)
                        {
                            view.last_modified_docs = [Some(view.doc), view.last_modified_docs[0]];
                        }
                    }
                }

                self.replace_document_in_view(view_id, id);
                self.record_jump(crate::history::Jump::Switch, from);

                dispatch(DocumentFocusLost {
                    editor: self,
                    doc: id,
                });
                return;
            }
            Action::Load => {
                let view_id = view!(self).id;
                let doc = doc_mut!(self, &id);
                doc.ensure_view_init(view_id);
                doc.mark_as_focused();
                return;
            }
            Action::HorizontalSplit | Action::VerticalSplit => {
                let focus_lost = self.tree.try_get(self.tree.focus).map(|view| view.doc);
                let left = self.window_content(self.tree.focus);
                // copy the current view, unless there is no view yet
                let view = self
                    .tree
                    .try_get(self.tree.focus)
                    .filter(|v| id == v.doc) // Different Document
                    .cloned()
                    .unwrap_or_else(|| View::new(id, self.config().gutters.clone()));
                let view_id = self.tree.split(
                    view,
                    match action {
                        Action::HorizontalSplit => Layout::Horizontal,
                        Action::VerticalSplit => Layout::Vertical,
                        _ => unreachable!(),
                    },
                );
                // initialize selection for view
                let doc = doc_mut!(self, &id);
                doc.ensure_view_init(view_id);
                doc.mark_as_focused();
                // leaving a terminal (this fork) gives normal mode back
                self.focus_moved(left);
                focus_lost
            }
        };

        self._refresh();
        if let Some(focus_lost) = focust_lost {
            dispatch(DocumentFocusLost {
                editor: self,
                doc: focus_lost,
            });
        }
    }

    /// Generate an id for a new document and register it.
    pub(crate) fn new_document(&mut self, mut doc: Document) -> DocumentId {
        let id = self.next_document_id;
        // Safety: adding 1 from 1 is fine, practically impossible to reach usize max
        self.next_document_id =
            DocumentId(unsafe { NonZeroUsize::new_unchecked(self.next_document_id.0.get() + 1) });
        doc.id = id;
        let path = doc.path().map(Path::to_path_buf);
        self.documents.insert(id, doc);
        if let Some(path) = path {
            self.adopt_closed_bookmarks(id, &path);
        }

        self.saving.open(id);

        id
    }

    pub fn new_file_from_document(&mut self, action: Action, doc: Document) -> DocumentId {
        let id = self.new_document(doc);
        self.switch(id, action);
        id
    }

    pub fn new_file(&mut self, action: Action) -> DocumentId {
        self.new_file_from_document(
            action,
            Document::default(self.config.clone(), self.syn_loader.clone()),
        )
    }

    pub fn new_file_from_stdin(&mut self, action: Action) -> Result<DocumentId, Error> {
        let (stdin, encoding, has_bom) = crate::document::read_to_string(&mut stdin(), None)?;
        let doc = Document::from(
            vortex_core::Rope::default(),
            Some((encoding, has_bom)),
            self.config.clone(),
            self.syn_loader.clone(),
        );
        let doc_id = self.new_file_from_document(action, doc);
        let doc = doc_mut!(self, &doc_id);
        let view = view_mut!(self);
        doc.ensure_view_init(view.id);
        let transaction =
            vortex_core::Transaction::insert(doc.text(), doc.selection(view.id), stdin.into())
                .with_selection(Selection::point(0));
        doc.apply(&transaction, view.id);
        doc.append_changes_to_history(view);
        Ok(doc_id)
    }

    pub fn document_id_by_path(&self, path: &Path) -> Option<DocumentId> {
        self.document_by_path(path).map(|doc| doc.id)
    }

    /// Opens the file at `path`, in the window `action` says.
    ///
    /// A binary file is shown in the hex view, a screen ([`crate::hex::HexView`]) over the window
    /// the file would open in (`Replace`: the window [`Self::switch`] would use; the split
    /// actions: a split of the current buffer, which the screen covers), and never becomes a
    /// document. The result is then the document the covered window still shows under the
    /// screen (a new scratch buffer when there was no window): a caller that moves the cursor
    /// afterwards moves the hidden text window's, which is harmless. `Action::Load` fails for a
    /// binary file: it has no window to load in.
    pub fn open(&mut self, path: &Path, action: Action) -> Result<DocumentId, DocumentOpenError> {
        let path = vortex_stdx::path::canonicalize(path);
        let id = self.document_id_by_path(&path);

        let id = if let Some(id) = id {
            id
        } else {
            // a binary file opens in the hex view (this fork), without being read
            if crate::hex::file_is_binary(&path) {
                return self.open_binary(&path, action);
            }
            let mut doc = Document::open(
                &path,
                None,
                true,
                self.config.clone(),
                self.syn_loader.clone(),
            )?;

            let diagnostics =
                Editor::doc_diagnostics(&self.language_servers, &self.diagnostics, &doc);
            doc.replace_diagnostics(diagnostics, &[], None);

            let trust_full = self
                .workspace_trust
                .query(doc.workspace_root(), TrustQuery::Git)
                .is_trusted();
            if let Some(diff_base) = self.diff_providers.get_diff_base(&path, trust_full) {
                doc.set_diff_base(diff_base);
            }
            doc.set_version_control_head(
                self.diff_providers.get_current_head_name(&path, trust_full),
            );

            let id = self.new_document(doc);
            self.launch_language_servers(id);

            vortex_event::dispatch(DocumentDidOpen {
                editor: self,
                doc: id,
            });

            id
        };

        self.switch(id, action);

        Ok(id)
    }

    /// `:q`, `C-w q`: closes the window `id` with what it covers (this fork: a screen opened
    /// over a buffer goes with it). A window that shows the scratch terminal or the debug panel,
    /// unless it is the last window, is only hidden, to come back where it was.
    pub fn close(&mut self, id: ViewId) {
        let chain = self.tree.chain(id);
        let kept = chain.iter().find_map(|&window| {
            let screen = self.tree.screen_view(window)?.screen;
            self.screen_hides(screen).then_some((window, screen))
        });
        if let Some((window, screen)) = kept {
            if self.tree.windows().count() > 1 {
                // a terminal's lines (its normal mode) go, so it shows live when it comes back
                self.drop_terminal_lines(screen);
                // the covers over it close
                let window = self.view_of(screen).unwrap_or(window);
                while self.tree.top_of(window) != window {
                    let top = self.tree.top_of(window);
                    let Some(shown) = self.tree.uncover(top) else {
                        break;
                    };
                    self.close_lines_of(top, shown);
                }
                self.hide_kept_screen(screen, window);
                return;
            }
        }
        self.close_window(id);
    }

    /// A text window of a screen's lines (`top`) just left the tree, uncovered: its document goes
    /// too. `shown` is the window under it, now shown.
    fn close_lines_of(&mut self, top: ViewId, _shown: ViewId) {
        let docs: Vec<DocumentId> = self
            .documents
            .values()
            .filter(|doc| doc.lines_of().is_some() && doc.selections().contains_key(&top))
            .map(|doc| doc.id())
            .collect();
        for doc in docs {
            let _ = self.close_document(doc, true);
        }
    }

    /// Closes the window `id`, whatever it shows, with what it covers (this fork): the screens
    /// among them close (a terminal's shell is killed), the documents forget the text windows.
    /// The last text window, closed while screens' windows stay, is kept, parked out of the
    /// layout, so that text commands always have one to act on.
    pub fn close_window(&mut self, id: ViewId) {
        let chain = self.tree.chain(id);
        let screens: Vec<crate::screen::ScreenId> = chain
            .iter()
            .filter_map(|&window| self.tree.screen_view(window).map(|view| view.screen))
            .collect();
        // a terminal's lines shown as text (view mode) go with the window
        let lines: Vec<DocumentId> = chain
            .iter()
            .filter_map(|&window| self.tree.try_get(window))
            .map(|view| view.doc)
            .filter(|&doc| !self.is_buffer(doc))
            .collect();
        let focused = self.tree.focus == id;
        let from = self.window_content(id);
        // the last text window of a buffer, alone or under the screens closing with it
        let last_text = (self.tree.windows().count() > 1)
            .then(|| {
                chain.iter().rev().copied().find(|&window| {
                    self.tree
                        .try_get(window)
                        .is_some_and(|view| self.is_buffer(view.doc))
                })
            })
            .flatten()
            .filter(|&keep| {
                !self
                    .tree
                    .all_views()
                    .any(|view| view.id != keep && self.is_buffer(view.doc))
            });
        if let Some(keep) = last_text {
            // the windows over it leave, the ones it covers go with it
            while self.tree.top_of(keep) != keep {
                let top = self.tree.top_of(keep);
                for doc in self.documents.values_mut() {
                    doc.remove_view(top);
                }
                if self.tree.uncover(top).is_none() {
                    break;
                }
            }
            self.tree.park(keep);
        } else {
            for &window in &chain {
                for doc in self.documents.values_mut() {
                    doc.remove_view(window);
                }
            }
            self.tree.remove(id);
        }
        for screen in screens {
            if self.screen_hides(screen) {
                // the last window: the editor quits, or another screen stays
                continue;
            }
            self.drop_screen(screen);
        }
        for doc in lines {
            let _ = self.close_document(doc, true);
        }
        // the focus may land on a terminal, or leave one (this fork)
        if focused {
            self.focus_moved(from);
        }
        self._refresh();
    }

    pub fn close_document(&mut self, doc_id: DocumentId, force: bool) -> Result<(), CloseError> {
        let doc = match self.documents.get(&doc_id) {
            Some(doc) => doc,
            None => return Err(CloseError::DoesNotExist),
        };
        if !force && doc.is_modified() {
            return Err(CloseError::BufferModified(doc.display_name().into_owned()));
        }

        // This will also disallow any follow-up writes
        self.saving.close(doc_id);
        self.keep_closed_bookmarks(doc_id);

        enum Action {
            Close(ViewId),
            ReplaceDoc(ViewId, DocumentId),
        }

        // the windows parked under a cover too (this fork)
        let actions: Vec<Action> = self
            .tree
            .all_views_mut()
            .filter_map(|view| {
                view.remove_document(&doc_id);

                if view.doc == doc_id {
                    // something was previously open in the view, switch to previous doc
                    if let Some(prev_doc) = view.docs_access_history.pop() {
                        Some(Action::ReplaceDoc(view.id, prev_doc))
                    } else {
                        // only the document that is being closed was in the view, close it
                        Some(Action::Close(view.id))
                    }
                } else {
                    None
                }
            })
            .collect();

        for action in actions {
            match action {
                Action::Close(view_id) => {
                    self.close_window(view_id);
                }
                Action::ReplaceDoc(view_id, doc_id) => {
                    self.replace_document_in_view(view_id, doc_id);
                }
            }
        }

        // closing a window above may have closed the document already (a screen's lines)
        let Some(doc) = self.documents.remove(&doc_id) else {
            return Ok(());
        };

        // the last text window, kept parked while screens are shown (this fork), shows another
        // buffer, or a new one
        let stale: Vec<ViewId> = self
            .tree
            .all_views()
            .filter(|view| view.doc == doc_id)
            .map(|view| view.id)
            .collect();

        // If the document we removed was visible in all views, we will have no more views. We don't
        // want to close the editor just for a simple buffer close, so we need to create a new view
        // containing either an existing document, or a brand new document.
        let no_windows = self.tree.windows().next().is_none();
        if no_windows || !stale.is_empty() {
            let doc_id = self
                .documents
                .iter()
                .filter(|(_, doc)| doc.lines_of().is_none())
                .map(|(&doc_id, _)| doc_id)
                .next()
                .unwrap_or_else(|| {
                    self.new_document(Document::default(
                        self.config.clone(),
                        self.syn_loader.clone(),
                    ))
                });
            for view in stale {
                self.replace_document_in_view(view, doc_id);
            }
            if no_windows {
                let view = View::new(doc_id, self.config().gutters.clone());
                let view_id = self.tree.insert(view);
                let doc = doc_mut!(self, &doc_id);
                doc.ensure_view_init(view_id);
                doc.mark_as_focused();
            }
        }

        // the buffer a terminal's command line was edited in: back to that terminal
        if let Some(terminal) = self.terminals.edits.remove(&doc_id) {
            if self.terminals.is_terminal(terminal) {
                self.show_screen(terminal);
            }
        }
        // a `vx` in a terminal waited on it (`git commit`): back to that terminal
        if let Some(terminal) = self.terminals.document_closed(doc_id) {
            self.show_screen(terminal);
        }

        self._refresh();

        vortex_event::dispatch(DocumentDidClose { editor: self, doc });

        Ok(())
    }

    pub fn save<P: Into<PathBuf>>(
        &mut self,
        doc_id: DocumentId,
        path: Option<P>,
        force: bool,
    ) -> anyhow::Result<()> {
        // convert a channel of futures to pipe into main queue one by one
        // via stream.then() ? then push into main future

        let path = path.map(|path| path.into());
        let doc = doc_mut!(self, &doc_id);
        let doc_save_future = doc.save(path, force)?;

        // When a file is written to, notify the file event handler.
        // Note: This can be removed once proper file watching is implemented.
        let handler = self.language_servers.file_event_handler.clone();
        let future = async move {
            let res = doc_save_future.await;
            if let Ok(event) = &res {
                handler.file_changed(event.path.clone());
            }
            res
        };

        self.saving.send(doc_id, Box::pin(future))
    }

    pub fn resize(&mut self, area: Rect) {
        if self.tree.resize(area) {
            self._refresh();
        };
    }

    pub fn focus(&mut self, view_id: ViewId) {
        if self.tree.focus == view_id {
            return;
        }

        // Reset mode to normal and ensure any pending changes are committed in the old document.
        self.enter_normal_mode();
        let (view, doc) = current!(self);
        doc.append_changes_to_history(view);
        // a screen's window (this fork) has no cursor of the editor's
        if self.tree.try_get(view_id).is_some() {
            self.ensure_cursor_in_view(view_id);
        }
        // Update history places with new document changes.
        for (view, _focused) in self.tree.views_mut() {
            let doc = doc_mut!(self, &view.doc);
            view.sync_changes(doc);
        }

        let prev_id = std::mem::replace(&mut self.tree.focus, view_id);
        if self.tree.try_get(view_id).is_some() {
            doc_mut!(self).mark_as_focused();
        }
        // a screen (this fork): a terminal entered types, one left is told
        self.screen_focused(prev_id);

        if let Some(focus_lost) = self.tree.try_get(prev_id).map(|view| view.doc) {
            dispatch(DocumentFocusLost {
                editor: self,
                doc: focus_lost,
            });
        }
    }

    pub fn focus_next(&mut self) {
        self.focus(self.tree.next());
    }

    pub fn focus_prev(&mut self) {
        self.focus(self.tree.prev());
    }

    pub fn focus_direction(&mut self, direction: tree::Direction) {
        let current_view = self.tree.focus;
        if let Some(id) = self.tree.find_split_in_direction(current_view, direction) {
            self.focus(id)
        }
    }

    pub fn swap_split_in_direction(&mut self, direction: tree::Direction) {
        self.tree.swap_split_in_direction(direction);
    }

    pub fn transpose_view(&mut self) {
        self.tree.transpose();
    }

    pub fn should_close(&self) -> bool {
        self.tree.is_empty()
    }

    pub fn ensure_cursor_in_view(&mut self, id: ViewId) {
        let config = self.config();
        let view = self.tree.get(id);
        let doc = doc_mut!(self, &view.doc);
        view.ensure_cursor_in_view(doc, config.scrolloff)
    }

    #[inline]
    pub fn document(&self, id: DocumentId) -> Option<&Document> {
        self.documents.get(&id)
    }

    #[inline]
    pub fn document_mut(&mut self, id: DocumentId) -> Option<&mut Document> {
        self.documents.get_mut(&id)
    }

    #[inline]
    pub fn documents(&self) -> impl Iterator<Item = &Document> {
        self.documents.values()
    }

    #[inline]
    pub fn documents_mut(&mut self) -> impl Iterator<Item = &mut Document> {
        self.documents.values_mut()
    }

    pub fn document_by_path<P: AsRef<Path>>(&self, path: P) -> Option<&Document> {
        self.documents()
            .find(|doc| doc.path().is_some_and(|p| p == path.as_ref()))
    }

    pub fn document_by_path_mut<P: AsRef<Path>>(&mut self, path: P) -> Option<&mut Document> {
        self.documents_mut()
            .find(|doc| doc.path().is_some_and(|p| p == path.as_ref()))
    }

    /// Returns all supported diagnostics for the document
    pub fn doc_diagnostics<'a>(
        language_servers: &'a vortex_lsp::Registry,
        diagnostics: &'a Diagnostics,
        document: &Document,
    ) -> impl Iterator<Item = vortex_core::Diagnostic> + 'a {
        Editor::doc_diagnostics_with_filter(language_servers, diagnostics, document, |_, _| true)
    }

    /// Returns all supported diagnostics for the document
    /// filtered by `filter` which is invocated with the raw `lsp::Diagnostic` and the language server id it came from
    pub fn doc_diagnostics_with_filter<'a>(
        language_servers: &'a vortex_lsp::Registry,
        diagnostics: &'a Diagnostics,
        document: &Document,
        filter: impl Fn(&lsp::Diagnostic, &DiagnosticProvider) -> bool + 'a,
    ) -> impl Iterator<Item = vortex_core::Diagnostic> + 'a {
        let text = document.text().clone();
        let language_config = document.language.clone();
        document
            .uri()
            .and_then(|uri| diagnostics.get(&uri))
            .map(|diags| {
                diags.iter().filter_map(move |(diagnostic, provider)| {
                    let server_id = provider.language_server_id()?;
                    let ls = language_servers.get_by_id(server_id)?;
                    language_config
                        .as_ref()
                        .and_then(|c| {
                            c.language_servers.iter().find(|features| {
                                features.name == ls.name()
                                    && features.has_feature(LanguageServerFeature::Diagnostics)
                            })
                        })
                        .and_then(|_| {
                            if filter(diagnostic, provider) {
                                Document::lsp_diagnostic_to_diagnostic(
                                    &text,
                                    language_config.as_deref(),
                                    diagnostic,
                                    provider.clone(),
                                    ls.offset_encoding(),
                                )
                            } else {
                                None
                            }
                        })
                })
            })
            .into_iter()
            .flatten()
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

    /// Closes language servers with timeout. The default timeout is 10000 ms, use
    /// `timeout` parameter to override this.
    pub async fn close_language_servers(&self, timeout: Option<u64>) {
        // Remove all language servers from the file event handler.
        // Note: this is non-blocking.
        for client in self.language_servers.iter_clients() {
            self.language_servers
                .file_event_handler
                .remove_client(client.id());
        }

        // Enqueue shutdown+exit for every server (non-blocking fire-and-forget).
        for client in self.language_servers.iter_clients() {
            client.force_shutdown();
        }

        // Wait until shutdown+exit have actually been written to each server's stdin
        // before the runtime (and the pipes) are torn down, so well-behaved servers
        // can act on `exit` before kill_on_drop reaps them. This waits only on our
        // own outbound write -- not on any server response -- so a slow server (e.g.
        // gopls flushing logs) doesn't delay it. Capped so a wedged write can't hang
        // the quit.
        let cap = Duration::from_millis(timeout.unwrap_or(1000));
        let _ = tokio::time::timeout(cap, async {
            for client in self.language_servers.iter_clients() {
                client.wait_shutdown_flushed().await;
            }
        })
        .await;
    }

    pub async fn wait_event(&mut self) -> EditorEvent {
        // the loop only runs once or twice and would be better implemented with a recursion + const generic
        // however due to limitations with async functions that can not be implemented right now
        loop {
            tokio::select! {
                biased;

                Some(event) = self.saving.next() => {
                    return EditorEvent::DocumentSaved(event)
                }
                Some(config_event) = self.config_events.1.recv() => {
                    return EditorEvent::ConfigEvent(config_event)
                }
                Some(message) = self.language_servers.incoming.next() => {
                    return EditorEvent::LanguageServerMessage(message)
                }
                Some(event) = self.debug.adapters.incoming.next() => {
                    return EditorEvent::DebuggerEvent(event)
                }

                _ = vortex_event::redraw_requested() => {
                    if  !self.needs_redraw{
                        self.needs_redraw = true;
                        let timeout = Instant::now() + Duration::from_millis(33);
                        if timeout < self.idle_timer.deadline() && timeout < self.redraw_timer.deadline(){
                            self.redraw_timer.as_mut().reset(timeout)
                        }
                    }
                }

                _ = &mut self.redraw_timer  => {
                    self.redraw_timer.as_mut().reset(Instant::now() + Duration::from_secs(86400 * 365 * 30));
                    return EditorEvent::Redraw
                }
                _ = &mut self.idle_timer  => {
                    return EditorEvent::IdleTimer
                }
            }
        }
    }

    pub async fn flush_writes(&mut self) -> anyhow::Result<()> {
        while self.saving.pending() {
            if let Some(save_event) = self.saving.next().await {
                let save_event = match save_event {
                    Ok(event) => event,
                    Err(err) => {
                        self.set_error(err.to_string());
                        bail!(err);
                    }
                };

                let doc = doc_mut!(self, &save_event.doc_id);
                doc.set_last_saved_revision(save_event.revision, save_event.save_time);
            }
        }

        Ok(())
    }

    /// Switches the editor into normal mode.
    pub fn enter_normal_mode(&mut self) {
        use vortex_core::graphemes;

        if self.mode == Mode::Normal {
            return;
        }

        self.mode = Mode::Normal;
        let (view, doc) = current!(self);

        try_restore_indent(doc, view);

        // if leaving append mode, move cursor back by 1
        if doc.restore_cursor {
            let text = doc.text().slice(..);
            let selection = doc.selection(view.id).clone().transform(|range| {
                let mut head = range.to();
                if range.head > range.anchor {
                    head = graphemes::prev_grapheme_boundary(text, head);
                }

                Range::new(range.from(), head)
            });

            doc.set_selection(view.id, selection);
            doc.restore_cursor = false;
        }

        // a line break is a space you can see (this fork): the spaces `a` put before breaks stay
        // only once text followed them
        doc.remove_bare_line_end_spaces(view.id);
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

fn try_restore_indent(doc: &mut Document, view: &mut View) {
    use vortex_core::{
        chars::char_is_whitespace,
        line_ending::{line_end_char_index, str_is_line_ending},
        unicode::segmentation::UnicodeSegmentation,
        Operation, Transaction,
    };

    fn inserted_a_new_blank_line(changes: &[Operation], pos: usize, line_end_pos: usize) -> bool {
        if let [Operation::Retain(move_pos), Operation::Insert(ref inserted_str), Operation::Retain(_)] =
            changes
        {
            let mut graphemes = inserted_str.graphemes(true);
            move_pos + inserted_str.len() == pos
                && graphemes.next().is_some_and(str_is_line_ending)
                && graphemes.all(|g| g.chars().all(char_is_whitespace))
                && pos == line_end_pos // ensure no characters exists after current position
        } else {
            false
        }
    }

    let doc_changes = doc.changes().changes();
    let text = doc.text().slice(..);
    let range = doc.selection(view.id).primary();
    let pos = range.cursor(text);
    let line_end_pos = line_end_char_index(&text, range.cursor_line(text));

    if inserted_a_new_blank_line(doc_changes, pos, line_end_pos) {
        // Removes tailing whitespaces for the primary selection only, preserving existing behavior
        let line_start_pos = text.line_to_char(range.cursor_line(text));
        let transaction =
            Transaction::change(doc.text(), [(line_start_pos, pos, None)].into_iter());
        doc.apply(&transaction, view.id);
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
