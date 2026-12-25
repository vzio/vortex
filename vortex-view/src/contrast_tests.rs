//! WCAG contrast checks of a theme's colors: the phosphor theme must meet them, the vortex theme
//! is only reported (`cargo test -p vortex-view contrast -- --nocapture`).

use super::*;

fn linear(channel: u8) -> f64 {
    let c = channel as f64 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(color: Color) -> f64 {
    let (r, g, b) = match color {
        Color::Rgb(r, g, b) => (r, g, b),
        // the palette name `black` is the terminal's black, taken as pure black here
        Color::Black => (0, 0, 0),
        color => panic!("expected an rgb color, found {color:?}"),
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

fn ratio(a: Color, b: Color) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The foreground of a scope, or the text's when it has none.
fn fg(theme: &Theme, scope: &str) -> Color {
    theme
        .get(scope)
        .fg
        .or(theme.get("ui.text").fg)
        .unwrap_or_else(|| panic!("no foreground for {scope}"))
}

/// The background of a scope, or the editor's when it has none.
fn bg(theme: &Theme, scope: &str) -> Color {
    theme
        .get(scope)
        .bg
        .or(theme.get("ui.background").bg)
        .unwrap_or_else(|| panic!("no background for {scope}"))
}

/// Which color of a scope a row takes.
#[derive(Clone, Copy)]
enum Part {
    Fg,
    Bg,
}
use Part::{Bg, Fg};

/// (description, first scope and part, second scope and part, minimum ratio)
type Row = (
    &'static str,
    (&'static str, Part),
    (&'static str, Part),
    f64,
);

const ROWS: &[Row] = &[
    (
        "text on background",
        ("ui.text", Fg),
        ("ui.background", Bg),
        7.0,
    ),
    (
        "comment on background",
        ("comment", Fg),
        ("ui.background", Bg),
        4.5,
    ),
    (
        "inactive text on background",
        ("ui.text.inactive", Fg),
        ("ui.background", Bg),
        4.5,
    ),
    (
        "text on cursorline",
        ("ui.text", Fg),
        ("ui.cursorline.primary", Bg),
        4.5,
    ),
    (
        "text on selection",
        ("ui.text", Fg),
        ("ui.selection", Bg),
        4.5,
    ),
    (
        "text on primary selection",
        ("ui.text", Fg),
        ("ui.selection.primary", Bg),
        4.5,
    ),
    (
        "string on its background",
        ("string", Fg),
        ("string", Bg),
        4.5,
    ),
    (
        "keyword on cursorline",
        ("keyword", Fg),
        ("ui.cursorline.primary", Bg),
        4.5,
    ),
    (
        "comment on cursorline",
        ("comment", Fg),
        ("ui.cursorline.primary", Bg),
        4.5,
    ),
    (
        "diff plus on background",
        ("diff.plus", Fg),
        ("ui.background", Bg),
        4.5,
    ),
    (
        "diff minus on background",
        ("diff.minus", Fg),
        ("ui.background", Bg),
        4.5,
    ),
    (
        "error on background",
        ("error", Fg),
        ("ui.background", Bg),
        4.5,
    ),
    (
        "warning on background",
        ("warning", Fg),
        ("ui.background", Bg),
        4.5,
    ),
    (
        "info on background",
        ("info", Fg),
        ("ui.background", Bg),
        4.5,
    ),
    (
        "hint on background",
        ("hint", Fg),
        ("ui.background", Bg),
        4.5,
    ),
    (
        "selection vs background",
        ("ui.selection", Bg),
        ("ui.background", Bg),
        1.3,
    ),
    (
        "cursor vs background",
        ("ui.cursor.primary", Bg),
        ("ui.background", Bg),
        3.0,
    ),
    (
        "cursor text on cursor",
        ("ui.cursor.primary", Fg),
        ("ui.cursor.primary", Bg),
        4.5,
    ),
];

const MARKDOWN_ROWS: &[Row] = &[
    (
        "heading 1 on its band",
        ("markup.heading.1", Fg),
        ("markup.heading.1", Bg),
        4.5,
    ),
    (
        "heading 2 on its band",
        ("markup.heading.2", Fg),
        ("markup.heading.2", Bg),
        4.5,
    ),
    (
        "heading 3 on its band",
        ("markup.heading.3", Fg),
        ("markup.heading.3", Bg),
        4.5,
    ),
    (
        "heading 4 on its background",
        ("markup.heading.4", Fg),
        ("markup.heading.4", Bg),
        4.5,
    ),
    (
        "heading 5 on its background",
        ("markup.heading.5", Fg),
        ("markup.heading.5", Bg),
        4.5,
    ),
    (
        "heading 6 on its background",
        ("markup.heading.6", Fg),
        ("markup.heading.6", Bg),
        4.5,
    ),
    (
        "heading 1 band vs background",
        ("markup.heading.1", Bg),
        ("ui.background", Bg),
        1.15,
    ),
    (
        "heading 2 band vs background",
        ("markup.heading.2", Bg),
        ("ui.background", Bg),
        1.15,
    ),
    (
        "heading 3 band vs background",
        ("markup.heading.3", Bg),
        ("ui.background", Bg),
        1.15,
    ),
    (
        "bold on its background",
        ("markup.bold", Fg),
        ("markup.bold", Bg),
        4.5,
    ),
    (
        "italic on its background",
        ("markup.italic", Fg),
        ("markup.italic", Bg),
        4.5,
    ),
    (
        "strikethrough on its background",
        ("markup.strikethrough", Fg),
        ("markup.strikethrough", Bg),
        4.5,
    ),
    (
        "unnumbered list on its background",
        ("markup.list.unnumbered", Fg),
        ("markup.list.unnumbered", Bg),
        4.5,
    ),
    (
        "numbered list on its background",
        ("markup.list.numbered", Fg),
        ("markup.list.numbered", Bg),
        4.5,
    ),
    (
        "checked item on its background",
        ("markup.list.checked", Fg),
        ("markup.list.checked", Bg),
        4.5,
    ),
    (
        "unchecked item on its background",
        ("markup.list.unchecked", Fg),
        ("markup.list.unchecked", Bg),
        4.5,
    ),
    (
        "quote on its background",
        ("markup.quote", Fg),
        ("markup.quote", Bg),
        4.5,
    ),
    (
        "link text on its background",
        ("markup.link.text", Fg),
        ("markup.link.text", Bg),
        4.5,
    ),
    (
        "link url on its background",
        ("markup.link.url", Fg),
        ("markup.link.url", Bg),
        4.5,
    ),
    (
        "link label on its background",
        ("markup.link.label", Fg),
        ("markup.link.label", Bg),
        4.5,
    ),
    (
        "inline code on its background",
        ("markup.raw.inline", Fg),
        ("markup.raw.inline", Bg),
        4.5,
    ),
    (
        "code block on its background",
        ("markup.raw.block", Fg),
        ("markup.raw.block", Bg),
        4.5,
    ),
    (
        "inline code bg vs background",
        ("markup.raw.inline", Bg),
        ("ui.background", Bg),
        1.15,
    ),
    (
        "code block bg vs background",
        ("markup.raw.block", Bg),
        ("ui.background", Bg),
        1.15,
    ),
    (
        "render dim on background",
        ("ui.markdown.dim", Fg),
        ("ui.background", Bg),
        3.0,
    ),
    (
        "render border on background",
        ("ui.markdown.border", Fg),
        ("ui.background", Bg),
        2.0,
    ),
    (
        "reading line vs background",
        ("ui.markdown.reading", Bg),
        ("ui.background", Bg),
        1.1,
    ),
    (
        "text on reading line",
        ("ui.text", Fg),
        ("ui.markdown.reading", Bg),
        7.0,
    ),
];

fn color_of(theme: &Theme, (scope, part): (&str, Part)) -> Color {
    match part {
        Fg => fg(theme, scope),
        Bg => bg(theme, scope),
    }
}

/// Each row of `rows` on `theme`: its description, the ratio, the minimum, and whether the
/// ratio reaches it.
fn report(theme: &Theme, rows: &[Row]) -> Vec<(String, f64, f64, bool)> {
    rows.iter()
        .map(|&(description, a, b, minimum)| {
            let ratio = ratio(color_of(theme, a), color_of(theme, b));
            (description.to_string(), ratio, minimum, ratio >= minimum)
        })
        .collect()
}

fn print_report(theme: &Theme, rows: &[Row]) {
    println!("contrast of the {} theme", theme.name());
    println!("{:<32} {:>7} {:>5}  result", "pair", "ratio", "min");
    for (description, ratio, minimum, pass) in report(theme, rows) {
        let result = if pass { "PASS" } else { "SHORT" };
        println!("{description:<32} {ratio:>7.2} {minimum:>5.1}  {result}");
    }
}

#[test]
fn the_wcag_formula_matches_known_values() {
    let black = Color::Rgb(0, 0, 0);
    let white = Color::Rgb(255, 255, 255);
    assert!((ratio(black, white) - 21.0).abs() < 1e-9);
    assert!((ratio(white, white) - 1.0).abs() < 1e-9);
    // #777777 on white is the well-known 4.48
    assert!((ratio(Color::Rgb(0x77, 0x77, 0x77), white) - 4.48).abs() < 0.01);
}

#[test]
fn contrast_of_the_phosphor_theme_meets_its_minimums() {
    let theme = Loader::new(&[]).load(PHOSPHOR_THEME_NAME).unwrap();
    print_report(&theme, ROWS);
    let short: Vec<_> = report(&theme, ROWS)
        .into_iter()
        .filter(|(_, _, _, pass)| !pass)
        .map(|(description, ratio, minimum, _)| format!("{description}: {ratio:.2} < {minimum}"))
        .collect();
    assert!(short.is_empty(), "too little contrast: {short:#?}");
}

/// The phosphor theme's syntax, with Alabaster's restraint: punctuation and operators recede
/// (5.8:1 on black, down from 7.8 and 8.3) but stay readable, on the cursor line too; every
/// literal value reads on the strings' shade.
const PHOSPHOR_SYNTAX_ROWS: &[Row] = &[
    (
        "punctuation on background",
        ("punctuation", Fg),
        ("ui.background", Bg),
        4.5,
    ),
    (
        "operator on background",
        ("operator", Fg),
        ("ui.background", Bg),
        4.5,
    ),
    (
        "punctuation on cursorline",
        ("punctuation.bracket", Fg),
        ("ui.cursorline.primary", Bg),
        4.5,
    ),
    (
        "constant on its shade",
        ("constant", Fg),
        ("constant", Bg),
        4.5,
    ),
    (
        "number on its shade",
        ("constant.numeric", Fg),
        ("constant.numeric", Bg),
        4.5,
    ),
    (
        "escape on its shade",
        ("constant.character.escape", Fg),
        ("constant.character.escape", Bg),
        4.5,
    ),
    (
        "function on background",
        ("function", Fg),
        ("ui.background", Bg),
        7.0,
    ),
];

#[test]
fn the_phosphor_syntax_keeps_alabasters_order() {
    let theme = Loader::new(&[]).load(PHOSPHOR_THEME_NAME).unwrap();
    print_report(&theme, PHOSPHOR_SYNTAX_ROWS);
    let short: Vec<_> = report(&theme, PHOSPHOR_SYNTAX_ROWS)
        .into_iter()
        .filter(|(_, _, _, pass)| !pass)
        .map(|(description, ratio, minimum, _)| format!("{description}: {ratio:.2} < {minimum}"))
        .collect();
    assert!(short.is_empty(), "too little contrast: {short:#?}");

    // punctuation below comments, comments below the text, the functions above it; keywords
    // are bold at the text's brightness
    let background = bg(&theme, "ui.background");
    let of = |scope: &str| ratio(fg(&theme, scope), background);
    let order = ["punctuation", "comment", "ui.text", "function"];
    for pair in order.windows(2) {
        assert!(
            of(pair[0]) < of(pair[1]),
            "{} {:.2} vs {} {:.2}",
            pair[0],
            of(pair[0]),
            pair[1],
            of(pair[1])
        );
    }
    assert_eq!(fg(&theme, "keyword"), fg(&theme, "ui.text"));
    assert!(theme.get("keyword").add_modifier.contains(Modifier::BOLD));
    // strings and every literal value share one shade
    for scope in ["constant", "constant.numeric", "constant.builtin"] {
        assert_eq!(bg(&theme, scope), bg(&theme, "string"), "{scope}");
    }
}

/// Reports, never asserts: the vortex theme is not to be changed.
#[test]
fn contrast_of_the_vortex_theme_is_reported() {
    let theme = Loader::new(&[]).load(DEFAULT_THEME_NAME).unwrap();
    print_report(&theme, ROWS);
    assert_eq!(report(&theme, ROWS).len(), ROWS.len());
}

#[test]
fn contrast_of_markdown_is_enough_in_every_built_in_theme() {
    for &name in VORTEX_THEMES {
        let theme = Loader::new(&[]).load(name).unwrap();
        print_report(&theme, MARKDOWN_ROWS);
        let short: Vec<_> = report(&theme, MARKDOWN_ROWS)
            .into_iter()
            .filter(|(_, _, _, pass)| !pass)
            .map(|(description, ratio, minimum, _)| {
                format!("{description}: {ratio:.2} < {minimum}")
            })
            .collect();
        assert!(short.is_empty(), "{name}: too little contrast: {short:#?}");
    }
}

/// Codex's tints (cards and their titles) read on the background, in every built-in theme.
#[test]
fn contrast_of_codex_tints_is_enough_in_every_built_in_theme() {
    for &name in VORTEX_THEMES {
        let theme = Loader::new(&[]).load(name).unwrap();
        let background = bg(&theme, "ui.background");
        let short: Vec<String> = (0..CODEX_TINTS.len())
            .filter_map(|index| {
                let fg = theme.codex_tint(index).fg.or(theme.get("ui.text").fg)?;
                let ratio = ratio(fg, background);
                (ratio < 4.5).then(|| format!("tint {}: {ratio:.2} < 4.5", index + 1))
            })
            .collect();
        assert!(short.is_empty(), "{name}: too little contrast: {short:#?}");
    }
}

/// Codex's relations (the minimap's lines) are set in every built-in theme, not left to the
/// keyword's color, and read on the background.
#[test]
fn contrast_of_codex_relations_is_enough_in_every_built_in_theme() {
    for &name in VORTEX_THEMES {
        let theme = Loader::new(&[]).load(name).unwrap();
        assert!(
            theme.try_get_exact("ui.codex.relation").is_some(),
            "{name}: ui.codex.relation is not set"
        );
        let relation = theme.codex_relation().fg.expect("a color");
        let background = bg(&theme, "ui.background");
        let ratio = ratio(relation, background);
        assert!(ratio >= 4.5, "{name}: relations {ratio:.2} < 4.5");
        // and it is not the dimmed structure's grey, nor the cursor
        assert_ne!(Some(relation), theme.get("ui.text.inactive").fg, "{name}");
    }
}

/// The Archive's changes are set in every built-in theme, read on the background and under
/// Codex's cursor, and are told apart from each other and from what is dimmed.
#[test]
fn contrast_of_codex_archive_is_enough_in_every_built_in_theme() {
    for &name in VORTEX_THEMES {
        let theme = Loader::new(&[]).load(name).unwrap();
        let background = bg(&theme, "ui.background");
        let cursor = theme.codex_cursor().bg.unwrap_or(background);
        let inactive = theme.get("ui.text.inactive").fg;
        let mut colors = Vec::new();
        for change in ["added", "changed", "deleted"] {
            let scope = format!("ui.codex.archive.{change}");
            assert!(
                theme.try_get_exact(&scope).is_some(),
                "{name}: {scope} is not set"
            );
            let color = theme.codex_archive(change).fg.expect("a color");
            let on_background = ratio(color, background);
            let on_cursor = ratio(color, cursor);
            println!("{name}: {scope} {on_background:.2}, under the cursor {on_cursor:.2}");
            assert!(
                on_background >= 4.5,
                "{name}: {scope} {on_background:.2} < 4.5"
            );
            assert!(
                on_cursor >= 3.0,
                "{name}: {scope} {on_cursor:.2} < 3 under the cursor"
            );
            assert_ne!(Some(color), inactive, "{name}: {scope} is dimmed");
            assert!(!colors.contains(&color), "{name}: {scope} is not its own");
            colors.push(color);
        }
    }
}

/// Codex's cursor (the Index's too) is a background: the text and the directories' color read
/// on it, in every built-in theme.
#[test]
fn contrast_of_codex_cursor_is_enough_in_every_built_in_theme() {
    for &name in VORTEX_THEMES {
        let theme = Loader::new(&[]).load(name).unwrap();
        let cursor = theme
            .codex_cursor()
            .bg
            .or(theme.get("ui.background").bg)
            .unwrap();
        let text = theme.get("ui.text").fg.unwrap();
        let directory = theme.get("ui.text.directory").fg.unwrap_or(text);
        let mut short = Vec::new();
        let on_text = ratio(text, cursor);
        if on_text < 4.5 {
            short.push(format!("ui.text under the cursor: {on_text:.2} < 4.5"));
        }
        let on_directory = ratio(directory, cursor);
        if on_directory < 3.0 {
            short.push(format!(
                "ui.text.directory under the cursor: {on_directory:.2} < 3"
            ));
        }
        assert!(short.is_empty(), "{name}: {short:#?}");
    }
}

/// The Folio runs' results (drawn after a block's fence) and the marks for hidden characters
/// are set in every built-in theme and read on the background.
#[test]
fn contrast_of_folio_runs_is_enough_in_every_built_in_theme() {
    for &name in VORTEX_THEMES {
        let theme = Loader::new(&[]).load(name).unwrap();
        let mut short = Vec::new();
        for state in ["running", "passed", "failed", "stopped", "char"] {
            let scope = format!("ui.folio.run.{state}");
            let style = theme.try_get_exact(&scope);
            assert!(style.is_some(), "{name}: {scope} is not set");
            let style = style.unwrap();
            let fg = style.fg.or(theme.get("ui.text").fg).unwrap();
            let bg = style.bg.or(theme.get("ui.background").bg).unwrap();
            let ratio = ratio(fg, bg);
            if ratio < 4.5 {
                short.push(format!("{scope}: {ratio:.2} < 4.5"));
            }
        }
        assert!(short.is_empty(), "{name}: too little contrast: {short:#?}");
    }
}

/// Whitespace rendering puts a glyph on every line and in every indent, so it must be quiet:
/// visible when looked for (at least 1.3 against the background, the bar of a selection), well
/// under the text (at most half the text's ratio) and no brighter than the indent guides, which
/// it is as weighty as (at most 0.1 above them), in every built-in theme.
#[test]
fn contrast_of_whitespace_is_quiet_in_every_built_in_theme() {
    for &name in VORTEX_THEMES {
        let theme = Loader::new(&[]).load(name).unwrap();
        let background = bg(&theme, "ui.background");
        let whitespace = ratio(fg(&theme, "ui.virtual.whitespace"), background);
        let text = ratio(fg(&theme, "ui.text"), background);
        let guide = ratio(fg(&theme, "ui.virtual.indent-guide"), background);
        println!("{name}: whitespace {whitespace:.2}, guide {guide:.2}, text {text:.2}");
        assert!(
            whitespace >= 1.3,
            "{name}: whitespace {whitespace:.2} < 1.3"
        );
        assert!(
            whitespace <= text / 2.0,
            "{name}: whitespace {whitespace:.2} > half of the text's {text:.2}"
        );
        assert!(
            whitespace <= guide + 0.1,
            "{name}: whitespace {whitespace:.2} is brighter than the indent guide {guide:.2}"
        );
    }
}

/// The mono theme's own minimums. Alabaster Mono's steps: text well over 7:1, comments
/// readable, punctuation deliberately dim (Alabaster's own is 2.5:1), strings readable on their
/// shade; the reds at what they're drawn as (red marks signs and underlines, which WCAG asks
/// 3:1 of); the modes, selections and menus readable as text.
const MONO_ROWS: &[Row] = &[
    (
        "text on background",
        ("ui.text", Fg),
        ("ui.background", Bg),
        7.0,
    ),
    (
        "variable on background",
        ("variable", Fg),
        ("ui.background", Bg),
        7.0,
    ),
    (
        "keyword on background",
        ("keyword", Fg),
        ("ui.background", Bg),
        7.0,
    ),
    (
        "function on background",
        ("function", Fg),
        ("ui.background", Bg),
        7.0,
    ),
    (
        "type on background",
        ("type", Fg),
        ("ui.background", Bg),
        7.0,
    ),
    (
        "comment on background",
        ("comment", Fg),
        ("ui.background", Bg),
        4.5,
    ),
    (
        // Alabaster Mono's comment step is 4.15:1 on its own background
        "comment on cursorline",
        ("comment", Fg),
        ("ui.cursorline.primary", Bg),
        4.0,
    ),
    (
        "punctuation on background",
        ("punctuation", Fg),
        ("ui.background", Bg),
        2.0,
    ),
    (
        "operator on background",
        ("operator", Fg),
        ("ui.background", Bg),
        2.0,
    ),
    (
        "inlay hint on background",
        ("ui.virtual.inlay-hint", Fg),
        ("ui.background", Bg),
        2.0,
    ),
    ("string on its shade", ("string", Fg), ("string", Bg), 7.0),
    (
        "constant on its shade",
        ("constant", Fg),
        ("constant", Bg),
        7.0,
    ),
    (
        "escape on its shade",
        ("constant.character.escape", Fg),
        ("constant.character.escape", Bg),
        4.5,
    ),
    (
        "string shade vs background",
        ("string", Bg),
        ("ui.background", Bg),
        1.25,
    ),
    (
        "escape shade vs string shade",
        ("constant.character.escape", Bg),
        ("string", Bg),
        1.15,
    ),
    (
        "diff plus on background",
        ("diff.plus", Fg),
        ("ui.background", Bg),
        7.0,
    ),
    (
        "diff minus on background",
        ("diff.minus", Fg),
        ("ui.background", Bg),
        3.0,
    ),
    (
        "diff delta on background",
        ("diff.delta", Fg),
        ("ui.background", Bg),
        4.5,
    ),
    (
        "error on background",
        ("error", Fg),
        ("ui.background", Bg),
        3.0,
    ),
    (
        "warning on background",
        ("warning", Fg),
        ("ui.background", Bg),
        4.5,
    ),
    (
        "conflict on background",
        ("conflict", Fg),
        ("ui.background", Bg),
        4.5,
    ),
    (
        "info on background",
        ("info", Fg),
        ("ui.background", Bg),
        4.5,
    ),
    (
        "hint on background",
        ("hint", Fg),
        ("ui.background", Bg),
        4.5,
    ),
    (
        "added line in a hunk on its band",
        ("diff.plus", Fg),
        ("diff.plus.line", Bg),
        7.0,
    ),
    (
        "text on cursorline",
        ("ui.text", Fg),
        ("ui.cursorline.primary", Bg),
        4.5,
    ),
    (
        "text on selection",
        ("ui.text", Fg),
        ("ui.selection", Bg),
        4.5,
    ),
    (
        "text on primary selection",
        ("ui.text", Fg),
        ("ui.selection.primary", Bg),
        4.5,
    ),
    (
        "normal mode",
        ("ui.statusline.normal", Fg),
        ("ui.statusline.normal", Bg),
        4.5,
    ),
    (
        "insert mode",
        ("ui.statusline.insert", Fg),
        ("ui.statusline.insert", Bg),
        4.5,
    ),
    (
        "select mode",
        ("ui.statusline.select", Fg),
        ("ui.statusline.select", Bg),
        4.5,
    ),
    (
        "cursor text on cursor",
        ("ui.cursor.primary", Fg),
        ("ui.cursor.primary", Bg),
        4.5,
    ),
    (
        "cursor vs background",
        ("ui.cursor.primary", Bg),
        ("ui.background", Bg),
        3.0,
    ),
    (
        "selected menu item",
        ("ui.menu.selected", Fg),
        ("ui.menu.selected", Bg),
        4.5,
    ),
    ("menu", ("ui.menu", Fg), ("ui.menu", Bg), 4.5),
    ("popup", ("ui.popup", Fg), ("ui.popup", Bg), 4.5),
    (
        "jump label",
        ("ui.virtual.jump-label", Fg),
        ("ui.virtual.jump-label", Bg),
        4.5,
    ),
    (
        "dashboard key",
        ("ui.dashboard.key", Fg),
        ("ui.dashboard.key", Bg),
        4.5,
    ),
    (
        "picker match on background",
        ("ui.picker.match", Fg),
        ("ui.background", Bg),
        4.5,
    ),
];

#[test]
fn contrast_of_the_mono_theme_meets_its_minimums() {
    let theme = Loader::new(&[]).load(MONO_THEME_NAME).unwrap();
    print_report(&theme, MONO_ROWS);
    let short: Vec<_> = report(&theme, MONO_ROWS)
        .into_iter()
        .filter(|(_, _, _, pass)| !pass)
        .map(|(description, ratio, minimum, _)| format!("{description}: {ratio:.2} < {minimum}"))
        .collect();
    assert!(short.is_empty(), "too little contrast: {short:#?}");

    // comments clearly dimmer than the text (at most half its ratio), punctuation dimmer still
    let background = bg(&theme, "ui.background");
    let of = |scope: &str| ratio(fg(&theme, scope), background);
    let (text, comment, punctuation) = (of("ui.text"), of("comment"), of("punctuation"));
    assert!(
        comment <= text / 2.0,
        "comment {comment:.2} vs text {text:.2}"
    );
    assert!(
        punctuation < comment,
        "punctuation {punctuation:.2} vs comment {comment:.2}"
    );

    // the selections stand out from the background at least as the vortex theme's do
    let vortex = Loader::new(&[]).load(DEFAULT_THEME_NAME).unwrap();
    for scope in ["ui.selection", "ui.selection.primary"] {
        let mono = ratio(bg(&theme, scope), background);
        let theirs = ratio(bg(&vortex, scope), bg(&vortex, "ui.background"));
        assert!(
            mono >= theirs,
            "{scope}: {mono:.2} < the vortex theme's {theirs:.2}"
        );
    }
}

/// The debugger's marks are set in every built-in theme with colors of its own: the badge that
/// says a live program can be changed reads as text, and so does the mark of a value changed by
/// hand, which is not the changed values' style; the underlines of the followed variable and the
/// record line's glyphs show against what they are drawn on.
#[test]
fn contrast_of_debugger_marks_is_enough_in_every_built_in_theme() {
    for &name in VORTEX_THEMES {
        let theme = Loader::new(&[]).load(name).unwrap();
        let set = |scope: &str| {
            theme
                .try_get_exact(scope)
                .unwrap_or_else(|| panic!("{name}: {scope} is not set"))
        };
        let check = |what: &str, a: Color, b: Color, minimum: f64| {
            let ratio = ratio(a, b);
            println!("{name}: {what} {ratio:.2}");
            assert!(ratio >= minimum, "{name}: {what} {ratio:.2} < {minimum}");
        };

        let badge = set("ui.modebar.state.overwrite");
        check(
            "overwrite badge",
            badge.fg.expect("a color"),
            badge.bg.expect("a filled badge"),
            4.5,
        );
        assert!(badge.add_modifier.contains(Modifier::BOLD), "{name}");
        for state in [
            "following",
            "looking",
            "idle",
            "playing",
            "paused",
            "rewind",
            "loading",
        ] {
            let other = theme.get(&format!("ui.modebar.state.{state}"));
            assert_ne!(badge, other, "{name}: overwrite looks like {state}");
        }

        let by_hand = set("ui.debug.value.by-hand");
        check(
            "value changed by hand",
            by_hand.fg.expect("a color"),
            bg(&theme, "ui.debug.panel"),
            4.5,
        );
        assert_ne!(by_hand, theme.get("ui.debug.value.changed"), "{name}");

        let background = bg(&theme, "ui.background");
        for mark in ["declared", "written", "read", "used"] {
            let scope = format!("ui.debug.variable.{mark}");
            let style = set(&scope);
            let color = style.underline_color.expect("an underline color");
            check(&scope, color, background, 3.0);
            assert_eq!(style.bg, None, "{name}: {scope} is a filled block");
        }

        let line = bg(&theme, "ui.modebar.lineline");
        for glyph in ["read", "write"] {
            let scope = format!("ui.modebar.lineline.{glyph}");
            set(&scope);
            check(&scope, fg(&theme, &scope), line, 3.0);
        }
    }
}

/// The places of the followed variable are told apart without color, and on a terminal that
/// draws every underline style as a plain one: by their modifiers, or by being underlined at all.
#[test]
fn the_variable_marks_differ_without_color_or_underline_style() {
    for &name in VORTEX_THEMES.iter().chain(&["base16_default"]) {
        let theme = Loader::new(&[]).load(name).unwrap();
        let marks: Vec<_> = ["declared", "written", "read", "used"]
            .iter()
            .map(|mark| {
                let scope = format!("ui.debug.variable.{mark}");
                let style = theme
                    .try_get_exact(&scope)
                    .unwrap_or_else(|| panic!("{name}: {scope} is not set"));
                assert!(
                    !style.add_modifier.contains(Modifier::REVERSED) && style.bg.is_none(),
                    "{name}: {scope} looks like a cursor"
                );
                (mark, (style.add_modifier, style.underline_style.is_some()))
            })
            .collect();
        for (index, (mark, look)) in marks.iter().enumerate() {
            for (other, theirs) in &marks[index + 1..] {
                assert_ne!(look, theirs, "{name}: {mark} and {other} look alike");
            }
        }

        let breakpoint = theme.get("ui.modebar.lineline.breakpoint");
        for glyph in ["read", "write"] {
            let scope = format!("ui.modebar.lineline.{glyph}");
            let style = theme.try_get_exact(&scope);
            assert!(style.is_some(), "{name}: {scope} is not set");
            assert_ne!(style, Some(breakpoint), "{name}: {scope}");
        }
    }
}
