//! What every kind of diagram shares: the front matter, comments, directives, and the first line
//! that says the kind.

use crate::{text, Error};

/// The lines of a diagram that say something, with their numbers in the source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Source {
    /// The word that says the kind, as written: `flowchart`, `sequenceDiagram`.
    pub kind: String,
    /// What follows it on its line, and where that is.
    pub rest: String,
    pub first: usize,
    /// The lines after it, trimmed at the end; blank lines and comments are left out.
    pub lines: Vec<(usize, String)>,
    /// The title of the front matter.
    pub title: Vec<String>,
    /// The front matter and the directives, for the few settings that change what is drawn.
    pub config: String,
}

impl Source {
    pub fn read(source: &str) -> Result<Self, Error> {
        let mut out = Self::default();
        let mut lines = source
            .lines()
            .enumerate()
            .map(|(at, line)| (at + 1, line))
            .peekable();
        while lines.next_if(|(_, line)| line.trim().is_empty()).is_some() {}
        if lines
            .next_if(|(_, line)| line.trim_end() == "---" || line.trim() == "---")
            .is_some()
        {
            for (_, line) in lines.by_ref() {
                if line.trim() == "---" {
                    break;
                }
                if let Some(title) = line.strip_prefix("title:") {
                    let title = title.trim();
                    let title = title
                        .strip_prefix('\'')
                        .and_then(|t| t.strip_suffix('\''))
                        .unwrap_or(title);
                    out.title = text::label(title);
                }
                out.config.push_str(line);
                out.config.push('\n');
            }
        }
        let mut directive = false;
        for (number, line) in lines {
            let mut line = line;
            // `%%{init: ...}%%` may take several lines
            if directive {
                out.config.push_str(line);
                out.config.push('\n');
                match line.split_once("}%%") {
                    Some((_, rest)) => {
                        directive = false;
                        line = rest;
                    }
                    None => continue,
                }
            }
            let mut trimmed = line.trim();
            if trimmed.starts_with("%%{") {
                match trimmed.split_once("}%%") {
                    Some((inside, rest)) => {
                        out.config.push_str(inside);
                        out.config.push('\n');
                        trimmed = rest.trim();
                        line = rest;
                    }
                    None => {
                        out.config.push_str(trimmed);
                        out.config.push('\n');
                        directive = true;
                        continue;
                    }
                }
            }
            if trimmed.is_empty() || trimmed.starts_with("%%") {
                continue;
            }
            if out.first == 0 {
                out.first = number;
                let end = trimmed
                    .find(|c: char| c.is_whitespace() || c == ';' || c == ':')
                    .unwrap_or(trimmed.len());
                out.kind = trimmed[..end].to_string();
                out.rest = trimmed[end..].trim().to_string();
                continue;
            }
            out.lines.push((number, line.trim_end().to_string()));
        }
        if out.first == 0 {
            return Err(Error::whole("an empty diagram"));
        }
        Ok(out)
    }

    /// The lines from the first on, for a kind whose first line may say more.
    pub fn statements(&self) -> impl Iterator<Item = (usize, &str)> {
        let rest = self.rest.trim_start_matches([';', ':']).trim();
        (!rest.is_empty())
            .then_some((self.first, rest))
            .into_iter()
            .chain(self.lines.iter().map(|(at, line)| (*at, line.trim())))
    }
}

/// `text` without the comment at its end, `%% ...` (not in quotes).
pub fn uncommented(text: &str) -> &str {
    let mut quoted = false;
    for (at, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '%' if !quoted && text[at..].starts_with("%%") => return text[..at].trim_end(),
            _ => {}
        }
    }
    text
}

/// `word` and what follows it in `line`, when the line starts with it as a word of its own.
pub fn after_word<'a>(line: &'a str, word: &str) -> Option<&'a str> {
    let start = line.get(..word.len())?;
    if !start.eq_ignore_ascii_case(word) {
        return None;
    }
    let rest = &line[word.len()..];
    (rest.is_empty() || rest.starts_with(|c: char| c.is_whitespace() || c == ':'))
        .then(|| rest.trim_start())
}

/// Whether a statement only styles, links or describes: understood, and not drawn.
pub fn is_ignored(line: &str) -> bool {
    [
        "classDef",
        "style",
        "linkStyle",
        "click",
        "accTitle",
        "accDescr",
        "cssClass",
        "callback",
        "href",
    ]
    .iter()
    .any(|word| after_word(line, word).is_some())
}

/// Leaves out the lines of `accDescr { ... }`, which may be several.
pub fn without_descriptions(lines: impl Iterator<Item = (usize, String)>) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut inside = false;
    for (number, line) in lines {
        if inside {
            inside = !line.contains('}');
            continue;
        }
        let trimmed = line.trim();
        if let Some(rest) = after_word(trimmed, "accDescr")
            .or_else(|| trimmed.strip_prefix("accDescr{").map(|_| "{"))
        {
            if rest.starts_with('{') || trimmed.starts_with("accDescr{") {
                inside = !trimmed.contains('}');
                continue;
            }
        }
        out.push((number, line));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_is_read() {
        let source = Source::read(
            "---\ntitle: A plan\nconfig:\n  look: x\n---\n%%{init: {\n 'theme': 'dark' }}%%\n%% note\nflowchart LR; a-->b\n\n  c %% d\n",
        )
        .unwrap();
        assert_eq!(
            (source.kind.as_str(), source.rest.as_str()),
            ("flowchart", "LR; a-->b")
        );
        assert_eq!(source.lines, [(11, "  c %% d".to_string())]);
        assert_eq!(source.title, ["A plan"]);
        assert_eq!(uncommented("a \"%%\" %% b"), "a \"%%\"");
    }

    #[test]
    fn an_empty_source_says_so() {
        assert_eq!(
            Source::read("\n%% x\n").unwrap_err().to_string(),
            "an empty diagram"
        );
    }
}
