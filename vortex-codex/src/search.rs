//! Looking for words in a repository: in its names, its paths, its comments, its code and the
//! messages it writes. What is found is a definition (or a file), at the line that says it best.
//!
//! Order is what decides. A definition's score is what each word of the query found of it: in its
//! name, whole or in part, in its path, in the comment over it, or in its code; a word that few names
//! have says more than one that many have. A message is compared with the texts in the code, whose
//! placeholders (`%s`, `{}`, `${name}`) stand for whatever the message has there. Tests come after
//! the rest.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use grep_regex::{RegexMatcher, RegexMatcherBuilder};
use grep_searcher::{sinks, BinaryDetection, SearcherBuilder};

use vortex_core::syntax::Loader;
use vortex_core::Rope;

use vortex_codex_layout::SymbolKind;

use crate::scan::Name;

mod message;
mod words;

use message::Message;
use words::{letters, parts, stem};

/// The largest file whose text is looked at: a longer one is data or generated.
const LARGEST: u64 = 2 * 1024 * 1024;
/// The most definitions told of one file.
const OF_A_FILE: usize = 6;
/// The longest line looked at: a longer one is minified or data.
const LINE: usize = 1000;
/// The score from which on a name is just what was looked for.
const EXACT: f32 = 1200.0;
/// The lines that are read together with the one after them.
const NEAR: u32 = 3;
/// The least that something of several words is about them.
const LEAST: f32 = 200.0;
/// The words that only hold a sentence together.
const JOINS: [&str; 24] = [
    "the", "an", "of", "to", "by", "in", "on", "at", "for", "from", "with", "when", "while", "and",
    "or", "is", "are", "be", "as", "it", "its", "that", "this", "into",
];
/// The most words of a query that count.
const WORDS: usize = 16;

/// A file that is looked in.
#[derive(Debug, Clone)]
pub struct File {
    /// Relative to the root, with `/`.
    pub path: Box<str>,
    /// Its definitions, in the order of the file.
    pub names: Arc<[Name]>,
    pub code: bool,
    /// Tests, examples and what is generated: after the rest.
    pub aside: bool,
}

/// The files of a repository to look in.
#[derive(Debug, Default)]
pub struct Files {
    root: PathBuf,
    files: Vec<File>,
}

/// The files that the editor has changed and not written: their text, by their index, and the
/// definitions in it.
#[derive(Debug, Default)]
pub struct Edited(HashMap<usize, (File, String)>);

impl Files {
    pub fn new(root: PathBuf, files: Vec<File>) -> Self {
        Self { root, files }
    }

    /// `texts`, those of files with changes that aren't on the disk, read as the files are.
    pub fn edited(&self, loader: &Loader, texts: HashMap<PathBuf, Rope>) -> Edited {
        if texts.is_empty() {
            return Edited::default();
        }
        let mut edited = HashMap::new();
        for (at, file) in self.files.iter().enumerate() {
            let path = self.root.join(&*file.path);
            if let Some(text) = texts.get(&path) {
                let names = crate::syntax::counts(loader, &path, text).map(|counts| counts.names);
                let file = File {
                    names: names.map_or_else(|| file.names.clone(), in_order),
                    ..file.clone()
                };
                edited.insert(at, (file, text.to_string()));
            }
        }
        Edited(edited)
    }

    pub fn path(&self, hit: &Hit) -> &str {
        &self.files[hit.file].path
    }

    /// What was found, when it is a definition and not the file.
    pub fn name<'a>(&self, hit: &'a Hit) -> Option<&'a Name> {
        hit.name.as_ref()
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }
}

/// The names of a file in the order of its lines.
pub fn in_order(mut names: Vec<Name>) -> Arc<[Name]> {
    names.sort_by_key(|name| name.at);
    names.into()
}

/// How something was found, from the surest to the least sure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum How {
    /// By its name (with its path).
    Named,
    /// It writes the message.
    Writes,
    /// Its text has the words.
    Says,
}

/// A definition or a file that was found.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    /// Its file, an index into those that were looked in.
    pub file: usize,
    /// The definition; `None` is the file itself.
    pub name: Option<Name>,
    /// The line that says it best.
    pub line: u32,
    pub how: How,
    /// 0 is code, 1 what isn't, 2 a test.
    group: u8,
    score: f32,
}

impl Hit {
    /// Whether its name is just what was looked for.
    pub fn is_exact(&self) -> bool {
        self.how == How::Named && self.group == 0 && self.score >= EXACT
    }

    /// Whether this one comes before `other`. (Equals in the order of the files.)
    pub fn order(&self, other: &Self) -> std::cmp::Ordering {
        let key = |hit: &Self| (hit.group, hit.file, hit.line);
        let (mine, others) = (key(self), key(other));
        mine.0
            .cmp(&others.0)
            .then(other.score.total_cmp(&self.score))
            .then(mine.cmp(&others))
    }
}

/// A word that is looked for.
#[derive(Debug, Clone)]
struct Word {
    low: String,
    /// Without its ending: `filtering` finds `filter`.
    stem: String,
    /// How much it says: the fewer names have it, the more.
    weight: f32,
}

/// What is looked for.
#[derive(Debug, Clone)]
pub struct Query {
    /// As typed, in lower case.
    low: String,
    typed: String,
    words: Vec<Word>,
    /// Only the letters and digits.
    joined: String,
    message: Option<Message>,
    matcher: Option<RegexMatcher>,
}

impl Query {
    pub fn new(text: &str) -> Self {
        let typed = text.trim().to_string();
        let low = typed.to_lowercase();
        let mut words: Vec<Word> = Vec::new();
        for word in low.split(|c: char| !(c.is_alphanumeric() || c == '_')) {
            let word = word.trim_matches('_');
            if word.is_empty() || words.iter().any(|one| one.low == word) || words.len() == WORDS {
                continue;
            }
            words.push(Word {
                low: word.to_string(),
                stem: stem(word).to_string(),
                weight: 1.0,
            });
        }
        // (a letter in a sentence says nothing)
        if words.iter().any(|word| word.low.len() > 2) {
            words.retain(|word| word.low.len() > 1);
        }
        // (`to` is in every other line)
        let says = |word: &&Word| !JOINS.contains(&&*word.low);
        let mut any: Vec<&str> = words.iter().filter(says).map(|word| &*word.stem).collect();
        if any.is_empty() {
            any = words.iter().map(|word| &*word.stem).collect();
        }
        let matcher = RegexMatcherBuilder::new()
            .case_insensitive(true)
            .build(&any.join("|"));
        Self {
            joined: letters(&low),
            message: Message::new(&typed),
            matcher: matcher.ok().filter(|_| !words.is_empty()),
            low,
            typed,
            words,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// The words, to show where they are.
    pub fn words(&self) -> impl Iterator<Item = &str> {
        self.words.iter().map(|word| word.stem.as_str())
    }

    /// Weighs each word by how many of the files have it in a name.
    fn weigh(&mut self, files: &[File], threads: usize, stop: &AtomicBool) {
        let counts: Vec<AtomicUsize> = self.words.iter().map(|_| AtomicUsize::new(0)).collect();
        each(files.len(), threads, 512, stop, &|from, to| {
            for (word, count) in self.words.iter().zip(&counts) {
                let has = |name: &str| contains(name, &word.stem);
                let with =
                    |file: &&File| has(&file.path) || file.names.iter().any(|name| has(&name.name));
                let with = files[from..to].iter().filter(with).count();
                count.fetch_add(with, Ordering::Relaxed);
            }
        });
        for (word, count) in self.words.iter_mut().zip(counts) {
            let with = count.into_inner();
            let rare = (files.len().max(1) as f32 / (with as f32 + 1.0)).max(1.0);
            // (a word that no name has isn't worth all the others)
            word.weight = 1.0 + rare.ln().min(3.0);
            if JOINS.contains(&&*word.low) {
                word.weight = 0.1;
            }
        }
    }
}

/// Whether `text` has `low` (lower case), whatever its case.
fn contains(text: &str, low: &str) -> bool {
    let (text, low) = (text.as_bytes(), low.as_bytes());
    let Some((&first, rest)) = low.split_first() else {
        return true;
    };
    text.iter().enumerate().any(|(at, byte)| {
        byte.to_ascii_lowercase() == first
            && text
                .get(at + 1..at + low.len())
                .is_some_and(|text| text.eq_ignore_ascii_case(rest))
    })
}

/// How well `word` is one of `parts` (of a name): 1 is whole, 0 not at all.
fn of_parts(word: &Word, parts: &[String]) -> f32 {
    let of_part = |part: &String| {
        if *part == word.low {
            1.0
        } else if stem(part) == word.stem {
            0.9
        } else if word.stem.len() > 2 && part.starts_with(&word.stem) {
            0.55
        } else if word.stem.len() > 2 && part.contains(&word.stem) {
            0.25
        } else {
            0.0
        }
    };
    let best = parts.iter().map(of_part).fold(0.0, f32::max);
    // (`rate_limiter` as one word; `keepalive` written `keep_alive`)
    if best < 0.9 && word.low.len() > 4 {
        let whole = parts.concat();
        let word = letters(&word.low);
        if whole == word {
            return 1.0;
        }
        if whole.contains(&word) {
            return best.max(0.7);
        }
    }
    best
}

/// What was seen of a definition.
struct Seen {
    name: Option<usize>,
    /// For each word, how well the comment over it says it, and its own lines.
    doc: Vec<f32>,
    body: Vec<f32>,
    /// The most that one line has, and that line.
    best: f32,
    line: u32,
    message: f32,
    /// A line has all of it as it was typed.
    phrase: bool,
    declares: bool,
}

/// What one file holds of the query, the best first.
struct Look<'a> {
    query: &'a Query,
    file: &'a File,
    at: usize,
    /// How well its path has each word.
    path: Vec<f32>,
    file_parts: Vec<String>,
}

impl<'a> Look<'a> {
    fn new(query: &'a Query, file: &'a File, at: usize) -> Self {
        let (folder, name) = file.path.rsplit_once('/').unwrap_or(("", &file.path));
        let stem = name.split('.').next().unwrap_or(name);
        let file_parts = parts(stem);
        let folders: Vec<String> = folder.split('/').rev().take(3).flat_map(parts).collect();
        let of = |word| of_parts(word, &file_parts).max(0.8 * of_parts(word, &folders));
        Self {
            path: query.words.iter().map(of).collect(),
            query,
            file,
            at,
            file_parts,
        }
    }

    fn total(&self) -> f32 {
        self.query.words.iter().map(|word| word.weight).sum()
    }

    /// The score of what each word found, from 0 to 1, and whether all found something.
    fn covered(&self, found: impl Fn(usize) -> f32) -> (f32, bool) {
        let words = self.query.words.iter().enumerate();
        let mut all = true;
        let sum: f32 = words
            .map(|(at, word)| {
                let found = found(at);
                all &= found > 0.0;
                found * word.weight
            })
            .sum();
        (sum / self.total().max(0.01), all)
    }

    /// How much of what was asked for a definition is about, from what of each word its name has,
    /// the comment over it, and its own lines: each says less than the one before, and what
    /// several say counts for more. Many lines don't make up for it: a long function has something
    /// of everything.
    fn about(&self, found: impl Fn(usize) -> (f32, f32, f32)) -> f32 {
        let (covered, _) = self.covered(|word| {
            let (own, doc, body) = found(word);
            let missed = (1.0 - 0.9 * own)
                * (1.0 - 1.5 * doc)
                * (1.0 - 0.45 * self.path[word])
                * (1.0 - 0.9 * body);
            1.0 - missed
        });
        600.0 * covered
    }

    fn hit(&self, name: Option<usize>, line: u32, how: How, score: f32) -> Hit {
        let test = name.is_some_and(|name| self.file.names[name].test);
        Hit {
            file: self.at,
            name: name.map(|name| self.file.names[name].clone()),
            line,
            how,
            group: match (self.file.aside || test, self.file.code || how == How::Named) {
                (true, _) => 2,
                (false, false) => 1,
                (false, true) => 0,
            },
            score,
        }
    }

    /// The file itself, when its path is what was asked for.
    fn itself(&self) -> Option<Hit> {
        let path = self.file.path.to_lowercase();
        let (_, name) = path.rsplit_once('/').unwrap_or(("", &path));
        let stem = name.split('.').next().unwrap_or(name);
        let low = self.query.low.trim_matches('/');
        let deep = path.matches('/').count() as f32;
        if low.contains('/') || low.contains('.') && !low.contains(' ') {
            // a path, or a part of one: the file that the folder is named after comes first
            let found = path.split_once(low);
            let found = found.filter(|(before, _)| before.is_empty() || before.ends_with('/'));
            let Some((_, rest)) = found else {
                // its parts, each in a folder or in the name (`forward/kafka`)
                let mut asked = low.split('/');
                let last = asked.next_back().filter(|last| name.contains(last))?;
                let mut folders = path[..path.len() - name.len()].split('/');
                let all = asked.all(|part| folders.any(|folder| folder.contains(part)));
                let whole = parts(stem).iter().any(|part| part == last);
                let score = if whole { 1150.0 } else { 800.0 };
                return (all && low.contains('/'))
                    .then(|| self.hit(None, 0, How::Named, score - deep));
            };
            let last = low.rsplit('/').next().unwrap_or(low);
            let main = ["mod", "index", "main", "lib", "__init__", "init", "route"];
            let score = match rest {
                "" => 1400.0,
                _ if rest.starts_with('.') => 1390.0,
                _ if !rest.starts_with('/') => 900.0,
                _ if rest.matches('/').count() > 1 => 1000.0 - 20.0 * deep,
                _ if stem == last => 1360.0,
                _ if main.contains(&stem) => 1350.0,
                _ => 1200.0,
            };
            return Some(self.hit(None, 0, How::Named, score - deep));
        }
        let whole = letters(stem) == self.query.joined || letters(name) == self.query.joined;
        let (covered, all) = self.covered(|word| self.path[word]);
        let own = self.query.words.iter();
        let own = own
            .filter(|word| of_parts(word, &self.file_parts) > 0.5)
            .count();
        if whole {
            return Some(self.hit(None, 0, How::Named, 900.0 - deep));
        }
        (all && own > 0).then(|| self.hit(None, 0, How::Named, 380.0 * covered - 4.0 * deep))
    }

    /// The score of a definition by its name (with its path), before anything of its text.
    fn named(&self, name: &str) -> Option<(f32, Vec<f32>)> {
        let query = self.query;
        // (the names of most definitions have nothing of it)
        let some = |word: &Word| contains(name, &word.stem);
        let joined = !query.joined.is_empty() && name.len() >= query.joined.len();
        if !query.words.iter().any(some) && !(joined && letters(name).contains(&query.joined)) {
            return None;
        }
        let last = name.rsplit(['.', ':', ' ']).next().unwrap_or(name);
        let own = parts(last);
        let found: Vec<f32> = query
            .words
            .iter()
            .map(|word| of_parts(word, &own))
            .collect();
        let whole = letters(last);
        let mut score = 0.0;
        if whole == query.joined {
            // (the letters' case says something only where one typed it)
            let cased = query.typed.chars().any(char::is_uppercase);
            score = if cased && last == query.typed {
                1300.0
            } else {
                1250.0
            };
        }
        let (mine, all) = self.covered(|word| found[word]);
        // the more of the name was asked for, the better
        let tight = query.joined.len() as f32 / whole.len().max(query.joined.len()).max(1) as f32;
        if all {
            score = f32::max(score, 420.0 + 380.0 * mine * (0.5 + 0.5 * tight));
        } else {
            // (`port manager` is the `Manager` of `ports.go`)
            let (both, all) = self.covered(|word| found[word].max(0.8 * self.path[word]));
            if all {
                score = 240.0 + 330.0 * both * (0.6 + 0.4 * tight.min(1.0));
            } else {
                score = self.about(|word| (found[word], 0.0, 0.0));
            }
        }
        Some((score, found))
    }

    /// Of names that say the same, a type is what one means before a function, a function before a
    /// field; and the first of a file before those that follow (a constructor, an overload).
    fn kind(&self, at: usize, score: f32) -> f32 {
        let name = &self.file.names[at];
        let kind: f32 = match name.what {
            kind if kind.has_members() => 40.0,
            SymbolKind::Function | SymbolKind::Method | SymbolKind::Macro => 20.0,
            _ => 0.0,
        };
        let same = |other: &&Name| other.name == name.name && !other.what.has_members();
        let before = self.file.names[..at].iter().filter(same).count();
        let again = (before + usize::from(self.has_type(at))).min(5) as f32;
        kind.min(0.1 * score) - (60.0 * again).min(0.3 * score)
    }

    /// Whether the file has a type of the name of the function `at`: that is its constructor.
    fn has_type(&self, at: usize) -> bool {
        let name = &self.file.names[at];
        let same = |other: &Name| other.what.has_members() && other.name == name.name;
        !name.what.has_members() && self.file.names[..at].iter().any(same)
    }

    /// The definitions found by their names alone.
    fn names(&self) -> Vec<Hit> {
        let names = self.file.names.iter().enumerate();
        let found = names.filter_map(|(at, name)| {
            let (score, _) = self.named(&name.name)?;
            (score > 0.0).then(|| {
                let score = score + self.kind(at, score);
                self.hit(Some(at), name.at.0, How::Named, score)
            })
        });
        found.chain(self.itself()).collect()
    }

    /// The definition that line `line` is in; the comment over one is its own.
    fn of_line(&self, line: u32, comment: bool) -> Option<usize> {
        let names = &self.file.names;
        let next = names.partition_point(|name| name.at.0 <= line);
        let above = |name: &Name| name.at.0 - line <= 12;
        match comment && names.get(next).is_some_and(above) {
            true => Some(next),
            false => next.checked_sub(1),
        }
    }

    /// What the lines that have some of the words say of the file's definitions.
    fn lines(&self, lines: &[(u32, String)]) -> Vec<Hit> {
        let query = self.query;
        let mut seen: Vec<Seen> = Vec::new();
        // the lines before, which are read together with one
        let mut near: VecDeque<(u32, Option<usize>, Vec<f32>)> = VecDeque::new();
        for (at, text) in lines {
            let low = text.to_lowercase();
            let comment = is_comment(&low);
            let name = self
                .of_line(*at, comment && !text.starts_with([' ', '\t']))
                .or_else(|| self.of_line(*at, comment));
            let found = |word: &Word| {
                let said = said(&low, word);
                if comment {
                    said
                } else {
                    0.7 * said
                }
            };
            let words: Vec<f32> = query.words.iter().map(found).collect();
            near.retain(|(line, of, _)| line + NEAR >= *at && *of == name);
            near.push_back((*at, name, words.clone()));
            let (mut line, all) = self.covered(|word| words[word]);
            let (around, _) = self.covered(|word| {
                let found = near.iter().map(|(_, _, words)| words[word]);
                found.fold(0.0, f32::max)
            });
            // all of it in one line, and as it was typed
            let phrase = query.words.len() > 1 && low.contains(&query.low);
            if all && query.words.len() > 1 {
                line += if phrase { 0.5 } else { 0.2 };
            }
            let message = query.message.as_ref().map_or(0.0, |of| of.written_by(text));
            let declares = !comment
                && self.file.code
                && query.words.len() == 1
                && declares(text, &query.words[0].low);
            let last = seen.iter_mut().rev().find(|seen| seen.name == name);
            let one = match last {
                Some(one) => one,
                None => {
                    seen.push(Seen {
                        name,
                        doc: vec![0.0; query.words.len()],
                        body: vec![0.0; query.words.len()],
                        best: -1.0,
                        line: *at,
                        message: 0.0,
                        phrase: false,
                        declares: false,
                    });
                    seen.last_mut().unwrap()
                }
            };
            // what is said over a definition is about all of it
            let over = comment && name.is_some_and(|name| self.file.names[name].at.0 > *at);
            let kept = if over { &mut one.doc } else { &mut one.body };
            for (best, found) in kept.iter_mut().zip(&words) {
                *best = best.max(*found);
            }
            let line = line.max(0.9 * around);
            let line = line + 4.0 * message + if declares { 2.0 } else { 0.0 };
            if line > one.best {
                (one.best, one.line) = (line, *at);
            }
            one.phrase |= phrase;
            one.message = one.message.max(message);
            one.declares |= declares;
        }
        let mut hits: Vec<Hit> = seen.iter().filter_map(|seen| self.said(seen)).collect();
        hits.sort_by(Hit::order);
        hits.truncate(OF_A_FILE);
        hits
    }

    fn said(&self, seen: &Seen) -> Option<Hit> {
        if seen.message > 0.0 {
            let score = 1000.0 + 1000.0 * seen.message;
            let mut hit = self.hit(seen.name, seen.line, How::Writes, score);
            if hit.group == 1 && seen.message > 0.95 {
                // (the texts of a program that speaks several languages)
                (hit.group, hit.score) = (0, score - 100.0);
            }
            return Some(hit);
        }
        if seen.declares {
            // (a field, a setting: a definition that has no name of its own here)
            let name = seen.name.map(|at| &self.file.names[at]);
            if name.is_none_or(|name| name.at.0 != seen.line) {
                // in a type it is a field; a function's are its own affair
                let own = name.map(|name| name.what);
                let own = matches!(own, Some(SymbolKind::Function | SymbolKind::Method));
                let score = if own { 900.0 } else { 1000.0 };
                return Some(self.hit(seen.name, seen.line, How::Says, score));
            }
        }
        let name = seen.name.map(|at| &*self.file.names[at].name);
        let (named, own) = name
            .and_then(|name| self.named(name))
            .unwrap_or_else(|| (0.0, vec![0.0; seen.doc.len()]));
        let about = self.about(|word| (own[word], seen.doc[word], seen.body[word]));
        let words = seen.doc.len();
        if words > 1 && about < LEAST && !seen.phrase {
            return None;
        }
        let kind = seen.name.map_or(0.0, |at| self.kind(at, about));
        // what is named so and says so comes before what is only named so
        let said = 60.0 * seen.best.clamp(0.0, 1.5) + 0.1 * about;
        let score = match named >= EXACT {
            true => named + kind + 0.1 * said,
            false => named.max(about) + kind + said,
        };
        let score = if seen.phrase { score + 200.0 } else { score };
        let whole = own.iter().all(|&own| own > 0.5);
        let (line, how) = match seen.name {
            Some(at) if whole || own.iter().any(|&own| own > 0.5) && seen.best < 0.4 => {
                (self.file.names[at].at.0, How::Named)
            }
            _ => (seen.line, How::Says),
        };
        Some(self.hit(seen.name, line, how, score))
    }
}

/// Whether a line (in lower case) is one of a comment, by how it begins.
fn is_comment(low: &str) -> bool {
    let line = low.trim_start();
    ["//", "/*", "* ", "# ", "--", "\"\"\"", ";;", "%%"]
        .iter()
        .any(|open| line.starts_with(open))
}

/// How well `text` (lower case) says `word`: whole, or with another ending, before what only begins
/// with it (`bot` is not `bottom`), before what only has it.
fn said(text: &str, word: &Word) -> f32 {
    let mut best: f32 = 0.0;
    for (at, _) in text.match_indices(&word.stem) {
        let rest = &text[at..];
        let end = rest.find(|c: char| !c.is_alphanumeric());
        let whole = &rest[..end.unwrap_or(rest.len())];
        let begins = !text[..at].ends_with(char::is_alphanumeric);
        best = best.max(
            match (begins, whole == word.low || stem(whole) == word.stem) {
                (true, true) => 0.5,
                (true, false) if word.stem.len() > 3 => 0.35,
                (_, _) => 0.12,
            },
        );
    }
    best
}

/// Whether a line declares `word` (lower case): nothing but a few plain words is before it, and a
/// type or a value follows.
fn declares(line: &str, word: &str) -> bool {
    let line = line.trim_start();
    let low = line.to_ascii_lowercase();
    let Some(at) = low.find(word) else {
        return false;
    };
    let before = &line[..at];
    let plain = |word: &str| {
        word.chars()
            .all(|c| c.is_ascii_lowercase() || "()".contains(c))
    };
    if before.len() > 24 || !(before.is_empty() || before.ends_with(' ')) {
        return false;
    }
    let after = &line[at + word.len()..];
    let mut rest = after.trim_start().chars();
    before.split_whitespace().all(plain)
        && before.split_whitespace().count() < 4
        && match rest.next() {
            Some(':') => rest.next() != Some(':'),
            Some('=') => !matches!(rest.next(), Some('=' | '>')),
            Some('?') => true,
            // (`MaxPorts int64`)
            Some(c) => before.is_empty() && after.starts_with(' ') && c.is_alphabetic(),
            None => false,
        }
}

/// Looks for `query` in `files`, and tells what it finds as it finds it: first by the names, then in
/// the texts, those of `edited` in the place of their files. The same definition may be told again,
/// with a better score. Ends once `stop` is set.
pub fn search(
    files: &Files,
    edited: &Edited,
    mut query: Query,
    stop: &AtomicBool,
    tell: &(dyn Fn(Vec<Hit>) + Sync),
) {
    if query.is_empty() {
        return;
    }
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, 8));
    query.weigh(&files.files, threads, stop);
    let query = &query;
    let count = files.len();
    let file = |at: usize| edited.0.get(&at).map_or(&files.files[at], |(file, _)| file);
    each(count, threads, 512, stop, &|from, to| {
        let of = |at: usize| Look::new(query, file(at), at).names();
        let hits: Vec<Hit> = (from..to).flat_map(of).collect();
        if !hits.is_empty() {
            tell(hits);
        }
    });
    // (a letter or two are in every line)
    let Some(matcher) = query.matcher.as_ref().filter(|_| query.joined.len() > 2) else {
        return;
    };
    each(count, threads, 32, stop, &|from, to| {
        let mut searcher = SearcherBuilder::new()
            .binary_detection(BinaryDetection::quit(0))
            .line_number(true)
            .build();
        let mut hits = Vec::new();
        for at in from..to {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let file = file(at);
            let path = files.root.join(&*file.path);
            let lines = match edited.0.get(&at) {
                Some((_, text)) => lines_of(|sink| {
                    searcher.search_slice(matcher, text.as_bytes(), sinks::Lossy(sink))
                }),
                None => {
                    if !std::fs::metadata(&path).is_ok_and(|file| file.len() <= LARGEST) {
                        continue;
                    }
                    lines_of(|sink| searcher.search_path(matcher, &path, sinks::Lossy(sink)))
                }
            };
            if !lines.is_empty() {
                let mut found = Look::new(query, file, at).lines(&lines);
                apart(&mut found, || match edited.0.get(&at) {
                    Some((_, text)) => Some(text.clone()),
                    None => std::fs::read_to_string(&path).ok(),
                });
                hits.append(&mut found);
            }
        }
        if !hits.is_empty() {
            tell(hits);
        }
    });
}

/// A comment over a definition, with an empty line between them (a licence, the head of a file),
/// isn't the definition's: the file says it.
fn apart(hits: &mut [Hit], text: impl FnOnce() -> Option<String>) {
    let over = |hit: &Hit| {
        let at = hit.name.as_ref()?.at.0;
        (hit.line < at).then_some(hit.line as usize..at as usize)
    };
    if !hits.iter().any(|hit| over(hit).is_some()) {
        return;
    }
    let Some(text) = text() else {
        return;
    };
    let empty: Vec<bool> = text.lines().map(|line| line.trim().is_empty()).collect();
    for hit in hits {
        let between = over(hit).and_then(|lines| empty.get(lines));
        if between.is_some_and(|lines| lines.contains(&true)) {
            hit.name = None;
        }
    }
}

type Lines<'a> = &'a mut dyn FnMut(u64, &str) -> std::io::Result<bool>;

/// The lines that `search` gives, by their number; none of a file that can't be read.
fn lines_of(search: impl FnOnce(Lines) -> std::io::Result<()>) -> Vec<(u32, String)> {
    let mut lines = Vec::new();
    let done = search(&mut |number, line| {
        if line.len() <= LINE {
            lines.push((number as u32 - 1, line.trim_end().to_string()));
        }
        Ok(lines.len() < 5000)
    });
    if done.is_err() {
        lines.clear();
    }
    lines
}

/// Runs `work` on parts of `count` things, `size` of them at a time, on some threads.
fn each(
    count: usize,
    threads: usize,
    size: usize,
    stop: &AtomicBool,
    work: &(dyn Fn(usize, usize) + Sync),
) {
    let next = AtomicUsize::new(0);
    let run = || loop {
        let from = next.fetch_add(size, Ordering::Relaxed);
        if from >= count || stop.load(Ordering::Relaxed) {
            return;
        }
        work(from, (from + size).min(count));
    };
    std::thread::scope(|scope| {
        for _ in 0..threads.min(count.div_ceil(size)) {
            scope.spawn(run);
        }
    });
}

/// What was found so far, in order, each definition once.
#[derive(Debug, Clone, Default)]
pub struct Hits(Vec<Hit>);

impl Hits {
    /// The most that are kept.
    pub const MOST: usize = 300;

    pub fn add(&mut self, hits: Vec<Hit>) {
        self.0.extend(hits);
        self.0.sort_by(Hit::order);
        let mut seen = HashSet::new();
        self.0
            .retain(|hit| seen.insert((hit.file, hit.name.as_ref().map(|name| name.at))));
        self.0.truncate(Self::MOST);
    }
}

impl std::ops::Deref for Hits {
    type Target = [Hit];

    fn deref(&self) -> &[Hit] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use parking_lot::Mutex;

    fn loader() -> Loader {
        let config = vortex_loader::config::default_lang_config();
        Loader::new(config.try_into().unwrap())
    }

    /// A repository of `files` on the disk, and what `query` finds in it, best first: the file, the
    /// definition and its line.
    fn found(files: &[(&str, &str)], texts: &[(&str, &str)], query: &str) -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let loader = loader();
        let of = |&(path, text): &(&str, &str)| {
            let at = dir.path().join(path);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(&at, text).unwrap();
            let counts = crate::syntax::counts(&loader, &at, &Rope::from(text));
            File {
                path: path.into(),
                code: counts.is_some(),
                names: in_order(counts.unwrap_or_default().names),
                aside: path.starts_with("tests/"),
            }
        };
        let files = Files::new(dir.path().into(), files.iter().map(of).collect());
        let text = |&(path, text): &(&str, &str)| (dir.path().join(path), Rope::from(text));
        let edited = files.edited(&loader, texts.iter().map(text).collect());
        let hits = Mutex::new(Hits::default());
        let stop = AtomicBool::new(false);
        search(&files, &edited, Query::new(query), &stop, &|found| {
            hits.lock().add(found)
        });
        let hits = hits.into_inner();
        let row = |hit: &Hit| {
            let name = files.name(hit).map_or("-", |name| &name.name);
            format!("{} {name} {}", files.path(hit), hit.line + 1)
        };
        hits.iter().map(row).collect()
    }

    #[test]
    fn a_whole_name_comes_before_one_that_has_it_and_code_before_tests() {
        let files = [
            (
                "src/bottom.rs",
                "pub fn bottom() {}\npub fn to_bottom() {}\n",
            ),
            ("src/net.rs", "pub struct BotList;\n\npub fn bot() {}\n"),
            ("tests/bot.rs", "fn bot() {}\n"),
        ];
        let found = found(&files, &[], "bot");
        assert_eq!(found[0], "src/net.rs bot 3");
        assert_eq!(found[1], "src/net.rs BotList 1");
        let last = |path: &str| found.iter().rposition(|row| row.starts_with(path));
        let first = |path: &str| found.iter().position(|row| row.starts_with(path));
        assert!(last("src/bottom.rs") < first("tests/"), "{found:?}");
    }

    #[test]
    fn a_message_leads_to_the_line_that_writes_it() {
        let files = [
            (
                "src/a.rs",
                "fn register(name: &str) {\n    let one = 1;\n    \
                 panic!(\"proxy [{name}] already exists\");\n}\n",
            ),
            (
                "src/proxy.rs",
                "/// A proxy exists already.\nfn proxy() {}\n",
            ),
            ("notes.md", "What says proxy [web] already exists?\n"),
        ];
        let found = found(&files, &[], "proxy [web] already exists");
        assert_eq!(found[0], "src/a.rs register 3");
    }

    #[test]
    fn the_words_of_a_comment_find_what_it_is_of() {
        let files = [
            (
                "src/pool.rs",
                "/// Gives a connection back, for its reuse.\npub fn release() {}\n\n\
                 pub fn other() {}\n",
            ),
            ("src/z.rs", "pub fn connection() {}\n"),
        ];
        let found = found(&files, &[], "connection reuse");
        assert_eq!(found[0], "src/pool.rs release 1");
    }

    #[test]
    fn the_head_of_a_file_is_not_the_comment_of_its_first_function() {
        let files = [("a.rs", "// Moves zebras.\n\n// Moves lions.\nfn f() {}\n")];
        assert_eq!(found(&files, &[], "zebras"), ["a.rs - 1"]);
        assert_eq!(found(&files, &[], "lions"), ["a.rs f 3"]);
        let edited = [("a.rs", "// Moves zebras.\nfn f() {}\n")];
        assert_eq!(found(&files, &edited, "zebras"), ["a.rs f 1"]);
    }

    #[test]
    fn a_path_finds_its_file_and_a_field_the_line_that_declares_it() {
        let files = [
            (
                "src/http/mod.rs",
                "pub struct Conf {\n    pub pool_size: usize,\n}\n",
            ),
            ("src/http/v1.rs", "fn f(c: Conf) { c.pool_size; }\n"),
        ];
        assert_eq!(found(&files, &[], "src/http")[0], "src/http/mod.rs - 1");
        let field = found(&files, &[], "pool_size");
        assert!(
            field[0].starts_with("src/http/mod.rs") && field[0].ends_with(" 2"),
            "{field:?}"
        );
    }

    #[test]
    fn what_is_typed_and_not_written_counts() {
        let files = [("src/a.rs", "fn old_name() {}\n")];
        let texts = [("src/a.rs", "// more\n\nfn new_name() {}\n")];
        assert_eq!(found(&files, &texts, "new_name"), ["src/a.rs new_name 3"]);
        assert!(found(&files, &texts, "old_name").is_empty());
        assert!(found(&files, &[], "").is_empty());
    }
}
