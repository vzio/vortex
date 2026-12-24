//! The preview of the selected item: what is previewed, its cache, and drawing it.

use crate::{
    compositor::Context,
    live::Pending,
    ui::{
        document::{render_document, LinePos, TextRenderer},
        text_decorations::DecorationManager,
        EditorView,
    },
};
use tui::{buffer::Buffer as Surface, widgets::Block};

use tui::widgets::Widget;

use std::{cell::Cell, collections::HashMap, io::Read as _, path::Path, sync::Arc};

use vortex_core::{char_idx_at_visual_offset, text_annotations::TextAnnotations};
use vortex_view::{
    document::{FileRead, FileReader},
    editor::FileExplorerConfig,
    graphics::{Margin, Rect},
    view::ViewPosition,
    Document, DocumentId, Editor,
};

use super::{Picker, MAX_FILE_SIZE_FOR_PREVIEW};

#[derive(PartialEq, Eq, Hash)]
pub enum PathOrId<'a> {
    Id(DocumentId),
    Path(&'a Path),
}

impl<'a> From<&'a Path> for PathOrId<'a> {
    fn from(path: &'a Path) -> Self {
        Self::Path(path)
    }
}

impl From<DocumentId> for PathOrId<'_> {
    fn from(v: DocumentId) -> Self {
        Self::Id(v)
    }
}

/// File path and range of lines (used to align and highlight lines)
pub type FileLocation<'a> = (PathOrId<'a>, Option<(usize, usize)>);

/// How much of a binary file its preview shows: more rows than a preview has.
const BINARY_PREVIEW_BYTES: u64 = 16 * 1024;

/// How many files a picker keeps read, each with its syntax tree. Past that the one shown longest
/// ago goes: going through a long list, or the last picker kept for `'`, holds no more.
const MAX_PREVIEWS: usize = 64;

/// The previews a picker read, and when each was last shown.
#[derive(Default)]
pub(super) struct PreviewCache {
    previews: HashMap<Arc<Path>, (CachedPreview, Cell<u64>)>,
    shown: Cell<u64>,
}

impl PreviewCache {
    /// The preview of `path` if it was read, to be shown now.
    fn show(&self, path: &Path) -> Option<(&Arc<Path>, &CachedPreview)> {
        let (path, (preview, shown)) = self.previews.get_key_value(path)?;
        self.shown.set(self.shown.get() + 1);
        shown.set(self.shown.get());
        Some((path, preview))
    }

    pub(super) fn get_mut(&mut self, path: &Path) -> Option<&mut CachedPreview> {
        self.previews.get_mut(path).map(|(preview, _)| preview)
    }

    fn insert(&mut self, path: Arc<Path>, preview: CachedPreview) {
        if self.previews.len() >= MAX_PREVIEWS {
            let oldest = self.previews.iter().min_by_key(|(_, (_, shown))| shown);
            if let Some(path) = oldest.map(|(path, _)| path.clone()) {
                self.previews.remove(&path);
            }
        }
        self.previews.insert(path, (preview, Cell::default()));
    }
}

pub enum CachedPreview {
    Document(Box<Document>),
    Directory(Vec<(String, bool)>),
    /// A binary file, previewed in the hex view, which reads only what it shows.
    Binary(Box<vortex_view::hex::HexBuffer>),
    LargeFile,
    NotFound,
}

// We don't store this enum in the cache so as to avoid lifetime constraints
// from borrowing a document already opened in the editor.
pub enum Preview<'picker, 'editor> {
    Cached(&'picker CachedPreview),
    EditorDocument(&'editor Document),
    /// The disk hasn't answered yet.
    Reading,
}

/// What the disk says of a path, read in the background.
enum Read {
    File(Box<FileRead>),
    Directory(Vec<(String, bool)>),
    /// The start of a binary file.
    Binary(Vec<u8>),
    LargeFile,
    NotFound,
}

impl Read {
    fn of(path: &Path, files: FileReader, directories: &FileExplorerConfig) -> Self {
        Self::try_of(path, files, directories).unwrap_or(Read::NotFound)
    }

    fn try_of(
        path: &Path,
        files: FileReader,
        directories: &FileExplorerConfig,
    ) -> std::io::Result<Self> {
        let metadata = std::fs::metadata(path)?;
        if metadata.is_dir() {
            let names = super::super::directory_content(path, directories)
                .iter()
                .filter_map(|(file_path, is_dir)| {
                    let name = file_path
                        .strip_prefix(path)
                        .map(|p| Some(p.as_os_str()))
                        .unwrap_or_else(|_| file_path.file_name())?
                        .to_string_lossy();
                    if *is_dir {
                        Some((format!("{}/", name), true))
                    } else {
                        Some((name.into_owned(), false))
                    }
                })
                .collect();
            return Ok(Read::Directory(names));
        }
        if !metadata.is_file() {
            return Ok(Read::NotFound);
        }
        // Up to 1kb tells the content type
        let mut start = Vec::with_capacity(1024);
        let mut file = std::fs::File::open(path)?;
        std::io::Read::by_ref(&mut file)
            .take(1024)
            .read_to_end(&mut start)?;
        if crate::is_binary(&start) {
            // its start in the hex view, whatever the size (read now, so that the cache keeps no
            // file open)
            let rest = BINARY_PREVIEW_BYTES - start.len() as u64;
            file.take(rest).read_to_end(&mut start)?;
            return Ok(Read::Binary(start));
        }
        if metadata.len() > MAX_FILE_SIZE_FOR_PREVIEW {
            return Ok(Read::LargeFile);
        }
        Ok(files
            .read(path, None)
            .map_or(Read::NotFound, |file| Read::File(Box::new(file))))
    }
}

/// The file being read for the preview: one at a time, so that going through a list on a slow disk
/// asks it for what is shown, not for everything passed over.
#[derive(Default)]
pub(super) struct PreviewReader(Pending<(Arc<Path>, Read)>);

impl Preview<'_, '_> {
    fn document(&self) -> Option<&Document> {
        match self {
            Preview::EditorDocument(doc) => Some(doc),
            Preview::Cached(CachedPreview::Document(doc)) => Some(doc),
            _ => None,
        }
    }

    /// The bytes of a binary file.
    fn hex(&self) -> Option<&vortex_view::hex::HexBuffer> {
        match self {
            Preview::Cached(CachedPreview::Binary(hex)) => Some(hex),
            _ => None,
        }
    }

    fn dir_content(&self) -> Option<&Vec<(String, bool)>> {
        match self {
            Preview::Cached(CachedPreview::Directory(dir_content)) => Some(dir_content),
            _ => None,
        }
    }

    /// Alternate text to show for the preview.
    fn placeholder(&self) -> &str {
        match *self {
            Self::EditorDocument(_) => "<Invalid file location>",
            Self::Cached(preview) => match preview {
                CachedPreview::Document(_) => "<Invalid file location>",
                CachedPreview::Directory(_) => "<Invalid directory location>",
                CachedPreview::Binary(_) => "<Binary file>",
                CachedPreview::LargeFile => "<File too large to preview>",
                CachedPreview::NotFound => "<File not found>",
            },
            Self::Reading => "<Reading>",
        }
    }
}
impl<T: 'static + Send + Sync, D: 'static + Send + Sync> Picker<T, D> {
    /// Takes the preview that was read, and has the selected item's read if it wasn't.
    fn read_preview(&mut self, editor: &Editor) {
        if let Some((path, read)) = self.preview_reader.0.take() {
            self.add_preview(editor, path, read);
        }
        if self.preview_reader.0.is_running() {
            return;
        }
        let path: Arc<Path> = {
            let Some(current) = self.selection() else {
                return;
            };
            let location = self.file_fn.as_ref().and_then(|file| file(editor, current));
            let Some((PathOrId::Path(path), _)) = location else {
                return;
            };
            if self.preview_cache.previews.contains_key(path)
                || editor.document_by_path(path).is_some()
            {
                return;
            }
            path.into()
        };
        let config = editor.config();
        let files = FileReader::new(&config);
        let directories = config.file_explorer.clone();
        let read = self.preview_reader.0.glance(move || {
            let read = Read::of(&path, files, &directories);
            (path, read)
        });
        if let Some((path, read)) = read {
            self.add_preview(editor, path, read);
        }
    }

    fn add_preview(&mut self, editor: &Editor, path: Arc<Path>, read: Read) {
        let preview = match read {
            Read::Directory(names) => CachedPreview::Directory(names),
            Read::Binary(start) => {
                let hex = vortex_view::hex::HexBuffer::from_bytes(start);
                CachedPreview::Binary(Box::new(hex))
            }
            Read::LargeFile => CachedPreview::LargeFile,
            Read::NotFound => CachedPreview::NotFound,
            Read::File(file) => {
                let mut doc = Document::from_read(
                    &path,
                    *file,
                    false,
                    editor.config.clone(),
                    editor.syn_loader.clone(),
                );
                let loader = editor.syn_loader.load();
                if let Some(language_config) = doc.detect_language_config(&loader) {
                    doc.language = Some(language_config);
                    // Asynchronously highlight the new document
                    vortex_event::send_blocking(&self.preview_highlight_handler, path.clone());
                }
                vortex_event::dispatch(crate::events::PreviewDidOpen { doc: &mut doc });
                CachedPreview::Document(Box::new(doc))
            }
        };
        self.preview_cache.insert(path, preview);
    }

    /// Get (cached) preview for the currently selected item. If a document corresponding
    /// to the path is already open in the editor, it is used instead.
    fn get_preview<'picker, 'editor>(
        &'picker mut self,
        editor: &'editor Editor,
    ) -> Option<(Preview<'picker, 'editor>, Option<(usize, usize)>)> {
        self.read_preview(editor);
        let current = self.selection()?;
        let (path_or_id, range) = (self.file_fn.as_ref()?)(editor, current)?;

        match path_or_id {
            PathOrId::Path(path) => {
                if let Some(doc) = editor.document_by_path(path) {
                    return Some((Preview::EditorDocument(doc), range));
                }

                if self.preview_cache.previews.contains_key(path) {
                    // NOTE: the `Arc<Path>` key, not the `&Path` in scope, as we can cheaply clone
                    // it for the preview highlight handler.
                    let (path, preview) = self.preview_cache.show(path).unwrap();
                    // (Only for a language: highlighting a plain text file does nothing, but
                    // asking for it redraws the picker, which asks again.)
                    if matches!(preview, CachedPreview::Document(doc) if doc.syntax().is_none() && doc.language_config().is_some())
                    {
                        vortex_event::send_blocking(&self.preview_highlight_handler, path.clone());
                    }
                    return Some((Preview::Cached(preview), range));
                }

                Some((Preview::Reading, range))
            }
            PathOrId::Id(id) => {
                let doc = editor.documents.get(&id).unwrap();
                Some((Preview::EditorDocument(doc), range))
            }
        }
    }

    pub(super) fn render_preview(&mut self, area: Rect, surface: &mut Surface, cx: &mut Context) {
        // -- Render the frame:
        // clear area
        let background = cx.editor.theme.get("ui.background");
        let text = cx.editor.theme.get("ui.text");
        let directory = cx.editor.theme.get("ui.text.directory");
        surface.clear_with(area, background);

        const BLOCK: Block<'_> = Block::bordered();

        // calculate the inner area inside the box
        let inner = BLOCK.inner(area);
        // 1 column gap on either side
        let margin = Margin::horizontal(1);
        let inner = inner.inner(margin);
        BLOCK.render(area, surface);

        if let Some(draw) = &self.draw_preview {
            if let Some(item) = self.selection() {
                draw(item, &self.editor_data, cx.editor, inner, surface);
            }
            return;
        }

        if let Some((preview, range)) = self.get_preview(cx.editor) {
            if let Some(hex) = preview.hex() {
                // its first rows, with no cursor
                let cursor = vortex_view::hex::HexCursor {
                    offset: u64::MAX,
                    ..Default::default()
                };
                super::super::hex_view::render_rows(
                    &cx.editor.theme,
                    cx.editor.config().hex.bytes_per_row,
                    hex,
                    &cursor,
                    inner,
                    surface,
                    false,
                );
                return;
            }
            let doc = match preview.document() {
                Some(doc)
                    if range.is_none_or(|(start, end)| {
                        start <= end && end <= doc.text().len_lines()
                    }) =>
                {
                    doc
                }
                _ => {
                    if let Some(dir_content) = preview.dir_content() {
                        for (i, (path, is_dir)) in
                            dir_content.iter().take(inner.height as usize).enumerate()
                        {
                            let style = if *is_dir { directory } else { text };
                            surface.set_stringn(
                                inner.x,
                                inner.y + i as u16,
                                path,
                                inner.width as usize,
                                style,
                            );
                        }
                        return;
                    }

                    let alt_text = preview.placeholder();
                    let x = inner.x + inner.width.saturating_sub(alt_text.len() as u16) / 2;
                    let y = inner.y + inner.height / 2;
                    surface.set_stringn(x, y, alt_text, inner.width as usize, text);
                    return;
                }
            };

            let mut offset = ViewPosition::default();
            if let Some((start_line, end_line)) = range {
                let height = end_line - start_line;
                let text = doc.text().slice(..);
                let start = text.line_to_char(start_line);
                let middle = text.line_to_char(start_line + height / 2);
                if height < inner.height as usize {
                    let text_fmt = doc.text_format(inner.width, None);
                    let annotations = TextAnnotations::default();
                    (offset.anchor, offset.vertical_offset) = char_idx_at_visual_offset(
                        text,
                        middle,
                        // align to middle
                        -(inner.height as isize / 2),
                        0,
                        &text_fmt,
                        &annotations,
                    );
                    if start < offset.anchor {
                        offset.anchor = start;
                        offset.vertical_offset = 0;
                    }
                } else {
                    offset.anchor = start;
                }
            }

            let loader = cx.editor.syn_loader.load();
            let config = cx.editor.config();

            let syntax_highlighter =
                EditorView::doc_syntax_highlighter(doc, offset.anchor, area.height, &loader);
            let mut overlay_highlights = Vec::new();
            if doc
                .language_config()
                .and_then(|config| config.rainbow_brackets)
                .unwrap_or(config.rainbow_brackets)
            {
                if let Some(overlay) = EditorView::doc_rainbow_highlights(
                    doc,
                    offset.anchor,
                    area.height,
                    &cx.editor.theme,
                    &loader,
                ) {
                    overlay_highlights.push(overlay);
                }
            }

            EditorView::doc_diagnostics_highlights_into(
                doc,
                &cx.editor.theme,
                &mut overlay_highlights,
            );

            let mut decorations = DecorationManager::default();

            if let Some((start, end)) = range {
                let style = cx
                    .editor
                    .theme
                    .try_get("ui.highlight")
                    .unwrap_or_else(|| cx.editor.theme.get("ui.selection"));
                let draw_highlight = move |renderer: &mut TextRenderer, pos: LinePos| {
                    if (start..=end).contains(&pos.doc_line) {
                        let area = Rect::new(
                            renderer.viewport.x,
                            pos.visual_line,
                            renderer.viewport.width,
                            1,
                        );
                        renderer.set_style(area, style)
                    }
                };
                decorations.add_decoration(draw_highlight);
            }

            render_document(
                surface,
                inner,
                doc,
                offset,
                // TODO: compute text annotations asynchronously here (like inlay hints)
                &TextAnnotations::default(),
                syntax_highlighter,
                overlay_highlights,
                &cx.editor.theme,
                decorations,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preview_shown_longest_ago_makes_room() {
        let path = |n: usize| Arc::<Path>::from(Path::new(&n.to_string()));
        let mut cache = PreviewCache::default();
        for n in 0..MAX_PREVIEWS {
            cache.insert(path(n), CachedPreview::NotFound);
            cache.show(&path(n)).unwrap();
        }
        // back on the first one
        cache.show(&path(0)).unwrap();
        cache.insert(path(MAX_PREVIEWS), CachedPreview::NotFound);
        assert_eq!(cache.previews.len(), MAX_PREVIEWS);
        assert!(cache.show(&path(1)).is_none());
        for kept in [0, 2, MAX_PREVIEWS - 1, MAX_PREVIEWS] {
            assert!(cache.show(&path(kept)).is_some(), "{kept}");
        }
    }
}
