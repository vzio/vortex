//! How the text of a document is laid out: tab and indent widths, soft wrap, the text format,
//! auto pairs and the snippet context.

use arc_swap::access::DynAccess;
use vortex_core::auto_pairs::AutoPairs;
use vortex_core::doc_formatter::TextFormat;
use vortex_core::snippets::SnippetRenderCtx;

use vortex_core::{
    selective_wrap::UnwrappedLines,
    syntax::{self},
};

use crate::{Editor, Theme, View};

use super::{Document, DEFAULT_TAB_WIDTH};

impl Document {
    /// The width that the tab character is rendered at
    pub fn tab_width(&self) -> usize {
        self.editor_config
            .tab_width
            .map(|n| n.get() as usize)
            .unwrap_or_else(|| {
                self.language_config()
                    .and_then(|config| config.indent.as_ref())
                    .map_or(DEFAULT_TAB_WIDTH, |config| config.tab_width)
            })
    }

    // The width (in spaces) of a level of indentation.
    pub fn indent_width(&self) -> usize {
        self.indent_style.indent_width(self.tab_width())
    }

    /// Whether the document should have a trailing line ending appended on save.
    pub fn insert_final_newline(&self) -> bool {
        self.editor_config
            .insert_final_newline
            .unwrap_or_else(|| self.config.load().insert_final_newline)
    }

    /// Whether the document should trim whitespace preceding line endings on save.
    pub fn trim_trailing_whitespace(&self) -> bool {
        self.editor_config
            .trim_trailing_whitespace
            .unwrap_or_else(|| self.config.load().trim_trailing_whitespace)
    }

    /// Get the document's auto pairs. If the document has a recognized
    /// language config with auto pairs configured, returns that;
    /// otherwise, falls back to the global auto pairs config. If the global
    /// config is false, then ignore language settings.
    pub fn auto_pairs<'a>(
        &'a self,
        editor: &'a Editor,
        loader: &'a syntax::Loader,
        view: &View,
    ) -> Option<&'a AutoPairs> {
        let global_config = (editor.auto_pairs).as_ref();

        // NOTE: If the user specifies the global auto pairs config as false, then
        //       we want to disable it globally regardless of language settings
        #[allow(clippy::question_mark)]
        {
            if global_config.is_none() {
                return None;
            }
        }

        self.syntax
            .as_ref()
            .and_then(|syntax| {
                let selection = self.selection(view.id).primary();
                let (start, end) = selection.into_byte_range(self.text().slice(..));
                let layer = syntax.layer_for_byte_range(start as u32, end as u32);

                let lang_config = loader.language(syntax.layer(layer).language).config();
                lang_config.auto_pairs.as_ref()
            })
            .or(global_config)
    }

    pub fn snippet_ctx(&self) -> SnippetRenderCtx {
        SnippetRenderCtx {
            // TODO snippet variable resolution
            resolve_var: Box::new(|_| None),
            tab_width: self.tab_width(),
            indent_style: self.indent_style,
            line_ending: self.line_ending.as_str(),
        }
    }

    pub fn text_width(&self) -> usize {
        self.editor_config
            .max_line_length
            .map(|n| n.get() as usize)
            .or_else(|| self.language_config().and_then(|config| config.text_width))
            .unwrap_or_else(|| self.config.load().text_width)
    }

    pub fn text_format(&self, mut viewport_width: u16, theme: Option<&Theme>) -> TextFormat {
        let config = self.config.load();
        let text_width = self.text_width();
        let mut soft_wrap_at_text_width = self
            .language_config()
            .and_then(|config| {
                config
                    .soft_wrap
                    .as_ref()
                    .and_then(|soft_wrap| soft_wrap.wrap_at_text_width)
            })
            .or(config.soft_wrap.wrap_at_text_width)
            .unwrap_or(false);
        if soft_wrap_at_text_width {
            // if the viewport is smaller than the specified
            // width then this setting has no effcet
            if text_width >= viewport_width as usize {
                soft_wrap_at_text_width = false;
            } else {
                viewport_width = text_width as u16;
            }
        }
        let config = self.config.load();
        let editor_soft_wrap = &config.soft_wrap;
        let language_soft_wrap = self
            .language
            .as_ref()
            .and_then(|config| config.soft_wrap.as_ref());
        let enable_soft_wrap = language_soft_wrap
            .and_then(|soft_wrap| soft_wrap.enable)
            .or(editor_soft_wrap.enable)
            .unwrap_or(false);
        let max_wrap = language_soft_wrap
            .and_then(|soft_wrap| soft_wrap.max_wrap)
            .or(config.soft_wrap.max_wrap)
            .unwrap_or(20);
        let max_indent_retain = language_soft_wrap
            .and_then(|soft_wrap| soft_wrap.max_indent_retain)
            .or(editor_soft_wrap.max_indent_retain)
            .unwrap_or(40);
        let wrap_indicator = language_soft_wrap
            .and_then(|soft_wrap| soft_wrap.wrap_indicator.clone())
            .or_else(|| config.soft_wrap.wrap_indicator.clone())
            .unwrap_or_else(|| "↪ ".into());
        let tab_width = self.tab_width() as u16;
        // a screen's lines are already as wide as its window was
        // lines that always wrap: with soft wrap off, only they wrap
        let always = self.wrapping.always();
        let soft_wrap = (enable_soft_wrap || !always.is_empty())
            && viewport_width > 10
            && self.read_only.lines_of().is_none();
        let except = language_soft_wrap
            .and_then(|soft_wrap| soft_wrap.except.as_deref())
            .or(editor_soft_wrap.except.as_deref())
            .unwrap_or_default();
        let unwrapped = if !soft_wrap {
            UnwrappedLines::default()
        } else if !enable_soft_wrap {
            UnwrappedLines::all_but(always, self.text.len_lines())
        } else if always.is_empty() {
            self.unwrapped_lines(except)
        } else {
            self.unwrapped_lines(except).without(always)
        };
        let unwrapped = if soft_wrap {
            unwrapped.with(&self.wrapping.long_lines(self.version, self.text.slice(..)))
        } else {
            unwrapped
        };
        TextFormat {
            soft_wrap,
            tab_width,
            max_wrap: max_wrap.min(viewport_width / 4),
            max_indent_retain: max_indent_retain.min(viewport_width * 2 / 5),
            // avoid spinning forever when the window manager
            // sets the size to something tiny
            viewport_width,
            wrap_indicator: wrap_indicator.into_boxed_str(),
            wrap_indicator_highlight: theme
                .and_then(|theme| theme.find_highlight("ui.virtual.wrap")),
            soft_wrap_at_text_width,
            unwrapped,
            line_breaks: self.line_break_widths(),
        }
    }

    /// Whether whitespace rendering may draw glyphs in this document: not in a screen's lines, such
    /// as a terminal's, which aren't text you edit.
    pub fn draws_whitespace(&self) -> bool {
        self.read_only.lines_of().is_none()
    }

    /// How many cells line breaks take in this document's layout: the widths of their glyphs when
    /// whitespace rendering draws line breaks, else 1.
    pub fn line_break_widths(&self) -> vortex_core::doc_formatter::LineBreakWidths {
        use crate::editor::{WhitespaceRenderValue, MAX_WHITESPACE_GLYPH_WIDTH};
        use vortex_core::unicode::width::UnicodeWidthStr;

        let config = self.config.load();
        let whitespace = &config.whitespace;
        if !self.draws_whitespace() || whitespace.render.newline() != WhitespaceRenderValue::All {
            return Default::default();
        }
        let width = |glyph: &str| glyph.width().clamp(1, MAX_WHITESPACE_GLYPH_WIDTH) as u8;
        vortex_core::doc_formatter::LineBreakWidths {
            lf: width(&whitespace.characters.newline),
            crlf: width(&whitespace.characters.crlf),
            cr: width(&whitespace.characters.cr),
        }
    }

    /// Whether a line is too long to highlight the text, and to wrap it.
    pub fn has_long_lines(&self) -> bool {
        let lines = self.wrapping.long_lines(self.version, self.text.slice(..));
        !lines.is_empty()
    }

    /// The lines of the nodes of kind `except` (selective soft wrap), from the syntax tree; none
    /// without one. Computed once per version of the text and tree.
    fn unwrapped_lines(&self, except: &[String]) -> UnwrappedLines {
        self.wrapping.unwrapped_lines(
            self.version,
            self.syntax.as_ref(),
            self.text.slice(..),
            except,
        )
    }

    /// Makes `lines` soft wrap whatever `soft-wrap` says (a Folio document's shell blocks, so that
    /// every character of a command that may run shows): whoever sets them finds them again when
    /// the text changes.
    pub fn set_always_wrapped(&mut self, lines: Vec<std::ops::Range<usize>>) {
        self.wrapping.set_always(lines);
    }
}
