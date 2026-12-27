//! A Markdown text without what only a browser shows: the tags of its HTML (the words between them
//! stay) and its badges, the links that hold nothing but pictures.

use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

/// What to take out of `text`, in order; and the HTML blocks.
fn marks(text: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut blocks = Vec::new();
    // the link that is open: whether it has a picture, and words of its own
    let mut link: Option<(bool, bool)> = None;
    let mut pictures = 0;
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    for (event, at) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            Event::Start(Tag::HtmlBlock) => blocks.push(at),
            Event::Html(_) | Event::InlineHtml(_) => out.push(at),
            Event::Start(Tag::Link { .. }) => link = Some((false, false)),
            Event::End(TagEnd::Link) => {
                if link.take() == Some((true, false)) {
                    out.retain(|inside| inside.start < at.start);
                    out.push(at);
                }
            }
            Event::Start(Tag::Image { .. }) => {
                pictures += 1;
                if let Some((picture, _)) = &mut link {
                    *picture = true;
                }
            }
            Event::End(TagEnd::Image) => pictures -= 1,
            Event::Text(_) | Event::Code(_) if pictures == 0 => {
                if let Some((_, words)) = &mut link {
                    *words = true;
                }
            }
            _ => {}
        }
    }
    (out, blocks)
}

/// `html` without its tags and comments.
fn untagged(html: &str, out: &mut String) {
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let tag = &rest[at..];
        let end = match tag.starts_with("<!--") {
            true => tag.find("-->").map(|end| end + 3),
            false => tag.find('>').map(|end| end + 1),
        };
        rest = end.map_or("", |end| &tag[end..]);
    }
    out.push_str(rest);
}

/// `text` without its tags and badges.
pub fn words_only(text: &str) -> String {
    let (marks, blocks) = marks(text);
    if marks.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let mut marks = marks.into_iter().peekable();
    while let Some(mark) = marks.next() {
        if mark.start < at {
            continue;
        }
        out.push_str(&text[at..mark.start]);
        at = mark.end;
        let Some(block) = blocks.iter().find(|block| block.contains(&mark.start)) else {
            // a tag in a line, or a badge
            continue;
        };
        // a block comes line by line, and a tag can go over some
        while let Some(more) = marks.next_if(|more| block.contains(&more.start)) {
            at = more.end;
        }
        let mut words = String::new();
        untagged(&text[mark.start..at], &mut words);
        // (words far to the right would be code)
        let lines = words.lines().map(str::trim).filter(|line| !line.is_empty());
        for line in lines {
            out.push_str(line);
            out.push_str("\n\n");
        }
    }
    out.push_str(&text[at..]);
    out
}

#[cfg(test)]
mod tests {
    use super::words_only;

    #[test]
    fn tags_and_badges_go_and_words_stay() {
        let text = "<p align=\"center\">\n    <img\n     src=\"a.png\">\n</p>\n\n\
            <h1>Umami</h1>\n<!-- a <b> -->\n\n\
            [![Build](b.svg)](ci) [![Chat](c.svg)](chat)\n\n\
            A <b>fast</b> one, see [the docs](docs) and ![a picture](p.png).\n\n\
            ```html\n<p>stays</p>\n```\n";
        let words = words_only(text);
        for gone in [
            "align", "img", "a.png", "Build", "Chat", "<b>", "<h1>", "<!--",
        ] {
            assert!(!words.contains(gone), "{gone}: {words}");
        }
        assert!(words.contains("Umami\n\n"), "{words}");
        assert!(words.contains("A fast one, see [the docs](docs) and ![a picture](p.png)."));
        assert!(words.contains("<p>stays</p>"), "{words}");
    }

    #[test]
    fn a_text_without_any_is_left_as_it_is() {
        let text = "# One\n\n- a < b\n    code\n";
        assert_eq!(words_only(text), text);
    }
}
