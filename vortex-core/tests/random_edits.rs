//! Random edits of files in every language: after each one, the updated syntax trees have the
//! injections and the highlights of a new parse (see docs/development/testing.md).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tree_house::{
    highlighter::{Highlight, Highlighter},
    tree_sitter::{InputEdit, Node, Point},
    Language, Layer, Syntax,
};
use vortex_core::{config::default_lang_loader, syntax::Loader, Rope};

/// No layer is given up for being slow, or a run would depend on the machine.
const TIMEOUT: Duration = Duration::from_secs(60);

/// Files with languages inside others, which the ones of the other tests have few of.
const NESTED: [(&str, &str, &str); 3] = [
    ("nested.md", "markdown", MARKDOWN),
    ("nested.html", "html", HTML),
    ("nested.nix", "nix", NIX),
];

const MARKDOWN: &str = r##"---
title: A page
tags: [a, b]
---

# A page with *code* and `more`

Some **bold** text with a [link](https://example.com "title") and <b>HTML</b>.

```rust
/// Doubled, as `x * 2`.
fn twice(x: u32) -> u32 { println!("{x:?} é"); x * 2 } // TODO: thrice
```

- an item
  - and one with <i>more *HTML*</i>
  ```js
  const re = /a+/g; html`<p>${re}</p>`;
  ```

> quoted `code`
> ```sh
> echo "$HOME" | awk '{ print $1 }'
> ```

| a | b |
|---|---|
| 1 | `2` 日本 |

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
    // greets, TODO: in é
    function greet(name) { return `Hello ${name}!`; }
    const re = /^a+$/g;
  </script>
</head>
<body style="color: red" onclick="greet('you')">
  <p>Text &amp; more</p>
  <!-- FIXME: a comment -->
  <script type="module">import a from "a"; a(1);</script>
</body>
</html>
"##;

const NIX: &str = r##"{ pkgs, lib }:
let
  script = /* bash */ ''
    set -e
    for f in ${lib.concatStringsSep " " [ "a" "b" ]}; do echo "$f" | sed 's/a+/b/'; done
  '';
  page = /* html */ ''
    <p style="color: red">${script}</p><script>let x = 1;</script>
  '';
in
{
  # TODO: more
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
    "1",
    " ",
    "  ",
    "\t",
    "\n",
    "\r\n",
    "(",
    ")",
    "{",
    "}",
    "[",
    "]",
    "<",
    ">",
    "\"",
    "'",
    "`",
    ";",
    ":",
    "=",
    "#",
    "$",
    "%",
    "\\",
    "/",
    "//",
    "--",
    "/*",
    "*/",
    "''",
    "${",
    "```",
    "```rust\n",
    "<script>",
    "</script>",
    "<!--",
    "-->",
    "é",
    "日本",
    "e\u{301}",
    "TODO: x",
    "- item\n",
    "**b**",
    "if x {\n",
    "end\n",
    "\"\"\"",
];

/// One replacement: characters of the text before it, and what is put there.
#[derive(Clone, Debug, PartialEq)]
struct Change {
    start: usize,
    end: usize,
    insert: String,
}

/// Changes made at once, sorted, that don't touch each other.
type Step = Vec<Change>;

/// Numbers without a pattern, the same in every run.
struct Random(u64);

impl Random {
    fn new(seed: u64) -> Self {
        let mut random = Self(0x9e37_79b9_7f4a_7c15 ^ (seed.wrapping_add(1) << 32));
        random.below(1);
        random
    }

    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit.max(1) as u64) as usize
    }
}

/// Changes in one to three places, most often where the last ones were.
fn random_step(text: &Rope, at: &mut usize, random: &mut Random) -> Step {
    let len = text.len_chars();
    let places = if random.below(6) == 0 { 3 } else { 1 };
    let mut step = Step::new();
    for _ in 0..places {
        if places > 1 || random.below(5) == 0 {
            *at = random.below(len + 1);
        }
        let start = (*at).min(len);
        let deleted = match random.below(12) {
            0..=6 => 0,
            7..=9 => 1 + random.below(4),
            10 => random.below(80),
            _ => random.below(len),
        };
        let end = (start + deleted).min(len);
        let insert = if deleted > 0 && random.below(3) > 0 {
            String::new()
        } else if random.below(8) == 0 {
            // a piece of the text itself
            let from = random.below(len + 1);
            let to = (from + random.below(60)).min(len);
            text.slice(from..to).to_string()
        } else {
            SNIPPETS[random.below(SNIPPETS.len())].to_string()
        };
        if start < end || !insert.is_empty() {
            step.push(Change { start, end, insert });
        }
    }
    step.sort_by_key(|change| change.start);
    step.dedup_by(|next, last| next.start <= last.end);
    if let Some(change) = step.first() {
        *at = change.start + change.insert.chars().count();
    }
    step
}

/// Makes the changes of `step` that are still in the text.
fn apply(text: &mut Rope, step: &Step) -> Vec<InputEdit> {
    let len = text.len_chars();
    let step: Vec<_> = step
        .iter()
        .filter(|change| change.start <= len)
        .map(|change| (change.start, change.end.min(len), change.insert.as_str()))
        .collect();
    let edits = step.iter().map(|&(start, end, insert)| {
        let start = text.char_to_byte(start) as u32;
        InputEdit {
            start_byte: start,
            old_end_byte: text.char_to_byte(end) as u32,
            new_end_byte: start + insert.len() as u32,
            start_point: Point::ZERO,
            old_end_point: Point::ZERO,
            new_end_point: Point::ZERO,
        }
    });
    let edits = edits.collect();
    for (start, end, insert) in step.into_iter().rev() {
        text.remove(start..end);
        text.insert(start, insert);
    }
    edits
}

fn highlights(syntax: &Syntax, text: &Rope, loader: &Loader) -> Vec<(u32, Vec<Highlight>)> {
    let mut highlighter = Highlighter::new(syntax, text.slice(..), loader, ..);
    let mut highlights: Vec<(u32, Vec<Highlight>)> = Vec::new();
    while highlighter.next_event_offset() != u32::MAX {
        let at = highlighter.next_event_offset();
        let (_, active) = highlighter.advance();
        let active: Vec<_> = active.collect();
        if highlights.last().is_some_and(|(last, _)| *last == at) {
            highlights.pop();
        }
        // where a layer begins and ends without changing anything doesn't show
        if highlights.last().map_or(&[][..], |(_, active)| active) != active {
            highlights.push((at, active));
        }
    }
    highlights
}

/// A layer: its language, the ranges it is injected in, and its tree.
type Shape = (Language, Vec<std::ops::Range<u32>>, String);

fn shapes(syntax: &Syntax) -> Vec<Shape> {
    fn dump(node: Node, out: &mut String) {
        let range = node.byte_range();
        *out += &format!("({} {}-{}", node.kind(), range.start, range.end);
        for i in 0..node.child_count() {
            dump(node.child(i).unwrap(), out);
        }
        out.push(')');
    }
    let mut layers: Vec<(Layer, Shape)> = Vec::new();
    let mut todo = vec![(syntax.root(), 0..u32::MAX)];
    while let Some((layer, range)) = todo.pop() {
        if let Some((_, known)) = layers.iter_mut().find(|(known, _)| *known == layer) {
            known.1.push(range);
            continue;
        }
        let data = syntax.layer(layer);
        let mut tree = String::new();
        if let Some(parsed) = data.tree() {
            dump(parsed.root_node(), &mut tree);
        }
        layers.push((layer, (data.language, vec![range], tree)));
        let injections = data.injections_at_byte_idx(0);
        todo.extend(injections.map(|injection| (injection.layer, injection.range.clone())));
    }
    let mut shapes: Vec<_> = layers.into_iter().map(|(_, shape)| shape).collect();
    for shape in &mut shapes {
        shape.1.sort_by_key(|range| range.start);
    }
    shapes.sort_by_key(|(language, ranges, _)| (*language, ranges[0].start, ranges[0].end));
    shapes
}

/// Whether tree-sitter itself made another tree of the same text by updating it than by parsing
/// it: nothing above it can put that right.
fn parsed_otherwise(updated: &Syntax, parsed: &Syntax) -> bool {
    let parsed = shapes(parsed);
    shapes(updated).iter().any(|(language, ranges, tree)| {
        parsed
            .iter()
            .any(|(other, places, new)| language == other && ranges == places && tree != new)
    })
}

/// What a run of `steps` over `source` breaks, and at which step. `other_trees` counts where
/// tree-sitter's own trees differ, or its queries give matches up.
fn play(
    loader: &Loader,
    language: Language,
    source: &str,
    steps: &[Step],
    other_trees: &mut usize,
) -> Option<(usize, String)> {
    let mut text = Rope::from(source);
    let mut syntax = Syntax::new(text.slice(..), language, TIMEOUT, loader).ok()?;
    for (i, step) in steps.iter().enumerate() {
        let old = text.clone();
        let edits = apply(&mut text, step);
        let updated = syntax.update(old.slice(..), text.slice(..), TIMEOUT, &edits, loader);
        if let Err(err) = updated {
            return Some((i, format!("the update failed: {err}")));
        }
        if let Some(stale) = syntax.stale(text.slice(..), loader) {
            return Some((i, stale));
        }
        let parsed = Syntax::new(text.slice(..), language, TIMEOUT, loader).unwrap();
        let is = highlights(&syntax, &text, loader);
        let should = highlights(&parsed, &text, loader);
        if is != should {
            if parsed.gave_up() || syntax.gave_up() || parsed_otherwise(&syntax, &parsed) {
                *other_trees += 1;
                // go on from the trees of the new parse
                syntax = parsed;
                continue;
            }
            let first = is.iter().zip(&should).position(|(is, should)| is != should);
            let first = first.unwrap_or(is.len().min(should.len()));
            return Some((
                i,
                format!(
                    "highlights: {:?}, not {:?}",
                    is.get(first),
                    should.get(first)
                ),
            ));
        }
    }
    None
}

/// The shortest steps and text found that still fail.
fn shrink(
    loader: &Loader,
    language: Language,
    source: &str,
    steps: Vec<Step>,
) -> (String, Vec<Step>, String) {
    let fails = |source: &str, steps: &[Step]| play(loader, language, source, steps, &mut 0);
    let mut source = source.to_string();
    let mut steps = steps;
    let started = Instant::now();
    loop {
        let before = (source.len(), steps.clone());
        // all but the last step into the text
        for merged in (1..steps.len()).rev() {
            let mut text = Rope::from(source.as_str());
            for step in &steps[..merged] {
                apply(&mut text, step);
            }
            let text = text.to_string();
            if fails(&text, &steps[merged..]).is_some() {
                source = text;
                steps.drain(..merged);
                break;
            }
        }
        for i in (0..steps.len()).rev() {
            let mut fewer = steps.clone();
            fewer.remove(i);
            if fails(&source, &fewer).is_some() {
                steps = fewer;
                continue;
            }
            for change in (0..steps[i].len()).rev() {
                let mut fewer = steps.clone();
                fewer[i].remove(change);
                if fails(&source, &fewer).is_some() {
                    steps = fewer;
                }
            }
        }
        // pieces of the text, smaller and smaller, the changes moved with what is left
        let mut size = source.chars().count().div_ceil(2);
        while size > 0 && started.elapsed() < Duration::from_secs(60) {
            let mut start = 0;
            while start < source.chars().count() {
                let end = start + size;
                let without: String = source
                    .chars()
                    .enumerate()
                    .filter(|(i, _)| *i < start || *i >= end)
                    .map(|(_, char)| char)
                    .collect();
                let place = |at: usize| match at {
                    at if at >= end => at - size,
                    at => at.min(start),
                };
                let mut moved = steps.clone();
                for change in &mut moved[0] {
                    (change.start, change.end) = (place(change.start), place(change.end));
                }
                let one = moved.len() == 1;
                if one && fails(&without, &moved).is_some() {
                    (source, steps) = (without, moved);
                } else {
                    start += size;
                }
            }
            size /= 2;
        }
        if before == (source.len(), steps.clone()) || started.elapsed() > Duration::from_secs(60) {
            break;
        }
    }
    let why = fails(&source, &steps).map_or(String::new(), |(_, why)| why);
    (source, steps, why)
}

/// The files to edit: their name, language and text.
fn files(loader: &Loader) -> Vec<(String, Language, String)> {
    fn walk(dir: &Path, found: &mut Vec<PathBuf>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        entries.sort();
        for path in entries {
            match path.is_dir() {
                true => walk(&path, found),
                false => found.push(path),
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    for (name, language, text) in NESTED {
        let language = loader.language_for_name(language).unwrap();
        files.push((name.to_string(), language, text.to_string()));
    }
    for dir in ["tests/indent", "tests/query/highlights"] {
        let mut found = Vec::new();
        walk(&root.join(dir), &mut found);
        for path in found {
            let name = path.strip_prefix(root).unwrap().display().to_string();
            // the directory of a highlight test is its language
            let parent = path.parent().and_then(Path::file_name).unwrap();
            let language = loader
                .language_for_name(parent.to_string_lossy())
                .or_else(|| loader.language_for_filename(&path));
            if let (Some(language), Ok(text)) = (language, std::fs::read_to_string(&path)) {
                files.push((name, language, text));
            }
        }
    }
    files
}

fn number(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.parse().ok()
}

/// Edits the files that `which` takes, and says what broke, in its shortest form.
fn check(seeds: std::ops::Range<u64>, steps: usize, which: impl Fn(&str) -> bool) {
    let loader = default_lang_loader();
    let scopes =
        "attribute comment constant constructor diff function keyword label markup module \
                  namespace operator punctuation special string tag type variable \
                  variable.builtin variable.parameter variable.other.member";
    loader.set_scopes(scopes.split_whitespace().map(String::from).collect());
    let started = Instant::now();
    let (mut edits, mut other_trees, mut failures) = (0, 0, Vec::new());
    for (name, language, source) in files(&loader) {
        // a grammar that isn't built has nothing to update
        if !which(&name)
            || Syntax::new(Rope::from("").slice(..), language, TIMEOUT, &loader).is_err()
        {
            continue;
        }
        for seed in seeds.clone() {
            let mut random = Random::new(seed);
            let mut text = Rope::from(source.as_str());
            let mut at = random.below(text.len_chars());
            let steps: Vec<_> = (0..steps)
                .map(|_| {
                    let step = random_step(&text, &mut at, &mut random);
                    apply(&mut text, &step);
                    step
                })
                .collect();
            edits += steps.len();
            let broken = play(&loader, language, &source, &steps, &mut other_trees);
            if let Some((step, _)) = broken {
                let steps = steps[..=step].to_vec();
                let (source, steps, why) = shrink(&loader, language, &source, steps);
                let failure = format!("{name}, seed {seed}: {why}\n{steps:?}\nin {source:?}");
                println!("{failure}");
                failures.push(failure);
                break;
            }
        }
    }
    println!(
        "{edits} edits in {:?}, {other_trees} where tree-sitter itself differs, {} failures",
        started.elapsed(),
        failures.len()
    );
    assert!(edits > 0, "no grammar is built");
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// The files with languages in others, and a few of the rest.
#[test]
fn a_few_random_edits() {
    check(0..1, 40, |name| name.starts_with("nested"));
    let sample = ["c.c", "go.go", "javascript", "php", "python", "vue"];
    check(1..2, 12, |name| {
        sample.iter().any(|part| name.contains(part))
    });
}

#[test]
#[ignore = "long: every file, see docs/development/testing.md"]
fn random_edits_of_every_language() {
    let seeds = match (number("RANDOM_SEED"), number("RANDOM_SEEDS")) {
        (Some(seed), seeds) => seed..seed + seeds.unwrap_or(1),
        (None, seeds) => 0..seeds.unwrap_or(5),
    };
    let file = std::env::var("RANDOM_FILE").unwrap_or_default();
    let steps = number("RANDOM_STEPS").unwrap_or(40) as usize;
    check(seeds, steps, |name| name.contains(&file));
}
