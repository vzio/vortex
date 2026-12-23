//! Labels: what their markup says, how wide they are, and how they wrap.

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// The cells `text` takes.
pub fn width(text: &str) -> usize {
    if text.is_ascii() {
        text.len()
    } else {
        text.width()
    }
}

/// The cells of the widest of `lines`.
pub fn widest<S: AsRef<str>>(lines: &[S]) -> usize {
    lines.iter().map(|l| width(l.as_ref())).max().unwrap_or(0)
}

/// Tags that only style their text: their text stays.
const STYLING: &[&str] = &[
    "a", "b", "big", "center", "code", "del", "em", "font", "i", "img", "ins", "kbd", "label",
    "mark", "q", "s", "small", "span", "strike", "strong", "sub", "sup", "tt", "u",
];
/// Tags that also begin a line.
const BREAKING: &[&str] = &[
    "br", "div", "h1", "h2", "h3", "h4", "h5", "h6", "hr", "li", "ol", "p", "pre", "ul",
];

/// The lines of a label as written in the source: quotes taken off, `<br>` and `\n` as breaks,
/// tags, entities and Markdown read. No line has a control character, and blank lines at either
/// end are dropped; an empty label has no lines.
pub fn label(raw: &str) -> Vec<String> {
    let raw = raw.trim();
    let raw = unquote(raw);
    let markdown = raw.len() >= 2 && raw.starts_with('`') && raw.ends_with('`');
    let raw = if markdown {
        &raw[1..raw.len() - 1]
    } else {
        raw
    };
    let text = entities(&tags(raw));
    let mut lines: Vec<String> = text
        .replace("\\n", "\n")
        .split('\n')
        .map(|line| {
            let line = if markdown || line.contains("**") || line.contains("__") {
                emphasis(line, markdown)
            } else {
                line.to_string()
            };
            icons(&plain(&line))
        })
        .collect();
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    let blank = lines.iter().take_while(|line| line.is_empty()).count();
    lines.drain(..blank);
    lines
}

/// `label` on one line.
pub fn one_line(raw: &str) -> String {
    label(raw).join(" ")
}

/// `text` without the double quotes around it.
pub fn unquote(text: &str) -> &str {
    text.strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'))
        .unwrap_or(text)
}

/// `line` with blanks collapsed and without control characters.
fn plain(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut blank = false;
    for c in line.chars() {
        if c.is_whitespace() || c == '\u{a0}' {
            blank = true;
        } else if !c.is_control()
            && !matches!(c, '\u{200b}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
        {
            if blank && !out.is_empty() {
                out.push(' ');
            }
            blank = false;
            out.push(c);
        }
    }
    out
}

/// `line` without the icons (`fa:fa-car`) before its text: a terminal has none. One that has
/// nothing else keeps its icon's name.
fn icons(line: &str) -> String {
    if !line.contains(":fa-") {
        return line.to_string();
    }
    let icon = |word: &&str| {
        word.split_once(':').is_some_and(|(set, name)| {
            matches!(set, "fa" | "fas" | "far" | "fab" | "fal" | "fad" | "fak")
                && name.starts_with("fa-")
        })
    };
    let kept: Vec<&str> = line.split(' ').filter(|word| !icon(word)).collect();
    match kept.is_empty() {
        true => line.rsplit(":fa-").next().unwrap_or(line).to_string(),
        false => kept.join(" "),
    }
}

/// `text` without HTML tags: breaks where one breaks the line, `List<String>` as written.
fn tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find('>') else { break };
        let inside = &rest[1..end];
        let name = inside
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if BREAKING.contains(&name.as_str()) {
            // the end of a block breaks the line too, but a list's item only at its start
            if !(inside.starts_with('/') && name == "li") && !(out.is_empty() && name != "br") {
                out.push('\n');
            }
        } else if !STYLING.contains(&name.as_str()) {
            out.push('<');
            rest = &rest[1..];
            continue;
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// `text` with its entities read: `&lt;`, `&#35;`, and Mermaid's `#lt;`, `#35;`.
fn entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['&', '#']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let name_at = 1 + usize::from(rest.starts_with("&#"));
        let end = rest[name_at..]
            .find(|c: char| !c.is_ascii_alphanumeric())
            .map(|end| end + name_at);
        let read = end
            .filter(|&end| rest[end..].starts_with(';') && end - name_at <= 8)
            .and_then(|end| Some((entity(&rest[name_at..end])?, end + 1)));
        match read {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end..];
            }
            None => {
                out.push_str(&rest[..1]);
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    if let Ok(code) = name.parse::<u32>() {
        return char::from_u32(code);
    }
    if let Some(hex) = name.strip_prefix(['x', 'X']) {
        if let Ok(code) = u32::from_str_radix(hex, 16) {
            return char::from_u32(code);
        }
    }
    Some(match name {
        "lt" => '<',
        "gt" => '>',
        "amp" => '&',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "semi" => ';',
        "colon" => ':',
        "num" => '#',
        "lpar" => '(',
        "rpar" => ')',
        "lbrack" | "lsqb" => '[',
        "rbrack" | "rsqb" => ']',
        "lbrace" | "lcub" => '{',
        "rbrace" | "rcub" => '}',
        "vert" | "verbar" => '|',
        "hearts" => '♥',
        "infin" => '∞',
        "times" => '×',
        "middot" => '·',
        "bull" => '•',
        "hellip" => '…',
        "ndash" => '–',
        "mdash" => '—',
        "larr" => '←',
        "rarr" => '→',
        "uarr" => '↑',
        "darr" => '↓',
        "harr" => '↔',
        "le" => '≤',
        "ge" => '≥',
        "ne" => '≠',
        "deg" => '°',
        "copy" => '©',
        "reg" => '®',
        "euro" => '€',
        _ => return None,
    })
}

/// `line` without the markers of Markdown's emphasis: `**`, `__`, and in a Markdown label `*`,
/// `_` and `` ` ``. A marker with nothing to close it stays.
fn emphasis(line: &str, all: bool) -> String {
    let mut line = line.to_string();
    let markers: &[&str] = if all {
        &["**", "__", "*", "_", "`"]
    } else {
        &["**", "__"]
    };
    for marker in markers {
        let mut from = 0;
        while let Some(open) = line[from..].find(marker).map(|at| at + from) {
            let inner = open + marker.len();
            // `snake_case` and `2 * 3` are no emphasis
            let opens = !line[..open].ends_with(char::is_alphanumeric)
                && line[inner..].starts_with(|c: char| !c.is_whitespace());
            let close = line[inner..].find(marker).map(|at| at + inner);
            match close {
                Some(close) if opens && close > inner => {
                    line.replace_range(close..close + marker.len(), "");
                    line.replace_range(open..inner, "");
                    from = close - marker.len();
                }
                _ => from = inner,
            }
        }
    }
    line
}

/// The runs of `text` between which a line may break: words with the blank before them left out,
/// and in scripts of wide characters, each character.
fn pieces(text: &str) -> Vec<(bool, &str)> {
    let mut out: Vec<(bool, &str)> = Vec::new();
    for word in text.split(' ').filter(|word| !word.is_empty()) {
        if word.is_ascii() {
            out.push((true, word));
            continue;
        }
        let mut start = 0;
        let mut first = true;
        for (at, grapheme) in word.grapheme_indices(true) {
            if width(grapheme) > 1 {
                if at > start {
                    out.push((first, &word[start..at]));
                    first = false;
                }
                out.push((first, &word[at..at + grapheme.len()]));
                first = false;
                start = at + grapheme.len();
            }
        }
        if start < word.len() {
            out.push((first, &word[start..]));
        }
    }
    out
}

/// `text` in lines of at most `room` cells: broken at blanks, in a word that is longer after its
/// punctuation, else anywhere. (A character wider than `room` is on its own.)
pub fn wrap(text: &str, room: usize) -> Vec<String> {
    let room = room.max(1);
    if width(text) <= room {
        return vec![text.to_string()];
    }
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0;
    for (spaced, piece) in pieces(text) {
        let mut piece = piece;
        let mut wide = width(piece);
        let blank = usize::from(spaced && used > 0);
        if used + blank + wide <= room {
            if blank > 0 {
                line.push(' ');
            }
            line.push_str(piece);
            used += blank + wide;
            continue;
        }
        if used > 0 {
            lines.push(std::mem::take(&mut line));
        }
        while wide > room {
            let at = cut(piece, room);
            lines.push(piece[..at].to_string());
            piece = &piece[at..];
            wide = width(piece);
        }
        line.push_str(piece);
        used = wide;
    }
    if used > 0 || lines.is_empty() {
        lines.push(line);
    }
    lines
}

/// Where to cut a word longer than `room`: after the last punctuation of its second half, or
/// before the last part of a name like `HTTPServerError`, else at `room`.
fn cut(word: &str, room: usize) -> usize {
    let mut used = 0;
    let mut end = 0;
    let mut good = None;
    let mut last = ' ';
    let ends_soon = width(word) <= room + 2;
    for (at, grapheme) in word.grapheme_indices(true) {
        let wide = width(grapheme);
        if used + wide > room && at > 0 {
            break;
        }
        let c = grapheme.chars().next().unwrap_or(' ');
        end = at + grapheme.len();
        let next = word[end..].chars().next().unwrap_or(' ');
        let begins =
            c.is_uppercase() && (last.is_lowercase() || last.is_uppercase() && next.is_lowercase());
        if begins && used > 1 && (used * 3 >= room || ends_soon) {
            good = Some(at);
        }
        used += wide;
        if used * 2 > room && "/-_.,:;=&?|)]}".contains(c) {
            good = Some(end);
        }
        last = c;
    }
    good.unwrap_or(end)
}

/// Each of `lines` wrapped.
pub fn wrap_all<S: AsRef<str>>(lines: &[S], room: usize) -> Vec<String> {
    lines
        .iter()
        .flat_map(|line| wrap(line.as_ref(), room))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_read() {
        assert_eq!(label("\"a<br/>b<BR>c\""), ["a", "b", "c"]);
        assert_eq!(
            label("\"`**Bold** and *it* snake_case`\""),
            ["Bold and it snake_case"]
        );
        assert_eq!(label("List<String> <b>x</b>"), ["List<String> x"]);
        assert_eq!(
            label("a #35; b #quot;q#quot; &lt;T&gt; #9829;"),
            ["a # b \"q\" <T> ♥"]
        );
        assert_eq!(label("R&D #1"), ["R&D #1"]);
        assert_eq!(label("fa:fa-car Drive"), ["Drive"]);
        assert_eq!(label("fa:fa-car"), ["car"]);
        assert_eq!(label("one\\ntwo"), ["one", "two"]);
        assert!(label("\" \"").is_empty());
        assert_eq!(label("2 ** 3 and a__b"), ["2 ** 3 and a__b"]);
        assert_eq!(label("<p>one</p><p>two</p>"), ["one", "", "two"]);
    }

    #[test]
    fn text_wraps() {
        assert_eq!(wrap("the quick brown fox", 9), ["the quick", "brown fox"]);
        assert_eq!(
            wrap("docs/setup/install.md", 12),
            ["docs/setup/", "install.md"]
        );
        assert_eq!(
            wrap("OpenAIAssistantAgent", 13),
            ["OpenAI", "Assistant", "Agent"]
        );
        assert_eq!(wrap("数据库服务器", 5), ["数据", "库服", "务器"]);
        assert_eq!(wrap("abcdef", 2), ["ab", "cd", "ef"]);
        assert_eq!(wrap("数", 1), ["数"]);
        assert_eq!(wrap("", 5), [""]);
    }
}
