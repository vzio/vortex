//! What a server says of a name, on a card's lines: a signature, the first line of its
//! documentation.

use vortex_codex_layout::SymbolKind;
use vortex_lsp::lsp;

use super::written::is_word;

/// What a completion offers: its name and what it is; `None` for what is no name of a package (a
/// keyword, a snippet).
pub fn named(item: &lsp::CompletionItem) -> Option<(String, SymbolKind)> {
    use lsp::CompletionItemKind as K;
    let label = item.label.trim();
    let name: String = label.chars().take_while(|&c| is_word(c)).collect();
    let rest = &label[name.len()..];
    let what = match item.kind {
        Some(K::KEYWORD | K::SNIPPET | K::TEXT | K::COLOR | K::REFERENCE | K::OPERATOR) => {
            return None
        }
        // `join!(...)`: a macro, which the protocol has no kind for
        Some(K::FUNCTION | K::METHOD) if rest.starts_with('!') => SymbolKind::Macro,
        Some(K::MODULE | K::FILE | K::FOLDER) => SymbolKind::Module,
        Some(K::CLASS) => SymbolKind::Class,
        Some(K::STRUCT) => SymbolKind::Struct,
        Some(K::ENUM) => SymbolKind::Enum,
        Some(K::INTERFACE) => SymbolKind::Interface,
        Some(K::TYPE_PARAMETER) => SymbolKind::TypeAlias,
        Some(K::FUNCTION | K::CONSTRUCTOR) => SymbolKind::Function,
        Some(K::METHOD) => SymbolKind::Method,
        Some(K::FIELD | K::PROPERTY) => SymbolKind::Field,
        Some(K::CONSTANT | K::ENUM_MEMBER) => SymbolKind::Constant,
        Some(K::VARIABLE | K::VALUE) => SymbolKind::Variable,
        _ => SymbolKind::Unknown,
    };
    (!name.is_empty()).then_some((name, what))
}

/// One line of `text`: its spaces and line breaks as one space each.
fn line(text: &str) -> Option<String> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!line.is_empty()).then_some(line)
}

/// The signature and the documentation's first line that a completion says.
pub fn of_item(item: &lsp::CompletionItem) -> (Option<String>, Option<String>) {
    let doc = item.documentation.as_ref().and_then(|doc| match doc {
        lsp::Documentation::String(text) => first_line(text),
        lsp::Documentation::MarkupContent(content) => first_line(&content.value),
    });
    let signature = item.detail.as_deref().and_then(|detail| {
        // what follows a blank line is prose
        line(detail.split("\n\n").next().unwrap_or(detail))
    });
    (signature, doc)
}

/// The first line of prose of `markdown`: no code, no rule, a heading without its marks.
pub fn first_line(markdown: &str) -> Option<String> {
    let mut code = false;
    for text in markdown.lines().map(str::trim) {
        if text.starts_with("```") {
            code = !code;
        } else if !code && text.chars().any(char::is_alphanumeric) {
            return line(text.trim_start_matches('#'));
        }
    }
    None
}

/// The signature and the documentation's first line that a hover says: its code, then the prose
/// of its last part (servers put the size of a type, or its module, in parts before it).
pub fn of_hover(hover: &lsp::Hover) -> (Option<String>, Option<String>) {
    let mark = |text: &lsp::MarkedString| match text {
        lsp::MarkedString::String(text) => text.clone(),
        lsp::MarkedString::LanguageString(code) => format!("```\n{}\n```", code.value),
    };
    let text = match &hover.contents {
        lsp::HoverContents::Scalar(text) => mark(text),
        lsp::HoverContents::Array(texts) => {
            texts.iter().map(mark).collect::<Vec<_>>().join("\n---\n")
        }
        lsp::HoverContents::Markup(content) => content.value.clone(),
    };
    let mut parts: Vec<String> = vec![String::new()];
    // the code before the first prose: the last block of it is the signature
    let (mut code, mut block, mut blocks, mut prose) = (false, String::new(), Vec::new(), false);
    for text in text.lines() {
        if text.trim_start().starts_with("```") {
            code = !code;
            if !code && !prose {
                blocks.push(std::mem::take(&mut block));
            }
        } else if code {
            if !prose {
                block.push_str(text);
                block.push('\n');
            }
        } else if text.trim() == "---" || text.trim() == "***" {
            parts.push(String::new());
        } else {
            prose |= !text.trim().is_empty();
            let part = parts.last_mut().expect("one part at least");
            part.push_str(text);
            part.push('\n');
        }
    }
    let doc = parts.iter().rev().find_map(|part| first_line(part));
    let signature = blocks.last().and_then(|block| {
        // what comes before a body, without the attributes above it
        let lines = block
            .lines()
            .skip_while(|line| line.trim_start().starts_with("#["));
        let head = lines.collect::<Vec<_>>().join("\n");
        line(head.split(" {").next().unwrap_or(&head))
    });
    (signature, doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hover(markdown: &str) -> (Option<String>, Option<String>) {
        of_hover(&lsp::Hover {
            contents: lsp::HoverContents::Markup(lsp::MarkupContent {
                kind: lsp::MarkupKind::Markdown,
                value: markdown.to_string(),
            }),
            range: None,
        })
    }

    #[test]
    fn a_hover_gives_the_signature_and_the_first_line_of_the_documentation() {
        let said = hover(
            "```rust\ntokio::task\n```\n\n```rust\npub fn spawn<F>(future: F) -> JoinHandle<F>\nwhere\n    F: Send,\n```\n\n---\n\nsize = 8\n\n---\n\nSpawns a new task.\n\nMore of it.\n\n```\nlet x = 1;\n```\n",
        );
        assert_eq!(
            said.0.as_deref(),
            Some("pub fn spawn<F>(future: F) -> JoinHandle<F> where F: Send,")
        );
        assert_eq!(said.1.as_deref(), Some("Spawns a new task."));
        let said =
            hover("```go\ntype Buffer struct {\n\tbuf []byte\n}\n```\n\nA Buffer is a buffer.");
        assert_eq!(said.0.as_deref(), Some("type Buffer struct"));
        assert_eq!(said.1.as_deref(), Some("A Buffer is a buffer."));
        assert_eq!(hover(""), (None, None));
    }

    #[test]
    fn a_completion_gives_a_name_and_what_it_is() {
        let item = |label: &str, kind| lsp::CompletionItem {
            label: label.to_string(),
            kind: Some(kind),
            ..Default::default()
        };
        use lsp::CompletionItemKind as K;
        let of = |label: &str, kind| named(&item(label, kind));
        assert_eq!(
            of("spawn(…)", K::FUNCTION),
            Some(("spawn".into(), SymbolKind::Function))
        );
        assert_eq!(
            of("join!(…)", K::FUNCTION),
            Some(("join".into(), SymbolKind::Macro))
        );
        assert_eq!(
            of("sync", K::MODULE),
            Some(("sync".into(), SymbolKind::Module))
        );
        assert_eq!(of("self", K::KEYWORD), None);
    }
}
