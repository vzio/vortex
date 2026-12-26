//! ROUGH: the words of the names, the comments and the code, looked for at once. (Fake: every text
//! file is read into memory the first time, and a definition ends where the next name begins.)

use std::sync::{Arc, OnceLock};

use vortex_codex::model::{Model, NodeId};

use crate::codex::session::Session;

pub struct Doc {
    file: NodeId,
    low: Vec<String>,
    aside: bool,
}

/// A definition or a file that holds what was looked for.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub file: NodeId,
    /// A definition (its name's place), or the file.
    pub at: Option<(u32, u32)>,
    pub name: String,
    /// Where it says it best, and the lines of the definition.
    pub line: usize,
    pub from: usize,
    pub to: usize,
    pub named: bool,
    /// A field, where it is declared; the rest is of its type.
    pub field: Option<usize>,
}

#[derive(Default)]
pub struct Words {
    corpus: Arc<OnceLock<Vec<Doc>>>,
    reading: bool,
}

fn comment(line: &str) -> bool {
    let line = line.trim_start();
    ["//", "/*", "*", "# ", "#[", "--", "\"\"\"", "@"].iter().any(|open| line.starts_with(open))
}

/// Whether `line` has `word`; as a whole name when `exact`.
pub fn holds(line: &str, word: &str, exact: bool) -> bool {
    if !exact {
        return line.contains(word);
    }
    let part = |c: char| c.is_alphanumeric() || c == '_';
    line.match_indices(word).any(|(at, _)| {
        !line[..at].chars().next_back().is_some_and(part) && !line[at + word.len()..].chars().next().is_some_and(part)
    })
}

impl Words {
    /// Reads the files, once, in the background.
    pub fn read(&mut self, session: &Session) {
        let Some(model) = session.model.as_ref().filter(|_| !self.reading) else { return };
        self.reading = true;
        let files: Vec<_> = model.files()
            .filter(|&id| model.node(id).bytes < 400_000)
            .map(|id| (id, model.root.join(model.path(id)), model.node(id).aside)).collect();
        let corpus = self.corpus.clone();
        std::thread::spawn(move || {
            let docs = files.into_iter().filter_map(|(file, path, aside)| {
                let text = String::from_utf8(std::fs::read(path).ok()?).ok()?;
                Some(Doc { file, low: text.lines().map(str::to_lowercase).collect(), aside })
            }).collect();
            let _ = corpus.set(docs);
            vortex_event::request_redraw();
        });
    }

    /// What has all the words; else what has the most of them (a message has what it was given
    /// written into it), and `false`.
    pub fn find_or_near(&self, session: &Session, query: &str) -> Option<(Vec<Hit>, bool)> {
        let all = self.find(session, query, false)?;
        let low = query.trim().to_lowercase();
        let words: Vec<&str> = low.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ':' | ',' | '(' | ')')).filter(|word| word.len() > 1).take(16).collect();
        if !all.is_empty() || words.len() < 2 {
            return Some((all, true));
        }
        let model = session.model.as_ref()?;
        let mut near: Vec<(usize, NodeId, usize)> = Vec::new();
        for doc in self.corpus.get()? {
            if model.node(doc.file).gone {
                continue;
            }
            let best = doc.low.iter().enumerate().filter(|(_, line)| line.len() < 2000).map(|(at, line)| (words.iter().filter(|word| line.contains(**word)).map(|word| word.len()).sum::<usize>() * if doc.aside { 1 } else { 2 }, at)).max_by_key(|(score, at)| (*score, std::cmp::Reverse(*at)));
            near.extend(best.filter(|(score, _)| *score > 0).map(|(score, at)| (score, doc.file, at)));
        }
        near.sort_by_key(|(score, _, at)| (std::cmp::Reverse(*score), *at));
        let best = near.first().map_or(0, |near| near.0);
        near.retain(|near| near.0 * 3 >= best * 2);
        let hits = near.into_iter().take(40).filter_map(|(_, file, line)| {
            let text = &self.corpus.get()?.iter().find(|doc| doc.file == file)?.low;
            let mut names: Vec<_> = session.names.get(&file).into_iter().flatten().collect();
            names.sort_by_key(|name| name.at);
            let at = names.iter().rposition(|name| name.at.0 as usize <= line);
            Some(match at {
                Some(at) => Hit { file, at: Some(names[at].at), name: names[at].name.to_string(), line, from: names[at].at.0 as usize, to: names.get(at + 1).map_or(text.len(), |next| next.at.0 as usize), named: false, field: None },
                None => Hit { file, at: None, name: model.node(file).name.clone(), line, from: 0, to: text.len(), named: false, field: None },
            })
        }).collect();
        Some((hits, false))
    }

    /// The definitions and files that hold all the words of `query`: by their name first, then in
    /// what they say, the best first. `None` while the files are read.
    pub fn find(&self, session: &Session, query: &str, exact: bool) -> Option<Vec<Hit>> {
        let model = session.model.as_ref()?;
        let corpus = self.corpus.get()?;
        let query = query.trim().to_lowercase();
        let words: Vec<&str> = query.split_whitespace().take(8).collect();
        if words.is_empty() { return Some(Vec::new()) }
        let all: u32 = (1 << words.len()) - 1;
        let mask = |text: &str| words.iter().enumerate().fold(0u32, |mask, (at, word)| if holds(text, word, exact) { mask | 1 << at } else { mask });
        let mut hits: Vec<(i64, Hit)> = Vec::new();
        for doc in corpus {
            if model.node(doc.file).gone { continue }
            let path = model.path(doc.file).display().to_string();
            let in_path = mask(&path.to_lowercase());
            let file_name = model.node(doc.file).name.to_lowercase();
            let code = matches!(model.node(doc.file).kind, vortex_codex::model::NodeKind::File { code: true, .. });
            let aside = if doc.aside { 60 } else { 0 } + if code { 0 } else { 45 };
            if !exact && in_path == all && mask(&file_name) != 0 {
                let whole = file_name.split('.').next() == Some(&query) || file_name == query;
                let score = 70 + if whole { 25 } else { 0 } - path.matches('/').count() as i64 - aside;
                hits.push((score, Hit { file: doc.file, at: None, name: model.node(doc.file).name.clone(), line: 0, from: 0, to: doc.low.len(), named: true, field: None }));
            }
            let mut names: Vec<(usize, (u32, u32), &str)> = session.names.get(&doc.file).map(|names| {
                names.iter().map(|name| (name.at.0 as usize, name.at, &*name.name)).collect()
            }).unwrap_or_default();
            names.sort();
            if exact {
                // a name declared inside of something isn't what the place is in
                names.retain(|name| doc.low.get(name.0).is_none_or(|line| !line.starts_with([' ', '\t']) || !line.trim_end().ends_with(';')));
            }
            let mut parts: Vec<(usize, usize, Option<usize>)> = vec![(0, names.first().map_or(doc.low.len(), |name| name.0), None)];
            for (at, name) in names.iter().enumerate() {
                // the comment over it is its own
                let mut from = name.0.min(doc.low.len());
                while from > 0 && comment(&doc.low[from - 1]) { from -= 1 }
                if let Some(last) = parts.last_mut() { last.1 = last.1.min(from).max(last.0) }
                parts.push((from, names.get(at + 1).map_or(doc.low.len(), |next| next.0), Some(at)));
            }
            for (from, to, name) in parts {
                let to = to.min(doc.low.len());
                let mut seen = 0;
                let (mut best, mut best_line, mut times, mut said) = (0, from, 0, false);
                for line in from..to {
                    let here = mask(&doc.low[line]);
                    if here == 0 { continue }
                    seen |= here;
                    let score = here.count_ones() * 4 + comment(&doc.low[line]) as u32;
                    if here == all { times += 1; said |= comment(&doc.low[line]) }
                    if score > best { (best, best_line) = (score, line) }
                }
                let own = name.map_or(0, |at| mask(&names[at].2.to_lowercase()));
                if exact && (own != 0 || times == 0) { continue }
                let whole_name = own | in_path;
                let named = own != 0 && whole_name == all;
                if !named && (own | seen) != all { continue }
                let mut score = best as i64 * 3 + (times as i64).min(6) * 2 + if said { 8 } else { 0 } - aside;
                if times == 0 { score -= 14 }
                score += in_path.count_ones() as i64 * 3 + own.count_ones() as i64 * 9;
                // a definition of one line is seldom what is meant
                if to - from < 2 { score -= 12 }
                if named {
                    let low = names[name.unwrap()].2.to_lowercase();
                    score += if low == query || low == query.replace(' ', "") || low == query.replace(' ', "_") { 80 } else if own == all { 45 } else { 15 };
                }
                hits.push((score, Hit {
                    field: None,
                    file: doc.file,
                    at: name.map(|at| names[at].1),
                    name: name.map_or_else(|| model.node(doc.file).name.clone(), |at| names[at].2.to_string()),
                    line: if named { name.map_or(from, |at| names[at].0) } else { best_line },
                    from, to, named,
                }));
            }
        }
        hits.sort_by_key(|(score, hit)| (!hit.named, std::cmp::Reverse(*score)));
        // the first names, then what says it, then the other names
        let named = hits.iter().filter(|(_, hit)| hit.named).count();
        let mut hits: Vec<Hit> = hits.into_iter().map(|(_, hit)| hit).collect();
        let mut says = hits.split_off(named);
        says.truncate(100);
        let more = if says.is_empty() { Vec::new() } else { hits.split_off(named.min(6)) };
        hits.extend(says);
        hits.extend(more.into_iter().take(40));
        Some(hits)
    }

    /// The names that were seen in a file, before a server has said what is in it.
    pub fn names(session: &Session, model: &Model, file: NodeId, lines: usize) -> Vec<Hit> {
        let mut names: Vec<_> = session.names.get(&file).map(|names| names.iter().map(|name| (name.at, name.name.to_string())).collect()).unwrap_or_default();
        names.sort();
        let _ = model;
        (0..names.len()).map(|at| {
            let from = names[at].0 .0 as usize;
            let to = names.get(at + 1).map_or(lines, |next| next.0 .0 as usize).max(from + 1);
            Hit { file, at: Some(names[at].0), name: names[at].1.clone(), line: from, from, to, named: true, field: None }
        }).filter(|hit| hit.to - hit.from > 1).collect()
    }
}
