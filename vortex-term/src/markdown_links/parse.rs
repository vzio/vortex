//! The links and headings of a Markdown text, with pulldown-cmark: a link in a code block or in
//! inline code is code, never a link.

use std::ops::Range;

use pulldown_cmark::{Event, LinkType, Parser, Tag, TagEnd};

use crate::markdown_view::{page::percent_decode, parse::slug};

/// What a link is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// `[text](docs/setup.md#install)`, `[text](#install)`, an image's `![alt](shot.png)`.
    Normal,
    /// `[[setup]]`, `[[setup|alias]]`, `[[setup#install]]`: a file by its name.
    Wiki,
    /// An address with a scheme (`https:`, `mailto:`...): never opened or checked.
    Web,
}

/// A link of the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub kind: Kind,
    /// The file it goes to, as written (percent-decoded for a normal link): a path for a normal
    /// link, a name for a wiki link, the address for a web link; empty for a heading of the same
    /// file (`#install`, `[[#install]]`).
    pub target: String,
    /// The `#anchor`, without the `#`, as written.
    pub anchor: Option<String>,
    /// Where the link is in the text, in bytes: all of it (`[text](dest)`, `[[name|alias]]`).
    pub span: Range<usize>,
}

impl Link {
    fn new(link_type: LinkType, dest: &str, span: Range<usize>) -> Option<Self> {
        let dest = dest.trim();
        match link_type {
            LinkType::WikiLink { .. } => {
                let (target, anchor) = split_anchor(dest);
                Some(Self {
                    kind: Kind::Wiki,
                    target: target.trim().to_string(),
                    anchor: anchor.map(|anchor| anchor.trim().to_string()),
                    span,
                })
            }
            _ if dest.is_empty() => None,
            LinkType::Email => Some(Self::web(format!("mailto:{dest}"), span)),
            _ if crate::markdown_view::is_web(dest) => Some(Self::web(dest.to_string(), span)),
            _ => {
                let dest = dest.strip_prefix("file://").unwrap_or(dest);
                let (path, anchor) = split_anchor(dest);
                // a query means nothing to a file
                let path = path.split_once('?').map_or(path, |(path, _)| path);
                Some(Self {
                    kind: Kind::Normal,
                    target: percent_decode(path),
                    anchor: anchor.map(str::to_string),
                    span,
                })
            }
        }
    }

    /// The link of a destination as written (`docs/setup.md#install`; for a wiki link
    /// `setup#install`), without a place in a text.
    pub fn of(wiki: bool, dest: &str) -> Option<Self> {
        let link_type = if wiki {
            LinkType::WikiLink { has_pothole: false }
        } else {
            LinkType::Inline
        };
        Self::new(link_type, dest, 0..0)
    }

    fn web(address: String, span: Range<usize>) -> Self {
        Self {
            kind: Kind::Web,
            target: address,
            anchor: None,
            span,
        }
    }

    /// The link as its target and anchor read, for messages: `docs/setup.md#install`.
    pub fn written(&self) -> String {
        match &self.anchor {
            Some(anchor) => format!("{}#{anchor}", self.target),
            None => self.target.clone(),
        }
    }
}

fn split_anchor(dest: &str) -> (&str, Option<&str>) {
    match dest.split_once('#') {
        Some((target, anchor)) => (target, Some(anchor)),
        None => (dest, None),
    }
}

/// The links of `text`, in order: links and images, normal, wiki and web.
pub fn links(text: &str) -> Vec<Link> {
    Parser::new_ext(text, crate::markdown_view::parse::options())
        .into_offset_iter()
        .filter_map(|(event, span)| match event {
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                ..
            })
            | Event::Start(Tag::Image {
                link_type,
                dest_url,
                ..
            }) => Link::new(link_type, &dest_url, span),
            _ => None,
        })
        .collect()
}

/// A heading of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// Its text, without the markers (`#`, emphasis, code).
    pub text: String,
    /// Its anchor as GitHub makes it: `{#id}` if it has one, else its slug, made unique in the
    /// file with `-1`, `-2`... after repeats.
    pub slug: String,
    /// Where it starts in the text, in bytes.
    pub start: usize,
}

/// The headings of `text`, in order.
pub fn headings(text: &str) -> Vec<Heading> {
    let mut headings = Vec::new();
    let mut seen = std::collections::HashMap::<String, usize>::new();
    let mut open: Option<(String, Option<String>, usize)> = None;
    for (event, span) in
        Parser::new_ext(text, crate::markdown_view::parse::options()).into_offset_iter()
    {
        match event {
            Event::Start(Tag::Heading { id, .. }) => {
                open = Some((String::new(), id.map(|id| id.to_string()), span.start));
            }
            Event::Text(part) | Event::Code(part) | Event::InlineMath(part) => {
                if let Some((text, _, _)) = &mut open {
                    text.push_str(&part);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some((text, _, _)) = &mut open {
                    text.push(' ');
                }
            }
            Event::End(TagEnd::Heading(_)) => {
                let Some((text, id, start)) = open.take() else {
                    continue;
                };
                let base = id.unwrap_or_else(|| slug(&text));
                let count = seen.entry(base.clone()).or_insert(0);
                let slug = if *count == 0 {
                    base
                } else {
                    format!("{base}-{count}")
                };
                *count += 1;
                headings.push(Heading {
                    text: text.trim().to_string(),
                    slug,
                    start,
                });
            }
            _ => {}
        }
    }
    headings
}

/// The heading of `headings` that `anchor` (as written in a link) names: by its anchor as
/// written, lowercased or made a slug; a wiki link may name it by its text too.
pub fn find_heading<'a>(headings: &'a [Heading], anchor: &str) -> Option<&'a Heading> {
    let decoded = percent_decode(anchor);
    let wanted = [decoded.clone(), decoded.to_lowercase(), slug(&decoded)];
    headings
        .iter()
        .find(|heading| wanted.contains(&heading.slug))
        .or_else(|| {
            let wanted = slug(&decoded);
            headings
                .iter()
                .find(|heading| slug(&heading.text) == wanted)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(text: &str) -> Vec<(Kind, String, Option<String>, String)> {
        links(text)
            .into_iter()
            .map(|link| {
                let source = text[link.span.clone()].to_string();
                (link.kind, link.target, link.anchor, source)
            })
            .collect()
    }

    #[test]
    fn normal_wiki_and_web_links() {
        let text = "See [setup](docs/setup.md#install), [here](#usage) and [[notes]].\n\
                    Also [[setup|the setup]], [[setup#Install steps]], [[#usage]].\n\
                    And <https://example.com>, [mail](mailto:a@b.c), ![shot](img/a%20b.png).\n";
        assert_eq!(
            summary(text),
            [
                (
                    Kind::Normal,
                    "docs/setup.md".into(),
                    Some("install".into()),
                    "[setup](docs/setup.md#install)".into()
                ),
                (
                    Kind::Normal,
                    "".into(),
                    Some("usage".into()),
                    "[here](#usage)".into()
                ),
                (Kind::Wiki, "notes".into(), None, "[[notes]]".into()),
                (
                    Kind::Wiki,
                    "setup".into(),
                    None,
                    "[[setup|the setup]]".into()
                ),
                (
                    Kind::Wiki,
                    "setup".into(),
                    Some("Install steps".into()),
                    "[[setup#Install steps]]".into()
                ),
                (
                    Kind::Wiki,
                    "".into(),
                    Some("usage".into()),
                    "[[#usage]]".into()
                ),
                (
                    Kind::Web,
                    "https://example.com".into(),
                    None,
                    "<https://example.com>".into()
                ),
                (
                    Kind::Web,
                    "mailto:a@b.c".into(),
                    None,
                    "[mail](mailto:a@b.c)".into()
                ),
                (
                    Kind::Normal,
                    "img/a b.png".into(),
                    None,
                    "![shot](img/a%20b.png)".into()
                ),
            ]
        );
    }

    #[test]
    fn links_in_code_are_code() {
        let text =
            "`[a](b.md)` and `[[c]]`\n\n```\n[d](e.md) [[f]]\n```\n\n    [g](h.md)\n\n[i](j.md)\n";
        let targets: Vec<_> = links(text).into_iter().map(|link| link.target).collect();
        assert_eq!(targets, ["j.md"]);
    }

    #[test]
    fn reference_links_have_their_definition() {
        let text = "[the guide][guide] and [guide]\n\n[guide]: docs/guide.md#start\n";
        let targets: Vec<_> = links(text).into_iter().map(|link| link.written()).collect();
        assert_eq!(targets, ["docs/guide.md#start", "docs/guide.md#start"]);
    }

    #[test]
    fn headings_have_githubs_anchors() {
        let text = "# Install `vx` *now*\n\n## Usage\n\n## Usage\n\nSetext\n======\n\n## Custom {#here}\n\n```\n# not a heading\n```\n";
        let found: Vec<_> = headings(text)
            .into_iter()
            .map(|heading| (heading.text, heading.slug))
            .collect();
        assert_eq!(
            found,
            [
                ("Install vx now".to_string(), "install-vx-now".to_string()),
                ("Usage".into(), "usage".into()),
                ("Usage".into(), "usage-1".into()),
                ("Setext".into(), "setext".into()),
                ("Custom".into(), "here".into()),
            ]
        );
    }

    #[test]
    fn a_heading_is_found_by_its_slug_or_its_text() {
        let found = headings("# Install steps\n\n## API (v2)\n");
        for anchor in [
            "install-steps",
            "Install-Steps",
            "Install%20steps",
            "Install steps",
        ] {
            assert_eq!(
                find_heading(&found, anchor).map(|heading| heading.slug.as_str()),
                Some("install-steps"),
                "{anchor}"
            );
        }
        assert_eq!(
            find_heading(&found, "api-v2").map(|heading| heading.slug.as_str()),
            Some("api-v2")
        );
        assert!(find_heading(&found, "missing").is_none());
    }
}
