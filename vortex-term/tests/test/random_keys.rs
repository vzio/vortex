//! Random keys and commands in the whole editor, on generated files (see
//! docs/development/testing.md). After each step the selections are in the text and on whole
//! characters; at the end undoing everything gives the original text, redoing it the last one with
//! its bookmarks, a save writes it, and the syntax tree highlights what a new parse does. Another
//! program creates and changes the file between the keys: a save without `!` leaves what it wrote.

use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc::RecvTimeoutError, Mutex};
use std::time::{Duration, Instant, SystemTime};

use termina::event::{Event, KeyEvent};
use tokio_stream::wrappers::UnboundedReceiverStream;
use vortex_core::{syntax::Loader, Syntax};
use vortex_stdx::rope::RopeSliceExt;
use vortex_term::application::Application;
use vortex_view::{doc_mut, document::Mode, input::parse_macro, view_mut, Document};

use super::helpers::{test_config, AppBuilder};

/// After how long a case that doesn't end is given up. One that waits is stopped before (see `run`).
const HANGS: Duration = Duration::from_secs(120);

/// What isn't typed but happens between the keys, written as keys no command has, so that a failure
/// is one text to replay: another program writes the file, ...
const OTHERS_ADD: &str = "<F21>";
const OTHERS_REPLACE: &str = "<F22>";
/// ... with what the buffer has, and the terminal has the focus again.
const OTHERS_AGREE: &str = "<F23>";
const FOCUS: &str = "<F24>";
const OUTSIDE: [&str; 6] = [
    OTHERS_ADD,
    OTHERS_ADD,
    OTHERS_REPLACE,
    OTHERS_AGREE,
    FOCUS,
    FOCUS,
];

/// A file and the keys typed in it.
#[derive(Clone, Debug, PartialEq)]
struct Case {
    /// The name of the file: its extension is the language. `new` doesn't exist.
    name: String,
    text: String,
    soft_wrap: bool,
    keys: Vec<String>,
}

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

    fn one<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.below(of.len())]
    }
}

/// The commands of the default keys that aren't typed: other screens, other files, programs and
/// what lasts longer than the text. A part of a name leaves out every command that has it.
const LEFT_OUT: &[&str] = &[
    "buffer",
    "clipboard",
    "code_action",
    "codex",
    "command_mode",
    "command_palette",
    "commit_picker",
    "completion",
    "debug",
    "declaration",
    "definition",
    "diag",
    "diff_view",
    "dynamic",
    "earlier",
    "explorer",
    "folio",
    "format_selections",
    "goto_file_hsplit",
    "goto_file_vsplit",
    "goto_last_modified",
    "goto_reference",
    "history",
    "hover",
    "implementation",
    "inline_blame",
    "later",
    "line_history",
    "macro",
    "markdown_view",
    "picker",
    "rename_symbol",
    "rerun",
    "search_symbol",
    "select_references",
    "split_new",
    "suspend",
    "terminal",
    "type_definition",
    "yank_place",
];

const REGEXES: [&str; 10] = [
    "a", "\\w+", ".", "^", "$", "\\s", "[a-m]+", "\\n", "é|日", "x*",
];

const PIPES: [&str; 6] = [
    "cat",
    "tr a-z A-Z",
    "echo x",
    "false",
    "printf 'a\\nb'",
    "wc -c",
];

const TYPED: [&str; 15] = [
    "sort",
    "reflow 20",
    "indent-style 4",
    "indent-style t",
    "line-ending crlf",
    "line-ending lf",
    "reload!",
    "write!",
    "write",
    "write",
    "update",
    "yank-join",
    "set soft-wrap.enable true",
    "tree-sitter-scopes",
    "goto 3",
];

const INSERTED: [&str; 34] = [
    "a",
    "b",
    "x ",
    "word",
    "é",
    "日本",
    "e\u{301}",
    "\u{200d}",
    "👩\u{200d}💻",
    "(",
    ")",
    "{",
    "}",
    "\"",
    "'",
    "`",
    "<space>",
    "- ",
    "// ",
    "#",
    "<ret>",
    "<ret>",
    "<tab>",
    "<S-tab>",
    "<backspace>",
    "<backspace>",
    "<del>",
    "<C-w>",
    "<A-d>",
    "<C-u>",
    "<C-k>",
    "<C-s>",
    "<left>",
    "<down>",
];

/// The keys to choose from: each command of the normal mode, once per way to type it.
struct Keys {
    commands: Vec<(String, String)>,
}

impl Keys {
    fn new() -> Self {
        let map = vortex_term::keymap::default();
        let mut commands = Vec::new();
        for (name, bindings) in map[&Mode::Normal].reverse_map() {
            if LEFT_OUT.iter().any(|part| name.contains(part)) || name == "goto_file" {
                continue;
            }
            for keys in bindings {
                let keys: String = keys.iter().map(|key| key.key_sequence_format()).collect();
                // the sticky modes take the keys after them (see `step`)
                if !keys.starts_with(['Z', 'M']) && !keys.starts_with("<space>w") {
                    commands.push((name.clone(), keys));
                }
            }
        }
        commands.sort();
        assert!(commands.len() > 100);
        Self { commands }
    }

    /// One step: a command with what it asks for, or some text typed.
    fn step(&self, random: &mut Random) -> String {
        let insert = |random: &mut Random| {
            let typed = 1 + random.below(5);
            (0..typed)
                .map(|_| *random.one(&INSERTED))
                .collect::<String>()
        };
        match random.below(24) {
            0..=2 => {
                let enter = random.one(&["i", "a", "I", "A", "o", "O", "c"]);
                return format!("{enter}{}<esc>", insert(random));
            }
            3 => return format!(":{}<ret>", random.one(&TYPED).replace(' ', "<space>")),
            4 => {
                // several cursors
                return random
                    .one(&[
                        "%s\\w+<ret>",
                        "%<A-s>",
                        "CC",
                        "%s.<ret>",
                        "xs[a-z]<ret>",
                        "%S\\s<ret>",
                    ])
                    .to_string();
            }
            // lines and selections that move, and pages that glide while the next key comes
            sticky @ 5..=6 => {
                let (mode, keys): (_, &[&str]) = match sticky {
                    5 => ("M", &["h", "j", "k", "l", "l", "2h", "3l", "2j", "9k"]),
                    _ => (
                        "Z",
                        &["<C-d>", "<C-u>", "<C-f>", "<C-b>", "j", "k", "t", "b"],
                    ),
                };
                let moves: String = (0..1 + random.below(4))
                    .map(|_| *random.one(keys))
                    .collect();
                return format!("{mode}{moves}<esc>");
            }
            7 => return random.one(&OUTSIDE).to_string(),
            _ => (),
        }
        let (name, keys) = random.one(&self.commands);
        let character =
            |random: &mut Random| *random.one(&["a", "é", "日", "(", "<space>", "<ret>"]);
        let pair = |random: &mut Random| *random.one(&["(", "[", "\"", "m", "a"]);
        let mut step = match random.below(8) {
            0 => format!("{}{keys}", 2 + random.below(11)),
            _ => keys.clone(),
        };
        match name.as_str() {
            "replace" => step += character(random),
            name if name.contains("till") || name.ends_with("_char") && name.contains("find") => {
                step += character(random)
            }
            "surround_add" | "surround_delete" => step += pair(random),
            "surround_replace" => {
                step += pair(random);
                step += random.one(&["{", "'", "x"]);
            }
            "select_textobject_around" | "select_textobject_inner" => {
                step += random.one(&["w", "W", "p", "(", "\"", "m", "f", "t", "a", "c", "e", "x"]);
            }
            "select_register" => step += random.one(&["a", "_", "/", "#"]),
            "goto_word" => step += random.one(&["aa", "ab", "<esc>"]),
            "search" | "rsearch" | "select_regex" | "split_selection" | "keep_selections"
            | "remove_selections" => {
                step += random.one(&REGEXES);
                step += "<ret>";
            }
            name if name.starts_with("shell_") => {
                step += &random.one(&PIPES).replace(' ', "<space>");
                step += "<ret>";
            }
            _ if keys.len() == 1 && "iIaAoOc".contains(keys) || name.starts_with("change_") => {
                step += &insert(random);
                step += "<esc>";
            }
            _ => (),
        }
        step
    }
}

/// A small file: of prose, of code, of one kind of trouble, or of all of them.
fn random_case(keys: &Keys, seed: u64, steps: usize) -> Case {
    const LINES: [&str; 16] = [
        "one two  three",
        "",
        "\tindented (a, b)",
        "    four spaces",
        "日本語 and é",
        "e\u{301}a\u{301} combining",
        "👩\u{200d}💻👍🏽 emoji",
        "{",
        "}",
        "- item `code` **bold**",
        "```rust",
        "```",
        "fn f(x: u32) { \"é\"; }",
        "<b class=\"x\">t</b>",
        "trailing   ",
        "# title",
    ];
    let mut random = Random::new(seed);
    let name = *random.one(&["a.txt", "a.rs", "a.md", "a.html", "a.py", "a.nix", "a.js"]);
    let end = *random.one(&["\n", "\n", "\n", "\r\n"]);
    let mut text = match random.below(12) {
        0 => String::new(),
        1 => end.to_string(),
        2 => "long words é ".repeat(200) + end,
        _ => {
            let lines = 1 + random.below(10);
            (0..lines)
                .map(|_| format!("{}{end}", random.one(&LINES)))
                .collect()
        }
    };
    let name = match random.below(6) {
        0 => name.replace("a.", "new."),
        _ => name.to_string(),
    };
    if name.starts_with("new.") {
        text.clear();
    }
    if random.below(4) == 0 {
        text.truncate(text.trim_end_matches(['\r', '\n']).len());
    }
    Case {
        name,
        text,
        soft_wrap: random.below(3) == 0,
        keys: (0..steps).map(|_| keys.step(&mut random)).collect(),
    }
}

thread_local! {
    /// Where the last panic of this thread was: the test's, for its report.
    static PANIC: RefCell<String> = const { RefCell::new(String::new()) };
}

/// The bookmarks of the document in focus, with their lines.
fn bookmarks(app: &Application) -> Vec<(u64, usize)> {
    let doc = vortex_view::current_ref!(app.editor).1;
    let mut marks: Vec<_> = doc.bookmarks.lines(doc.text().slice(..)).collect();
    marks.sort();
    marks
}

/// Every view's selections and place in its text.
fn check_selections(app: &Application) -> Result<(), String> {
    for (view, _) in app.editor.tree.views() {
        let Some(doc) = app.editor.document(view.doc) else {
            return Err(format!("no document of {:?}", view.id));
        };
        let text = doc.text().slice(..);
        let len = text.len_chars();
        let selection = doc.selection(view.id);
        for range in selection.ranges() {
            for at in [range.anchor, range.head] {
                if at > len {
                    return Err(format!("{range:?} in a text of {len}"));
                }
                if !text.is_grapheme_boundary(text.char_to_byte(at)) {
                    return Err(format!(
                        "{range:?} is in a character of {:?}",
                        text.to_string()
                    ));
                }
            }
            if range.is_empty() && range.head < len {
                return Err(format!("{range:?} has no width in {:?}", text.to_string()));
            }
        }
        let sorted = selection
            .ranges()
            .windows(2)
            .all(|two| two[0].to() <= two[1].from());
        if !sorted {
            return Err(format!("{selection:?} overlap or are not in order"));
        }
        let mut marked: Vec<_> = doc.bookmarks.lines(text).map(|(_, line)| line).collect();
        marked.sort();
        if marked.windows(2).any(|two| two[0] == two[1]) {
            return Err(format!("two bookmarks on a line: {marked:?}"));
        }
        let anchor = doc.view_offset(view.id).anchor;
        if anchor > len {
            return Err(format!("the window starts at {anchor} in a text of {len}"));
        }
    }
    Ok(())
}

/// The updated tree highlights what a new parse does, unless tree-sitter itself made another tree
/// of the same text or gave up on matches of a query (`random_edits.rs` in `vortex-core` looks into the layers).
fn check_syntax(doc: &Document, loader: &Loader) -> Result<(), String> {
    let text = doc.text().slice(..);
    let (Some(syntax), Some(language)) = (doc.syntax(), doc.language_config()) else {
        return Ok(());
    };
    let language = language.language();
    let Ok(parsed) = Syntax::new(text, language, loader) else {
        return Ok(());
    };
    let nodes = |syntax: &Syntax| {
        let mut nodes = Vec::new();
        let mut walk = syntax.walk();
        loop {
            let node = walk.node();
            nodes.push((node.kind().to_string(), node.byte_range()));
            if walk.goto_first_child() {
                continue;
            }
            while !walk.goto_next_sibling() {
                if !walk.goto_parent() {
                    return nodes;
                }
            }
        }
    };
    let highlights = |syntax: &Syntax| {
        let mut highlighter = syntax.highlighter(text, loader, ..);
        let mut spans = Vec::new();
        while highlighter.next_event_offset() != u32::MAX {
            let at = highlighter.next_event_offset();
            spans.push((at, highlighter.advance().1.collect::<Vec<_>>()));
        }
        spans
    };
    let (is, should) = (highlights(syntax), highlights(&parsed));
    if is == should || parsed.gave_up() || syntax.gave_up() || nodes(syntax) != nodes(&parsed) {
        return Ok(());
    }
    let first = is.iter().zip(&should).find(|(is, should)| is != should);
    Err(format!("highlights: {first:?} in {:?}", text.to_string()))
}

/// What a run without a failure looked at, so that one that looks at nothing shows.
#[derive(Default)]
struct Played {
    /// Whether it came to the checks at the end. A step can close the editor.
    whole: bool,
    /// Whether the text was another at the end.
    changed: bool,
    /// Whether it had a syntax tree at the end.
    parsed: bool,
}

/// The file on disk, which another program writes too.
struct Disk {
    path: PathBuf,
    /// What the other program wrote last, while the buffer doesn't know it.
    theirs: Option<String>,
    /// The keys since then.
    keys: String,
    /// When it wrote.
    time: SystemTime,
}

impl Disk {
    fn read(&self) -> Option<String> {
        std::fs::read_to_string(&self.path).ok()
    }

    /// `key`, one of [`OUTSIDE`], happens. Everything typed before was done.
    async fn outside(&mut self, app: &mut Application, key: &str) -> Result<(), String> {
        let text = vortex_view::current_ref!(app.editor).1.text().to_string();
        let on_disk = self.read().unwrap_or_default();
        let wrote = match key {
            FOCUS => {
                let modified = vortex_view::current_ref!(app.editor).1.is_modified();
                app.handle_terminal_events(Ok(Event::FocusIn)).await;
                let now = vortex_view::current_ref!(app.editor).1.text().to_string();
                let should = match &self.theirs {
                    Some(theirs) if !modified => theirs,
                    _ => &text,
                };
                return match now == *should {
                    true => Ok(()),
                    false => Err(format!("with the focus: {now:?}, not {should:?}")),
                };
            }
            OTHERS_ADD => on_disk + "theirs\n",
            OTHERS_REPLACE => "é\n日本 (x)\n".to_string(),
            _ => text,
        };
        std::fs::write(&self.path, &wrote).unwrap();
        // a clock that ticks slowly isn't what this is about
        self.time = self.time.max(SystemTime::now()) + Duration::from_millis(20);
        let file = std::fs::File::options().write(true).open(&self.path);
        file.unwrap().set_modified(self.time).unwrap();
        self.keys.clear();
        self.theirs = Some(wrote);
        Ok(())
    }

    /// What the other program wrote is still there, unless it was loaded or a `!` overwrote it.
    fn check(&mut self, app: &Application) -> Result<(), String> {
        let Some(theirs) = &self.theirs else {
            return Ok(());
        };
        let on_disk = self.read();
        let asked = ["write!", "reload!"]
            .iter()
            .any(|typed| self.keys.contains(typed));
        if on_disk.as_ref() != Some(theirs) && !asked {
            return Err(format!("overwritten: {on_disk:?}, not {theirs:?}"));
        }
        if asked || *vortex_view::current_ref!(app.editor).1.text() == theirs.as_str() {
            self.theirs = None;
        }
        Ok(())
    }
}

/// Whether a picker opened a file of the working directory: that one is not to be typed in.
fn elsewhere(app: &Application, root: &std::path::Path) -> bool {
    let (_, doc) = vortex_view::current_ref!(app.editor);
    doc.path().is_some_and(|open| !open.starts_with(root))
}

/// Types the keys of `case`, one step after the other, and checks.
async fn play(case: &Case) -> Result<Played, String> {
    let dir = tempfile::tempdir().unwrap();
    let root = vortex_stdx::path::canonicalize(dir.path());
    let path = root.join(&case.name);
    if !case.name.starts_with("new.") {
        std::fs::write(&path, &case.text).unwrap();
    }
    let mut disk = Disk {
        path: path.clone(),
        theirs: None,
        keys: String::new(),
        time: SystemTime::now(),
    };
    let mut config = test_config();
    config.editor.soft_wrap.enable = Some(case.soft_wrap);
    config.editor.idle_timeout = Duration::from_millis(5);
    // a save writes the text, not a formatted one
    config.editor.auto_format = false;
    // keys come while a page still glides
    config.editor.animations.scroll = true.into();
    let mut app = AppBuilder::new()
        .with_config(config)
        .with_file(&path, None)
        .build()
        .map_err(|err| format!("can't start: {err:#}"))?;
    // a new file starts with a line
    let first = vortex_view::current_ref!(app.editor).1.text().to_string();
    let (_tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let mut nothing = UnboundedReceiverStream::new(rx);

    for (i, step) in case.keys.iter().enumerate() {
        let one_window = app.editor.tree.views().count() == 1;
        if one_window && step.trim_start_matches(|c: char| c.is_ascii_digit()) == "<C-w>q" {
            continue;
        }
        for key in parse_macro(step).map_err(|err| format!("{step}: {err}"))? {
            if elsewhere(&app, &root) {
                return Ok(Played::default());
            }
            let name = key.key_sequence_format();
            if OUTSIDE.contains(&name.as_str()) {
                // spent already when nothing came since it was idle last
                app.editor.reset_idle_timer();
                if !app.event_loop_until_idle(&mut nothing).await {
                    return Ok(Played::default());
                }
                disk.check(&app)?;
                disk.outside(&mut app, &name).await?;
                disk.check(&app)?;
                continue;
            }
            disk.keys += &name;
            let event = Event::Key(KeyEvent::from(key));
            app.handle_terminal_events(Ok(event)).await;
            if app.editor.should_close() {
                return Ok(Played::default());
            }
        }
        // what waits for a moment, as writes and shell commands do
        if step.starts_with(':') && !app.event_loop_until_idle(&mut nothing).await {
            return Ok(Played::default());
        }
        if step.starts_with(':') {
            disk.check(&app)?;
        }
        check_selections(&app).map_err(|err| format!("after step {i}, {step}: {err}"))?;
    }
    for key in parse_macro("<esc><esc>").unwrap() {
        app.handle_terminal_events(Ok(Event::Key(KeyEvent::from(key))))
            .await;
    }
    if !app.event_loop_until_idle(&mut nothing).await {
        return Ok(Played::default());
    }
    if elsewhere(&app, &root) {
        return Ok(Played::default());
    }
    check_selections(&app)?;
    disk.check(&app)?;

    let mut played = Played {
        whole: true,
        ..Played::default()
    };
    let loader = app.editor.syn_loader.load().clone();
    let text = {
        let (_, doc) = vortex_view::current_ref!(app.editor);
        check_syntax(doc, &loader)?;
        played.parsed = doc.syntax().is_some();
        played.changed = *doc.text() != first.as_str();
        doc.text().to_string()
    };

    // everything undone and redone
    let marks = bookmarks(&app);
    let (count, original) = steps_of(&mut app, true);
    if original != first {
        return Err(format!("undone: {original:?}, not {first:?}"));
    }
    check_selections(&app).map_err(|err| format!("undone: {err}"))?;
    check_syntax(vortex_view::current_ref!(app.editor).1, &loader)
        .map_err(|err| format!("undone: {err}"))?;
    for i in 0..count {
        let view = view_mut!(app.editor);
        if !doc_mut!(app.editor, &view.doc).redo(view) {
            return Err(format!("only {i} of {count} changes redone"));
        }
    }
    check_selections(&app).map_err(|err| format!("redone: {err}"))?;
    let redone = vortex_view::current_ref!(app.editor).1.text().to_string();
    if redone != text {
        return Err(format!("redone: {redone:?}, not {text:?}"));
    }
    // (one whose line was deleted and made again in one insertion is back too)
    let again = bookmarks(&app);
    if marks.iter().any(|mark| !again.contains(mark)) {
        return Err(format!("bookmarks: {again:?}, not {marks:?} in {text:?}"));
    }
    check_syntax(vortex_view::current_ref!(app.editor).1, &loader)
        .map_err(|err| format!("redone: {err}"))?;

    // written and read again
    for key in parse_macro(":write!<ret>").unwrap() {
        app.handle_terminal_events(Ok(Event::Key(KeyEvent::from(key))))
            .await;
    }
    app.event_loop_until_idle(&mut nothing).await;
    let saved = vortex_view::current_ref!(app.editor).1.text().to_string();
    let on_disk = std::fs::read_to_string(&path).map_err(|err| err.to_string())?;
    if on_disk != saved {
        return Err(format!("written: {on_disk:?}, not {saved:?}"));
    }
    if saved.trim_end_matches(['\r', '\n']) != text.trim_end_matches(['\r', '\n']) {
        return Err(format!("saved: {saved:?}, not {text:?}"));
    }
    // from then on nobody else wrote it: a plain save does too
    for key in parse_macro("<esc><esc>ix<esc>:write<ret>").unwrap() {
        app.handle_terminal_events(Ok(Event::Key(KeyEvent::from(key))))
            .await;
    }
    app.event_loop_until_idle(&mut nothing).await;
    let saved = vortex_view::current_ref!(app.editor).1.text().to_string();
    let on_disk = std::fs::read_to_string(&path).map_err(|err| err.to_string())?;
    if on_disk != saved {
        return Err(format!("written again: {on_disk:?}, not {saved:?}"));
    }
    Ok(played)
}

/// Undoes everything: how many changes there were, and the text it leaves.
fn steps_of(app: &mut Application, undo: bool) -> (usize, String) {
    let mut count = 0;
    let view = view_mut!(app.editor);
    let doc = doc_mut!(app.editor, &view.doc);
    while undo && doc.undo(view) {
        count += 1;
    }
    (count, doc.text().to_string())
}

/// Plays `case` in a runtime of its own: a panic is a failure like the others.
fn run(case: &Case) -> Result<Played, String> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let limit = Duration::from_secs(60);
    let played = catch_unwind(AssertUnwindSafe(|| {
        runtime.block_on(async { tokio::time::timeout(limit, play(case)).await })
    }));
    let result = match played {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => Err(format!("not done after {limit:?}")),
        Err(_) => Err(PANIC.with(|panic| panic.take())),
    };
    runtime.shutdown_background();
    result
}

/// What a failure is about, to keep to the same one while shrinking it.
fn kind(why: &str) -> String {
    if why.starts_with("panic") {
        return why.chars().take(80).collect();
    }
    let why = why.split_once("}: ").map_or(why, |(_, why)| why);
    let head: String = why.chars().filter(|c| !c.is_ascii_digit()).collect();
    head.chars().take(12).collect()
}

/// The shortest keys and text found that still fail.
fn shrink(mut case: Case) -> (Case, String) {
    let started = Instant::now();
    let mut why = run(&case).err().unwrap_or_default();
    let mut fails = |smaller: &Case, case: &mut Case| {
        if started.elapsed() > Duration::from_secs(120) {
            return false;
        }
        match run(smaller) {
            Err(other) => {
                (*case, why) = (smaller.clone(), other);
                true
            }
            Ok(_) => false,
        }
    };
    loop {
        let before = case.clone();
        let mut size = case.keys.len().div_ceil(2);
        while size > 0 {
            let mut start = 0;
            while start < case.keys.len() {
                let mut smaller = case.clone();
                let end = (start + size).min(case.keys.len());
                smaller.keys.drain(start..end);
                if !fails(&smaller, &mut case) {
                    start += size;
                }
            }
            size /= 2;
        }
        // the keys of a step that types text
        for step in 0..case.keys.len() {
            let mut at = 1;
            loop {
                let keys = parse_macro(&case.keys[step]).unwrap_or_default();
                if at + 1 >= keys.len() {
                    break;
                }
                let mut smaller = case.clone();
                let left = keys.iter().enumerate().filter(|(i, _)| *i != at);
                smaller.keys[step] = left.map(|(_, key)| key.key_sequence_format()).collect();
                if !fails(&smaller, &mut case) {
                    at += 1;
                }
            }
        }
        let mut size = case.text.chars().count().div_ceil(2);
        while size > 0 {
            let mut start = 0;
            while start < case.text.chars().count() {
                let mut smaller = case.clone();
                let chars = case.text.chars().enumerate();
                let left = chars.filter(|(i, _)| *i < start || *i >= start + size);
                smaller.text = left.map(|(_, char)| char).collect();
                if !fails(&smaller, &mut case) {
                    start += size;
                }
            }
            size /= 2;
        }
        for smaller in [
            Case {
                soft_wrap: false,
                ..case.clone()
            },
            Case {
                name: "a.txt".into(),
                ..case.clone()
            },
        ] {
            if smaller != case {
                fails(&smaller, &mut case);
            }
        }
        if case == before || started.elapsed() > Duration::from_secs(120) {
            return (case, why);
        }
    }
}

fn number(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.parse().ok()
}

/// Plays the cases of `seeds` on several threads. Prints each new kind of failure in its shortest
/// form.
fn hunt(seeds: std::ops::Range<u64>, steps: usize) {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let place = info
            .location()
            .map(|at| format!("{}:{}", at.file(), at.line()));
        let what = info.payload();
        let what = what
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| what.downcast_ref::<&str>().map(|what| what.to_string()));
        let panic = format!(
            "panic at {}: {}",
            place.unwrap_or_default(),
            what.unwrap_or_default()
        );
        PANIC.with(|last| last.replace(panic));
        // the tests that run beside this one, and the one seed asked for
        let one = std::env::var_os("RANDOM_SEED").is_some();
        if one || std::thread::current().name() != Some("random keys") {
            before(info);
        }
    }));

    let keys = Keys::new();
    let started = Instant::now();
    let next = AtomicU64::new(seeds.start);
    let failures = Mutex::new(Vec::<(String, String)>::new());
    let failed = AtomicU64::new(0);
    let sums = [const { AtomicU64::new(0) }; 4];
    let threads = number("RANDOM_THREADS").unwrap_or(4);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            let hunt = || loop {
                let seed = next.fetch_add(1, Ordering::Relaxed);
                if seed >= seeds.end {
                    return;
                }
                let case = random_case(&keys, seed, steps);
                let (done, wait) = std::sync::mpsc::channel::<()>();
                let shown = format!(
                    "seed {seed} hangs: replay({:?}, {:?}, {}, {:?});",
                    case.name,
                    case.text,
                    case.soft_wrap,
                    case.keys.concat()
                );
                // a loop without an end can't be stopped from outside: it is said, with the keys
                std::thread::spawn(move || {
                    if wait.recv_timeout(HANGS) == Err(RecvTimeoutError::Timeout) {
                        println!("{shown}");
                        std::process::abort();
                    }
                });
                let result = run(&case);
                drop(done);
                let why = match result {
                    Ok(played) => {
                        let counts = [true, played.whole, played.changed, played.parsed];
                        for (sum, count) in sums.iter().zip(counts) {
                            sum.fetch_add(count.into(), Ordering::Relaxed);
                        }
                        continue;
                    }
                    Err(why) => why,
                };
                failed.fetch_add(1, Ordering::Relaxed);
                println!("seed {seed} fails");
                let kind = kind(&why);
                {
                    let mut failures = failures.lock().unwrap();
                    if failures.iter().filter(|(known, _)| *known == kind).count() > 2 {
                        continue;
                    }
                    failures.push((kind.clone(), format!("seed {seed}: {why}")));
                }
                let (case, why) = shrink(case);
                let Case {
                    name,
                    text,
                    soft_wrap,
                    keys,
                } = &case;
                let failure = format!(
                    "seed {seed}: {why}\nreplay({name:?}, {text:?}, {soft_wrap}, {:?});\n",
                    keys.concat()
                );
                println!("{failure}");
                let mut failures = failures.lock().unwrap();
                let found = failures
                    .iter_mut()
                    .find(|(_, failure)| failure.starts_with(&format!("seed {seed}: ")));
                *found.unwrap() = (kind, failure);
            };
            std::thread::Builder::new()
                .name("random keys".into())
                .stack_size(16 * 1024 * 1024)
                .spawn_scoped(scope, hunt)
                .unwrap();
        }
    });
    let failures = failures.into_inner().unwrap();
    println!(
        "{} seeds of {steps} steps in {:?}, {} failed",
        seeds.end - seeds.start,
        started.elapsed(),
        failed.into_inner()
    );
    let [passed, whole, changed, parsed] = sums.map(AtomicU64::into_inner);
    println!(
        "of the {passed} others {whole} were checked to the end, {changed} with another text and \
         {parsed} with a syntax tree"
    );
    let failures: Vec<_> = failures.into_iter().map(|(_, failure)| failure).collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(
        passed < 10 || whole.min(changed).min(parsed) > passed / 2,
        "it hardly checks anything"
    );
}

/// Plays the keys of a failure, as [`hunt`] prints it.
#[track_caller]
fn replay(name: &str, text: &str, soft_wrap: bool, keys: &str) {
    let case = Case {
        name: name.to_string(),
        text: text.to_string(),
        soft_wrap,
        keys: vec![keys.to_string()],
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    if let Err(why) = runtime.block_on(play(&case)) {
        panic!("{why}\n{case:?}");
    }
}

#[test]
fn the_bracket_of_white_space_before_the_first_token_is_none() {
    replay("a.rs", "\n", false, "mm");
    replay("a.js", "g", false, "o<esc><A-I>dmm");
}

#[test]
fn backspace_in_pairs_side_by_side_deletes_them() {
    replay("a.txt", "()", false, "li<backspace>");
    replay("a.txt", "()()", false, "%s\\)<ret>i<backspace>");
    replay("a.txt", "()()x()", false, "%s\\)<ret>a<left><backspace>");
}

#[test]
fn enter_on_the_page_of_an_empty_file_has_no_link_to_follow() {
    replay("a.md", "", false, "]gi<ret><esc>");
}

#[test]
fn a_bookmark_is_gone_to_from_the_page_of_its_file() {
    replay("a.md", "", false, "<C-s><C-i>");
}

#[test]
fn a_new_line_after_nothing_but_an_empty_node_is_indented() {
    replay("a.nix", "`", false, "<gt>O<C-s>\u{200d}<esc>uo/<esc>O<esc>");
}

#[test]
fn pairs_around_a_selection_of_everything_are_looked_for_once() {
    for keys in ["%mdm", "%mrm[", "%mim", "%2mam"] {
        replay("a.rs", "f()", false, keys);
        replay("a.rs", "f(a)(b)", false, keys);
    }
}

#[test]
fn a_bookmark_set_after_a_change_is_back_once_it_is_redone() {
    replay(
        "a.txt",
        "",
        false,
        "|printf<space>'\\nb'<ret>:reflow<ret><C-s>",
    );
}

#[test]
fn a_few_random_keys() {
    hunt(0..12, 25);
}

#[test]
#[ignore = "long: see docs/development/testing.md"]
fn long() {
    let seeds = match (number("RANDOM_SEED"), number("RANDOM_SEEDS")) {
        (Some(seed), seeds) => seed..seed + seeds.unwrap_or(1),
        (None, seeds) => 0..seeds.unwrap_or(500),
    };
    hunt(seeds, number("RANDOM_STEPS").unwrap_or(40) as usize);
}
