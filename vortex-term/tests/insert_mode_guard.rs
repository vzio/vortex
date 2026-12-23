//! A text buffer enters insert mode in one place: `enter_insert_mode` in
//! `vortex-term/src/commands.rs`, which refuses it on a past version (see
//! docs/guide/git/past-versions.md) before the command changes anything. This test keeps it that
//! way: it fails on any other assignment of `Mode::Insert` in the sources. A command that enters
//! insert mode calls `enter_insert_mode` first and stops when it returns `false`. The allowlist
//! below says why each other place may set it: keep it to terminals, whose insert mode types into
//! the shell.
use regex::Regex;

mod sources;

/// The files that may set `Mode::Insert`, how many times, and why.
const ALLOWED: &[(&str, usize, &str)] = &[
    (
        "vortex-term/src/commands/mode.rs",
        1,
        "`enter_insert_mode` itself, the one way in for text buffers",
    ),
    (
        "vortex-term/src/terminal/modes.rs",
        2,
        "a terminal's insert mode types into its shell, not into a buffer",
    ),
    (
        "vortex-view/src/screen.rs",
        1,
        "entering a live terminal's window types into its shell",
    ),
];

#[test]
fn insert_mode_is_entered_in_one_place() {
    let Some(files) = sources::tracked("*.rs") else {
        return;
    };
    let assignment = Regex::new(r"\bmode\s*=\s*(?:[\w:]+::)?Mode::Insert\b").unwrap();
    let mut found = Vec::new();
    let mut allowed_seen = vec![0; ALLOWED.len()];
    for (file, source) in &files {
        if !file.contains("/src/") || file.contains("/tests/") {
            continue;
        }
        for (number, line) in source.lines().enumerate() {
            if line.trim_start().starts_with("//") || !assignment.is_match(line) {
                continue;
            }
            match ALLOWED.iter().position(|(allowed, ..)| *allowed == file) {
                Some(index) => allowed_seen[index] += 1,
                None => found.push(format!("{file}:{}: {}", number + 1, line.trim())),
            }
        }
    }
    for ((file, count, _), seen) in ALLOWED.iter().zip(&allowed_seen) {
        assert_eq!(
            seen, count,
            "{file} sets Mode::Insert {seen} times, the allowlist says {count}: a new way into \
             insert mode goes through `enter_insert_mode` (vortex-term/src/commands.rs)"
        );
    }
    assert!(
        found.is_empty(),
        "insert mode entered outside `enter_insert_mode` (vortex-term/src/commands.rs), which \
         refuses it on a past version:\n{}",
        found.join("\n")
    );
}
