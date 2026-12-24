use anyhow::{bail, Error};
use arc_swap::access::DynAccess;
use arc_swap::ArcSwap;
use std::sync::OnceLock;
use vortex_core::encoding::Encoding;
use vortex_core::snippets::ActiveSnippet;
use vortex_core::text_annotations::{InlineAnnotation, Overlay};
use vortex_event::TaskController;
use vortex_vcs::DiffHandle;

use serde::de::{self, Deserialize, Deserializer};
use serde::Serialize;
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::{Arc, Weak};

use vortex_core::{
    editor_config::EditorConfig,
    history::{History, State},
    indent::IndentStyle,
    syntax::{self, config::LanguageConfiguration},
    ChangeSet, Diagnostic, LineEnding, Rope, Selection, Syntax,
};

use crate::{editor::Config, view::ViewPosition, DocumentId, Editor, ViewId};

const DEFAULT_INDENT: IndentStyle = IndentStyle::Tabs;
const DEFAULT_TAB_WIDTH: usize = 4;

pub const DEFAULT_LANGUAGE_NAME: &str = "text";

pub const SCRATCH_BUFFER_NAME: &str = "[scratch]";

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum Mode {
    Normal = 0,
    Select = 1,
    Insert = 2,
}

impl Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Mode::Normal => f.write_str("normal"),
            Mode::Select => f.write_str("select"),
            Mode::Insert => f.write_str("insert"),
        }
    }
}

impl FromStr for Mode {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "normal" => Ok(Mode::Normal),
            "select" => Ok(Mode::Select),
            "insert" => Ok(Mode::Insert),
            _ => bail!("Invalid mode '{}'", s),
        }
    }
}

// toml deserializer doesn't seem to recognize string as enum
impl<'de> Deserialize<'de> for Mode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(de::Error::custom)
    }
}

impl Serialize for Mode {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.collect_str(self)
    }
}

/// Marks drawn on characters that may hide: each a mark before the character (`<U+202E`) and one
/// over it (`>`), or, for a character that is part of another grapheme, the whole mark (`<U+200D>`)
/// after that grapheme.
#[derive(Debug, Clone, Default)]
pub struct CharMarks {
    pub before: Vec<InlineAnnotation>,
    pub over: Vec<Overlay>,
}

pub struct Document {
    pub(crate) id: DocumentId,
    text: Rope,
    selections: HashMap<ViewId, Selection>,
    view_data: HashMap<ViewId, ViewData>,
    pub active_snippet: Option<ActiveSnippet>,
    /// The bookmarks of its lines.
    pub bookmarks: crate::bookmarks::Marks,

    /// What language servers and features draw over the text.
    pub decorations: Decorations,

    path: Option<PathBuf>,
    relative_path: OnceLock<Option<PathBuf>>,
    /// Lazily-computed workspace root for this document (the ancestor that contains a `.git` /
    /// `.svn` / `.jj` / `.vortex`). Avoids per-call `find_workspace_in` ancestor walks for hot
    /// consumers like the statusline trust indicator, LSP launch, and DAP launch. Taken in
    /// `set_path` so save-as recomputes.
    workspace_root: OnceLock<PathBuf>,
    encoding: &'static vortex_core::encoding::Encoding,
    has_bom: bool,

    pub restore_cursor: bool,

    /// The spaces `a` put before line breaks (this fork: a line break is a space you can see),
    /// at their positions in the text, mapped through every change. Leaving insert mode removes
    /// those that no text followed ([`Document::remove_bare_line_end_spaces`]).
    line_end_spaces: Option<LineEndSpaces>,

    /// Current indent style.
    pub indent_style: IndentStyle,
    editor_config: EditorConfig,

    /// The document's default line ending.
    pub line_ending: LineEnding,

    pub syntax: Option<Syntax>,
    /// See [`Self::has_words_indexed`].
    has_words_indexed: bool,
    /// See [`Self::is_unparsed`].
    unparsed: bool,
    /// Corresponding language scope name. Usually `source.<lang>`.
    pub language: Option<Arc<LanguageConfiguration>>,

    /// Pending changes since last history commit.
    changes: ChangeSet,
    /// State at last commit. Used for calculating reverts.
    old_state: Option<State>,
    /// Undo tree.
    // It can be used as a cell where we will take it out to get some parts of the history and put
    // it back as it separated from the edits. We could split out the parts manually but that will
    // be more troublesome.
    pub history: Cell<History>,
    pub config: Arc<dyn DynAccess<Config>>,
    /// The lines that wrap or don't, besides what `soft-wrap` says.
    wrapping: Wrapping,

    savepoints: Vec<Weak<SavePoint>>,

    /// The file on disk: when it was last saved, and what it looked like.
    disk: OnDisk,

    last_saved_revision: usize,
    version: i32, // should be usize?
    pub(crate) modified_since_accessed: bool,

    pub(crate) diagnostics: Vec<Diagnostic>,
    /// Whether git reports the file as unmerged: its conflict blocks are then diagnostics, found
    /// again on every edit.
    conflicted: bool,
    pub(crate) language_servers: HashMap<LanguageServerName, Arc<Client>>,

    /// What the document is compared against: the diffs and the repository's head.
    diffs: Diffs,

    // when document was used for most-recent-used buffer picker
    pub focused_at: std::time::Instant,

    pub readonly: bool,

    /// What makes the text a screen's lines or a file at a commit: read-only, not a buffer of
    /// its own.
    read_only: ReadOnly,

    pub previous_diagnostic_ids: HashMap<LanguageServerId, String>,

    /// What the features keep about this document, each under its own type: dropped with it.
    pub extensions: crate::extensions::Extensions,

    // NOTE: this field should eventually go away - we should use the Editor's syn_loader instead
    // of storing a copy on every doc. Then we can remove the surrounding `Arc` and use the
    // `ArcSwap` directly.
    syn_loader: Arc<ArcSwap<syntax::Loader>>,
}

#[derive(Debug, Clone, Default)]
pub struct DocumentColorSwatches {
    pub color_swatches: Vec<InlineAnnotation>,
    pub colors: Vec<syntax::Highlight>,
    pub color_swatches_padding: Vec<InlineAnnotation>,
}

/// Highlight ranges returned by LSP `textDocument/documentHighlight` for a view.
#[derive(Debug, Clone, Default)]
pub struct DocumentHighlights {
    pub ranges: Vec<std::ops::Range<usize>>,
}

#[derive(Debug, Clone)]
pub struct DocumentLink {
    /// Character offsets in the document for the link range.
    pub start: usize,
    pub end: usize,
    pub link: lsp::DocumentLink,
    pub language_server_id: LanguageServerId,
}

/// Inlay hints for a single `(Document, View)` combo.
///
/// There are `*_inlay_hints` field for each kind of hints an LSP can send since we offer the
/// option to style theme differently in the theme according to the (currently supported) kinds
/// (`type`, `parameter` and the rest).
///
/// Inlay hints are always `InlineAnnotation`s, not overlays or line-ones: LSP may choose to place
/// them anywhere in the text and will sometime offer config options to move them where the user
/// wants them but it shouldn't be Vortex who decides that so we use the most precise positioning.
///
/// The padding for inlay hints needs to be stored separately for before and after (the LSP spec
/// uses 'left' and 'right' but not all text is left to right so let's be correct) padding because
/// the 'before' padding must be added to a layer *before* the regular inlay hints and the 'after'
/// padding comes ... after.
#[derive(Debug, Clone)]
pub struct DocumentInlayHints {
    /// Identifier for the inlay hints stored in this structure. To be checked to know if they have
    /// to be recomputed on idle or not.
    pub id: DocumentInlayHintsId,

    /// Inlay hints of `TYPE` kind, if any.
    pub type_inlay_hints: Vec<InlineAnnotation>,

    /// Inlay hints of `PARAMETER` kind, if any.
    pub parameter_inlay_hints: Vec<InlineAnnotation>,

    /// Inlay hints that are neither `TYPE` nor `PARAMETER`.
    ///
    /// LSPs are not required to associate a kind to their inlay hints, for example Rust-Analyzer
    /// currently never does (February 2023) and the LSP spec may add new kinds in the future that
    /// we want to display even if we don't have some special highlighting for them.
    pub other_inlay_hints: Vec<InlineAnnotation>,

    /// Inlay hint padding. When creating the final `TextAnnotations`, the `before` padding must be
    /// added first, then the regular inlay hints, then the `after` padding.
    pub padding_before_inlay_hints: Vec<InlineAnnotation>,
    pub padding_after_inlay_hints: Vec<InlineAnnotation>,
}

impl DocumentInlayHints {
    /// Generate an empty list of inlay hints with the given ID.
    pub fn empty_with_id(id: DocumentInlayHintsId) -> Self {
        Self {
            id,
            type_inlay_hints: Vec::new(),
            parameter_inlay_hints: Vec::new(),
            other_inlay_hints: Vec::new(),
            padding_before_inlay_hints: Vec::new(),
            padding_after_inlay_hints: Vec::new(),
        }
    }
}

/// Associated with a [`Document`] and [`ViewId`], uniquely identifies the state of inlay hints for
/// for that document and view: if this changed since the last save, the inlay hints for the view
/// should be recomputed.
///
/// We can't store the `ViewOffset` instead of the first and last asked-for lines because if
/// softwrapping changes, the `ViewOffset` may not change while the displayed lines will.
#[derive(Copy, Clone, PartialEq, Eq)]
pub struct DocumentInlayHintsId {
    /// First line for which the inlay hints were requested.
    pub first_line: usize,
    /// Last line for which the inlay hints were requested.
    pub last_line: usize,
}

mod decorations;
mod diagnostics;
mod diffs;
mod disk;
mod edit;
mod encoding;
mod format;
mod io;
mod language;
mod past;
pub use decorations::Decorations;
use diffs::Diffs;
use disk::ContentHash;
pub use edit::*;
pub use encoding::*;
pub use io::*;
pub use past::{Past, ReadOnly};
mod wrapping;
pub use disk::{DiskChange, DiskState, OnDisk};
use wrapping::Wrapping;

use std::fmt;
impl fmt::Debug for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Document")
            .field("id", &self.id)
            .field("text", &self.text)
            .field("selections", &self.selections)
            .field(
                "inlay_hints_outdated",
                &self.decorations.inlay_hints_outdated,
            )
            .field("text_annotations", &self.decorations.inlay_hints)
            .field("view_data", &self.view_data)
            .field("path", &self.path)
            .field("encoding", &self.encoding)
            .field("restore_cursor", &self.restore_cursor)
            .field("syntax", &self.syntax)
            .field("language", &self.language)
            .field("changes", &self.changes)
            .field("old_state", &self.old_state)
            // .field("history", &self.history)
            .field("last_saved_time", &self.disk.last_saved_time())
            .field("last_saved_revision", &self.last_saved_revision)
            .field("version", &self.version)
            .field("modified_since_accessed", &self.modified_since_accessed)
            .field("diagnostics", &self.diagnostics)
            // .field("language_server", &self.language_server)
            .finish()
    }
}

impl fmt::Debug for DocumentInlayHintsId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Much more agreable to read when debugging
        f.debug_struct("DocumentInlayHintsId")
            .field("lines", &(self.first_line..self.last_line))
            .finish()
    }
}

impl Editor {
    pub(crate) fn clear_doc_relative_paths(&mut self) {
        for doc in self.documents_mut() {
            doc.relative_path.take();
        }
    }
}

use vortex_lsp::{lsp, Client, LanguageServerId, LanguageServerName};
use vortex_stdx::Url;

/// The largest text whose words complete in other buffers, in bytes.
const WORDS_INDEXED: usize = 4 * 1024 * 1024;

impl Document {
    pub fn from(
        text: Rope,
        encoding_with_bom_info: Option<(&'static Encoding, bool)>,
        config: Arc<dyn DynAccess<Config>>,
        syn_loader: Arc<ArcSwap<syntax::Loader>>,
    ) -> Self {
        let (encoding, has_bom) =
            encoding_with_bom_info.unwrap_or((vortex_core::encoding::UTF_8, false));
        let line_ending = config.load().default_line_ending.into();
        let changes = ChangeSet::new(text.slice(..));
        let old_state = None;
        let has_words_indexed = text.len_bytes() <= WORDS_INDEXED;

        Self {
            id: DocumentId::default(),
            active_snippet: None,
            path: None,
            relative_path: OnceLock::new(),
            workspace_root: OnceLock::new(),
            encoding,
            has_bom,
            text,
            selections: HashMap::default(),
            view_data: Default::default(),
            indent_style: DEFAULT_INDENT,
            editor_config: EditorConfig::default(),
            line_ending,
            restore_cursor: false,
            line_end_spaces: None,
            syntax: None,
            has_words_indexed,
            unparsed: false,
            language: None,
            changes,
            old_state,
            diagnostics: Vec::new(),
            conflicted: false,
            version: 0,
            history: Cell::new(History::default()),
            wrapping: Wrapping::default(),
            extensions: Default::default(),
            savepoints: Vec::new(),
            disk: OnDisk::new(),
            last_saved_revision: 0,
            modified_since_accessed: false,
            language_servers: HashMap::new(),
            diffs: Diffs::default(),
            config,
            focused_at: std::time::Instant::now(),
            readonly: false,
            read_only: ReadOnly::default(),
            bookmarks: Default::default(),
            decorations: Default::default(),
            syn_loader,
            previous_diagnostic_ids: HashMap::new(),
        }
    }

    pub fn default(
        config: Arc<dyn DynAccess<Config>>,
        syn_loader: Arc<ArcSwap<syntax::Loader>>,
    ) -> Self {
        let line_ending: LineEnding = config.load().default_line_ending.into();
        let text = Rope::from(line_ending.as_str());
        Self::from(text, None, config, syn_loader)
    }

    /// The lines of the screen `screen` as a read-only text (a terminal's in view mode), named
    /// `name`, `text` with `selection` in the window `view` and its top at `top`.
    pub fn screen_lines(
        screen: crate::screen::ScreenId,
        name: String,
        text: Rope,
        config: Arc<dyn DynAccess<Config>>,
        syn_loader: Arc<ArcSwap<syntax::Loader>>,
    ) -> Self {
        let mut doc = Self::from(text, None, config, syn_loader);
        doc.read_only.set_lines_of(screen, name);
        doc
    }

    /// A file as it was at a commit: `text` read-only, named `src/main.rs @ a1b2c3d`, highlighted
    /// as `past.path`'s language, with the hunks of the commit marked against `other` (the version
    /// on the other side of the commit; `None`: there is none, all of it is marked).
    pub fn past_version(
        text: Rope,
        past: Past,
        other: Option<Rope>,
        config: Arc<dyn DynAccess<Config>>,
        syn_loader: Arc<ArcSwap<syntax::Loader>>,
    ) -> Self {
        let mut doc = Self::from(text, None, config, syn_loader.clone());
        let loader = syn_loader.load_full();
        let language = loader
            .language_for_filename(&past.path)
            .or_else(|| loader.language_for_shebang(doc.text().slice(..)))
            .map(|language| loader.language(language).config().clone());
        doc.set_language(language, &loader);
        doc.detect_indent_and_line_ending();
        doc.read_only.set_past(
            past,
            DiffHandle::new(other.unwrap_or_default(), doc.text.clone()),
        );
        doc
    }

    /// The commit and file this is a past version of, if it is one (see
    /// [`Self::past_version`]).
    pub fn past(&self) -> Option<&Past> {
        self.read_only.past()
    }

    /// The hunks a past version marks: the commit's, against the other side of it.
    pub fn past_marks(&self) -> Option<&DiffHandle> {
        self.read_only.past_marks()
    }

    /// Whether an edit was refused since the last call (a past version can't change).
    pub fn take_refused_edit(&mut self) -> bool {
        self.read_only.take_refused_edit()
    }

    /// The screen whose lines this text is, if it is one's (see [`Self::screen_lines`]).
    pub fn lines_of(&self) -> Option<crate::screen::ScreenId> {
        self.read_only.lines_of()
    }

    pub fn id(&self) -> DocumentId {
        self.id
    }

    /// Current document version, incremented at each change.
    pub fn version(&self) -> i32 {
        self.version
    }

    pub fn diff_handle(&self) -> Option<&DiffHandle> {
        self.diffs.handle()
    }

    /// Intialize/updates the differ for this document with a new base.
    pub fn set_diff_base(&mut self, diff_base: Vec<u8>) {
        if let Ok((diff_base, ..)) = from_reader(&mut diff_base.as_slice(), Some(self.encoding)) {
            self.diffs.set_base(diff_base, &self.text)
        } else {
            self.diffs.clear_base();
        }
    }

    /// Drops the differ: the file has no base any more (it left `HEAD`).
    pub fn clear_diff_base(&mut self) {
        self.diffs.clear_base();
    }

    /// The diff against the baseline of the watch session: its hunks are the changes of the
    /// session.
    pub fn watch_diff(&self) -> Option<&DiffHandle> {
        self.diffs.watch()
    }

    /// Diffs the document against `baseline`, the content of its file when the watch session
    /// started (`None`: it didn't exist, so all of it is new). Kept while the document is edited,
    /// until [`Self::clear_watch_base`].
    pub fn set_watch_base(&mut self, baseline: Option<&[u8]>) {
        let base = match baseline {
            Some(mut bytes) => match from_reader(&mut bytes, Some(self.encoding)) {
                Ok((rope, ..)) => rope,
                Err(_) => return self.diffs.clear_watch_base(),
            },
            None => Rope::new(),
        };
        self.diffs.set_watch_base(base, &self.text);
    }

    pub fn clear_watch_base(&mut self) {
        self.diffs.clear_watch_base();
    }

    pub fn version_control_head(&self) -> Option<Arc<Box<str>>> {
        self.diffs.head()
    }

    pub fn set_version_control_head(
        &mut self,
        version_control_head: Option<Arc<ArcSwap<Box<str>>>>,
    ) {
        self.diffs.set_head(version_control_head);
    }

    pub fn changes(&self) -> &ChangeSet {
        &self.changes
    }

    #[inline]
    /// File path on disk.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// File path as a URL.
    pub fn url(&self) -> Option<Url> {
        Url::from_file_path(self.path()?).ok()
    }

    pub fn uri(&self) -> Option<vortex_core::Uri> {
        Some(self.path()?.into())
    }

    #[inline]
    pub fn text(&self) -> &Rope {
        &self.text
    }

    #[inline]
    pub fn selection(&self, view_id: ViewId) -> &Selection {
        &self.selections[&view_id]
    }

    #[inline]
    pub fn selections(&self) -> &HashMap<ViewId, Selection> {
        &self.selections
    }

    fn view_data(&self, view_id: ViewId) -> &ViewData {
        self.view_data
            .get(&view_id)
            .expect("This should only be called after ensure_view_init")
    }

    fn view_data_mut(&mut self, view_id: ViewId) -> &mut ViewData {
        self.view_data.entry(view_id).or_default()
    }

    pub(crate) fn get_view_offset(&self, view_id: ViewId) -> Option<ViewPosition> {
        Some(self.view_data.get(&view_id)?.view_position)
    }

    pub fn view_offset(&self, view_id: ViewId) -> ViewPosition {
        self.view_data(view_id).view_position
    }

    pub fn set_view_offset(&mut self, view_id: ViewId, new_offset: ViewPosition) {
        self.view_data_mut(view_id).view_position = new_offset;
    }

    pub fn relative_path(&self) -> Option<&Path> {
        self.relative_path
            .get_or_init(|| {
                self.path
                    .as_ref()
                    .map(|path| vortex_stdx::path::get_relative_path(path).to_path_buf())
            })
            .as_deref()
    }

    /// The workspace root for this document — the nearest ancestor that contains a `.git`, `.svn`,
    /// `.jj`, or `.vortex`. Falls back to the current working directory's workspace when the
    /// document has no path (scratch buffers). Lazily memoised on first call.
    pub fn workspace_root(&self) -> &Path {
        self.workspace_root
            .get_or_init(|| match self.path.as_deref() {
                Some(p) => p
                    .parent()
                    .map(|dir| vortex_loader::find_workspace_in(dir).0)
                    .unwrap_or_else(|| vortex_loader::find_workspace().0),
                None => vortex_loader::find_workspace().0,
            })
    }

    pub fn display_name(&self) -> Cow<'_, str> {
        if let Some(name) = self.read_only.screen_name() {
            return name.into();
        }
        if let Some(past) = self.read_only.past() {
            return past.name.as_str().into();
        }
        self.relative_path()
            .map_or_else(|| SCRATCH_BUFFER_NAME.into(), |path| path.to_string_lossy())
    }

    /// Set the inlay hints for this document and `view_id`.
    pub fn set_inlay_hints(&mut self, view_id: ViewId, inlay_hints: DocumentInlayHints) {
        self.decorations.inlay_hints.insert(view_id, inlay_hints);
    }

    pub fn set_jump_labels(&mut self, view_id: ViewId, labels: Vec<Overlay>) {
        self.decorations.jump_labels.insert(view_id, labels);
    }

    pub fn remove_jump_labels(&mut self, view_id: ViewId) {
        self.decorations.jump_labels.remove(&view_id);
    }

    pub fn set_document_highlights(
        &mut self,
        view_id: ViewId,
        ranges: Vec<std::ops::Range<usize>>,
    ) {
        if ranges.is_empty() {
            self.decorations.document_highlights.remove(&view_id);
        } else {
            self.decorations
                .document_highlights
                .insert(view_id, DocumentHighlights { ranges });
        }
    }

    pub fn clear_document_highlights(&mut self, view_id: ViewId) {
        self.decorations.document_highlights.remove(&view_id);
    }

    pub fn clear_all_document_highlights(&mut self) {
        self.decorations.document_highlights.clear();
        self.decorations.document_highlight_controllers.clear();
    }

    pub fn document_highlights(&self, view_id: ViewId) -> Option<&[std::ops::Range<usize>]> {
        self.decorations
            .document_highlights
            .get(&view_id)
            .map(|highlights| highlights.ranges.as_slice())
    }

    pub fn document_highlight_controller(&mut self, view_id: ViewId) -> &mut TaskController {
        self.decorations
            .document_highlight_controllers
            .entry(view_id)
            .or_default()
    }

    pub fn set_code_action_hints(&mut self, view_id: ViewId) {
        self.decorations.code_action_hints.insert(view_id);
    }

    pub fn clear_code_action_hints(&mut self, view_id: ViewId) {
        self.decorations.code_action_hints.remove(&view_id);
    }

    pub fn clear_all_code_action_hints(&mut self) {
        self.decorations.code_action_hints.clear();
        self.decorations.code_action_controllers.clear();
    }

    pub fn code_action_hints(&self, view_id: ViewId) -> bool {
        self.decorations.code_action_hints.contains(&view_id)
    }

    pub fn code_action_controller(&mut self, view_id: ViewId) -> &mut TaskController {
        self.decorations
            .code_action_controllers
            .entry(view_id)
            .or_default()
    }

    /// Get the inlay hints for this document and `view_id`.
    pub fn inlay_hints(&self, view_id: ViewId) -> Option<&DocumentInlayHints> {
        self.decorations.inlay_hints.get(&view_id)
    }

    /// Completely removes all the inlay hints saved for the document, dropping them to free memory
    /// (since it often means inlay hints have been fully deactivated).
    pub fn reset_all_inlay_hints(&mut self) {
        self.decorations.inlay_hints = Default::default();
    }
}

#[derive(Debug, Default)]
pub struct ViewData {
    view_position: ViewPosition,
}

#[cfg(test)]
mod test {
    use arc_swap::ArcSwap;
    use vortex_core::Transaction;

    use super::*;

    #[test]
    fn changeset_to_changes_ignore_line_endings() {
        use vortex_lsp::{lsp, Client, OffsetEncoding};
        let text = Rope::from("hello\r\nworld");
        let mut doc = Document::from(
            text,
            None,
            Arc::new(ArcSwap::new(Arc::new(crate::editor::Config::default()))),
            Arc::new(ArcSwap::from_pointee(syntax::Loader::default())),
        );
        let view = ViewId::default();
        doc.set_selection(view, Selection::single(0, 0));

        let transaction =
            Transaction::change(doc.text(), vec![(5, 7, Some("\n".into()))].into_iter());
        let old_doc = doc.text().clone();
        doc.apply(&transaction, view);
        let changes = Client::changeset_to_changes(
            &old_doc,
            doc.text(),
            transaction.changes(),
            OffsetEncoding::Utf8,
        );

        assert_eq!(doc.text(), "hello\nworld");

        assert_eq!(
            changes,
            &[lsp::TextDocumentContentChangeEvent {
                range: Some(lsp::Range::new(
                    lsp::Position::new(0, 5),
                    lsp::Position::new(1, 0)
                )),
                text: "\n".into(),
                range_length: None,
            }]
        );
    }

    #[test]
    fn changeset_to_changes() {
        use vortex_lsp::{lsp, Client, OffsetEncoding};
        let text = Rope::from("hello");
        let mut doc = Document::from(
            text,
            None,
            Arc::new(ArcSwap::new(Arc::new(crate::editor::Config::default()))),
            Arc::new(ArcSwap::from_pointee(syntax::Loader::default())),
        );
        let view = ViewId::default();
        doc.set_selection(view, Selection::single(5, 5));

        // insert

        let transaction = Transaction::insert(doc.text(), doc.selection(view), " world".into());
        let old_doc = doc.text().clone();
        doc.apply(&transaction, view);
        let changes = Client::changeset_to_changes(
            &old_doc,
            doc.text(),
            transaction.changes(),
            OffsetEncoding::Utf8,
        );

        assert_eq!(
            changes,
            &[lsp::TextDocumentContentChangeEvent {
                range: Some(lsp::Range::new(
                    lsp::Position::new(0, 5),
                    lsp::Position::new(0, 5)
                )),
                text: " world".into(),
                range_length: None,
            }]
        );

        // delete

        let transaction = transaction.invert(&old_doc);
        let old_doc = doc.text().clone();
        doc.apply(&transaction, view);
        let changes = Client::changeset_to_changes(
            &old_doc,
            doc.text(),
            transaction.changes(),
            OffsetEncoding::Utf8,
        );

        // line: 0-based.
        // col: 0-based, gaps between chars.
        // 0 1 2 3 4 5 6 7 8 9 0 1
        // |h|e|l|l|o| |w|o|r|l|d|
        //           -------------
        // (0, 5)-(0, 11)
        assert_eq!(
            changes,
            &[lsp::TextDocumentContentChangeEvent {
                range: Some(lsp::Range::new(
                    lsp::Position::new(0, 5),
                    lsp::Position::new(0, 11)
                )),
                text: "".into(),
                range_length: None,
            }]
        );

        // replace

        // also tests that changes are layered, positions depend on previous changes.

        doc.set_selection(view, Selection::single(0, 5));
        let transaction = Transaction::change(
            doc.text(),
            vec![(0, 2, Some("aei".into())), (3, 5, Some("ou".into()))].into_iter(),
        );
        // aeilou
        let old_doc = doc.text().clone();
        doc.apply(&transaction, view);
        let changes = Client::changeset_to_changes(
            &old_doc,
            doc.text(),
            transaction.changes(),
            OffsetEncoding::Utf8,
        );

        assert_eq!(
            changes,
            &[
                // 0 1 2 3 4 5
                // |h|e|l|l|o|
                // ----
                //
                // aeillo
                lsp::TextDocumentContentChangeEvent {
                    range: Some(lsp::Range::new(
                        lsp::Position::new(0, 0),
                        lsp::Position::new(0, 2)
                    )),
                    text: "aei".into(),
                    range_length: None,
                },
                // 0 1 2 3 4 5 6
                // |a|e|i|l|l|o|
                //         -----
                //
                // aeilou
                lsp::TextDocumentContentChangeEvent {
                    range: Some(lsp::Range::new(
                        lsp::Position::new(0, 4),
                        lsp::Position::new(0, 6)
                    )),
                    text: "ou".into(),
                    range_length: None,
                }
            ]
        );
    }

    #[test]
    fn test_line_ending() {
        assert_eq!(
            Document::default(
                Arc::new(ArcSwap::new(Arc::new(crate::editor::Config::default()))),
                Arc::new(ArcSwap::from_pointee(syntax::Loader::default()))
            )
            .text()
            .to_string(),
            vortex_core::NATIVE_LINE_ENDING.as_str()
        );
    }
}
