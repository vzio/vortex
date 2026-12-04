//! WCAG contrast checks of a theme's colors: the matrix theme must meet them, the vortex theme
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
fn contrast_of_the_matrix_theme_meets_its_minimums() {
    let theme = Loader::new(&[]).load(MATRIX_THEME_NAME).unwrap();
    print_report(&theme, ROWS);
    let short: Vec<_> = report(&theme, ROWS)
        .into_iter()
        .filter(|(_, _, _, pass)| !pass)
        .map(|(description, ratio, minimum, _)| format!("{description}: {ratio:.2} < {minimum}"))
        .collect();
    assert!(short.is_empty(), "too little contrast: {short:#?}");
}

/// Reports, never asserts: the vortex theme is not to be changed.
#[test]
fn contrast_of_the_vortex_theme_is_reported() {
    let theme = Loader::new(&[]).load(DEFAULT_THEME_NAME).unwrap();
    print_report(&theme, ROWS);
    assert_eq!(report(&theme, ROWS).len(), ROWS.len());
}

#[test]
fn contrast_of_markdown_is_enough_in_both_themes() {
    for name in [DEFAULT_THEME_NAME, MATRIX_THEME_NAME] {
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

/// Codex's tints (cards and their titles) read on the background, in both built-in themes.
#[test]
fn contrast_of_codex_tints_is_enough_in_both_themes() {
    for name in [DEFAULT_THEME_NAME, MATRIX_THEME_NAME] {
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

/// Codex's colors by kind (cards, blocks, blips) read on the background and under the cursor,
/// and are told apart by lightness, whatever the reader's color vision (in the matrix theme,
/// lightness is all there is); its lines are visible yet fainter than the tree lines, which are
/// stronger than the connections.
#[test]
fn contrast_of_codex_kinds_is_enough_in_both_themes() {
    for name in [DEFAULT_THEME_NAME, MATRIX_THEME_NAME] {
        let theme = Loader::new(&[]).load(name).unwrap();
        let background = bg(&theme, "ui.background");
        let cursor = theme
            .codex_cursor()
            .bg
            .or(theme.get("ui.background").bg)
            .unwrap();
        let text = theme.get("ui.text").fg.unwrap();
        let kind = |index: usize| theme.codex_kind(index).fg.unwrap_or(text);
        let line = |index: usize| theme.codex_line(index).fg.unwrap_or(text);
        let mut short = Vec::new();
        for (index, (scope, _)) in CODEX_KINDS.iter().enumerate() {
            let on_background = ratio(kind(index), background);
            if on_background < 4.5 {
                short.push(format!("{scope}: {on_background:.2} < 4.5"));
            }
            let on_cursor = ratio(kind(index), cursor);
            if on_cursor < 3.0 {
                short.push(format!("{scope} under the cursor: {on_cursor:.2} < 3"));
            }
            for (other, (other_scope, _)) in CODEX_KINDS.iter().enumerate().skip(index + 1) {
                let apart = ratio(kind(index), kind(other));
                if apart < 1.2 {
                    short.push(format!("{scope} and {other_scope}: {apart:.2} < 1.2 apart"));
                }
            }
        }
        let tree = ratio(line(0), background);
        for (index, scope) in CODEX_LINES.iter().enumerate() {
            let visible = ratio(line(index), background);
            if visible < 2.0 {
                short.push(format!("{scope}: {visible:.2} < 2"));
            }
            if index > 0 && visible >= tree {
                short.push(format!(
                    "{scope}: {visible:.2}, not fainter than tree lines ({tree:.2})"
                ));
            }
        }
        assert!(short.is_empty(), "{name}: {short:#?}");
    }
}
