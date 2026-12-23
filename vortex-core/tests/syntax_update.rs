//! An update of the syntax trees looks only where an edit changed them: after each of many random
//! edits, what it kept of the injections and the locals has to be what the queries find when they
//! run over all of the new trees.

use std::time::{Duration, Instant};

use tree_house::{
    highlighter::{Highlight, Highlighter},
    tree_sitter::{InputEdit, Point},
    Language, Syntax,
};
use vortex_core::{config::default_lang_loader, syntax::Loader, Rope};

/// Doc comments (Markdown in one layer of many pieces), macros and strings with injections.
const RUST: &str = r##"
/// A record, kept in the *store*.
///
/// ```
/// let record = Record::new(3); // the third
/// assert_eq!(record.score(&[1.0]), 0.0);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub id: u64,
    pub tags: Vec<&'static str>,
}

impl Record {
    /// Builds the record with the given `id`.
    pub fn new(id: u64) -> Self {
        // TODO: the name is derived from the id
        let name = format!("record-{}-{id:?}", id + 1);
        let re = Regex::new(r"^a+(b|c)$").unwrap();
        println!("{name} {:?}", vec![name.clone(), format!("{re}")]);
        Self { id, tags: vec!["a", "b", "c"] }
    }

    /// The score, by [weights](https://example.com).
    /// - one per tag
    /// - `0.0` without
    pub fn score(&self, weights: &[f64]) -> f64 {
        let mut total = 0.0;
        for (i, w) in weights.iter().enumerate() {
            if self.tags.len() > i { total += w * (self.id as f64 + i as f64); }
        }
        total
    }
}
"##;

const MARKDOWN: &str = r##"---
title: A page
---

# A page with *code*

Some **bold** text with `code` and a [link](https://example.com).

```rust
/// Doubled.
fn twice(x: u32) -> u32 { x * 2 }
```

- an item
  - and one with <b>HTML</b>

| a | b |
|---|---|
| 1 | `2` |

```html
<style>p { color: red; }</style>
<script>const x = `a${1 + 2}`;</script>
```
"##;

/// Its locals are found by supertypes: a variable in a pattern or in an expression.
const HASKELL: &str = r##"{-# LANGUAGE QuasiQuotes #-}
module Main (main) where

import qualified Data.Map as Map
import Data.List (sortBy)

-- | A record of a page
data Page = Page
  { title :: String
  , hits :: Int
  } deriving (Show, Eq)

class Named a where
  name :: a -> String

instance Named Page where
  name page = title page

count :: [Page] -> Map.Map String Int
count pages = foldr add Map.empty pages
  where
    add page acc = Map.insertWith (+) (name page) (hits page) acc

query :: String
query = [sql| select id, title from pages where hits > 3 |]

best :: Int -> [Page] -> [Page]
best n = take n . sortBy (\a b -> compare (hits b) (hits a))

main :: IO ()
main = do
  let pages = [Page "one" 3, Page "two" 5]
      limit = 10
  mapM_ (\(k, v) -> putStrLn (k ++ ": " ++ show v)) (Map.toList (count pages))
  case best limit pages of
    [] -> putStrLn "none"
    (first : rest) -> do
      print first
      print (length rest)
"##;

const HTML: &str = r##"<!DOCTYPE html>
<html>
<head>
  <style>body { margin: 0; } .a > b { color: #fff; }</style>
  <script>
    // greets
    function greet(name) { return `Hello ${name}!`; }
    const re = /^a+$/g;
  </script>
</head>
<body style="color: red" onclick="greet('you')">
  <p>Text</p>
  <script type="module">import a from "a"; a(1);</script>
</body>
</html>
"##;

const NIX: &str = r##"{ pkgs, lib }:
let
  script = /* bash */ ''
    set -e
    for f in ${lib.concatStringsSep " " [ "a" "b" ]}; do echo "$f"; done
  '';
in
{
  buildPhase = ''
    make -j$NIX_BUILD_CORES
    echo ${script}
  '';
  installPhase = "mkdir -p $out";
}
"##;

const SNIPPETS: &[&str] = &[
    "a",
    "x",
    " ",
    "\n",
    "(",
    ")",
    "{",
    "}",
    "\"",
    "'",
    "`",
    ";",
    "#",
    "//",
    "/// a *doc*\n",
    "/*",
    "*/",
    "''",
    "${",
    "```rust\n",
    "```",
    "<script>",
    "</script>",
    "<!--",
    "-->",
    "let x = 2;\n",
    "println!(\"{}\", y);\n",
    "é",
    "- item\n",
    "**b**",
];

/// Numbers without a pattern, the same in every run.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit.max(1) as u64) as usize
    }
}

/// Edits `text` in one to three places, most often where the last edit was.
fn edit(text: &mut Rope, at: &mut usize, random: &mut Random) -> Vec<InputEdit> {
    let places = if random.below(6) == 0 { 3 } else { 1 };
    let mut edits: Vec<(usize, usize, &str)> = Vec::new();
    for _ in 0..places {
        if places > 1 || random.below(5) == 0 {
            *at = random.below(text.len_chars() + 1);
        }
        let start = (*at).min(text.len_chars());
        let deleted = match random.below(10) {
            0..=5 => 0,
            6..=8 => 1 + random.below(4),
            _ => random.below(80),
        };
        let end = (start + deleted).min(text.len_chars());
        let insert = match deleted > 0 && random.below(3) > 0 {
            true => "",
            false => SNIPPETS[random.below(SNIPPETS.len())],
        };
        if start < end || !insert.is_empty() {
            edits.push((start, end, insert));
        }
    }
    edits.sort_unstable();
    edits.dedup_by(|next, last| next.0 <= last.1);
    if let Some((start, _, insert)) = edits.first() {
        *at = start + insert.chars().count();
    }

    let point = Point::ZERO;
    let input = edits.iter().map(|&(start, end, insert)| {
        let start = text.char_to_byte(start) as u32;
        InputEdit {
            start_byte: start,
            old_end_byte: text.char_to_byte(end) as u32,
            new_end_byte: start + insert.len() as u32,
            start_point: point,
            old_end_point: point,
            new_end_point: point,
        }
    });
    let input = input.collect();
    for (start, end, insert) in edits.into_iter().rev() {
        text.remove(start..end);
        text.insert(start, insert);
    }
    input
}

fn check(loader: &Loader, language: &str, source: &str) {
    // no layer is given up for being slow, or the run would depend on the machine
    let timeout = Duration::from_secs(60);
    let language_id = loader.language_for_name(language).unwrap();
    for seed in 1..=4 {
        let mut random = Random(0x9e37_79b9_7f4a_7c15 ^ (seed << 32));
        let mut text = Rope::from(source);
        let mut syntax = Syntax::new(text.slice(..), language_id, timeout, loader).unwrap();
        let mut at = random.below(text.len_chars());
        for step in 0..60 {
            let before = text.clone();
            let edits = edit(&mut text, &mut at, &mut random);
            let (old, new) = (before.slice(..), text.slice(..));
            syntax.update(old, new, timeout, &edits, loader).unwrap();
            if let Some(stale) = syntax.stale(new, loader) {
                panic!("{language}, seed {seed}, step {step}: {edits:?} in\n{before}\n{stale}");
            }
        }
    }
}

#[test]
fn an_update_finds_what_the_queries_find_in_the_whole_file() {
    let loader = default_lang_loader();
    // with a style for the definitions, or the locals aren't looked up
    let scopes = ["variable", "variable.parameter", "function", "type"];
    loader.set_scopes(scopes.map(String::from).to_vec());
    for (language, source) in [
        ("rust", RUST),
        ("markdown", MARKDOWN),
        ("html", HTML),
        ("nix", NIX),
        ("haskell", HASKELL),
    ] {
        check(&loader, language, source);
    }
}

/// A text whose trees are updated, to compare with a new parse.
#[derive(Clone)]
struct Edited<'a> {
    loader: &'a Loader,
    language: Language,
    text: Rope,
    syntax: Syntax,
}

impl<'a> Edited<'a> {
    fn new(loader: &'a Loader, language: &str, text: &str) -> Self {
        let language = loader.language_for_name(language).unwrap();
        let text = Rope::from(text);
        let syntax = Self::parse(loader, language, &text);
        Self {
            loader,
            language,
            text,
            syntax,
        }
    }

    fn parse(loader: &Loader, language: Language, text: &Rope) -> Syntax {
        Syntax::new(text.slice(..), language, Duration::from_secs(60), loader).unwrap()
    }

    /// Replaces these ranges at once, and compares what is highlighted with a new parse.
    fn edit(&mut self, edits: &[(usize, usize, &str)]) {
        let old = self.text.clone();
        for (start, end, insert) in edits.iter().rev() {
            self.text.remove(*start..*end);
            self.text.insert(*start, insert);
        }
        let input: Vec<_> = edits
            .iter()
            .map(|(start, end, insert)| InputEdit {
                start_byte: *start as u32,
                old_end_byte: *end as u32,
                new_end_byte: (start + insert.len()) as u32,
                start_point: Point::ZERO,
                old_end_point: Point::ZERO,
                new_end_point: Point::ZERO,
            })
            .collect();
        let (old, new) = (old.slice(..), self.text.slice(..));
        let timeout = Duration::from_secs(60);
        self.syntax
            .update(old, new, timeout, &input, self.loader)
            .unwrap();
        let parsed = Self::parse(self.loader, self.language, &self.text);
        assert_eq!(
            self.highlights(&self.syntax),
            self.highlights(&parsed),
            "{edits:?} in {:?}",
            old.to_string()
        );
    }

    fn highlights(&self, syntax: &Syntax) -> Vec<(u32, Vec<Highlight>)> {
        let mut highlighter = Highlighter::new(syntax, self.text.slice(..), self.loader, ..);
        let mut highlights = Vec::new();
        while highlighter.next_event_offset() != u32::MAX {
            let at = highlighter.next_event_offset();
            let (_, active) = highlighter.advance();
            highlights.push((at, active.collect()));
        }
        highlights
    }
}

fn loader_with_scopes() -> Loader {
    let loader = default_lang_loader();
    let scopes = "comment constructor function keyword label markup operator punctuation string \
                  type variable variable.parameter";
    loader.set_scopes(scopes.split_whitespace().map(String::from).collect());
    loader
}

/// What is highlighted after an update is what a new parse of the text has, wherever the edit is
/// and whatever is next to it: one at the start moves all the layers, another goes to every place.
#[test]
fn an_update_highlights_what_a_new_parse_does() {
    let loader = loader_with_scopes();
    for (language, source) in [
        ("svelte", "<p>{t }</p> {#if a }b{/if}\n"),
        (
            "markdown",
            "`a` *b* c\n\n```js\nx: y; \n```\n\n- <b>c</b>\n",
        ),
        (
            "rust",
            "/// a `b` *c*\n/// d\nfn f() { vec![a, b ]; } // TODO: x\n",
        ),
    ] {
        let edited = Edited::new(&loader, language, source);
        for start in 1..=source.len() {
            for (end, insert) in [(start, "x"), (start + 1, ""), (start + 1, " ")] {
                if end <= source.len() {
                    edited.clone().edit(&[(0, 0, "\n"), (start, end, insert)]);
                }
            }
        }
    }
}

/// The code of a doc comment is a piece per line, and so is a macro called in it. A comment in one
/// of its lines is the macro's, and hides nothing of what comes after it.
#[test]
fn a_macro_in_a_doc_comment_has_all_its_lines() {
    let loader = loader_with_scopes();
    let source = "/// ```\n/// println!(\n///     \"{}\", /* TODO */ a,\n///     b\n/// );\n/// ```\nfn f() {}\n";
    let text = Rope::from(source);
    let language = loader.language_for_name("rust").unwrap();
    let syntax = Syntax::new(text.slice(..), language, Duration::from_secs(60), &loader).unwrap();
    let language_at = |what: &str| {
        let at = source.find(what).unwrap() as u32;
        let layer = syntax.layer(syntax.layer_for_byte_range(at, at));
        loader.language(layer.language).config().language_id.clone()
    };
    for what in ["\"{}", "/* TODO", " a,", "b\n"] {
        assert_eq!(language_at(what), "rust-format-args-macro", "{what:?}");
    }
    let todo = source.find("TODO").unwrap();
    let mut edited = Edited::new(&loader, "rust", source);
    edited.edit(&[(todo, todo + 1, "")]);
    edited.edit(&[(todo + 9, todo + 9, "x")]);
}

/// A comment in a comment, both looked into (`TODO`), lies between two pieces of the outer one.
#[test]
fn an_update_keeps_what_is_in_nested_comments() {
    let loader = loader_with_scopes();
    let nested = "/* a /* TODO: b */ lorem ipsum dolor sit amet /* TODO: d */ e */\n";
    let after = "object A {\n  /* TODO: k */\n  val y = 1 // l\n}\n";
    let source = format!("package a\n\n{nested}{after}{after}");
    let lorem = source.find("lorem").unwrap();
    let mut edited = Edited::new(&loader, "scala", &source);
    edited.edit(&[(lorem, lorem + 27, "")]);
    edited.edit(&[(0, 0, "\n")]);
}

/// In a broken text a query may have more matches under way than tree-sitter follows, and leave
/// some out, anywhere. They are back once the text is whole again, not at the next edit near them.
#[test]
fn what_a_query_leaves_out_of_a_broken_text_comes_back() {
    let loader = loader_with_scopes();
    let script = |n: usize| {
        format!(
            "  s{n} = pkgs.writeShellApplication {{\n    name = \"s\";\n    \
             text = ''\n      echo {n}\n    '';\n  }};\n"
        )
    };
    let scripts: String = (0..4).map(script).collect();
    let mut edited = Edited::new(&loader, "nix", &format!("{{ pkgs }}:\n{{\n{scripts}}}\n"));
    let start = "{\n  s0 = pkg";
    let at = edited.text.to_string().find(start).unwrap();
    edited.edit(&[(at, at + start.len(), "")]);
    edited.edit(&[(at, at, start)]);
}

/// The names of a function's parameters are asked for with the function's own, around which an
/// edit is.
#[test]
fn an_update_forgets_the_old_name_of_a_parameter() {
    let loader = loader_with_scopes();
    let function = |name: &str| format!("{name} first second =\n    first + second\n\n");
    let source: String = ["add", "sub", "mul", "div", "rem"].map(function).concat();
    let mut edited = Edited::new(&loader, "gren", &source);
    edited.edit(&[(3, 3, "x")]);
    edited.edit(&[(4, 4, "y")]);
    edited.edit(&[(9, 9, "z")]);
    edited.edit(&[(10, 10, "z")]);
}

/// The grammar of Markdown's emphasis looks ahead for its end, and lost it here when it started
/// from the old tree.
#[test]
fn emphasis_stays_while_its_text_is_typed() {
    let loader = loader_with_scopes();
    let mut edited = Edited::new(&loader, "markdown", " *d*\n```");
    edited.edit(&[(2, 3, "")]);
    edited.edit(&[(2, 2, "{}")]);
    edited.edit(&[(3, 3, "()")]);
}

/// The budget of typing: what a key costs must not come back to the size of the file. Times, but
/// of one run: the trees of the whole file against the median update after a typed character.
#[test]
fn a_key_in_a_big_file_costs_a_small_part_of_its_parse() {
    /// The updates that must fit in a parse of the whole file: more than 60 do, and 3 did when
    /// every key ran the queries over all of it.
    const FIT: u32 = 15;

    let loader = default_lang_loader();
    let scopes = ["variable", "variable.parameter", "function", "type"];
    loader.set_scopes(scopes.map(String::from).to_vec());
    let timeout = Duration::from_secs(60);
    let language = loader.language_for_name("rust").unwrap();

    let mut text = Rope::from(RUST.repeat(300)); // 11,000 lines
    let start = Instant::now();
    let mut syntax = Syntax::new(text.slice(..), language, timeout, &loader).unwrap();
    let whole = start.elapsed();

    // typed in the middle, into the name of a variable
    let at = text.len_bytes() / 2;
    let name = "total";
    let start_byte = at + text.byte_slice(at..).to_string().find(name).unwrap() + name.len();
    let mut updates: Vec<Duration> = (0..15)
        .map(|typed| {
            let old = text.clone();
            let byte = start_byte + typed;
            text.insert_char(text.byte_to_char(byte), 'x');
            let edit = InputEdit {
                start_byte: byte as u32,
                old_end_byte: byte as u32,
                new_end_byte: byte as u32 + 1,
                start_point: Point::ZERO,
                old_end_point: Point::ZERO,
                new_end_point: Point::ZERO,
            };
            let start = Instant::now();
            syntax
                .update(old.slice(..), text.slice(..), timeout, &[edit], &loader)
                .unwrap();
            start.elapsed()
        })
        .collect();
    updates.sort();
    let update = updates[updates.len() / 2];
    println!("the whole file {whole:?}, a key {update:?}");
    assert!(
        update * FIT < whole,
        "a key takes {update:?}, the parse of the whole file {whole:?}"
    );
}

/// The queries compare words with the text (`#eq?`, `#any-of?`): a word that begins in one chunk
/// of the rope and ends in the next is the same word.
#[test]
fn a_word_over_the_end_of_a_chunk_is_found() {
    let loader = loader_with_scopes();
    loader.set_scopes(vec!["variable.builtin".to_string()]);
    let source = "self.x = 1\n".repeat(1000);
    let edited = Edited::new(&loader, "python", &source);
    assert!(edited.text.chunks().count() > 5);
    let found = edited.highlights(&edited.syntax);
    let found = found.iter().filter(|(_, active)| !active.is_empty());
    assert_eq!(found.count(), 1000);
}

/// Parses `text`, which a scanner that goes on for ever at its end never finishes. No time limit of
/// the parser stops one.
fn ends(language: &'static str, text: &'static str) {
    let (done, wait) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        Edited::new(&loader_with_scopes(), language, text);
        done.send(()).unwrap();
    });
    let parsed = wait.recv_timeout(Duration::from_secs(30));
    assert!(
        parsed.is_ok(),
        "the {language} grammar doesn't come to an end"
    );
}

#[test]
fn a_comment_at_the_end_of_a_perl_file_ends() {
    ends("perl", "foo # x");
}

#[test]
fn a_quote_at_the_end_of_a_koto_file_ends() {
    ends("koto", "x =\n  'a");
}

#[test]
fn a_comment_at_the_end_of_a_sourcepawn_macro_ends() {
    ends("sourcepawn", "#define A b /* c");
}
