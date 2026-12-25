//! The hard cases: what each opens, and which keys are measured in it. A new case is a `Case` in
//! [`cases`]; its data is a function of `generate.rs`.

use std::{path::Path, time::Duration};

use super::generate;
use crate::DynError;

pub type Data = (&'static str, fn(&Path) -> Result<(), DynError>);

const MILLION: Data = ("million", generate::million_files);
const FILES: Data = ("files", generate::many_files);
const COMMITS: Data = ("commits", generate::many_commits);
const CHANGES: Data = ("changes", generate::many_changes);
const DEEP: Data = ("deep", generate::deep_folders);
const RUST: Data = ("rust", generate::rust_repository);
const LARGE: Data = ("large", generate::large_files);
const CURSORS: Data = ("cursors", generate::cursor_lines);
const HEX: Data = ("hex", generate::huge_binary);
const MATCHES: Data = ("matches", generate::many_matches);

/// Keys whose last one is measured. Keys are written as they are, or `<space>`, `<ret>`, `<esc>`,
/// `<pagedown>`, `<C-x>`, `<A-x>`.
#[derive(Clone)]
pub struct Step {
    pub label: String,
    pub keys: String,
    /// Done when this is on the screen, instead of when the output rests.
    pub until: Option<&'static str>,
    /// What the screen must show afterwards, or the row is marked: the step didn't do what it says.
    pub expect: Option<&'static str>,
    pub settle: Duration,
    /// The keys are pressed this often, and the median is reported.
    pub times: usize,
    /// Done when the program has ended.
    pub exit: bool,
}

impl Step {
    fn until(mut self, text: &'static str) -> Self {
        self.until = Some(text);
        self
    }
    fn expect(mut self, text: &'static str) -> Self {
        self.expect = Some(text);
        self
    }
    /// For what answers after a pause, such as a search as you type.
    fn settle(mut self, millis: u64) -> Self {
        self.settle = Duration::from_millis(millis);
        self
    }
    fn times(mut self, times: usize) -> Self {
        self.times = times;
        self
    }
    fn exit(mut self) -> Self {
        self.exit = true;
        self
    }
}

fn step(label: &str, keys: &str) -> Step {
    Step {
        label: label.into(),
        keys: keys.into(),
        until: None,
        expect: None,
        settle: Duration::from_millis(150),
        times: 1,
        exit: false,
    }
}

/// A step for each letter of a query, the last one done when `until` shows.
fn query(label: &str, text: &str, until: Option<&'static str>) -> Vec<Step> {
    let count = text.chars().count();
    text.chars()
        .enumerate()
        .map(|(n, c)| {
            let mut step = step(&format!("{label}: letter {} `{c}`", n + 1), &c.to_string());
            step.settle = Duration::from_millis(600);
            if n + 1 == count {
                step.until = until;
            }
            step
        })
        .collect()
}

pub struct Case {
    pub name: &'static str,
    /// What `--only` selects together: about a minute of measuring.
    pub group: &'static str,
    pub data: Data,
    pub args: Vec<String>,
    /// Added to the configuration.
    pub config: &'static str,
    /// The mode of the language server for Rust; none without.
    pub server: Option<&'static str>,
    /// Files that the steps change: each run works on copies, in a folder of its own.
    pub copies: &'static [&'static str],
    /// On the screen when the program is ready for the first step.
    pub ready: &'static str,
    pub steps: Vec<Step>,
}

fn case(
    group: &'static str,
    name: &'static str,
    data: Data,
    file: &str,
    ready: &'static str,
) -> Case {
    Case {
        name,
        group,
        data,
        args: (!file.is_empty())
            .then(|| file.to_string())
            .into_iter()
            .collect(),
        config: "",
        server: None,
        copies: &[],
        ready,
        steps: Vec::new(),
    }
}

/// Opening, moving, typing, saving and closing a large file.
fn large(
    group: &'static str,
    name: &'static str,
    files: &'static [&'static str],
    marker: &'static str,
) -> Case {
    let mut case = case(group, name, LARGE, "", "");
    case.copies = files;
    case.steps = vec![
        step(":open", &format!(":open {}<ret>", files[0]))
            .until(marker)
            .settle(500),
        step("j", "j"),
        step("l", "l"),
        step("w", "w"),
        step("ge", "ge"),
        step("gg", "gg"),
        step("i (insert)", "i"),
        step("type a letter", "x").times(5),
        step("esc", "<esc>"),
        step(":w", ":w<ret>").until("written").settle(500),
        step(":bc!", ":bc!<ret>").settle(500),
    ];
    case
}

fn lsp(name: &'static str, server: &'static str) -> Case {
    let slow = server == "slow";
    let until = |step: Step, text| if slow { step.until(text) } else { step };
    let mut case = case(name, name, RUST, "main.rs", "rustmarker");
    case.server = Some(server);
    case.copies = &["main.rs"];
    case.steps = vec![
        step("j", "j").times(5),
        until(
            step("space k (hover)", "<space>k").settle(500),
            "BENCHHOVER",
        ),
        step("esc", "<esc>"),
        until(step("gd (definition)", "gd").settle(500), " 501:1"),
        step("gg", "gg"),
        step("o (insert)", "o"),
        step("type a letter", "s").times(3),
        step("`.` (completion)", ".").settle(500),
        step("type with completion asked", "a").times(3),
        step("esc esc", "<esc><esc>"),
        step(":w", ":w<ret>").until("written").settle(500),
        step(":q! (until it ends)", ":q!<ret>").exit(),
    ];
    case
}

pub fn cases() -> Vec<Case> {
    let mut cases = Vec::new();

    let many = |group, name| case(group, name, FILES, "aaa_start.txt", "startmarker");
    let mut picker = many("picker", "200k files picker");
    picker.steps = vec![step("space f", "<space>f").settle(1000)];
    picker.steps.extend(query("file picker", "file42", None));
    picker.steps.extend([
        step("picker esc", "<esc>"),
        step("space ' (reopen)", "<space>'")
            .expect("file42")
            .settle(1000),
        step("picker esc again", "<esc>"),
    ]);
    cases.push(picker);

    let mut tree = many("tree", "200k files tree");
    tree.steps = vec![
        step("space e (tree)", "<space>e")
            .expect("aaa_big/")
            .settle(1000),
        step("tree j", "j"),
        step("tree k", "k"),
        step("tree l (expand 50,000)", "l")
            .until("big00000")
            .settle(1000),
        step("tree j in 50,000", "j").times(5),
        step("tree pagedown", "<pagedown>"),
        step("tree ge", "ge"),
        step("tree gg", "gg"),
        step("tree q", "q"),
        step(":open in 50,000", ":open aaa_big/").settle(1000),
    ];
    tree.steps.extend(query(":open in 50,000", "big250", None));
    tree.steps.extend([
        step(":open in 50,000: the rest", "00.txt<ret>").settle(500),
        step("space E (reveal)", "<space>E")
            .expect(">     big25000.txt")
            .settle(1000),
        step("tree j after reveal", "j"),
        step("tree q", "q"),
    ]);
    cases.push(tree);

    let mut filter = many("tree-filter", "200k files tree filter");
    filter.steps = vec![
        step("space e (tree)", "<space>e").settle(1000),
        step("s (filter)", "s").settle(1000),
    ];
    filter.steps.extend(query("tree filter", "file42", None));
    filter.steps.extend([
        step("filter esc (normal mode)", "<esc>").settle(500),
        step("j in filtered tree", "j"),
        step("filter esc (clear)", "<esc>").settle(1000),
        step("tree q", "q").settle(500),
    ]);
    cases.push(filter);

    let mut search = many("search", "200k files search");
    search.steps = vec![step("space / (search)", "<space>/").settle(1000)];
    search
        .steps
        .extend(query("global search", "zzneedle", None));
    search.steps.extend([
        step("search esc", "<esc>")
            .expect("startmarker")
            .settle(500),
        step("space g (changed files)", "<space>g")
            .expect("file001.rs")
            .settle(2000),
        step("changed files tab", "<tab>"),
        step("changed files esc", "<esc>"),
    ]);
    cases.push(search);

    let mut million = case(
        "million",
        "1.1M files picker",
        MILLION,
        "aaa_start.txt",
        "startmarker",
    );
    million.steps = vec![step("space f (until all listed)", "<space>f")
        .until("1100001/1100001")
        .settle(1000)];
    million.steps.extend(query("file picker", "file42", None));
    million.steps.extend([
        step("picker esc", "<esc>").settle(500),
        step("space ' (reopen)", "<space>'")
            .expect("file42")
            .settle(1000),
        step("picker esc again", "<esc>").settle(500),
    ]);
    cases.push(million);

    let mut commits = case("git", "50k commits", COMMITS, "f00.txt", "version");
    commits.steps = vec![
        step("space l (log)", "<space>l")
            .until("number 49999")
            .settle(1000),
        step("log j", "j").times(5),
        step("log pagedown", "<pagedown>"),
        step("log ge", "ge").until("number 00000").settle(500),
        step("log gg", "gg").settle(500),
        step("log s (filter)", "s"),
    ];
    commits
        .steps
        .extend(query("log filter", "04242", Some("number 04242")));
    commits
        .steps
        .extend([step("filter esc", "<esc>"), step("log q", "q").settle(500)]);
    cases.push(commits);

    let mut changes = case(
        "changes",
        "5k modified files",
        CHANGES,
        "m0000.txt",
        "changed",
    );
    changes.steps = vec![
        step("space l (log)", "<space>l")
            .until("Uncommitted")
            .settle(1000),
        step("ret (uncommitted changes)", "<ret>")
            .until("5000/5000")
            .settle(1000),
        step("changes j", "j").times(5),
        step("changes pagedown", "<pagedown>"),
        step("changes ge", "ge").until("m4999.txt").settle(500),
        step("changes gg", "gg").settle(500),
        step("changes q", "q").settle(500),
        step("log q", "q").settle(500),
        step("space g (changed files)", "<space>g")
            .until("m0003.txt")
            .settle(1000),
        step("changed files tab", "<tab>"),
        step("changed files esc", "<esc>"),
    ];
    cases.push(changes);

    let mut deep = case("small", "60 folders deep", DEEP, "", "");
    deep.args = vec![generate::deep_path()];
    deep.ready = "the leaf";
    deep.steps = vec![
        step("space E (reveal)", "<space>E").settle(1000),
        step("tree k", "k"),
        step("tree j", "j"),
        step("tree q", "q"),
    ];
    cases.push(deep);

    let mut rust = case("rust", "rust 20k lines", RUST, "main.rs", "rustmarker");
    rust.config = "[editor.soft-wrap]\nenable = true\n[editor.inline-blame]\nenable = true\n";
    let typing = |place: &str| {
        vec![
            step(&format!("i ({place})"), "i"),
            step(&format!("type a letter ({place})"), "x").times(8),
            step(&format!("ret ({place})"), "<ret>").times(3),
            step("esc", "<esc>"),
            step(&format!("u ({place})"), "u").settle(500),
        ]
    };
    rust.steps = vec![step("j", "j").times(5)];
    rust.steps.extend(typing("top"));
    rust.steps
        .push(step("10000gg", "10000gg").until(" 10000:").settle(500));
    rust.steps.extend(typing("middle"));
    rust.steps.push(step("/", "/"));
    rust.steps.extend(query("search", "weigh", None));
    rust.steps.extend([
        step("search ret", "<ret>"),
        step("n", "n").times(5),
        step("pagedown", "<pagedown>").times(5),
        step("ge", "ge").settle(500),
        step("gg", "gg").settle(500),
        step("% (select all)", "%").settle(500),
        step("> (indent all)", ">").settle(1000),
        step("u (undo indent)", "u").settle(1000),
    ]);
    cases.push(rust);

    let mut all = case("rust", "rust 20k all on", RUST, "main.rs", "rustmarker");
    all.server = Some("hints");
    all.config = "[editor.soft-wrap]\nenable = true\n[editor.inline-blame]\nenable = true\n\
                  [editor.lsp]\ndisplay-inlay-hints = true\n";
    all.steps = vec![
        step("j (blame follows)", "j")
            .expect("hint:")
            .settle(700)
            .times(5),
        step("10000gg", "10000gg").expect("hint:").settle(700),
        step("j (blame follows, middle)", "j")
            .expect("Bench")
            .settle(700)
            .times(5),
        step("i", "i"),
        step("type a letter", "x").expect("hint:").times(8),
        step("ret", "<ret>").times(3),
        step("esc", "<esc>"),
        step("u (undo)", "u").settle(500),
        step("pagedown", "<pagedown>").expect("hint:").times(5),
    ];
    cases.push(all);

    let mut diagnostics = case(
        "diagnostics",
        "lsp 5k diagnostics",
        RUST,
        "main.rs",
        "rustmarker",
    );
    diagnostics.server = Some("fast");
    diagnostics.copies = &["main.rs"];
    diagnostics.config = "[editor.lsp]\ndisplay-inlay-hints = true\n";
    diagnostics.steps = vec![
        step("j", "j").times(5),
        step("i", "i"),
        step("type a letter", "x").times(8),
        step("esc", "<esc>"),
        step("j after typing", "j"),
        step("pagedown", "<pagedown>").times(3),
        step("space d (diagnostics)", "<space>d")
            .until("benchdiag 0 ")
            .settle(1000),
        step("picker tab", "<tab>").times(3),
    ];
    diagnostics
        .steps
        .extend(query("diagnostics filter", "4999", None));
    diagnostics.steps.push(step("picker esc", "<esc>"));
    cases.push(diagnostics);

    cases.push(lsp("lsp 10 s answers", "slow"));
    cases.push(lsp("lsp never answers", "never"));
    let mut noinit = case(
        "lsp never initializes",
        "lsp never initializes",
        RUST,
        "main.rs",
        "rustmarker",
    );
    noinit.server = Some("noinit");
    noinit.copies = &["main.rs"];
    noinit.steps = vec![
        step("j", "j").times(5),
        step("space k (hover)", "<space>k").settle(500),
        step("o (insert)", "o"),
        step("type a letter", "s").times(3),
        step("esc", "<esc>"),
        step(":w", ":w<ret>").until("written").settle(500),
        step(":q! (until it ends)", ":q!<ret>").exit(),
    ];
    cases.push(noinit);

    cases.push(large(
        "large",
        "1M lines",
        &["million.txt"],
        "millionmarker",
    ));
    cases.push(large(
        "text-100mb",
        "100 MB text",
        &["plain.txt"],
        "plainmarker",
    ));
    cases.push(large("log", "100 MB .rs log", &["log.rs"], "logmarker"));
    cases.push(large(
        "line",
        "10 MB line .txt",
        &["line.txt"],
        "linemarker",
    ));
    cases.push(large(
        "json",
        "10 MB line .json",
        &["line.json"],
        "linemarker",
    ));

    let mut cursors = case("small", "10k cursors", CURSORS, "cursors.txt", "row 0 of");
    cursors.copies = &["cursors.txt"];
    cursors.steps = vec![
        step("%", "%"),
        step("A-s (split lines)", "<A-s>").settle(500),
        step("i", "i"),
        step("type a letter", "x").times(5),
        step("esc", "<esc>"),
        step("j", "j"),
        step("w", "w"),
        step("u (undo typing)", "u").settle(500),
    ];
    cases.push(cursors);

    let mut hex = case("hex", "hex 4 GiB", HEX, "huge.bin", "0x00000000");
    hex.steps = vec![
        step("G offset ret", "G0x80000000<ret>").until("0x80000000"),
        step("ge", "ge").until("0xffffffe0"),
        step("gg", "gg").until("0x00000000"),
        step("/ pattern ret (reads 4 GiB)", "/\"NEEDLEXYZ\"<ret>")
            .until("0xFFFFFFF0")
            .settle(1000),
        step("gg after search", "gg").until("0x00000000"),
        step("pagedown", "<pagedown>").times(5),
    ];
    cases.push(hex);

    let mut matches = case("matches", "1.5M matches", MATCHES, "aaa.txt", "startmarker");
    matches.steps = vec![step("space /", "<space>/").settle(1000)];
    matches
        .steps
        .extend(query("global search", "needle", Some("1500000")));
    matches
        .steps
        .extend(query("filter path", "%path m149", None));
    matches.steps.extend([
        step("picker tab", "<tab>").times(3),
        step("picker esc", "<esc>").settle(1000),
        step("space ' (reopen)", "<space>'").settle(1000),
        step("picker esc again", "<esc>").settle(1000),
    ]);
    cases.push(matches);

    cases
}

/// A feature that is opened and closed, to see what memory it keeps.
pub struct Feature {
    pub name: &'static str,
    pub data: Data,
    pub file: &'static str,
    pub ready: &'static str,
    pub open: Step,
    pub close: Step,
}

pub fn features() -> Vec<Feature> {
    let feature = |name, data, file, ready, open: Step, close: &str| Feature {
        name,
        data,
        file,
        ready,
        open: open.settle(1000),
        close: step("close", close).settle(500),
    };
    let files = |name, open: &str, close| {
        let open = step("open", open);
        feature(name, FILES, "aaa_start.txt", "startmarker", open, close)
    };
    vec![
        files("file tree", "<space>e", "q"),
        files("file picker", "<space>f", "<esc>"),
        files("global search", "<space>/zzneedle", "<esc>"),
        feature(
            "commit log",
            COMMITS,
            "f00.txt",
            "version",
            step("open", "<space>l").until("number 49999"),
            "q",
        ),
        feature(
            "uncommitted changes",
            CHANGES,
            "m0000.txt",
            "changed",
            step("open", "<space>l<ret>").until("5000/5000"),
            "qq",
        ),
        feature(
            "hex view",
            HEX,
            "",
            "",
            step("open", ":open huge.bin<ret>").until("0x00000000"),
            ":bc!<ret>",
        ),
        feature(
            "100 MB file",
            LARGE,
            "",
            "",
            step("open", ":open plain.txt<ret>").until("plainmarker"),
            ":bc!<ret>",
        ),
        feature(
            "symbol picker",
            RUST,
            "main.rs",
            "rustmarker",
            step("open", "<space>s").until("Record0"),
            "<esc>",
        ),
    ]
}
