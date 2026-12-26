//! ROUGH: what a folder, a file or a symbol says it is for, in its own words: a README's first
//! paragraph, a comment at the head of a file, the comment over a definition; else the names of
//! what it holds. Comments are told by how their lines begin, not by the grammar (a fake of the
//! rough version).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use vortex_codex::model::{Model, NodeId, NodeKind};
use vortex_codex_layout::{Graph, NodeId as GraphId, SymbolKind};

use crate::codex::session::{Map, Session};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ink {
    #[default]
    Text,
    Name,
    Folder,
    Heading,
    /// The Flow's words, its ways out, and what ran.
    Word,
    Out,
    Lit,
    Dim,
    Key,
}

/// A piece of a line.
pub type Bit = (String, Ink);

pub fn bit(text: impl Into<String>, ink: Ink) -> Bit {
    (text.into(), ink)
}

#[derive(Default)]
pub struct Said {
    texts: HashMap<PathBuf, Rc<Vec<String>>>,
    folders: HashMap<PathBuf, Option<Rc<Vec<String>>>>,
}

pub fn width(text: &str) -> usize {
    vortex_core::unicode::width::UnicodeWidthStr::width(text)
}

pub fn cut(text: &str, most: usize) -> String {
    if width(text) <= most {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = width(c.encode_utf8(&mut [0; 4]));
        if used + w + 1 > most {
            break;
        }
        used += w;
        out.push(c);
    }
    if most > 0 {
        out.push('…');
    }
    out
}

pub fn wrap(text: &str, most: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && width(&line) + 1 + width(word) > most {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&cut(word, most));
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

const OPEN: [&str; 14] = [
    "//!", "///", "//", "/**", "/*!", "/*", "*/", "*", "##", "#", "--[[", "---", "--", "\"\"\"",
];

fn is_comment(line: &str) -> bool {
    let line = line.trim_start();
    if line.starts_with("#[") || line.starts_with("#!") {
        return false;
    }
    if let Some(rest) = line.strip_prefix('#') {
        // the preprocessor's lines
        let word: String = rest.trim_start().chars().take_while(|c| c.is_alphabetic()).collect();
        if !rest.starts_with([' ', '#']) || word.is_empty() && rest.trim().is_empty() {
            return rest.trim().is_empty();
        }
        return !matches!(
            word.as_str(),
            "include" | "define" | "if" | "ifdef" | "ifndef" | "pragma" | "endif" | "undef" | "else"
        );
    }
    OPEN.iter().any(|open| line.starts_with(open))
}

fn bare(line: &str) -> String {
    let mut line = line.trim();
    for open in OPEN {
        if let Some(rest) = line.strip_prefix(open) {
            line = rest;
            break;
        }
    }
    let line = line.trim();
    let line = line.strip_suffix("*/").unwrap_or(line);
    line.trim_end_matches("\"\"\"").trim().to_string()
}

fn noise(line: &str) -> bool {
    let low = line.to_lowercase();
    let words = line.chars().filter(|c| c.is_alphanumeric()).count();
    words < 5
        || [
            "lint-disable", "istanbul", "todo", "copyright", "licen", "spdx", "eslint", "@ts-", "prettier", "go:build", "+build",
            "permission is hereby", "all rights", "vim:", "eslint-", "biome-", "region",
        ]
        .iter()
        .any(|word| low.contains(word))
}

/// Paragraphs of a comment's lines.
fn paragraphs(lines: impl Iterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = vec![String::new()];
    for line in lines {
        if line.is_empty() || line.starts_with("```") || line.starts_with('@') {
            if line.starts_with("```") || line.starts_with('@') {
                break;
            }
            if !out.last().unwrap().is_empty() {
                out.push(String::new());
            }
            continue;
        }
        let last = out.last_mut().unwrap();
        if !last.is_empty() {
            last.push(' ');
        }
        last.push_str(&line);
    }
    out.retain(|p| !p.is_empty() && !noise(p));
    out
}

/// The text without a link's address, an emphasis' stars, a tag.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '<' if chars.peek().is_some_and(|c| c.is_alphabetic() || *c == '/' || *c == '!') => {
                for c in chars.by_ref() {
                    if c == '>' {
                        break;
                    }
                }
                out.push(' ');
            }
            ']' if chars.peek() == Some(&'(') => {
                for c in chars.by_ref() {
                    if c == ')' {
                        break;
                    }
                }
            }
            '!' if chars.peek() == Some(&'[') => {
                let mut depth = 0;
                while let Some(c) = chars.next() {
                    match c {
                        '[' => depth += 1,
                        ']' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                if chars.peek() == Some(&'(') {
                    for c in chars.by_ref() {
                        if c == ')' {
                            break;
                        }
                    }
                }
            }
            '[' | ']' | '*' => {}
            c => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn sentence(text: &str) -> String {
    let mut end = text.len();
    for (at, _) in text.match_indices(". ") {
        if at > 12 && !text[..at].ends_with("e.g") && !text[..at].ends_with("i.e") {
            end = at + 1;
            break;
        }
    }
    text[..end].to_string()
}

/// `1.8k`
pub fn short(lines: u64) -> String {
    match lines {
        0 => String::new(),
        1..=999 => lines.to_string(),
        1000..=9_999 => format!("{:.1}k", lines as f64 / 1000.0),
        _ => format!("{}k", lines / 1000),
    }
}

impl Said {
    pub fn text(&mut self, path: &Path) -> Rc<Vec<String>> {
        if let Some(text) = self.texts.get(path) {
            return text.clone();
        }
        let small = std::fs::metadata(path).is_ok_and(|data| data.len() < 2_000_000);
        let text = small
            .then(|| std::fs::read(path).ok())
            .flatten()
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default();
        let lines: Rc<Vec<String>> =
            Rc::new(text.lines().map(|line| line.replace('\t', "    ")).collect());
        self.texts.insert(path.to_path_buf(), lines.clone());
        lines
    }

    /// The paragraphs at the head of a file, when they are the file's and no definition's.
    pub fn head(&mut self, path: &Path) -> Vec<String> {
        let text = self.text(path);
        let mut at = 0;
        while at < text.len().min(60) {
            let line = text[at].trim();
            if line.is_empty() || line.starts_with("#!") {
                at += 1;
                continue;
            }
            if !is_comment(line) && !line.starts_with("\"\"\"") {
                break;
            }
            let from = at;
            let block = line.starts_with("/*") || line.starts_with("\"\"\"") || line.starts_with("--[[");
            while at < text.len() {
                let line = text[at].trim();
                if block {
                    at += 1;
                    if line.ends_with("*/") || (line.ends_with("\"\"\"") && (at > from + 1 || line.len() > 5)) || line.contains("]]") {
                        break;
                    }
                } else if is_comment(line) {
                    at += 1;
                } else {
                    break;
                }
            }
            let said = paragraphs(text[from..at].iter().map(|line| bare(line)));
            if said.is_empty() {
                continue;
            }
            let next = text.get(at).map(|line| line.trim()).unwrap_or("");
            let inner = text[from].trim_start().starts_with("//!") || text[from].trim_start().starts_with("\"\"\"");
            let opens = ["package ", "import", "use ", "mod ", "#include", "from ", "local ", "\"use", "extern "];
            if inner || next.is_empty() || opens.iter().any(|open| next.starts_with(open)) {
                return said.iter().map(|p| plain(p)).collect();
            }
            break;
        }
        Vec::new()
    }

    /// The comment over the definition at `line` (from 0), or the string that opens it.
    pub fn over(&mut self, path: &Path, line: usize) -> Vec<String> {
        let text = self.text(path);
        let mut at = line.min(text.len());
        while at > 0 && (text[at - 1].trim_start().starts_with("#[") || text[at - 1].trim_start().starts_with('@')) {
            at -= 1;
        }
        let end = at;
        while at > 0 && is_comment(&text[at - 1]) {
            at -= 1;
        }
        if at < end {
            return paragraphs(text[at..end].iter().map(|line| bare(line)))
                .iter()
                .map(|p| plain(p))
                .collect();
        }
        // a language server's definition begins at its comment
        let mut to = line;
        while to < text.len() && is_comment(&text[to]) {
            to += 1;
        }
        if to > line {
            return paragraphs(text[line..to].iter().map(|line| bare(line)))
                .iter()
                .map(|p| plain(p))
                .collect();
        }
        for next in line + 1..(line + 3).min(text.len()) {
            if text[next].trim().starts_with("\"\"\"") {
                let to = (next + 1..text.len()).find(|&at| text[at].contains("\"\"\"")).unwrap_or(next);
                return paragraphs(text[next..=to].iter().map(|line| bare(line)));
            }
        }
        Vec::new()
    }

    /// The first line of a definition that isn't its comment or an attribute.
    pub fn begins(&mut self, path: &Path, line: usize) -> usize {
        let text = self.text(path);
        let mut at = line;
        while at < text.len()
            && (is_comment(&text[at])
                || text[at].trim_start().starts_with("#[")
                || text[at].trim_start().starts_with('@')
                || text[at].trim().is_empty())
        {
            at += 1;
        }
        if at < text.len() { at } else { line }
    }

    /// A README's paragraphs, or what a manifest or a file named for the folder says of it.
    pub fn folder(&mut self, dir: &Path) -> Option<Rc<Vec<String>>> {
        if let Some(said) = self.folders.get(dir) {
            return said.clone();
        }
        let said = self.read_folder(dir).filter(|said| !said.is_empty()).map(Rc::new);
        self.folders.insert(dir.to_path_buf(), said.clone());
        said
    }

    fn read_folder(&mut self, dir: &Path) -> Option<Vec<String>> {
        let names: Vec<String> = std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        let find = |start: &str| {
            names.iter().find(|name| name.to_lowercase().starts_with(start)).cloned()
        };
        if let Some(name) = find("readme") {
            let text = self.text(&dir.join(&name));
            let mut out: Vec<String> = Vec::new();
            let mut now = String::new();
            let mut code = false;
            // inside a tag that goes on for several lines
            let mut tag = false;
            for line in text.iter() {
                let line = line.trim();
                let was = tag;
                if !code {
                    match (line.rfind('<'), line.rfind('>')) {
                        (Some(open), close) if close.is_none_or(|close| close < open) && line[open + 1..].starts_with(|c: char| c.is_ascii_alphabetic()) => tag = true,
                        (_, Some(_)) => tag = false,
                        _ => {}
                    }
                }
                if line.starts_with("```") {
                    code = !code;
                }
                let skip = code
                    || was
                    || tag
                    || line.is_empty()
                    || line.starts_with(['#', '=', '|', '>'])
                    || line.starts_with("```")
                    || line.starts_with("- ")
                    || line.starts_with("* ")
                    || line.starts_with("---")
                    || line.starts_with("===");
                let line = plain(line.trim_start_matches(['-', '+']));
                if skip || (line.is_empty() && now.is_empty()) || line.starts_with("http") {
                    if now.split_whitespace().count() > 5 {
                        out.push(std::mem::take(&mut now));
                        if out.len() == 4 {
                            break;
                        }
                    }
                    now.clear();
                    continue;
                }
                now.push_str(&line);
                now.push(' ');
            }
            if now.split_whitespace().count() > 5 && out.len() < 4 {
                out.push(now);
            }
            let out: Vec<String> = out.into_iter().map(|p| p.trim().to_string()).filter(|p| !noise(p)).collect();
            if !out.is_empty() {
                return Some(out);
            }
        }
        for name in ["Cargo.toml", "package.json", "pyproject.toml", "plugin.json"] {
            if names.iter().any(|one| one == name) {
                let text = self.text(&dir.join(name));
                let said = text.iter().find_map(|line| {
                    let line = line.trim().trim_start_matches('"');
                    let rest = line.strip_prefix("description")?;
                    let (_, after) = rest.split_once(['=', ':'])?;
                    let after = after.trim().trim_end_matches(',').trim_matches('"').to_string();
                    (after.len() > 5).then_some(after)
                });
                if let Some(said) = said {
                    return Some(vec![said]);
                }
            }
        }
        let base = dir.file_name()?.to_string_lossy().to_lowercase();
        let mut inside: Vec<PathBuf> = names
            .iter()
            .filter(|name| {
                let stem = name.split('.').next().unwrap_or(name).to_lowercase();
                name.contains('.') && (["mod", "lib", "index", "doc", "main", "__init__"].contains(&stem.as_str()) || stem == base)
            })
            .map(|name| dir.join(name))
            .collect();
        inside.sort();
        // `src/` of a package, and `net.rs` beside `net/`
        inside.extend(["src/lib.rs", "src/main.rs", "src/index.ts"].map(|name| dir.join(name)));
        inside.push(dir.with_extension("rs"));
        for path in inside {
            if path.is_file() {
                let said = self.head(&path);
                if !said.is_empty() {
                    return Some(said);
                }
            }
        }
        // in some languages any file of the folder may speak for it: `package x` under a comment
        let mut files: Vec<PathBuf> = names.iter().map(|name| dir.join(name)).collect();
        files.sort();
        for path in files {
            let text = path.is_file().then(|| self.text(&path));
            let Some(text) = text else { continue };
            let Some(at) = text.iter().take(60).position(|line| line.starts_with("package ")) else {
                continue;
            };
            if at > 0 && is_comment(&text[at - 1]) {
                let said = self.head(&path);
                if !said.is_empty() {
                    return Some(said);
                }
            }
        }
        None
    }

    /// The documents that the README of `dir` links to and that are there, in its order.
    pub fn links(&mut self, dir: &Path) -> Vec<String> {
        let Some(name) = std::fs::read_dir(dir).ok().and_then(|all| {
            all.flatten().map(|one| one.file_name().to_string_lossy().into_owned()).find(|name| name.to_lowercase().starts_with("readme"))
        }) else { return Vec::new() };
        let text = self.text(&dir.join(name));
        let mut out: Vec<String> = Vec::new();
        for line in text.iter() {
            for open in ["](", "href=\"", "link:", "]: "] {
                for (at, _) in line.match_indices(open) {
                    let to = &line[at + open.len()..];
                    let to = to.split([')', '"', '[', '#', ' ']).next().unwrap_or("").trim_start_matches("./");
                    let ending = to.rsplit_once('.').map_or("", |(_, ending)| ending);
                    if to.starts_with('.') || to.contains(':') || ending.is_empty() || ["png", "svg", "gif", "jpg", "webp", "mp4"].contains(&ending) { continue }
                    if !out.iter().any(|one| one == to) && dir.join(to).is_file() {
                        out.push(to.to_string());
                    }
                }
            }
        }
        out
    }

    /// The symbols of `file` that say what it is: public ones first, the longest first.
    pub fn main_symbols(&self, session: &Session, file: NodeId) -> Vec<NodeId> {
        let Some(model) = &session.model else { return Vec::new() };
        let mut all: Vec<NodeId> = model
            .node(file)
            .children
            .iter()
            .copied()
            .filter(|&id| {
                let node = model.node(id);
                !node.gone && !node.aside && !matches!(node.what, SymbolKind::Constant | SymbolKind::Variable | SymbolKind::Module)
                    && node.lines != 1
            })
            .collect();
        let stem = model.node(file).name.split('.').next().unwrap_or("").to_lowercase().replace('_', "");
        all.sort_by_key(|&id| {
            let node = model.node(id);
            (
                node.name.to_lowercase().replace('_', "") != stem,
                node.public == Some(false),
                std::cmp::Reverse(node.lines),
            )
        });
        all
    }

    /// One line: what `id` says it is for. The second: whether these are its own words, not only
    /// the names of what is in it.
    pub fn purpose(&mut self, session: &Session, id: NodeId) -> (String, bool) {
        let (Some(model), Some(map)) = (&session.model, &session.map) else {
            return Default::default();
        };
        let node = model.node(id);
        let path = model.root.join(model.path(id));
        match node.kind {
            NodeKind::Repo | NodeKind::Folder => {
                if let Some(said) = self.folder(&path) {
                    return (sentence(&said[0]), true);
                }
                let mut names: Vec<GraphId> = map
                    .to_graph
                    .get(&id)
                    .map(|&id| children(map, id).0)
                    .unwrap_or_default();
                names.truncate(6);
                let names: Vec<String> = names
                    .iter()
                    .map(|&id| map.graph.node(id).name.clone())
                    .collect();
                (names.join(", "), false)
            }
            NodeKind::File { .. } => {
                let head = self.head(&path);
                if let Some(first) = head.first() {
                    return (sentence(first), true);
                }
                let main = self.main_symbols(session, id);
                for &one in main.iter().take(1) {
                    if let Some(span) = model.node(one).span {
                        let said = self.over(&path, span.start.0 as usize);
                        if let Some(first) = said.first() {
                            return (format!("{}: {}", model.node(one).name, sentence(first)), true);
                        }
                    }
                }
                let names: Vec<&str> = main.iter().take(6).map(|&id| model.node(id).name.as_str()).collect();
                (names.join(", "), false)
            }
            NodeKind::Dependency => ("a package outside the repository".into(), false),
            _ => {
                let Some(span) = node.span else { return Default::default() };
                let said = self.over(&path, span.start.0 as usize);
                match said.first() {
                    Some(first) => (sentence(first), true),
                    None => {
                        let detail = node.detail.clone().unwrap_or_default();
                        let detail = match detail.is_empty() {
                            true => {
                                let at = self.begins(&path, span.start.0 as usize);
                                self.text(&path).get(at).cloned().unwrap_or_default()
                            }
                            false => detail,
                        };
                        let detail: Vec<&str> = detail.split_whitespace().collect();
                        (detail.join(" ").trim_end_matches('{').trim().to_string(), false)
                    }
                }
            }
        }
    }
}

/// What is below a folder: folders and code by weight, and apart what is no code (documents,
/// configuration, tests, what stands aside).
pub fn children(map: &Map, id: GraphId) -> (Vec<GraphId>, Vec<GraphId>) {
    use vortex_codex_layout::sections::{section, SectionKind};
    let all = section(&map.graph, &map.facts, id, SectionKind::Children).items;
    all.into_iter()
        .partition(|&id| map.graph.total_lines(id) > 0 && !map.graph.node(id).aside)
}

/// The symbols below a file or a type in the order of the source; how many one-line constants
/// were left out.
pub fn symbols(model: &Model, map: &Map, id: NodeId) -> (Vec<NodeId>, usize) {
    use vortex_codex_layout::sections::{section, SectionKind};
    let Some(&at) = map.to_graph.get(&id) else { return (Vec::new(), 0) };
    let kind = match model.node(id).kind {
        NodeKind::File { .. } => SectionKind::Symbols,
        _ => SectionKind::Members,
    };
    let mut all: Vec<NodeId> = section(&map.graph, &map.facts, at, kind)
        .items
        .iter()
        .filter_map(|id| map.to_model.get(id).copied())
        .collect();
    let before = all.len();
    let file = matches!(model.node(id).kind, NodeKind::File { .. });
    all.retain(|&id| {
        let node = model.node(id);
        !(file && node.lines <= 1 && !matches!(node.kind, NodeKind::Member { callable: true }))
    });
    let out = before - all.len();
    all.sort_by_key(|&id| (model.node(id).aside, model.node(id).span.map(|span| span.start)));
    (all, out)
}

/// Where the program starts: the files with an entry point, those with the most imports first.
/// How many files a file leads to by its imports.
fn reach(map: &Map, from: GraphId) -> usize {
    use vortex_codex_layout::sections::{section, SectionKind};
    let mut seen = std::collections::HashSet::from([from]);
    let mut next = vec![from];
    while let Some(at) = next.pop() {
        for one in section(&map.graph, &map.facts, at, SectionKind::Imports).items {
            if seen.insert(one) { next.push(one) }
        }
    }
    seen.len()
}

pub fn starts(map: &Map) -> Vec<GraphId> {
    let mut all: Vec<GraphId> = map
        .graph
        .nodes()
        .filter(|(id, node)| {
            node.entry && !node.aside && node.kind == vortex_codex_layout::Kind::File
                && !map.graph.ancestors(*id).any(|up| map.graph.node(up).aside)
        })
        .map(|(id, _)| id)
        .collect();
    // what others import isn't where it starts
    let own = |id: &GraphId| {
        use vortex_codex_layout::sections::{section, SectionKind};
        section(&map.graph, &map.facts, *id, SectionKind::ImportedBy).items.is_empty()
    };
    if all.iter().any(own) { all.retain(own) }
    all.sort_by_cached_key(|&id| {
        let node = map.graph.node(id);
        (std::cmp::Reverse(reach(map, id)), std::cmp::Reverse(node.sites), map.graph.depth(id))
    });
    all
}

pub fn root_name(map: &Map) -> String {
    map.graph.node(Graph::ROOT).name.clone()
}
