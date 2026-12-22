//! An update of the syntax trees looks only where an edit changed them: after each of many random
//! edits, what it kept of the injections and the locals has to be what the queries find when they
//! run over all of the new trees.

use std::time::{Duration, Instant};

use tree_house::{
    tree_sitter::{InputEdit, Point},
    Syntax,
};
use vortex_core::{config::default_lang_loader, syntax::Loader, Rope, RopeSlice};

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
        let mut rope = Rope::from(source);
        // In one piece: the predicates of the queries (`#eq?`) don't find a word that is in two
        // chunks of a rope, and where these end isn't the same from one edit to the next.
        let mut text = source.to_string();
        let mut syntax =
            Syntax::new(RopeSlice::from(&*text), language_id, timeout, loader).unwrap();
        let mut at = random.below(rope.len_chars());
        for step in 0..60 {
            let edits = edit(&mut rope, &mut at, &mut random);
            let before = std::mem::replace(&mut text, rope.to_string());
            let (old, new) = (RopeSlice::from(&*before), RopeSlice::from(&*text));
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
    ] {
        check(&loader, language, source);
    }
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
