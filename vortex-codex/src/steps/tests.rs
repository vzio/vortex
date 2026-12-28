//! What functions do, told of a file of each language, and nothing of them left out.

use std::path::Path;
use std::sync::Arc;

use vortex_core::syntax::Loader;
use vortex_core::{Rope, Syntax};

use super::rows::{begin, rows, Fold, Frame, Key, Page};
use super::way::{way, How};
use super::{is_word, Does, File, Step};

fn loader() -> Loader {
    let config = vortex_loader::config::default_lang_config();
    Loader::new(config.try_into().unwrap())
}

/// A fixture's name, the path and the text of its file, and what each function does.
type Fixture = (String, String, String, Vec<(String, String)>);

/// Each `tests/steps/<language>.txt`: `== path`, a file, then what its functions do, each after a
/// line `--- name`, `--- name open` (all of its rows) or `--- name way to text`.
fn fixtures() -> Vec<Fixture> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/steps");
    let mut files: Vec<_> = std::fs::read_dir(folder).unwrap().flatten().collect();
    files.sort_by_key(|file| file.file_name());
    let read = files.into_iter().map(|file| {
        let text = std::fs::read_to_string(file.path()).unwrap();
        let mut parts = text.split("\n--- ");
        let source = parts.next().unwrap().strip_prefix("== ").unwrap();
        let (path, source) = source.split_once('\n').unwrap();
        let told = parts.map(|part| {
            let (name, told) = part.split_once('\n').unwrap_or((part, ""));
            (name.to_string(), told.to_string())
        });
        let name = file.file_name().to_string_lossy().into_owned();
        (
            name,
            path.to_string(),
            format!("{source}\n"),
            told.collect(),
        )
    });
    read.collect()
}

fn read(loader: &Loader, path: &str, text: &str) -> File {
    let file = File::read(loader, Path::new(path), &Rope::from(text));
    file.unwrap_or_else(|| panic!("no steps.scm for {path}"))
}

/// A call leads into the repository when the file has a function of its name.
fn leads(file: &File, at: usize) -> bool {
    let name: String = file.text[at..]
        .chars()
        .take_while(|&c| is_word(c))
        .collect();
    file.functions.iter().any(|function| function.name == name)
}

/// The rows of the function `name`, as a page at 120 columns has them.
fn told(file: &Arc<File>, name: &str, is_open: bool) -> String {
    let function = file.functions.iter().position(|it| it.name == name);
    let function = function.unwrap_or_else(|| panic!("no function {name}"));
    let mut page = Page::default();
    page.frames.push(Frame {
        file: file.clone(),
        function,
        by_name: false,
    });
    const WIDTH: usize = 58;
    begin(&mut page, WIDTH, &leads);
    loop {
        let rows = rows(&page, WIDTH, &leads);
        let closed = rows
            .into_iter()
            .filter(|row| row.fold == Fold::Closed && row.opens_call.is_none());
        let keys: Vec<Key> = closed.map(|row| row.key).collect();
        if !is_open || keys.is_empty() {
            break;
        }
        page.open.extend(keys);
    }
    let mut said = String::new();
    for row in rows(&page, WIDTH, &leads) {
        let fold = match row.fold {
            Fold::Whole => ' ',
            Fold::Closed => '▸',
            Fold::Open => '▾',
        };
        let line = file.line(row.at) + 1;
        said += &format!("{line:3} {}{fold} {}\n", "  ".repeat(row.depth), row.text);
    }
    said
}

fn led(file: &File, name: &str, to: &str) -> String {
    let function = file.functions.iter().find(|it| it.name == name).unwrap();
    let at = function.span.start + file.text[function.span.clone()].find(to).unwrap();
    let musts = way(file, &function.steps, at);
    let one = |how, text: &str| match how {
        How::If => format!("if {text}\n"),
        How::Not => format!("not {text}\n"),
        How::In => format!("in {text}\n"),
        How::Past => format!("unless left at {text}\n"),
        How::Maybe => "maybe\n".to_string(),
        How::Later => format!("later {text}\n"),
    };
    musts.iter().map(|must| one(must.how, &must.text)).collect()
}

#[test]
fn languages() {
    let loader = loader();
    let mut failed = String::new();
    for (fixture, path, text, parts) in fixtures() {
        let file = Arc::new(read(&loader, &path, &text));
        for (name, before) in parts {
            let now = match name.split_once(" way to ") {
                Some((name, to)) => led(&file, name, to),
                None => match name.strip_suffix(" open") {
                    Some(name) => told(&file, name, true),
                    None => told(&file, &name, false),
                },
            };
            if now.trim_end() != before.trim_end() {
                failed += &format!("{fixture}\n--- {name}\n{now}\n");
            }
        }
    }
    assert!(failed.is_empty(), "told otherwise:\n{failed}");
}

/// Every `if`, `for`, `return`, assignment and call of the source has become a row, or is counted
/// in one.
#[test]
fn nothing_is_left_out() {
    let loader = loader();
    let mut left = String::new();
    for (fixture, path, text, _) in fixtures() {
        for (line, what) in left_out(&loader, &path, &text) {
            left += &format!("{fixture}: line {line}: {what}\n");
        }
    }
    assert!(left.is_empty(), "left out:\n{left}");
}

/// With everything unfolded, each step is in the text of a row.
#[test]
fn everything_can_be_unfolded() {
    let loader = loader();
    let mut left = String::new();
    for (fixture, path, text, _) in fixtures() {
        let file = Arc::new(read(&loader, &path, &text));
        for (line, what) in unshown(&file) {
            left += &format!("{fixture}: line {line}: {what}\n");
        }
    }
    assert!(left.is_empty(), "in no row:\n{left}");
}

/// The steps of the functions of `file` that no row says, however far they are unfolded.
fn unshown(file: &Arc<File>) -> Vec<(usize, String)> {
    let mut left = Vec::new();
    for (index, function) in file.functions.iter().enumerate() {
        // (it has no page of steps, and where it is opened a row says so)
        if function.is_broken {
            continue;
        }
        let mut page = Page::default();
        page.frames.push(Frame {
            file: file.clone(),
            function: index,
            by_name: false,
        });
        let text = unfolded(&mut page, 1 << 20);
        let mut said = std::collections::HashMap::<&str, usize>::new();
        for word in text.split(|c| !is_word(c)) {
            *said.entry(word).or_default() += 1;
        }
        let mut words = Vec::new();
        begin_with(file, &function.steps, &mut words);
        // (`prepare()()`: both by one name)
        words.sort();
        words.dedup();
        for (at, word) in words {
            match said.get_mut(word).filter(|left| **left > 0) {
                Some(left) => *left -= 1,
                None => left.push((file.line(at) + 1, format!("`{word}`"))),
            }
        }
    }
    left
}

/// Opens all of `page` but its calls, and says its rows.
fn unfolded(page: &mut Page, width: usize) -> String {
    loop {
        let rows = rows(page, width, &leads);
        let closed = rows
            .iter()
            .filter(|row| row.fold == Fold::Closed && row.opens_call.is_none());
        let keys: Vec<Key> = closed.map(|row| row.key.clone()).collect();
        if keys.is_empty() {
            return rows.into_iter().map(|row| row.text + "\n").collect();
        }
        page.open.extend(keys);
    }
}

/// The word that each step begins with, of a call the name of what it calls.
fn begin_with<'a>(file: &'a File, steps: &[Step], out: &mut Vec<(usize, &'a str)>) {
    for step in steps {
        let at = match step.does {
            Does::Call => step.name_at(file),
            _ => step.span.start,
        };
        let word = file.text[at..].split(|c| !is_word(c)).next().unwrap_or("");
        let is_one = matches!(step.does, Does::Call | Does::Exit | Does::Set | Does::New);
        if is_one && !matches!(word, "" | "_") {
            out.push((at, word));
        }
        for one in step.below() {
            begin_with(file, std::slice::from_ref(one), out);
        }
    }
}

/// What has no step in the functions of a file. What a call and an assignment are is told by the
/// names of the grammar's nodes: this is not to say what the queries say.
fn left_out(loader: &Loader, path: &str, text: &str) -> Vec<(usize, String)> {
    let file = read(loader, path, text);
    let mut left = Vec::new();
    for function in &file.functions {
        for (at, word) in &function.unread {
            left.push((file.line(*at) + 1, format!("`{word}`")));
        }
        if function.is_broken {
            let line = file.line(function.span.start) + 1;
            left.push((line, format!("{} is broken", function.name)));
        }
    }
    let rope = Rope::from(text);
    let language = loader.language_for_filename(Path::new(path)).unwrap();
    let syntax = Syntax::new(rope.slice(..), language, loader).unwrap();
    let mut cursor = syntax.tree().root_node().walk();
    loop {
        let node = cursor.node();
        let range = node.byte_range();
        let range = range.start as usize..range.end as usize;
        let functions = file.functions.iter();
        let around =
            functions.filter(|it| it.body.start <= range.start && range.end <= it.body.end);
        let function = around.min_by_key(|it| it.body.len());
        let function = function.filter(|it| {
            let mut within = file.definitions.iter();
            !within.any(|one| it.body.start <= one.start && one.contains(&range.start))
        });
        if let Some(function) = function.filter(|_| node.is_named()) {
            let kind = node.kind();
            let has = |words: &[&str]| words.iter().any(|word| kind.contains(word));
            let is_call = has(&["call", "invocation", "creation", "new_expression"])
                && !has(&[
                    "type",
                    "suffix",
                    "signature",
                    "callable",
                    "array",
                    "constructor",
                    "parameter",
                    // (a value, as a list of them is)
                    "anonymous",
                    // (`#endif`)
                    "preproc",
                ]);
            // (`rows: list[str]` says a type only)
            let is_empty = kind == "assignment" && !text[range.clone()].contains('=');
            // (`.{ .limit = 8 }` makes a value, `list[0]` reads one)
            let is_field = kind == "assignment_expression" && text[range.clone()].starts_with('.');
            let is_index = path.ends_with(".swift")
                && kind == "call_expression"
                && text[range.clone()].ends_with(']');
            let is_call = is_call && !is_index;
            let is_set = !is_empty
                && !is_field
                && has(&[
                    "assignment",
                    "update_expression",
                    "inc_statement",
                    "dec_statement",
                ])
                && !has(&["operator", "default"]);
            // (`Some(it)` makes a value)
            let given = node.children().last().filter(|_| node.child_count() > 1);
            let end = given.map_or(range.end, |given| given.start_byte() as usize);
            let name = &text[range.start..end];
            let name = name
                .find("::<")
                .filter(|_| name.ends_with('>'))
                .map_or(name, |at| &name[..at]);
            let last = name.rsplit([':', '.']).next().unwrap_or("");
            let makes = path.ends_with(".rs") && last.starts_with(|c: char| c.is_uppercase());
            // (a function that is called where it is written)
            let mut first = node.child(0);
            while let Some(inner) = first.as_ref().filter(|it| it.kind().starts_with("paren")) {
                first = inner.named_child(0);
            }
            let is_function = |kind: &str| {
                ["func", "closure", "lambda", "arrow"]
                    .iter()
                    .any(|word| kind.contains(word))
                    && !["call", "generic", "template"]
                        .iter()
                        .any(|word| kind.contains(word))
            };
            let is_own = is_call && first.is_some_and(|it| is_function(it.kind()));
            let fits: &[Does] = match (is_call, is_set) {
                _ if is_own => &[Does::Now, Does::Beside, Does::AtEnd],
                (true, _) if !makes => &[Does::Call],
                (_, true) => &[Does::Set, Does::New, Does::Later, Does::Loop, Does::If],
                _ => &[],
            };
            if !fits.is_empty() && !stands(&function.steps, &range, fits) {
                left.push((
                    file.line(range.start) + 1,
                    format!("{kind} `{}`", &text[range]),
                ));
            }
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return left;
            }
        }
    }
}

fn stands(steps: &[Step], range: &std::ops::Range<usize>, fits: &[Does]) -> bool {
    steps.iter().any(|step| {
        let is_it = match step.does {
            Does::Call => step.span == *range,
            _ => step.span.start <= range.start && range.end <= step.span.end,
        };
        fits.contains(&step.does) && is_it
            || step
                .below()
                .any(|one| stands(std::slice::from_ref(one), range, fits))
    })
}

/// The functions of real repositories: `STEPS_OF=folder cargo test … -- --ignored real --nocapture`.
#[test]
#[ignore = "needs a folder of source"]
fn real() {
    let loader = loader();
    let folder = std::env::var("STEPS_OF").unwrap();
    let (mut functions, mut all, mut cut, mut deep) = (0, 0, 0, 0);
    let mut left = 0;
    for entry in ignore::WalkBuilder::new(folder).build().flatten() {
        let path = entry.path();
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let Some(file) = File::read(&loader, path, &Rope::from(text.as_str())) else {
            continue;
        };
        for (line, what) in left_out(&loader, &path.to_string_lossy(), &text) {
            let what: String = what.chars().take(90).collect();
            println!("{}:{line}: {}", path.display(), what.replace('\n', " "));
            left += 1;
        }
        functions += file.functions.len();
        let file = Arc::new(file);
        for (line, what) in unshown(&file) {
            println!("{}:{line}: UNSHOWN {what}", path.display());
            left += 1;
        }
        for index in 0..file.functions.len() {
            let mut page = Page::default();
            page.frames.push(Frame {
                file: file.clone(),
                function: index,
                by_name: false,
            });
            begin(&mut page, 58, &leads);
            let rows = rows(&page, 58, &leads);
            all += rows.len();
            cut += rows.iter().filter(|row| row.is_cut).count();
            deep += rows.iter().filter(|row| row.fold != Fold::Whole).count();
        }
    }
    println!("{functions} functions, {all} rows, {cut} cut, {deep} to open; {left} left out");
}
