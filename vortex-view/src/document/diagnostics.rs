//! The diagnostics of a document: converting those of the language servers, merge conflicts, and
//! replacing or clearing them.

use vortex_core::chars::char_is_word;
use vortex_core::diagnostic::DiagnosticProvider;
use vortex_lsp::util::lsp_pos_to_pos;

use vortex_core::{syntax::config::LanguageConfiguration, Diagnostic, Rope};

use vortex_lsp::{lsp, LanguageServerId};

use super::Document;

impl Document {
    pub fn lsp_diagnostic_to_diagnostic(
        text: &Rope,
        language_config: Option<&LanguageConfiguration>,
        diagnostic: &vortex_lsp::lsp::Diagnostic,
        provider: DiagnosticProvider,
        offset_encoding: vortex_lsp::OffsetEncoding,
    ) -> Option<Diagnostic> {
        use vortex_core::diagnostic::{Range, Severity::*};

        // TODO: convert inside server
        let start =
            if let Some(start) = lsp_pos_to_pos(text, diagnostic.range.start, offset_encoding) {
                start
            } else {
                log::warn!("lsp position out of bounds - {:?}", diagnostic);
                return None;
            };

        let end = if let Some(end) = lsp_pos_to_pos(text, diagnostic.range.end, offset_encoding) {
            end
        } else {
            log::warn!("lsp position out of bounds - {:?}", diagnostic);
            return None;
        };

        let severity = diagnostic.severity.and_then(|severity| match severity {
            lsp::DiagnosticSeverity::ERROR => Some(Error),
            lsp::DiagnosticSeverity::WARNING => Some(Warning),
            lsp::DiagnosticSeverity::INFORMATION => Some(Info),
            lsp::DiagnosticSeverity::HINT => Some(Hint),
            severity => {
                log::error!("unrecognized diagnostic severity: {:?}", severity);
                None
            }
        });

        if let Some(lang_conf) = language_config {
            if let Some(severity) = severity {
                if severity < lang_conf.diagnostic_severity {
                    return None;
                }
            }
        };
        use vortex_core::diagnostic::{DiagnosticTag, NumberOrString};

        let code = match diagnostic.code.clone() {
            Some(x) => match x {
                lsp::NumberOrString::Number(x) => Some(NumberOrString::Number(x)),
                lsp::NumberOrString::String(x) => Some(NumberOrString::String(x)),
            },
            None => None,
        };

        let tags = if let Some(tags) = &diagnostic.tags {
            let new_tags = tags
                .iter()
                .filter_map(|tag| match *tag {
                    lsp::DiagnosticTag::DEPRECATED => Some(DiagnosticTag::Deprecated),
                    lsp::DiagnosticTag::UNNECESSARY => Some(DiagnosticTag::Unnecessary),
                    _ => None,
                })
                .collect();

            new_tags
        } else {
            Vec::new()
        };

        let ends_at_word =
            start != end && end != 0 && text.get_char(end - 1).is_some_and(char_is_word);
        let starts_at_word = start != end && text.get_char(start).is_some_and(char_is_word);

        Some(Diagnostic {
            range: Range { start, end },
            ends_at_word,
            starts_at_word,
            zero_width: start == end,
            line: diagnostic.range.start.line as usize,
            message: diagnostic.message.clone(),
            severity,
            code,
            tags,
            source: diagnostic.source.clone(),
            data: diagnostic.data.clone(),
            provider,
        })
    }

    #[inline]
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Whether git reports the file as unmerged, see [`Document::set_conflicted`].
    pub fn is_conflicted(&self) -> bool {
        self.conflicted
    }

    /// Marks the file as unmerged or not, and replaces its conflict diagnostics with the
    /// conflict blocks of its text (none when it isn't unmerged).
    pub fn set_conflicted(&mut self, conflicted: bool) {
        self.conflicted = conflicted;
        self.update_conflict_diagnostics();
    }

    /// Finds the conflict blocks of the text again, when the file is unmerged (on every edit).
    pub fn update_conflict_diagnostics(&mut self) {
        let provider = DiagnosticProvider::Conflict;
        if !self.conflicted {
            if self.diagnostics.iter().any(|d| d.provider == provider) {
                self.replace_diagnostics([], &[], Some(&provider));
            }
            return;
        }
        let text = self.text.clone();
        let text = text.slice(..);
        let blocks =
            vortex_vcs::conflict::conflict_blocks(text.lines().map(std::borrow::Cow::from));
        let diagnostics = blocks.into_iter().map(|block| {
            let start = text.line_to_char(*block.lines.start());
            // to the end of the `>>>>>>>` line, without its line ending
            let end = vortex_core::line_ending::line_end_char_index(&text, *block.lines.end());
            Diagnostic {
                range: vortex_core::diagnostic::Range { start, end },
                ends_at_word: false,
                starts_at_word: false,
                zero_width: false,
                line: *block.lines.start(),
                message: block.message(),
                severity: Some(vortex_core::diagnostic::Severity::Conflict),
                code: None,
                provider: provider.clone(),
                tags: Vec::new(),
                source: Some("git".to_string()),
                data: None,
            }
        });
        let diagnostics: Vec<_> = diagnostics.collect();
        self.replace_diagnostics(diagnostics, &[], Some(&provider));
    }

    pub fn replace_diagnostics(
        &mut self,
        diagnostics: impl IntoIterator<Item = Diagnostic>,
        unchanged_sources: &[String],
        provider: Option<&DiagnosticProvider>,
    ) {
        if unchanged_sources.is_empty() {
            if let Some(provider) = provider {
                self.diagnostics
                    .retain(|diagnostic| &diagnostic.provider != provider);
            } else {
                // all the language servers' diagnostics: the editor's own (conflicts) stay
                self.diagnostics
                    .retain(|diagnostic| diagnostic.provider.language_server_id().is_none());
            }
        } else {
            self.diagnostics.retain(|d| {
                if provider.is_some_and(|provider| provider != &d.provider) {
                    return true;
                }

                if let Some(source) = &d.source {
                    unchanged_sources.contains(source)
                } else {
                    false
                }
            });
        }
        self.diagnostics.extend(diagnostics);
        self.diagnostics.sort_by_key(|diagnostic| {
            (
                diagnostic.range,
                diagnostic.severity,
                diagnostic.provider.clone(),
            )
        });
    }

    /// clears diagnostics for a given language server id if set, otherwise all diagnostics are cleared
    pub fn clear_diagnostics_for_language_server(&mut self, id: LanguageServerId) {
        self.diagnostics
            .retain(|d| d.provider.language_server_id() != Some(id));
    }
}
