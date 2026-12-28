use super::*;

fn source(file: &str, text: &str) -> (Loader, Source) {
    let loader = Loader::new(
        vortex_loader::config::default_lang_config()
            .try_into()
            .unwrap(),
    );
    let source = Source::new(&loader, Path::new(file), Rope::from(text));
    assert!(source.syntax.is_some(), "{file}: no grammar");
    (loader, source)
}

/// The comments of a text: their first line, from 1, and what they say.
fn said(file: &str, text: &str) -> Vec<(usize, String)> {
    let (_, source) = source(file, text);
    let comments = source.comments.iter();
    comments
        .map(|comment| (comment.lines.start + 1, comment.text.clone()))
        .collect()
}

#[test]
fn comments_are_what_the_grammar_says_they_are() {
    // a line that begins like a comment inside a string isn't one
    let rust = "//! The file.\n//! Two lines.\n\nconst A: &str = \"\n// not one\n\";\n\n/// Adds.\n#[inline]\nfn add() {} // beside\n";
    assert_eq!(
        said("a.rs", rust),
        [(1, "The file.\nTwo lines.".into()), (8, "Adds.".into())]
    );
    let python = "#!/usr/bin/env python3\n\"\"\"Reads mail.\n\n  Slowly.\n\"\"\"\nx = \"\"\"\n# not one\n\"\"\"\n# one\ndef f():\n    '''Does it.'''\n    return 1\n";
    assert_eq!(
        said("a.py", python),
        [
            (2, "Reads mail.\n\nSlowly.".into()),
            (9, "one".into()),
            (11, "Does it.".into())
        ]
    );
    let c = "/*\n * Parses.\n *  - a list\n */\nint a; /* beside */\n/** One. **/\nint b;\n";
    assert_eq!(
        said("a.c", c),
        [(1, "Parses.\n - a list".into()), (6, "One.".into())]
    );
    assert_eq!(
        said("a.lua", "-- Says it.\nlocal a = 1\n"),
        [(1, "Says it.".into())]
    );
}

/// The lines, from 1 and both included, of the definition on line `at`, and of its comment.
fn extent(file: &str, text: &str, at: usize, callable: bool) -> (usize, usize, Option<usize>) {
    let (loader, source) = source(file, text);
    let extent = source.extent(&loader, at - 1..at, callable);
    let comment = extent.comment.map(|lines| lines.start + 1);
    (extent.from + 1, extent.to, comment)
}

#[test]
fn a_definition_is_whole_whatever_line_a_server_gave() {
    let rust = "/// Adds.\n/// Two.\n#[inline]\n#[must_use]\npub fn add(\n    a: u8,\n) -> u8 {\n    a\n}\n\nstruct A;\n";
    // from its name's line, its attributes', its comment's
    for at in [5, 3, 1] {
        assert_eq!(extent("a.rs", rust, at, true), (3, 9, Some(1)), "line {at}");
    }
    assert_eq!(extent("a.rs", rust, 11, false), (11, 11, None));

    let java = "class A {\n    /** Runs. */\n    @Override\n    public void run() {\n        go();\n    }\n}\n";
    assert_eq!(extent("A.java", java, 4, true), (3, 6, Some(2)));

    let python = "@cache\ndef f(a):\n    \"\"\"Does it.\"\"\"\n    return a\n\nx = 1\n";
    assert_eq!(extent("a.py", python, 2, true), (1, 4, None));

    let c = "/* Parses. */\nstatic int\nparse(int a)\n{\n  return a;\n}\n";
    assert_eq!(extent("a.c", c, 3, true), (2, 6, Some(1)));
}

#[test]
fn what_documents_from_inside_is_found_there() {
    let text = "def f(a):\n    \"\"\"Does it.\"\"\"\n    return a\n\ndef g():\n    return \"a\"\n";
    let (loader, source) = source("a.py", text);
    let f = source.extent(&loader, 0..1, true);
    assert_eq!(source.inside(&f).map(|c| c.text.as_str()), Some("Does it."));
    let g = source.extent(&loader, 4..5, true);
    assert_eq!(source.inside(&g), None);
}
