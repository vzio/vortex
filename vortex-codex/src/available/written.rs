//! How the repository writes the names of a package: `tokio::sync::Mutex`, `fmt.Println`, `import
//! { Router } from "express"`. Read from the text alone, for any language that separates the names
//! of a path by punctuation and groups them in braces; a language server confirms what is found
//! ([`super`]).

use vortex_core::RopeSlice;

/// How far before a name its statement is read.
const REACH: usize = 4000;

/// A name and the character it starts at.
pub type Name = (String, usize);

/// A path as written, through the braces that group its end (`tokio::{sync::Mutex}`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Written {
    /// Outermost first.
    pub names: Vec<Name>,
    /// What stands between two of them.
    pub separator: Option<String>,
}

pub fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Punctuation that can separate the names of a path.
fn is_separator(c: char) -> bool {
    matches!(c, ':' | '.' | '\\' | '-' | '>' | '/')
}

fn is_quote(c: char) -> bool {
    matches!(c, '"' | '\'' | '`')
}

fn char_at(text: RopeSlice, at: usize) -> Option<char> {
    (at < text.len_chars()).then(|| text.char(at))
}

/// The word around `at`: its text and its start.
fn word(text: RopeSlice, at: usize) -> Option<Name> {
    let mut start = at;
    while start > 0 && is_word(text.char(start - 1)) {
        start -= 1;
    }
    let name: String = text
        .chars_at(start.min(text.len_chars()))
        .take_while(|&c| is_word(c))
        .collect();
    (!name.is_empty()).then_some((name, start))
}

/// The separator that ends at `end`, with a word before it: its text and its start.
fn separator_before(text: RopeSlice, end: usize) -> Option<(String, usize)> {
    let mut start = end;
    while start > 0 && is_separator(text.char(start - 1)) {
        start -= 1;
    }
    let found = (1..=2).contains(&(end - start)) && start > 0 && is_word(text.char(start - 1));
    found.then(|| (text.slice(start..end).to_string(), start))
}

/// The `{` around `at`, in the same statement.
fn brace_around(text: RopeSlice, at: usize) -> Option<usize> {
    let mut depth = 0;
    for index in (at.saturating_sub(REACH)..at).rev() {
        match text.char(index) {
            '}' => depth += 1,
            '{' if depth == 0 => return Some(index),
            '{' => depth -= 1,
            ';' => return None,
            _ => {}
        }
    }
    None
}

/// The path that ends with the name at `at`.
pub fn written(text: RopeSlice, at: usize) -> Written {
    let mut found = Written::default();
    let Some(last) = word(text, at) else {
        return found;
    };
    let mut start = last.1;
    found.names.push(last);
    loop {
        let before = separator_before(text, start).or_else(|| {
            // grouped in braces: what stands before them
            let mut end = start;
            while end > 0 && text.char(end - 1).is_whitespace() {
                end -= 1;
            }
            matches!(char_at(text, end.checked_sub(1)?)?, '{' | ',').then_some(())?;
            separator_before(text, brace_around(text, end)?)
        });
        let Some((separator, end)) = before else {
            break;
        };
        let Some(name) = word(text, end - 1) else {
            break;
        };
        start = name.1;
        found.names.push(name);
        found.separator.get_or_insert(separator);
    }
    found.names.reverse();
    found
}

/// Whether the name at `at` is written in quotes: the import names its package as a string.
pub fn is_quoted(text: RopeSlice, at: usize) -> bool {
    at > 0 && is_quote(text.char(at - 1))
}

/// What the import whose quoted package is at `at` names beside it: the names in its braces, and
/// those outside them (`import express, { Router } from "express"`).
pub fn beside(text: RopeSlice, at: usize) -> (Vec<Name>, Vec<Name>) {
    let end = at.saturating_sub(1);
    let mut start = end;
    while start > 0 && end - start < REACH && !matches!(text.char(start - 1), ';' | '"' | '\'') {
        start -= 1;
    }
    let (mut inside, mut outside) = (Vec::new(), Vec::new());
    let (mut depth, mut index) = (0, start);
    while index < end {
        let c = text.char(index);
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ if is_word(c) => {
                let Some(name) = word(text, index) else {
                    break;
                };
                index += name.0.chars().count();
                match depth {
                    0 => outside.push(name),
                    _ => inside.push(name),
                }
                continue;
            }
            _ => {}
        }
        index += 1;
    }
    (inside, outside)
}

/// The names in the braces of every import of `text` that names its package as the string
/// `package`.
pub fn imported_from(text: RopeSlice, package: &str) -> Vec<String> {
    let whole = text.to_string();
    let found = whole.match_indices(package).filter_map(|(byte, _)| {
        let at = text.byte_to_char(byte);
        let after = char_at(text, at + package.chars().count())?;
        (is_quoted(text, at) && is_quote(after)).then_some(at)
    });
    found
        .flat_map(|at| beside(text, at).0)
        .map(|(name, _)| name)
        .collect()
}

/// Every path of `text` that starts with `unit` and names something in it: `tokio::sync::Mutex`,
/// `fmt.Println`.
pub fn paths_from(text: RopeSlice, unit: &str) -> Vec<Written> {
    let mut found = Vec::new();
    let whole = text.to_string();
    let mut from = 0;
    while let Some(byte) = whole[from..].find(unit).map(|at| from + at) {
        from = byte + unit.len();
        let before = whole[..byte].chars().next_back();
        if before.is_some_and(|c| is_word(c) || is_separator(c)) {
            continue;
        }
        let mut end = text.byte_to_char(from);
        let mut path = Written {
            names: vec![(unit.to_string(), text.byte_to_char(byte))],
            separator: None,
        };
        loop {
            let separator: String = text
                .chars_at(end)
                .take_while(|&c| is_separator(c))
                .take(3)
                .collect();
            let start = end + separator.chars().count();
            let names = (1..=2).contains(&separator.len())
                && char_at(text, start).is_some_and(|c| is_word(c) && !c.is_numeric());
            let Some(name) = names.then(|| word(text, start)).flatten() else {
                break;
            };
            end = start + name.0.chars().count();
            path.names.push(name);
            path.separator.get_or_insert(separator);
        }
        if path.names.len() > 1 {
            found.push(path);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use vortex_core::Rope;

    fn at(text: &str, name: &str) -> usize {
        let byte = text.rfind(name).unwrap();
        text[..byte].chars().count()
    }

    fn path(text: &str, name: &str) -> (String, Option<String>) {
        let rope = Rope::from(text);
        let written = written(rope.slice(..), at(text, name));
        let names: Vec<&str> = written
            .names
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        (names.join(" "), written.separator)
    }

    #[test]
    fn a_path_is_read_through_its_braces() {
        let sep = |text: &str| Some(text.to_string());
        assert_eq!(
            path("use tokio::sync::Mutex;", "Mutex"),
            ("tokio sync Mutex".into(), sep("::"))
        );
        let grouped =
            "use std::fmt;\nuse tokio::{\n    io,\n    sync::{mpsc, Mutex},\n    spawn,\n};";
        assert_eq!(path(grouped, "Mutex").0, "tokio sync Mutex");
        assert_eq!(path(grouped, "spawn").0, "tokio spawn");
        assert_eq!(path(grouped, "fmt").0, "std fmt");
        assert_eq!(
            path("fmt.Println(x)", "Println"),
            ("fmt Println".into(), sep("."))
        );
        assert_eq!(
            path("use App\\Http\\Kernel;", "Kernel").0,
            "App Http Kernel"
        );
        assert_eq!(path("use anyhow;", "anyhow"), ("anyhow".into(), None));
        assert_eq!(
            path("import { Router } from x", "Router"),
            ("Router".into(), None)
        );
    }

    #[test]
    fn an_import_of_a_string_names_things_beside_it() {
        let text =
            "import a from 'b'\nimport express, {\n  Router,\n  json as j,\n} from \"express\";";
        let rope = Rope::from(text);
        let site = at(text, "express");
        assert!(is_quoted(rope.slice(..), site));
        let (inside, outside) = beside(rope.slice(..), site);
        let names =
            |names: Vec<Name>| -> Vec<String> { names.into_iter().map(|(name, _)| name).collect() };
        assert_eq!(names(inside), ["Router", "json", "as", "j"]);
        assert_eq!(names(outside), ["import", "express", "from"]);
    }

    #[test]
    fn every_import_of_a_package_names_what_it_takes() {
        let text = Rope::from(
            "import { Queue } from 'mq';\nimport { Other } from 'mq/other';\nimport {\n  Job,\n  Worker,\n} from \"mq\";\n",
        );
        assert_eq!(
            imported_from(text.slice(..), "mq"),
            ["Queue", "Job", "Worker"]
        );
    }

    #[test]
    fn the_paths_from_a_name_are_found_where_it_is_a_whole_word() {
        let text = "fmt.Println(a.fmt.B, xfmt.C, fmt . D, fmt)\ntokio::sync::mpsc::channel(1.5)";
        let rope = Rope::from(text);
        let paths = |unit: &str| -> Vec<String> {
            paths_from(rope.slice(..), unit)
                .into_iter()
                .map(|path| {
                    let names: Vec<String> = path.names.into_iter().map(|(name, _)| name).collect();
                    names.join(" ")
                })
                .collect()
        };
        assert_eq!(paths("fmt"), ["fmt Println"]);
        assert_eq!(paths("tokio"), ["tokio sync mpsc channel"]);
        assert_eq!(paths("nothing"), Vec::<String>::new());
    }
}
