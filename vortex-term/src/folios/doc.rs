//! A Folio document's text (this fork): what Codex adds to Markdown, found line by line, outside
//! fenced code blocks.
//!
//! - **The pin**, an HTML comment: `<!-- codex: commit <full id> -->`, with ` + uncommitted` when
//!   it was saved with uncommitted changes.
//! - **Snippets**: a `file:lines` reference (`src/auth.rs:12-30`, `src/auth.rs:12`) or a symbol
//!   path (`src/auth.rs > Session > open`) alone on a line. A snippet whose file had uncommitted
//!   changes when the pin was set keeps its text in the fenced block right under it, tagged
//!   `captured` after its language (```` ```rust captured ````): plain Markdown shows the
//!   reference and the code, Vortex one snippet.
//! - **References**: the same inside a sentence.
//! - **Diagrams**: the fenced blocks whose info string is `codex` (see
//!   `vortex_codex_layout::block`).
//! - **The title**: the first heading.

use std::ops::Range;
use std::sync::LazyLock;

use vortex_core::regex::Regex;

/// What a reference names.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Reference {
    /// Lines of a file, 0-based and half open (`src/a.rs:12-30` is `11..30`).
    Lines { path: String, lines: Range<u32> },
    /// A symbol by its path in Codex (`src/auth.rs > Session > open`).
    Symbol { path: String },
}

impl Reference {
    /// Its file, relative to the repository's root.
    pub fn file(&self) -> &str {
        match self {
            Reference::Lines { path, .. } => path,
            Reference::Symbol { path } => path.split(" > ").next().unwrap_or(path),
        }
    }

    /// As it is written (`src/a.rs:12-30`, `src/a.rs:12`, `src/a.rs > f`).
    pub fn text(&self) -> String {
        match self {
            Reference::Lines { path, lines } if lines.len() <= 1 => {
                format!("{path}:{}", lines.start + 1)
            }
            Reference::Lines { path, lines } => {
                format!("{path}:{}-{}", lines.start + 1, lines.end)
            }
            Reference::Symbol { path } => path.clone(),
        }
    }

    /// The path in Codex it names: the file for lines, the symbol's path for a symbol.
    pub fn codex_path(&self) -> &str {
        match self {
            Reference::Lines { path, .. } => path,
            Reference::Symbol { path } => path,
        }
    }
}

/// Whether `path` reads as a file of the repository: relative, no spaces, and a `/` or an
/// extension (so that `note:12` in prose isn't one).
fn is_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains("://")
        && path
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '/' | '_' | '-'))
        && path.rsplit('/').next().is_some_and(|name| {
            let name = name.trim_start_matches('.');
            name.contains('.') || path.contains('/')
        })
        && !path.ends_with('/')
        && !path.ends_with('.')
}

static LINES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"([A-Za-z0-9_.][A-Za-z0-9_./-]*):([0-9]+)(?:-([0-9]+))?(?::[0-9]+)?").unwrap()
});
static SYMBOL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"([A-Za-z0-9_.][A-Za-z0-9_./-]*\.[A-Za-z0-9]+)((?: > [A-Za-z_$][A-Za-z0-9_$]*)+)")
        .unwrap()
});

/// `text`, all of it, as a reference.
pub fn reference(text: &str) -> Option<Reference> {
    let text = text.trim();
    references(text)
        .into_iter()
        .find(|(range, _)| *range == (0..text.len()))
        .map(|(_, reference)| reference)
}

/// The references inside `text`, with their byte ranges, in order.
pub fn references(text: &str) -> Vec<(Range<usize>, Reference)> {
    let boundary_before = |at: usize| {
        text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '.' | '/' | '_' | '-')))
    };
    let boundary_after = |at: usize| {
        text[at..]
            .chars()
            .next()
            .is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '_' | '-' | ':' | '/')))
    };
    let mut found: Vec<(Range<usize>, Reference)> = Vec::new();
    for captures in SYMBOL.captures_iter(text) {
        let whole = captures.get(0).unwrap();
        if !boundary_before(whole.start()) || !boundary_after(whole.end()) {
            continue;
        }
        let path = &captures[1];
        if is_path(path) {
            found.push((
                whole.range(),
                Reference::Symbol {
                    path: whole.as_str().to_string(),
                },
            ));
        }
    }
    for captures in LINES.captures_iter(text) {
        let whole = captures.get(0).unwrap();
        if !boundary_before(whole.start()) || !boundary_after(whole.end()) {
            continue;
        }
        if found
            .iter()
            .any(|(range, _)| range.start < whole.end() && whole.start() < range.end)
        {
            continue;
        }
        let path = &captures[1];
        // a sentence's full stop isn't the path's
        if !is_path(path) {
            continue;
        }
        let Ok(start) = captures[2].parse::<u32>() else {
            continue;
        };
        let end = match captures.get(3) {
            Some(end) => match end.as_str().parse::<u32>() {
                Ok(end) => end,
                Err(_) => continue,
            },
            None => start,
        };
        if start == 0 || end < start {
            continue;
        }
        found.push((
            whole.range(),
            Reference::Lines {
                path: path.to_string(),
                lines: start - 1..end,
            },
        ));
    }
    found.sort_by_key(|(range, _)| range.start);
    found
}

/// The pin: the commit the document describes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    /// The commit, in full.
    pub commit: String,
    /// It was saved with uncommitted changes.
    pub uncommitted: bool,
    /// Its line.
    pub line: usize,
}

impl Pin {
    /// The commit as it is shown: its first 7 characters.
    pub fn short(&self) -> &str {
        short(&self.commit)
    }
}

/// A commit id as it is shown.
pub fn short(commit: &str) -> &str {
    &commit[..commit.len().min(7)]
}

/// The pin's comment line.
pub fn pin_line(commit: &str, uncommitted: bool) -> String {
    if uncommitted {
        format!("<!-- codex: commit {commit} + uncommitted -->")
    } else {
        format!("<!-- codex: commit {commit} -->")
    }
}

static PIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*<!--\s*codex:\s*commit\s+([0-9a-fA-F]{7,64})(\s*\+\s*uncommitted)?\s*-->\s*$")
        .unwrap()
});

/// A snippet's text kept in the document: the fenced block under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Captured {
    /// The block's lines, its fences included.
    pub lines: Range<usize>,
    pub language: String,
    pub text: String,
}

/// A reference alone on its line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    pub line: usize,
    pub reference: Reference,
    pub captured: Option<Captured>,
}

/// A reference inside a line of prose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inline {
    pub line: usize,
    /// Its bytes in the line.
    pub range: Range<usize>,
    pub reference: Reference,
}

/// A ```` ```codex ```` block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagram {
    /// The opening fence's line.
    pub fence: usize,
    /// The lines between the fences.
    pub body: Range<usize>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    pub line: usize,
    pub level: usize,
    pub text: String,
}

/// What a Folio document holds, see the module's documentation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Doc {
    pub pin: Option<Pin>,
    pub headings: Vec<Heading>,
    pub diagrams: Vec<Diagram>,
    pub snippets: Vec<Snippet>,
    pub references: Vec<Inline>,
}

impl Doc {
    /// The first heading's text.
    pub fn title(&self) -> Option<&str> {
        self.headings.first().map(|heading| heading.text.as_str())
    }

    /// The diagram whose block holds `line` (its fences too).
    pub fn diagram_at(&self, line: usize) -> Option<usize> {
        self.diagrams
            .iter()
            .position(|diagram| diagram.fence <= line && line <= diagram.body.end)
    }

    /// The snippet at `line` (its captured block too).
    pub fn snippet_at(&self, line: usize) -> Option<&Snippet> {
        self.snippets.iter().find(|snippet| {
            snippet.line == line
                || snippet
                    .captured
                    .as_ref()
                    .is_some_and(|captured| captured.lines.contains(&line))
        })
    }

    /// Every reference: the snippets' and the inline ones, in order.
    pub fn all_references(&self) -> impl Iterator<Item = (usize, &Reference)> {
        let mut all: Vec<(usize, &Reference)> = self
            .snippets
            .iter()
            .map(|snippet| (snippet.line, &snippet.reference))
            .chain(
                self.references
                    .iter()
                    .map(|inline| (inline.line, &inline.reference)),
            )
            .collect();
        all.sort_by_key(|(line, _)| *line);
        all.into_iter()
    }
}

/// A fence's character, length and info string, if `line` opens or closes one.
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let c = rest.chars().next().filter(|&c| c == '`' || c == '~')?;
    let length = rest.chars().take_while(|&ch| ch == c).count();
    if length < 3 {
        return None;
    }
    let info = rest[length..].trim();
    if c == '`' && info.contains('`') {
        return None;
    }
    Some((c, length, info))
}

/// Reads a Folio document's text.
pub fn parse(text: &str) -> Doc {
    let lines: Vec<&str> = text.lines().collect();
    let mut doc = Doc::default();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        if let Some((c, length, info)) = fence(line) {
            // the block runs to its closing fence, or to the end
            let body_start = at + 1;
            let mut end = body_start;
            while end < lines.len() {
                if fence(lines[end]).is_some_and(|(close, len, info)| {
                    close == c && len >= length && info.is_empty()
                }) {
                    break;
                }
                end += 1;
            }
            let body = body_start..end;
            let body_text = || {
                let mut text = lines[body.clone()].join("\n");
                if !body.is_empty() {
                    text.push('\n');
                }
                text
            };
            let words: Vec<&str> = info.split_whitespace().collect();
            if words.first() == Some(&"codex") && words.len() == 1 {
                doc.diagrams.push(Diagram {
                    fence: at,
                    body: body.clone(),
                    text: body_text(),
                });
            } else if words.last() == Some(&"captured") && words.len() <= 2 {
                // under the snippet right above it (a blank line between is allowed)
                let above = (0..at).rev().find(|&line| !lines[line].trim().is_empty());
                let close = end.min(lines.len().saturating_sub(1));
                if let Some(snippet) = doc
                    .snippets
                    .last_mut()
                    .filter(|snippet| Some(snippet.line) == above && at - snippet.line <= 2)
                {
                    snippet.captured = Some(Captured {
                        lines: at..close + 1,
                        language: if words.len() == 2 {
                            words[0].to_string()
                        } else {
                            String::new()
                        },
                        text: body_text(),
                    });
                }
            }
            at = end + 1;
            continue;
        }
        if doc.pin.is_none() {
            if let Some(captures) = PIN.captures(line) {
                doc.pin = Some(Pin {
                    commit: captures[1].to_ascii_lowercase(),
                    uncommitted: captures.get(2).is_some(),
                    line: at,
                });
                at += 1;
                continue;
            }
        }
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        if indent <= 3 && trimmed.starts_with('#') {
            let level = trimmed.chars().take_while(|&c| c == '#').count();
            let rest = &trimmed[level..];
            if level <= 6 && (rest.is_empty() || rest.starts_with(' ')) {
                let text = rest.trim().trim_end_matches('#').trim().to_string();
                doc.headings.push(Heading {
                    line: at,
                    level,
                    text,
                });
            }
        }
        if indent < 4 {
            match reference(line) {
                Some(reference) => doc.snippets.push(Snippet {
                    line: at,
                    reference,
                    captured: None,
                }),
                None => {
                    for (range, reference) in references(line) {
                        // inline code counts, a link's address doesn't
                        let before = &line[..range.start];
                        if before.ends_with("](") {
                            continue;
                        }
                        doc.references.push(Inline {
                            line: at,
                            range,
                            reference,
                        });
                    }
                }
            }
        }
        at += 1;
    }
    doc
}

/// The text with its pin set to `commit` (the line replaced, or added at the top).
pub fn set_pin(text: &str, commit: &str, uncommitted: bool) -> String {
    let doc = parse(text);
    let line = pin_line(commit, uncommitted);
    let mut lines: Vec<&str> = text.lines().collect();
    match &doc.pin {
        Some(pin) => lines[pin.line] = &line,
        None => lines.insert(0, &line),
    }
    let mut out = lines.join("\n");
    if text.ends_with('\n') || doc.pin.is_none() && text.is_empty() {
        out.push('\n');
    }
    out
}

/// The text with diagram `index`'s body replaced by `body` (which ends with a line break).
pub fn set_diagram(text: &str, index: usize, body: &str) -> Option<String> {
    let doc = parse(text);
    let diagram = doc.diagrams.get(index)?;
    let lines: Vec<&str> = text.lines().collect();
    let mut out = String::new();
    for line in &lines[..diagram.body.start] {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str(body);
    let unclosed = diagram.body.end >= lines.len();
    if unclosed {
        out.push_str("```\n");
    }
    for line in &lines[diagram.body.end.min(lines.len())..] {
        out.push_str(line);
        out.push('\n');
    }
    if !text.ends_with('\n') && !unclosed {
        out.pop();
    }
    Some(out)
}

/// The text with each snippet's captured block set: `Some((language, text))` to keep that text
/// under it, `None` to have none. By the snippets' lines; others are left as they are.
pub fn set_captures(text: &str, captures: &[(usize, Option<(String, String)>)]) -> String {
    let doc = parse(text);
    let lines: Vec<&str> = text.lines().collect();
    let mut out = String::new();
    let mut at = 0;
    while at < lines.len() {
        out.push_str(lines[at]);
        out.push('\n');
        let Some(snippet) = doc.snippets.iter().find(|snippet| snippet.line == at) else {
            at += 1;
            continue;
        };
        let Some((_, capture)) = captures.iter().find(|(line, _)| *line == at) else {
            at += 1;
            continue;
        };
        let mut next = at + 1;
        if let Some(captured) = &snippet.captured {
            // the blank line before the old block goes with it
            next = captured.lines.end;
        }
        if let Some((language, code)) = capture {
            let info = if language.is_empty() {
                "captured".to_string()
            } else {
                format!("{language} captured")
            };
            let fence = if code.contains("```") { "~~~~" } else { "```" };
            out.push_str(&format!("{fence}{info}\n"));
            out.push_str(code);
            if !code.is_empty() && !code.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(fence);
            out.push('\n');
        }
        at = next;
    }
    if !text.ends_with('\n') {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(path: &str, lines: Range<u32>) -> Reference {
        Reference::Lines {
            path: path.into(),
            lines,
        }
    }

    #[test]
    fn references_are_paths_with_lines_or_symbol_paths() {
        assert_eq!(
            reference("src/auth.rs:12-30"),
            Some(lines("src/auth.rs", 11..30))
        );
        assert_eq!(
            reference("  src/auth.rs:12 "),
            Some(lines("src/auth.rs", 11..12))
        );
        assert_eq!(reference("README.md:3"), Some(lines("README.md", 2..3)));
        assert_eq!(
            reference("src/auth.rs > Session > open"),
            Some(Reference::Symbol {
                path: "src/auth.rs > Session > open".into()
            })
        );
        for not in [
            "note:12",
            "http://x.com:80",
            "src/a.rs:0",
            "src/a.rs:5-2",
            "src/a.rs",
            "a > b",
            "/abs/a.rs:3",
            "see src/a.rs:3",
        ] {
            assert_eq!(reference(not), None, "{not}");
        }
        assert_eq!(lines("a.rs", 11..30).text(), "a.rs:12-30");
        assert_eq!(lines("a.rs", 11..12).text(), "a.rs:12");
    }

    #[test]
    fn inline_references_keep_their_place_in_the_sentence() {
        let text = "Login (src/auth.rs:12-30) calls `src/db.rs > query`. See README.md:3.";
        let found = references(text);
        let texts: Vec<&str> = found
            .iter()
            .map(|(range, _)| &text[range.clone()])
            .collect();
        assert_eq!(
            texts,
            ["src/auth.rs:12-30", "src/db.rs > query", "README.md:3"]
        );
    }

    const DOC: &str = "<!-- codex: commit 0123456789abcdef0123456789abcdef01234567 -->
# Auth flow

How a login goes through `src/auth.rs:3`.

src/auth.rs:12-30

```codex
codex 1
file 0,0 src/auth.rs
```

src/db.rs:4
```rust captured
fn query() {}
```

```rust
src/not.rs:1
```
## After
src/auth.rs > Session > open
";

    #[test]
    fn a_document_has_its_pin_snippets_references_and_diagrams() {
        let doc = parse(DOC);
        let pin = doc.pin.clone().unwrap();
        assert_eq!(pin.short(), "0123456");
        assert!(!pin.uncommitted);
        assert_eq!(doc.title(), Some("Auth flow"));
        assert_eq!(doc.headings.len(), 2);
        assert_eq!(doc.references.len(), 1);
        assert_eq!(doc.references[0].reference, lines("src/auth.rs", 2..3));
        let snippets: Vec<(usize, String)> = doc
            .snippets
            .iter()
            .map(|snippet| (snippet.line, snippet.reference.text()))
            .collect();
        assert_eq!(
            snippets,
            [
                (5, "src/auth.rs:12-30".to_string()),
                (12, "src/db.rs:4".to_string()),
                (21, "src/auth.rs > Session > open".to_string())
            ]
        );
        let captured = doc.snippets[1].captured.clone().unwrap();
        assert_eq!(captured.lines, 13..16);
        assert_eq!(captured.language, "rust");
        assert_eq!(captured.text, "fn query() {}\n");
        assert_eq!(doc.diagrams.len(), 1);
        assert_eq!(doc.diagrams[0].text, "codex 1\nfile 0,0 src/auth.rs\n");
        assert_eq!(doc.diagram_at(9), Some(0));
        assert_eq!(doc.diagram_at(11), None);
    }

    #[test]
    fn the_pin_is_set_in_place_or_added_at_the_top() {
        let text = set_pin(DOC, "ffffffffffffffffffffffffffffffffffffffff", true);
        assert!(text.starts_with(
            "<!-- codex: commit ffffffffffffffffffffffffffffffffffffffff + uncommitted -->\n# Auth"
        ));
        assert_eq!(text.lines().count(), DOC.lines().count());
        let text = set_pin("# A\n", "abcdefabcdefabcdefabcdefabcdefabcdefabcd", false);
        assert_eq!(
            text,
            "<!-- codex: commit abcdefabcdefabcdefabcdefabcdefabcdefabcd -->\n# A\n"
        );
        assert!(parse(&text).pin.is_some());
    }

    #[test]
    fn a_diagram_body_is_replaced_whole() {
        let text = set_diagram(DOC, 0, "codex 1\nfile 0,0 src/a.rs\nfile 1,0 src/b.rs\n").unwrap();
        let doc = parse(&text);
        assert_eq!(
            doc.diagrams[0].text,
            "codex 1\nfile 0,0 src/a.rs\nfile 1,0 src/b.rs\n"
        );
        assert_eq!(text.lines().count(), DOC.lines().count() + 1);
        assert_eq!(set_diagram(DOC, 1, ""), None);
    }

    #[test]
    fn captured_text_goes_under_its_snippet_and_comes_off_again() {
        let text = set_captures(
            DOC,
            &[
                (5, Some(("rust".into(), "fn login() {}\n".into()))),
                (12, None),
            ],
        );
        let doc = parse(&text);
        assert_eq!(
            doc.snippets[0].captured.as_ref().unwrap().text,
            "fn login() {}\n"
        );
        assert_eq!(doc.snippets[1].captured, None);
        assert_eq!(doc.diagrams.len(), 1);
        // and back
        let back = set_captures(
            &text,
            &[
                (5, None),
                (15, Some(("rust".into(), "fn query() {}\n".into()))),
            ],
        );
        assert_eq!(back, DOC);
    }
}
