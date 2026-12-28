//! A file read to be shown: its text, its tree, its comments and where its definitions begin and
//! end. All of it by the grammar and its queries: a comment is what the highlights query captures
//! as one, or what the tags query captures as `@doc` (a string that documents, in languages that
//! have those).

use std::ops::Range;
use std::path::Path;
use std::time::Duration;

use vortex_core::syntax::{Loader, QueryIterEvent};
use vortex_core::tree_sitter::Node;
use vortex_core::{Rope, Syntax};

/// How long a file may take to parse: nobody waits for it.
const PARSE: Duration = Duration::from_secs(2);

/// Comments one under the other, or a string that documents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    /// Its lines, from 0.
    pub lines: Range<usize>,
    /// What it says, without its markers.
    pub text: String,
    /// It speaks of what it is in, not of what comes after it (`//!`, a documentation string).
    pub inner: bool,
    /// One comment over several lines, not one per line.
    pub block: bool,
}

/// Where a definition is, in lines from 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extent {
    /// The comment over it, when there is one right over it.
    pub comment: Option<Range<usize>>,
    /// Its first line, with its attributes.
    pub from: usize,
    /// The line that names it.
    pub name: usize,
    /// The line after its last.
    pub to: usize,
}

impl Extent {
    /// Its lines, the comment over it with them.
    pub fn whole(&self) -> Range<usize> {
        let from = self.comment.as_ref().map_or(self.from, |lines| lines.start);
        from..self.to
    }
}

pub struct Source {
    pub text: Rope,
    pub syntax: Option<Syntax>,
    /// In their order.
    pub comments: Vec<Comment>,
}

impl Source {
    /// Reads `text`, the file at `path`.
    pub fn new(loader: &Loader, path: &Path, text: Rope) -> Self {
        let language = loader.language_for_filename(path).or_else(|| {
            // a script without an ending says on its first line what runs it
            loader.language_for_shebang(text.slice(..))
        });
        let syntax = language
            .and_then(|language| Syntax::new_within(PARSE, text.slice(..), language, loader).ok());
        let comments = syntax
            .as_ref()
            .map(|syntax| comments(loader, syntax, &text))
            .unwrap_or_default();
        Self {
            text,
            syntax,
            comments,
        }
    }

    pub fn lines(&self) -> usize {
        lines(&self.text)
    }

    /// Line `at` without its line break.
    pub fn line(&self, at: usize) -> String {
        line(&self.text, at)
    }

    /// The comment that ends right over line `at`, about what is there.
    pub fn over(&self, at: usize) -> Option<&Comment> {
        self.comments
            .iter()
            .find(|comment| comment.lines.end == at && !comment.inner)
    }

    /// The string or the inner comment that documents what is at `lines` from inside it: the first
    /// in it, before anything else but the lines that name it.
    pub fn inside(&self, extent: &Extent) -> Option<&Comment> {
        self.comments.iter().find(|comment| {
            comment.inner && comment.lines.start > extent.name && comment.lines.end <= extent.to
        })
    }

    /// Where the definition is that a server or the tags query says is on `lines` (from 0, the last
    /// one included): some say the line of its name alone, some begin at the comment over it.
    /// `callable` when it is a function: its body is part of it whatever `lines` says.
    pub fn extent(&self, loader: &Loader, lines: Range<usize>, callable: bool) -> Extent {
        let count = self.lines();
        let start = lines.start.min(count.saturating_sub(1));
        let mut end = lines.end.clamp(start + 1, count.max(start + 1));
        let mut from = start;
        // a server's may begin at the comment over it
        while let Some(comment) = self
            .comments
            .iter()
            .find(|comment| comment.lines.contains(&from) && comment.lines.end < count)
        {
            from = comment.lines.end;
            end = end.max(from + 1);
        }
        let Some(syntax) = &self.syntax else {
            let comment = self.over(from).map(|comment| comment.lines.clone());
            return Extent {
                comment,
                from,
                name: from,
                to: end,
            };
        };
        let mut name = from;
        while let Some(attribute) = self.attribute_at(syntax, name).filter(|&end| end < count) {
            name = attribute;
        }
        let mut to = end;
        if let Some(node) = self.widest_at(syntax, name) {
            let node = match callable && node_lines(&self.text, &node).len() <= 2 {
                true => self.body_around(loader, syntax, &node).unwrap_or(node),
                false => node,
            };
            let lines = node_lines(&self.text, &node);
            // what it returns can be on a line of its own over its name
            from = from.min(lines.start);
            to = to.max(lines.end);
        }
        while from > 0 {
            let Some(above) = self.attribute_ending(syntax, from) else {
                break;
            };
            from = above;
        }
        Extent {
            comment: self.over(from).map(|comment| comment.lines.clone()),
            from,
            name,
            to,
        }
    }

    /// The bytes of line `at`, from its first character that isn't blank.
    fn begin(&self, at: usize) -> Option<u32> {
        let text = line(&self.text, at);
        let indent = text.len() - text.trim_start().len();
        (indent < text.len()).then(|| (self.text.line_to_byte(at) + indent) as u32)
    }

    /// The widest node that begins where line `at` does, but the file itself.
    fn widest_at<'a>(&self, syntax: &'a Syntax, at: usize) -> Option<Node<'a>> {
        let begin = self.begin(at)?;
        let mut node = syntax.descendant_for_byte_range(begin, begin + 1)?;
        while let Some(parent) = node.parent() {
            if parent.start_byte() < begin || parent.parent().is_none() {
                break;
            }
            node = parent;
        }
        Some(node)
    }

    /// The line after the attribute (or annotation, or decorator) that line `at` begins with, when
    /// what it is about begins on a later one.
    fn attribute_at(&self, syntax: &Syntax, at: usize) -> Option<usize> {
        let begin = self.begin(at)?;
        let mut node = syntax.descendant_for_byte_range(begin, begin + 1)?;
        loop {
            if is_attribute(node.kind()) && node.start_byte() == begin {
                let end = node_lines(&self.text, &node).end;
                // (`@Override public void run()` names it on the same line)
                let rest = line(&self.text, end - 1);
                let after = node.end_byte() as usize - self.text.line_to_byte(end - 1);
                return rest
                    .get(after..)
                    .is_none_or(|rest| rest.trim().is_empty())
                    .then_some(end);
            }
            node = node
                .parent()
                .filter(|parent| parent.start_byte() == begin)?;
        }
    }

    /// The first line of the attribute that ends right over line `at`.
    fn attribute_ending(&self, syntax: &Syntax, at: usize) -> Option<usize> {
        let end = self.text.line_to_byte(at - 1) + line(&self.text, at - 1).trim_end().len();
        let last = (end as u32).checked_sub(1)?;
        let mut node = syntax.descendant_for_byte_range(last, last + 1)?;
        loop {
            if is_attribute(node.kind()) && node.end_byte() as usize == end {
                return Some(node_lines(&self.text, &node).start);
            }
            node = node
                .parent()
                .filter(|parent| parent.end_byte() as usize == end)?;
        }
    }

    /// The function that `node`, its name and what is beside it, is of, by the text objects.
    fn body_around<'a>(
        &self,
        loader: &'a Loader,
        syntax: &'a Syntax,
        node: &Node<'a>,
    ) -> Option<Node<'a>> {
        let query = loader.textobject_query(syntax.root_language())?;
        let root = syntax.tree().root_node();
        let start = node_lines(&self.text, node).start;
        let mut found = query.capture_nodes("function.around", &root, self.text.slice(..))?;
        let around = |range: &Range<usize>| {
            range.start <= node.start_byte() as usize && range.end >= node.end_byte() as usize
        };
        let mut smallest: Option<Range<usize>> = None;
        for one in found.by_ref() {
            let range = one.byte_range();
            let near = self.text.byte_to_line(range.start) + 3 >= start;
            if around(&range) && near && smallest.as_ref().is_none_or(|s| range.len() < s.len()) {
                smallest = Some(range);
            }
        }
        let range = smallest?;
        syntax.descendant_for_byte_range(range.start as u32, range.end as u32)
    }
}

/// By the names grammars give it.
fn is_attribute(kind: &str) -> bool {
    ["attribute", "decorator", "annotation"]
        .iter()
        .any(|word| kind.contains(word))
        && kind != "attribute"
}

/// The lines of a text: an empty one after the last line break isn't one.
pub fn lines(text: &Rope) -> usize {
    let count = text.len_lines();
    match count > 1 && text.line(count - 1).len_chars() == 0 {
        true => count - 1,
        false => count,
    }
}

fn line(text: &Rope, at: usize) -> String {
    if at >= text.len_lines() {
        return String::new();
    }
    let line = text.line(at).to_string();
    line.trim_end_matches(['\n', '\r']).to_string()
}

/// The lines a node is on.
fn node_lines(text: &Rope, node: &Node) -> Range<usize> {
    let start = text.byte_to_line(node.start_byte() as usize);
    let mut end = node.end_byte() as usize;
    // (some end after their line break)
    if end > node.start_byte() as usize && end > text.line_to_byte(text.byte_to_line(end)) {
        return start..text.byte_to_line(end) + 1;
    }
    end = end.saturating_sub(1).max(node.start_byte() as usize);
    start..text.byte_to_line(end) + 1
}

/// The comments of a text, those of lines one under the other as one.
fn comments(loader: &Loader, syntax: &Syntax, text: &Rope) -> Vec<Comment> {
    let language = syntax.root_language();
    let root = syntax.root_layer();
    // what documents, then what is a comment: the captures of two queries
    let mut found: Vec<(Range<u32>, bool)> = Vec::new();
    let mut capture = |documents: bool| {
        let query = |language| match documents {
            true => loader.tag_query(language).map(|tags| &tags.query),
            false => loader.highlight_query(language),
        };
        let Some(of) = query(language) else {
            return;
        };
        let wanted = |name: &str| match documents {
            true => name == "doc",
            false => name.starts_with("comment") && !name.starts_with("comment.unused"),
        };
        if !of.captures().any(|(_, name)| wanted(name)) {
            return;
        }
        let mut nodes = syntax.query_iter::<_, (), _>(text.slice(..), query, ..);
        while let Some(event) = nodes.next() {
            let QueryIterEvent::Match(one) = event else {
                continue;
            };
            if nodes.current_layer() != root || !wanted(of.capture_name(one.capture)) {
                continue;
            }
            let range = one.node.byte_range();
            if found.iter().any(|(known, _)| *known == range) {
                continue;
            }
            // (a language's `@doc` may be the comment that its other query has too)
            let string = documents && !one.node.is_extra() && !one.node.kind().contains("comment");
            if documents && !string {
                continue;
            }
            found.push((range, string));
        }
    };
    capture(true);
    capture(false);
    found.sort_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.end)));
    let config = loader.language(language).config();
    let markers = Markers::new(
        config.comment_tokens.iter().flatten().map(String::as_str),
        config
            .block_comment_tokens
            .iter()
            .flatten()
            .map(|token| (token.start.as_str(), token.end.as_str())),
    );
    let mut out: Vec<Comment> = Vec::new();
    let mut covered = 0;
    for (range, string) in found {
        if range.start < covered {
            continue;
        }
        covered = range.end;
        let (start, end) = (range.start as usize, range.end as usize);
        let first = text.byte_to_line(start);
        let before = text.byte_slice(text.line_to_byte(first)..start);
        // at the end of a line of code: about that line
        if before.chars().any(|c| !c.is_whitespace()) {
            continue;
        }
        let written = text.byte_slice(start..end).to_string();
        let written = written.trim_end();
        // what runs a script isn't what it says
        if start == 0 && written.starts_with("#!") {
            continue;
        }
        let last = text.byte_to_line(start + written.len().saturating_sub(1));
        let (said, inner) = match string {
            true => (unquoted(written), true),
            false => markers.stripped(written),
        };
        let block = last > first || string;
        if let Some(previous) = out.last_mut() {
            let follows = previous.lines.end == first && !previous.block && !block;
            if follows && previous.inner == inner {
                previous.lines.end = last + 1;
                previous.text.push('\n');
                previous.text.push_str(&said);
                continue;
            }
        }
        out.push(Comment {
            lines: first..last + 1,
            text: said,
            inner,
            block,
        });
    }
    out
}

/// What a string that documents says: without its quotes and the margin its lines have.
fn unquoted(written: &str) -> String {
    let start = written.find(['"', '\'']).unwrap_or(0);
    let text = written[start..].trim_matches(['"', '\'']);
    let text = text.strip_suffix("\"\"\"").unwrap_or(text);
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    lines.join("\n").trim().to_string()
}

/// How a language's comments begin and end.
struct Markers {
    line: Vec<String>,
    start: Vec<String>,
    end: Vec<String>,
}

impl Markers {
    fn new<'a>(
        lines: impl Iterator<Item = &'a str>,
        blocks: impl Iterator<Item = (&'a str, &'a str)>,
    ) -> Self {
        let longest_first = |mut list: Vec<String>| {
            list.sort_by_key(|marker| std::cmp::Reverse(marker.len()));
            list
        };
        let (start, end): (Vec<_>, Vec<_>) = blocks
            .map(|(start, end)| (start.to_string(), end.to_string()))
            .unzip();
        Self {
            line: longest_first(lines.map(str::to_string).collect()),
            start: longest_first(start),
            end: longest_first(end),
        }
    }

    /// What a comment says, and whether it says it of what it is in.
    fn stripped(&self, written: &str) -> (String, bool) {
        let opens = |markers: &[String]| {
            let marker = markers.iter().find(|m| written.starts_with(m.as_str()));
            marker.map(String::len)
        };
        let is_line = opens(&self.line).is_some();
        let marker = opens(&self.start).max(opens(&self.line)).unwrap_or(0);
        let inner = written[marker..].starts_with('!');
        let mut lines: Vec<String> = Vec::new();
        for (at, line) in written.lines().enumerate() {
            let mut line = line.trim();
            if at == 0 || is_line {
                let marker = self
                    .line
                    .iter()
                    .chain(&self.start)
                    .filter(|m| line.starts_with(m.as_str()))
                    .map(String::len)
                    .max();
                line = &line[marker.unwrap_or(0)..];
                // `///`, `//!`, `/**`, `##`, `---`, `/*====`
                line = line.trim_start_matches(['/', '!', '*', '#', '-', ';', '%', '=']);
            } else if line.starts_with("**") && line.trim_matches(['*', '/']).trim().is_empty() {
                line = "";
            } else if line == "*" || line.starts_with("* ") || line.starts_with("*\t") {
                line = &line[1..];
            }
            for end in &self.end {
                if let Some(rest) = line.strip_suffix(end.as_str()) {
                    line = rest.trim_end_matches(['*', '=', '-']);
                    break;
                }
            }
            // one space is the marker's; more are the text's (a list's, an example's)
            lines.push(
                line.strip_prefix(' ')
                    .unwrap_or(line)
                    .trim_end()
                    .to_string(),
            );
        }
        (lines.join("\n").trim_matches('\n').to_string(), inner)
    }
}

#[cfg(test)]
mod tests;
