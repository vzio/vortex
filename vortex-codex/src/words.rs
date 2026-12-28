//! What a folder, a file or a definition says it is for, in its own words: a README's first
//! paragraphs or a manifest's description, the comment at the head of a file, the comment over a
//! definition.
//!
//! Few files say it, and wrong words are worse than none: a licence, a tool's directives, badges and
//! sponsors aren't what a file is for, a comment over the first definition is that definition's, and
//! words that a folder around has too are that folder's.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use vortex_core::syntax::Loader;
use vortex_core::Rope;
use vortex_lsp::OffsetEncoding;

use crate::source::{Extent, Source};

/// The most paragraphs worth keeping of anything.
const MOST: usize = 4;
/// The bytes at the head of a file where it says what it is.
pub const HEAD: usize = 16 * 1024;

/// The paragraphs of a comment (they are written as Markdown in most languages, and what isn't
/// reads the same).
pub fn of_comment(text: &str) -> Vec<String> {
    let mut kept = String::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        // the tags of the languages' documentation: some say that what follows is the file's, the
        // others are about parameters, authors, licences
        if let Some(tag) = trimmed.strip_prefix(['@', '\\']) {
            let word: String = tag.chars().take_while(|c| c.is_alphanumeric()).collect();
            let rest = tag[word.len()..].trim_start();
            let speaks = ["file", "fileoverview", "overview", "brief", "summary"];
            if !speaks.contains(&word.as_str()) && !word.is_empty() {
                break;
            }
            kept.push_str(rest);
            kept.push('\n');
            continue;
        }
        // (an indented line is code to Markdown, and a drawing or an example to a reader)
        let indent = line.len() - trimmed.len();
        kept.push_str(if indent < 4 { trimmed } else { line });
        kept.push('\n');
    }
    let paragraphs = paragraphs(&kept, true);
    if paragraphs.first().is_some_and(|first| is_legal(first)) {
        return Vec::new();
    }
    paragraphs.into_iter().filter(|p| !is_noise(p)).collect()
}

/// The paragraphs of a README that say what it is of, `name` (its folder's): the one that begins
/// with `name is`, wherever it is, then those before its sections begin (what is under
/// `Installation` says how to install it), or in one about what it is.
pub fn of_readme(text: &str, name: &str) -> Vec<String> {
    let says = |p: &String| {
        let low = p.to_lowercase();
        // what to do, not what it is
        let asks = [
            "to ",
            "if you",
            "you can",
            "run ",
            "install ",
            "use ",
            "alternatively",
        ];
        let points = ["can be found", "is available"];
        p.split_whitespace().count() > 5
            && !asks.iter().any(|begin| low.starts_with(begin))
            && !points.iter().any(|words| sentence(&low).contains(words))
            && !low.ends_with(':')
            && !is_noise(p)
            && !is_legal(p)
    };
    let mut found = paragraphs(introduction(text), false);
    found.retain(says);
    let is = format!("{} is ", name.to_lowercase());
    let mut all = paragraphs(text, false).into_iter();
    if let Some(one) = all.find(|p| says(p) && p.to_lowercase().starts_with(&is)) {
        found.retain(|p| *p != one);
        found.insert(0, one);
    }
    found.truncate(MOST);
    found
}

/// The part of a README that says what it is about.
fn introduction(text: &str) -> &str {
    let about = [
        "about",
        "overview",
        "introduction",
        "description",
        "what is",
        "what's",
        "summary",
        "purpose",
    ];
    let mut title: Option<String> = None;
    let mut headings = 0;
    let mut start = None;
    for (event, range) in Parser::new(text).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { .. }) => match start {
                Some(start) => return &text[start..range.start],
                None => title = Some(String::new()),
            },
            Event::Text(words) | Event::Code(words) => {
                if let Some(title) = &mut title {
                    title.push_str(&words);
                }
            }
            Event::End(TagEnd::Heading(_)) => {
                let title = title.take().unwrap_or_default().to_lowercase();
                headings += 1;
                let before = &text[..range.start];
                if headings > 1 && about.iter().any(|word| title.contains(word)) {
                    start = Some(range.end);
                } else if paragraphs(before, false).iter().any(|p| !is_noise(p)) {
                    return before;
                }
            }
            _ => {}
        }
    }
    match start {
        Some(start) => &text[start..],
        None if headings < 2 => text,
        None => "",
    }
}

/// The paragraphs of a Markdown text that are neither in a list nor in a quote, without links'
/// addresses, images and tags. `code`: what looks like a tag is the text's (`Vec<T>`).
fn paragraphs(text: &str, code: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut now: Option<String> = None;
    let (mut inside, mut image) = (0, 0);
    for event in Parser::new(text) {
        match event {
            Event::Start(Tag::List(_) | Tag::BlockQuote(_)) => {
                // what only opens a list says nothing by itself
                if out.last().is_some_and(|last: &String| last.ends_with(':')) {
                    out.pop();
                }
                inside += 1;
            }
            Event::End(TagEnd::List(_) | TagEnd::BlockQuote(_)) => inside -= 1,
            Event::Start(Tag::Paragraph) if inside == 0 => now = Some(String::new()),
            Event::End(TagEnd::Paragraph) => {
                let said = now.take().unwrap_or_default();
                let words: Vec<&str> = said.split_whitespace().collect();
                if !words.is_empty() {
                    out.push(words.join(" "));
                }
            }
            Event::Start(Tag::Image { .. }) => image += 1,
            Event::End(TagEnd::Image) => image -= 1,
            Event::Text(text) | Event::Code(text) if image == 0 => {
                if let Some(now) = &mut now {
                    now.push_str(&text);
                }
            }
            Event::InlineHtml(text) if code => {
                if let Some(now) = &mut now {
                    now.push_str(&text);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some(now) = &mut now {
                    now.push(' ');
                }
            }
            _ => {}
        }
    }
    out
}

/// Whether a text is about rights: with it, all of its comment is.
fn is_legal(text: &str) -> bool {
    let low = text.to_lowercase();
    let words = [
        "copyright",
        "(c) ",
        "©",
        "spdx-",
        "licensed under",
        "licensed to",
        "license as published",
        "permission is hereby",
        "all rights reserved",
        "redistribution and use",
        "mozilla public",
        "is free software",
        "is part of the",
        "mit license",
        "apache license",
        "bsd license",
        "author of this software",
        "licence of",
        "license of",
    ];
    words.iter().any(|word| low.contains(word)) || low.starts_with("license")
}

/// Whether a paragraph says something to a tool, or to who writes the file, and nothing of it.
fn is_noise(text: &str) -> bool {
    let low = text.to_lowercase();
    let first = low.split_whitespace().next().unwrap_or("");
    let words = text
        .split_whitespace()
        .filter(|word| word.chars().filter(|c| c.is_alphabetic()).count() > 1)
        .count();
    // `shells: bash`, `vim: set ft=`, `eslint-disable no-console`, `todo(x): `
    let directive = first.ends_with(':') && !first.contains(['/', '`'])
        || [
            "global",
            "globals",
            "shellcheck",
            "noinspection",
            "pylint",
            "flake8",
            "noqa",
            // (what the reader is asked to do)
            "please",
        ]
        .contains(&first)
        || [
            "eslint",
            "prettier",
            "istanbul",
            "biome",
            "stylelint",
            "todo",
            "fixme",
            "xxx",
        ]
        .iter()
        .any(|tool| first.starts_with(tool));
    let known = [
        "://",
        "sponsor",
        "lint-disable",
        "@ts-",
        "go:build",
        "+build",
        "-*-",
        "vim:",
        "code generated",
        "auto-generated",
        "autogenerated",
        "automatically generated",
        "generated by",
        "do not edit",
        "don't edit",
        "#region",
        "contributed by",
        "maintained by",
        "author:",
        "backers",
        "join our",
        "discord",
    ];
    // a line of dashes, or code that was commented out
    let drawn = text.chars().filter(|c| c.is_alphabetic()).count() * 2 < text.chars().count();
    let code = text.ends_with([';', '{', '}']);
    // (it only points elsewhere)
    let points = low.starts_with("see ") || low.starts_with("please see ");
    words < 2 || points || directive || drawn || code || known.iter().any(|word| low.contains(word))
}

/// The first sentence of `text`.
pub fn sentence(text: &str) -> &str {
    for (at, _) in text.match_indices(". ") {
        let before = &text[..at];
        let word = before.rsplit([' ', '(']).next().unwrap_or("");
        let short = [
            "e.g", "i.e", "etc", "vs", "cf", "resp", "approx", "inc", "no",
        ];
        if !short.contains(&word.to_lowercase().as_str()) && word.chars().count() > 1 {
            return &text[..at + 1];
        }
    }
    text
}

/// `text` without the name of the file that it begins with: `async.h - calls that wait` says only
/// `calls that wait`.
fn unnamed(text: &str) -> &str {
    let (name, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let file = name.trim_end_matches(':');
    let named = file.rsplit_once('.').is_some_and(|(stem, ending)| {
        !stem.is_empty()
            && (1..=4).contains(&ending.len())
            && ending.chars().all(|c| c.is_ascii_alphanumeric())
    });
    let rest = rest.trim_start();
    let said = rest.trim_start_matches(['-', '\u{2013}', '\u{2014}', ':']);
    match named && (rest.is_empty() || said.len() < rest.len() || file.len() < name.len()) {
        true => said.trim_start(),
        false => text,
    }
}

/// What the file of `source` says it is for: the first comment that is the file's and says it.
/// `source` may be its head alone ([`HEAD`]).
pub fn of_file(loader: &Loader, source: &Source) -> Vec<String> {
    let Some(syntax) = &source.syntax else {
        return Vec::new();
    };
    let sites = crate::syntax::sites_in(loader, syntax, &source.text, OffsetEncoding::Utf8);
    let mut at = 0;
    let count = source.lines();
    let mut comments = source.comments.iter().peekable();
    while at < count {
        let line = source.line(at);
        let Some(comment) = comments.next_if(|comment| comment.lines.start == at) else {
            if !line.trim().is_empty() && !(at == 0 && line.starts_with("#!")) {
                return Vec::new();
            }
            at += 1;
            continue;
        };
        at = comment.lines.end;
        let mut said = of_comment(&comment.text);
        if let Some(first) = said.first_mut() {
            *first = unnamed(first).to_string();
        }
        said.retain(|words| !words.is_empty());
        if said.is_empty() {
            continue;
        }
        // a comment with nothing between it and the first definition, or the first import, is theirs
        let next = source.line(at);
        let theirs = || {
            let first = source.extent(loader, at..at + 1, false);
            let lines = at as u32..first.to as u32;
            let mut names = sites.definitions.iter().map(|symbol| symbol.name_at.0);
            let mut imports = sites.imports.iter().map(|import| import.at.0);
            names.any(|line| lines.contains(&line))
                || !comment.block && imports.any(|line| lines.contains(&line))
        };
        if comment.inner || next.trim().is_empty() || !theirs() {
            return said;
        }
        return Vec::new();
    }
    Vec::new()
}

/// What a definition says of itself: the comment over it, or the string that documents it inside.
pub fn of_definition(source: &Source, extent: &Extent) -> Vec<String> {
    let over = source.over(extent.from);
    over.or_else(|| source.inside(extent))
        .map(|comment| of_comment(&comment.text))
        .unwrap_or_default()
}

/// The text of a file, its head alone when it is long; none when it isn't text.
pub fn head_of(path: &Path) -> Option<Rope> {
    use std::io::Read;
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).ok()?;
    file.take(HEAD as u64).read_to_end(&mut bytes).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    let whole = bytes.len() < HEAD;
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    if !whole {
        // (up to a whole line)
        text.truncate(text.rfind('\n').map_or(0, |at| at + 1));
    }
    Some(Rope::from(text))
}

/// The manifests that say what their folder is, and where in them.
const MANIFESTS: [(&str, &[&str]); 5] = [
    ("Cargo.toml", &["package", "description"]),
    ("package.json", &["description"]),
    ("pyproject.toml", &["project", "description"]),
    ("pyproject.toml", &["tool", "poetry", "description"]),
    ("composer.json", &["description"]),
];

fn of_manifest(text: &str, name: &str, keys: &[&str]) -> Option<String> {
    let mut value: serde_json::Value = match name.ends_with(".json") {
        true => serde_json::from_str(text).ok()?,
        false => serde_json::to_value(toml::from_str::<toml::Value>(text).ok()?).ok()?,
    };
    for key in keys {
        value = value.get_mut(key)?.take();
    }
    let said: Vec<&str> = value.as_str()?.split_whitespace().collect();
    (said.len() > 1).then(|| said.join(" "))
}

/// The folders of a repository, for what they say of themselves.
pub struct Folders<'a> {
    root: &'a Path,
    loader: &'a Loader,
    /// All that each folder around one asked about says.
    around: RefCell<HashMap<PathBuf, Rc<Vec<String>>>>,
}

impl<'a> Folders<'a> {
    pub fn new(root: &'a Path, loader: &'a Loader) -> Self {
        Self {
            root,
            loader,
            around: RefCell::default(),
        }
    }

    /// What the folder `dir` says it is for, in paragraphs.
    pub fn words(&self, dir: &Path) -> Vec<String> {
        let around: Vec<Rc<Vec<String>>> = dir
            .ancestors()
            .skip(1)
            .take_while(|above| above.starts_with(self.root))
            .map(|above| self.all(above))
            .collect();
        let known = |words: &String| around.iter().any(|said| said.contains(words));
        self.candidates(dir)
            .iter()
            .map(|candidate| self.read(candidate))
            // (words that a folder around it has are that folder's)
            .find(|said| said.first().is_some_and(|first| !known(first)))
            .unwrap_or_default()
    }

    fn all(&self, dir: &Path) -> Rc<Vec<String>> {
        if let Some(said) = self.around.borrow().get(dir) {
            return said.clone();
        }
        let candidates = self.candidates(dir);
        let said = candidates.iter().flat_map(|candidate| self.read(candidate));
        let said = Rc::new(said.collect::<Vec<_>>());
        let mut around = self.around.borrow_mut();
        around.insert(dir.to_path_buf(), said.clone());
        said
    }

    /// The files that may say what `dir` is for, the likeliest first.
    fn candidates(&self, dir: &Path) -> Vec<Candidate> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| !kind.is_dir()))
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        let own = dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut out = Vec::new();
        // `README.md` before `README_zh.md`
        let readmes = names.iter().filter(|name| {
            let low = name.to_lowercase();
            let prose = ["", "md", "markdown", "rst", "txt", "adoc", "org"];
            low.starts_with("readme") && prose.contains(&low.rsplit_once('.').map_or("", |n| n.1))
        });
        if let Some(name) = readmes.min_by_key(|name| name.len()) {
            out.push(Candidate::Readme(dir.join(name), own.clone()));
        }
        for (name, keys) in MANIFESTS {
            if names.iter().any(|one| one == name) {
                out.push(Candidate::Manifest(dir.join(name), name, keys));
            }
        }
        // the file that stands for its folder: in it, in its `src/`, or beside it
        let stands = |name: &str| {
            let stem = name.split('.').next().unwrap_or(name).to_lowercase();
            let known = ["mod", "lib", "index", "doc", "main", "__init__"];
            is_code(self.loader, name)
                && (known.contains(&stem.as_str()) || stem == own.to_lowercase())
        };
        let list = |dir: PathBuf| -> Vec<PathBuf> {
            let entries = std::fs::read_dir(&dir).into_iter().flatten().flatten();
            let names = entries.map(|entry| entry.file_name().to_string_lossy().into_owned());
            let mut found: Vec<PathBuf> = names
                .filter(|name| stands(name))
                .map(|name| dir.join(name))
                .collect();
            found.sort();
            found
        };
        let inside = names.iter().filter(|name| stands(name));
        out.extend(inside.map(|name| Candidate::Code(dir.join(name), None)));
        if out.iter().any(|one| matches!(one, Candidate::Manifest(..))) {
            let src = list(dir.join("src")).into_iter();
            out.extend(src.map(|path| Candidate::Code(path, None)));
        }
        if let Some(parent) = dir.parent().filter(|_| dir != self.root) {
            let beside = std::fs::read_dir(parent).into_iter().flatten().flatten();
            let names = beside.map(|entry| entry.file_name().to_string_lossy().into_owned());
            let mut names: Vec<String> = names
                .filter(|name| {
                    let stem = name.rsplit_once('.').map(|(stem, _)| stem);
                    stem == Some(own.as_str()) && is_code(self.loader, name)
                })
                .collect();
            names.sort();
            let paths = names.into_iter().map(|name| parent.join(name));
            out.extend(paths.map(|path| Candidate::Code(path, None)));
        }
        // in some languages any file of a package may say what the package is: `Package http ...`
        let others = names.iter().filter(|name| is_code(self.loader, name));
        let package = format!("Package {own} ");
        out.extend(
            others
                .take(40)
                .map(|name| Candidate::Code(dir.join(name), Some(package.clone()))),
        );
        out
    }

    fn read(&self, candidate: &Candidate) -> Vec<String> {
        match candidate {
            Candidate::Readme(path, name) => {
                let text = std::fs::read(path).unwrap_or_default();
                of_readme(&String::from_utf8_lossy(&text), name)
            }
            Candidate::Manifest(path, name, keys) => {
                let text = std::fs::read_to_string(path).unwrap_or_default();
                of_manifest(&text, name, keys).into_iter().collect()
            }
            Candidate::Code(path, begins) => {
                let Some(text) = head_of(path) else {
                    return Vec::new();
                };
                if begins.as_ref().is_some_and(|b| !contains(&text, b)) {
                    return Vec::new();
                }
                let said = of_file(self.loader, &Source::new(self.loader, path, text));
                match begins {
                    Some(begins) if !said.first().is_some_and(|p| p.starts_with(begins)) => {
                        Vec::new()
                    }
                    _ => said,
                }
            }
        }
    }
}

fn contains(text: &Rope, words: &str) -> bool {
    text.to_string().contains(words)
}

enum Candidate {
    /// With the name of what it is of.
    Readme(PathBuf, String),
    Manifest(PathBuf, &'static str, &'static [&'static str]),
    /// A file of code, whose words must begin with the second.
    Code(PathBuf, Option<String>),
}

fn is_code(loader: &Loader, name: &str) -> bool {
    loader
        .language_for_filename(Path::new(name))
        .is_some_and(|language| loader.tag_query(language).is_some())
}

#[cfg(test)]
mod tests;
