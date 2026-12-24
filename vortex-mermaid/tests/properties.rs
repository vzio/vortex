//! What holds for any diagram: made at random, and for any text at all.

use std::time::{Duration, Instant};

use vortex_mermaid::{draw, Charset, Ink, Options};

/// Numbers that look random and are the same each time.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, most: usize) -> usize {
        (self.next() % most as u64) as usize
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.below(from.len())]
    }
}

fn options(width: usize, charset: Charset) -> Options {
    Options { width, charset }
}

/// The drawing as a grid of cells; the second cell of a wide character is empty.
fn grid(source: &str, options: &Options) -> Vec<Vec<(String, Ink)>> {
    let drawing = draw(source, options).unwrap_or_else(|error| panic!("{error}\n{source}"));
    let rows: Vec<Vec<(String, Ink)>> = drawing
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .flat_map(|(text, ink)| {
                    text.chars().flat_map(move |c| {
                        let wide = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
                        let blank = (1..wide).map(move |_| (String::new(), *ink));
                        std::iter::once((c.to_string(), *ink)).chain(blank)
                    })
                })
                .collect()
        })
        .collect();
    for row in &rows {
        assert!(
            row.len() <= drawing.width,
            "a row of {} cells in a drawing of {}:\n{}",
            row.len(),
            drawing.width,
            drawing.to_text()
        );
    }
    rows
}

/// The names in `grid`, and the box around each: left, top, right, bottom.
fn boxes(
    grid: &[Vec<(String, Ink)>],
    names: &[String],
    source: &str,
) -> Vec<(usize, usize, usize, usize)> {
    let text: Vec<Vec<char>> = grid
        .iter()
        .map(|row| {
            row.iter()
                .map(|(cell, _)| cell.chars().next().unwrap_or(' '))
                .collect()
        })
        .collect();
    let shown = || -> String {
        text.iter()
            .map(|row| row.iter().collect::<String>() + "\n")
            .collect()
    };
    let at = |x: usize, y: usize| text[y].get(x).copied().unwrap_or(' ');
    names
        .iter()
        .map(|name| {
            let name: Vec<char> = name.chars().collect();
            let found = (0..text.len()).find_map(|y| {
                text[y]
                    .windows(name.len())
                    .position(|cells| cells == name)
                    .map(|x| (x, y))
            });
            let (x, y) = found.unwrap_or_else(|| panic!("no {name:?} in\n{}\n{source}", shown()));
            // the sides of its box, left and right of the name, up and down to the corners
            let left = (0..x).rev().find(|&x| at(x, y) != ' ').unwrap_or(x);
            let right = (x + name.len()..text[y].len()).find(|&x| at(x, y) != ' ');
            let right = right.unwrap_or(x);
            let wrong =
                |what: &str| -> ! { panic!("{name:?} has {what} in\n{}\n{source}", shown()) };
            let reach = |step: isize, corners: [char; 2]| {
                let mut row = y;
                loop {
                    if row != y {
                        if [at(left, row), at(right, row)] == corners {
                            return row;
                        }
                        if (left + 1..right).any(|x| at(x, row) != ' ') {
                            wrong("something in its box");
                        }
                    }
                    if !"│├┤".contains(at(left, row)) || !"│├┤".contains(at(right, row))
                    {
                        wrong("a broken side");
                    }
                    match row.checked_add_signed(step).filter(|&row| row < text.len()) {
                        Some(next) => row = next,
                        None => wrong("no end"),
                    }
                }
            };
            let (top, bottom) = (reach(-1, ['┌', '┐']), reach(1, ['└', '┘']));
            for x in left + 1..right {
                if !"─┬┴".contains(at(x, top)) || !"─┬┴".contains(at(x, bottom)) {
                    wrong("a line through its outline");
                }
            }
            (left, top, right, bottom)
        })
        .collect()
}

fn assert_apart(boxes: &[(usize, usize, usize, usize)], source: &str) {
    for (nth, a) in boxes.iter().enumerate() {
        for b in &boxes[nth + 1..] {
            let apart = a.2 < b.0 || b.2 < a.0 || a.3 < b.1 || b.3 < a.1;
            assert!(apart, "{a:?} and {b:?} overlap\n{source}");
        }
    }
}

/// A flowchart of `nodes` boxes named `n0x`, `n1x` and so on, with groups if `grouped`.
fn flowchart(
    random: &mut Random,
    nodes: usize,
    grouped: bool,
) -> (String, Vec<String>, Vec<String>) {
    let names: Vec<String> = (0..nodes).map(|at| format!("n{at}x")).collect();
    let mut labels = Vec::new();
    let mut source = format!("flowchart {}\n", random.pick(&["TB", "BT", "LR", "RL"]));
    if grouped {
        let mut at = 0;
        let mut depth = 0;
        let mut groups = 0;
        while at < nodes {
            match random.below(6) {
                0 if depth < 3 => {
                    source.push_str(&format!("subgraph g{groups}[title{groups}]\n"));
                    if random.below(3) == 0 {
                        source.push_str(&format!("direction {}\n", random.pick(&["TB", "LR"])));
                    }
                    // (no group is empty)
                    source.push_str(&format!("{}\n", names[at]));
                    at += 1;
                    labels.push(format!("title{groups}"));
                    groups += 1;
                    depth += 1;
                }
                1 if depth > 0 => {
                    source.push_str("end\n");
                    depth -= 1;
                }
                _ => {
                    source.push_str(&format!("{}\n", names[at]));
                    at += 1;
                }
            }
        }
        source.push_str(&"end\n".repeat(depth));
        for _ in 0..random.below(3).min(groups) {
            let group = random.below(groups);
            let node = random.below(nodes);
            source.push_str(&format!("g{group} --> n{node}x\n"));
        }
    }
    for name in &names {
        source.push_str(&format!("{name}\n"));
    }
    for at in 0..random.below(nodes * 2 + 1) {
        let (from, to) = (random.below(nodes), random.below(nodes));
        let arrow = random.pick(&["-->", "---", "-.->", "<-->", "--x", "--o"]);
        let label = if random.below(3) == 0 {
            labels.push(format!("label{at}y"));
            format!("|label{at}y|")
        } else {
            String::new()
        };
        source.push_str(&format!("n{from}x {arrow}{label} n{to}x\n"));
    }
    (source, names, labels)
}

#[test]
fn flowcharts_hold_together() {
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    for round in 0..400 {
        let nodes = 1 + random.below(14);
        let (source, names, labels) = flowchart(&mut random, nodes, round % 2 == 1);
        let options = options([40, 80, 120][round % 3], Charset::Boxes);
        let grid = grid(&source, &options);
        assert_apart(&boxes(&grid, &names, &source), &source);
        let text = draw(&source, &options).unwrap().to_text();
        for label in &labels {
            assert!(
                text.contains(label.as_str()),
                "no {label} in\n{text}\n{source}"
            );
        }
        // the same source is the same drawing
        assert_eq!(text, draw(&source, &options).unwrap().to_text());
    }
}

#[test]
fn sequences_hold_together() {
    let mut random = Random(0x1234_5678_9abc_def1);
    for round in 0..300 {
        let many = 1 + random.below(7);
        let names: Vec<String> = (0..many).map(|at| format!("p{at}x")).collect();
        let mut source = "sequenceDiagram\n".to_string();
        for name in &names {
            source.push_str(&format!("participant {name}\n"));
        }
        let mut labels = Vec::new();
        let mut depth = 0;
        for at in 0..random.below(25) {
            let who = |random: &mut Random| format!("p{}x", random.below(many));
            let (a, b) = (who(&mut random), who(&mut random));
            let label = format!("said{at}y");
            match random.below(10) {
                0 if depth < 4 => {
                    let word = random.pick(&["loop", "alt", "opt", "par", "critical"]);
                    source.push_str(&format!("{word} {label}\n"));
                    depth += 1;
                }
                1 if depth > 0 => {
                    source.push_str("end\n");
                    depth -= 1;
                    continue;
                }
                2 => source.push_str(&format!("Note over {a},{b}: {label}\n")),
                3 => source.push_str(&format!("Note right of {a}: {label}\n")),
                4 => source.push_str(&format!("Note left of {a}: {label}\n")),
                _ => {
                    let arrow = random.pick(&["->>", "-->>", "->", "-x", "-)", "<<->>"]);
                    source.push_str(&format!("{a}{arrow}{b}: {label}\n"));
                }
            }
            labels.push(label);
        }
        source.push_str(&"end\n".repeat(depth));
        let options = options([40, 80, 120][round % 3], Charset::Boxes);
        let grid = grid(&source, &options);
        assert_apart(&boxes(&grid, &names, &source), &source);
        let text = draw(&source, &options).unwrap().to_text();
        for label in &labels {
            assert!(
                text.contains(label.as_str()),
                "no {label} in\n{text}\n{source}"
            );
        }
    }
}

/// Every diagram of the corpus.
fn corpus() -> Vec<String> {
    let mut out = Vec::new();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus");
    let mut kinds: Vec<_> = std::fs::read_dir(root)
        .unwrap()
        .map(|one| one.unwrap().path())
        .collect();
    kinds.sort();
    for kind in kinds.iter().filter(|path| path.is_dir()) {
        let mut files: Vec<_> = std::fs::read_dir(kind)
            .unwrap()
            .map(|one| one.unwrap().path())
            .collect();
        files.sort();
        out.extend(
            files
                .iter()
                .map(|file| std::fs::read_to_string(file).unwrap()),
        );
    }
    out
}

#[test]
fn no_text_breaks_it() {
    let mut random = Random(0xdead_beef_cafe_f00d);
    let corpus = corpus();
    let bits = [
        "\"",
        "[",
        "]",
        "(",
        ")",
        "{",
        "}",
        "-->",
        "->>",
        ":",
        ";",
        "\n",
        " ",
        "%%",
        "end",
        "|",
        "`",
        "é",
        "数",
        "\u{200d}",
        "\t",
        "<br>",
        "&",
        "#",
        "~",
        ",",
        "0",
        "99999999999999999999",
        "-",
        "@{",
        "subgraph",
        "[*]",
        "--",
        "\u{0}",
        "::",
        "class",
        "section",
    ];
    for source in &corpus {
        for _ in 0..12 {
            let mut chars: Vec<char> = source.chars().collect();
            for _ in 0..1 + random.below(6) {
                let at = random.below(chars.len().max(1));
                match random.below(3) {
                    0 => {
                        let to = (at + 1 + random.below(12)).min(chars.len());
                        chars.drain(at.min(to)..to);
                    }
                    1 => {
                        let bit: Vec<char> = random.pick(&bits).chars().collect();
                        let at = at.min(chars.len());
                        chars.splice(at..at, bit);
                    }
                    _ => {
                        // a piece from elsewhere
                        let from = random.below(chars.len().max(1));
                        let to = (from + random.below(30)).min(chars.len());
                        let piece = chars[from.min(to)..to].to_vec();
                        let at = at.min(chars.len());
                        chars.splice(at..at, piece);
                    }
                }
            }
            let text: String = chars.into_iter().collect();
            let start = Instant::now();
            for charset in [Charset::Boxes, Charset::Ascii] {
                let width = 1 + random.below(120);
                if let Ok(drawing) = draw(&text, &options(width, charset)) {
                    for row in &drawing.rows {
                        let wide: usize = row
                            .iter()
                            .map(|(text, _)| unicode_width::UnicodeWidthStr::width(text.as_str()))
                            .sum();
                        assert!(wide <= drawing.width, "{wide} > {}\n{text}", drawing.width);
                    }
                }
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "too slow:\n{text}"
            );
        }
    }
}

#[test]
fn plain_text_has_no_other_characters() {
    for source in corpus() {
        if !source.is_ascii() || source.contains(['&', '#', '\\']) {
            continue;
        }
        if let Ok(drawing) = draw(&source, &options(80, Charset::Ascii)) {
            let text = drawing.to_text();
            assert!(text.is_ascii(), "{text}\n{source}");
        }
    }
}

#[test]
fn large_diagrams_are_drawn_soon_or_not_at_all() {
    let mut random = Random(7);
    let (tree, _, _) = {
        let mut source = "flowchart TD\n".to_string();
        for at in 1..500 {
            source.push_str(&format!(
                "n{}[box {}] --> n{at}[box {at}]\n",
                at / 3,
                at / 3
            ));
        }
        (source, 0, 0)
    };
    let (web, ..) = flowchart(&mut random, 500, false);
    let (groups, ..) = flowchart(&mut random, 500, true);
    let mut chain = "flowchart LR\n".to_string();
    for at in 1..500 {
        chain.push_str(&format!("n{}-- goes to -->n{at}\n", at - 1));
    }
    for (name, source) in [
        ("tree", tree),
        ("web", web),
        ("groups", groups),
        ("chain", chain),
    ] {
        let start = Instant::now();
        let drawn = draw(&source, &options(100, Charset::Boxes));
        let took = start.elapsed();
        println!(
            "{name}: {took:?} {:?}",
            drawn
                .as_ref()
                .map(|one| (one.width, one.rows.len()))
                .map_err(ToString::to_string)
        );
        if let Err(error) = drawn {
            assert!(error.to_string().contains("too "), "{error}");
        }
        // (a build with checks and without optimization is some twenty times slower)
        if !cfg!(debug_assertions) {
            assert!(took < Duration::from_millis(50), "{name} took {took:?}");
        }
    }
}
