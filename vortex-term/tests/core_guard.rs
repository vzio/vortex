//! What keeps the core in the shape `docs/development/architecture.md` describes, checked in the
//! sources:
//!
//! - **State has an owner.** A session's state is a field of the editor, a document, a screen or
//!   the application, or in their [`Extensions`](vortex_view::extensions::Extensions); a static
//!   that can change is for what belongs to the process, and says so in a comment that starts
//!   with `Process-wide:`.
//! - **Nothing knows the kinds of screens there are.** A kind is declared once, as the `KIND` of
//!   its module; what differs between them is a method of `ScreenType` or `ScreenUi`, never a
//!   comparison elsewhere.
//! - **Files stay readable.** At most [`MAX_LINES`] lines of code, unless the file says at its top
//!   why it is long and is listed here.
use regex::Regex;

mod sources;

/// The lines of code of a file, without its tests.
const MAX_LINES: usize = 1500;

/// The files longer than that: tables, mostly. Each says why at its top.
const LONG: &[&str] = &["vortex-term/src/commands/typed.rs"];

/// The comparisons with a kind of screen outside of its own module, and why.
const KINDS: &[(&str, &str)] = &[(
    "vortex-term/src/codex/folio/send.rs",
    "Codex's own two screens: the folio's window looks for the canvas beside it",
)];

/// Files of other projects, which keep their shape.
const VENDORED: &[&str] = &["lsp-types/", "dap-types/"];

/// The sources, without the tests in files of their own.
fn code() -> Option<Vec<(String, String)>> {
    let mut files = sources::tracked("*.rs")?;
    files.retain(|(file, _)| {
        !VENDORED.iter().any(|vendored| file.contains(vendored))
            && file.contains("/src/")
            && !file.ends_with("tests.rs")
            && !file.ends_with("_test.rs")
            && !file.contains("/tests/")
    });
    Some(files)
}

/// The lines of the file without the modules of its tests, wherever they are.
fn without_tests(source: &str) -> Vec<&str> {
    let lines: Vec<&str> = source.lines().collect();
    let mut code = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let tests = lines[at].starts_with("#[cfg(test)]")
            && lines
                .get(at + 1)
                .is_some_and(|line| line.contains("mod ") && line.trim_end().ends_with('{'));
        if tests {
            // a module ends at the first brace that isn't indented
            at += lines[at..].iter().take_while(|line| **line != "}").count();
        } else {
            code.push(lines[at]);
        }
        at += 1;
    }
    code
}

#[test]
fn state_that_can_change_is_not_static() {
    let Some(files) = code() else {
        return;
    };
    let declared = Regex::new(
        r"^\s*(?:pub(?:\([a-z]+\))? )?static (?:mut |\w+: .*\b(?:\w*Mutex|RwLock|\w*Cell|Atomic\w+|Once\w*|ArcSwap\w*|Semaphore)\b)|^\s*(?:\w+::)*(?:thread_local|runtime_local)! \{",
    )
    .unwrap();
    // a constant computed on first use can't change, unless what it holds can
    let lazy = Regex::new(r"static \w+: [\w:]*(?:LazyLock|Lazy)<(.*)").unwrap();
    let changes = Regex::new(r"\b(?:\w*Mutex|RwLock|\w*Cell|Atomic\w+|ArcSwap\w*)\b").unwrap();
    let is_constant = |line: &str| {
        let held = lazy.captures(line);
        held.is_some_and(|held| !changes.is_match(&held[1]))
    };
    let block = Regex::new(r"(?:thread_local|runtime_local)! \{").unwrap();
    let mut found = Vec::new();
    let mut seen = 0;
    for (file, source) in &files {
        let lines = without_tests(source);
        let mut inside = false;
        for (number, line) in lines.iter().enumerate() {
            if line.trim() == "}" {
                inside = false;
            }
            if !declared.is_match(line) || is_constant(line) || inside {
                continue;
            }
            inside = block.is_match(line);
            seen += 1;
            // the comment right above, over the attributes
            let says = lines[..number]
                .iter()
                .rev()
                .map(|line| line.trim())
                .take_while(|line| line.starts_with("//") || line.starts_with("#["))
                .any(|line| line.contains("Process-wide:"));
            if !says {
                found.push(format!("{file}:{}: {}", number + 1, line.trim()));
            }
        }
    }
    // the guard reads something: if the macros were renamed, it must follow
    assert!(seen > 5, "only {seen} statics found");
    assert!(
        found.is_empty(),
        "state in statics. A session's state belongs to the editor, a document, a screen or the \
         application (their fields, or `extensions`): two editors in one process must not share \
         it. What really is the process's says so in a comment, `Process-wide: ...`:\n{}",
        found.join("\n")
    );
}

#[test]
fn only_a_screen_knows_its_kind() {
    let Some(files) = code() else {
        return;
    };
    let declares = Regex::new(r"\bconst KIND: ScreenKind = ScreenKind::of\(").unwrap();
    // `kind == terminal::KIND`, `kind(id) != Some(vortex_view::debug::KIND)`
    let compares = Regex::new(r"(?:==|!=)\s*(?:Some\()?(?:\w+::)+KIND\b").unwrap();
    let mut found = Vec::new();
    let mut kinds = 0;
    for (file, source) in &files {
        if file == "vortex-view/src/screen.rs" {
            continue;
        }
        for (number, line) in without_tests(source).iter().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            if declares.is_match(line) {
                kinds += 1;
            } else if line.contains("ScreenKind::")
                || compares.is_match(line) && !KINDS.iter().any(|(allowed, _)| allowed == file)
            {
                found.push(format!("{file}:{}: {}", number + 1, line.trim()));
            }
        }
    }
    assert!(kinds >= 7, "only {kinds} kinds of screens found");
    assert!(
        found.is_empty(),
        "a kind of screen named outside of its module. What a kind does differently is a method \
         of `ScreenType` (vortex-view) or `ScreenUi` (vortex-term) with a default:\n{}",
        found.join("\n")
    );
}

#[test]
fn files_stay_readable() {
    let Some(files) = code() else {
        return;
    };
    let mut found = Vec::new();
    for (file, source) in &files {
        let lines = without_tests(source).len();
        let listed = LONG.contains(&file.as_str());
        let says = source
            .lines()
            .take_while(|line| line.starts_with("//!"))
            .any(|line| line.contains("Long because"));
        match lines > MAX_LINES {
            true if !listed => found.push(format!("{file}: {lines} lines")),
            true if !says => found.push(format!("{file}: doesn't say `Long because` at its top")),
            false if listed => found.push(format!("{file}: {lines} lines, take it off the list")),
            _ => {}
        }
    }
    assert!(
        found.is_empty(),
        "files over {MAX_LINES} lines of code: split them by concern, into modules of theirs:\n{}",
        found.join("\n")
    );
}
