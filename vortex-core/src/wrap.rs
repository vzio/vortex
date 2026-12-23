use smartstring::{LazyCompact, SmartString};
use textwrap::{Options, WordSplitter::NoHyphenation};

/// Given a slice of text, return the text re-wrapped to fit it
/// within the given width.
///
/// `comment_tokens` are those of the language, and `indent` is the white space before the text on
/// its line: a comment of one line has no other line to take the marker from.
pub fn reflow_hard_wrap(
    text: &str,
    text_width: usize,
    comment_tokens: &[&str],
    indent: &str,
) -> SmartString<LazyCompact> {
    if let Some(wrapped) = reflow_comment_line(text, text_width, comment_tokens, indent) {
        return wrapped.into();
    }
    let options = Options::new(text_width)
        .word_splitter(NoHyphenation)
        .word_separator(textwrap::WordSeparator::AsciiSpace);
    textwrap::refill(text, options).into()
}

/// [`reflow_hard_wrap`] of a text of one line that is a comment: every line gets its marker.
fn reflow_comment_line(
    text: &str,
    text_width: usize,
    comment_tokens: &[&str],
    indent: &str,
) -> Option<String> {
    let line = text.trim_end_matches(['\n', '\r']);
    let ending = &text[line.len()..];
    if line.contains('\n') {
        return None;
    }
    let code = line.trim_start();
    let token = comment_tokens
        .iter()
        .filter(|token| code.starts_with(**token))
        .max_by_key(|token| token.len())?;
    let body = code[token.len()..].trim_start();
    let marker = &line[..line.len() - body.len()];
    // the first line already stands behind `indent`, which isn't part of the text
    let prefix = format!("{indent}{marker}");
    let options = Options::new(text_width)
        .word_splitter(NoHyphenation)
        .word_separator(textwrap::WordSeparator::AsciiSpace)
        .initial_indent(&prefix)
        .subsequent_indent(&prefix);
    let filled = textwrap::fill(body, options);
    let line_ending = if ending == "\r\n" { "\r\n" } else { "\n" };
    let filled = filled[indent.len()..].replace('\n', line_ending);
    Some(filled + ending)
}
