//! The mono theme (`mono_theme.toml`): Alabaster Mono's greys over the vortex theme, with its reds
//! as the only hue. It must leave no purple anywhere, take over every syntax and Markdown scope of
//! its parent, and keep Alabaster Mono's type weights.

use super::*;

/// The vortex theme's purples, by palette name: none of their values may show in the mono
/// theme, under that name or as a copy of the hex.
const PURPLES: &[&str] = &[
    "purple",
    "purple_mid",
    "purple_light",
    "purple_soft",
    "purple_dark",
    "cursor",
    "cursor_dim",
    "plum",
    "selection",
    "selection_primary",
    "codex_cursor",
    "band_purple",
    "mode_screen",
];

/// The keys of a theme file that aren't scopes.
const NOT_SCOPES: &[&str] = &["palette", "effects", "inherits"];

fn mono() -> Theme {
    Loader::new(&[]).load(MONO_THEME_NAME).unwrap()
}

/// A palette color of the vortex theme.
fn vortex_color(name: &str) -> Color {
    let palette = DEFAULT_THEME_DATA["palette"].as_table().unwrap();
    ThemePalette::string_to_rgb(palette[name].as_str().unwrap()).unwrap()
}

fn scope_keys(data: &Value) -> Vec<String> {
    data.as_table()
        .unwrap()
        .keys()
        .filter(|key| !NOT_SCOPES.contains(&key.as_str()))
        .cloned()
        .collect()
}

/// The scopes of the syntax and of Markdown: not the UI's, not the diagnostics'.
fn is_syntax(scope: &str) -> bool {
    !scope.starts_with("ui.")
        && !scope.starts_with("diagnostic")
        && !matches!(scope, "error" | "warning" | "info" | "hint" | "conflict")
        && !scope.starts_with("diff.watch")
}

/// Every style the theme has, its own and its parent's: the UI's and the syntax's.
fn all_styles(theme: &Theme) -> Vec<(&String, Style)> {
    theme
        .styles
        .iter()
        .map(|(scope, style)| (scope, *style))
        .collect()
}

#[test]
fn the_mono_theme_is_built_in_listed_and_loads_without_warnings() {
    assert!(BUILT_IN_THEMES.contains(&MONO_THEME_NAME));
    assert!(VORTEX_THEMES.contains(&MONO_THEME_NAME));
    let (theme, warnings) = Theme::from_toml(MONO_THEME_DATA.clone());
    assert!(warnings.is_empty(), "{warnings:?}");
    let (loaded, warnings) = Loader::new(&[])
        .load_with_warnings(MONO_THEME_NAME)
        .unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(loaded.name(), MONO_THEME_NAME);
    assert_eq!(loaded.scopes(), theme.scopes());
    // it inherits the vortex theme: every scope of its parent is there, and its effects
    let vortex = Loader::new(&[]).load(DEFAULT_THEME_NAME).unwrap();
    for scope in vortex.styles.keys() {
        assert!(loaded.styles.contains_key(scope), "{scope} is missing");
    }
    assert_eq!(loaded.effects(), vortex.effects());
}

#[test]
fn a_user_theme_can_inherit_the_mono_theme() {
    let dir = tempfile::tempdir().unwrap();
    let themes = dir.path().join("themes");
    std::fs::create_dir_all(&themes).unwrap();
    std::fs::write(
        themes.join("child.toml"),
        "inherits = \"vortex_mono\"\n\"ui.text\" = \"#123456\"\n",
    )
    .unwrap();
    let loader = Loader::new(&[dir.path().to_path_buf()]);
    let (child, warnings) = loader.load_with_warnings("child").unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(child.get("ui.text").fg, Some(Color::Rgb(0x12, 0x34, 0x56)));
    assert_eq!(child.get("comment"), mono().get("comment"));
}

#[test]
fn the_mono_theme_has_no_purple() {
    let purples: Vec<(&str, Color)> = PURPLES
        .iter()
        .map(|&name| (name, vortex_color(name)))
        .collect();
    let theme = mono();
    let mut found = Vec::new();
    for (scope, style) in all_styles(&theme) {
        for (part, color) in [
            ("fg", style.fg),
            ("bg", style.bg),
            ("underline", style.underline_color),
        ] {
            if let Some(&(name, _)) = purples.iter().find(|(_, purple)| Some(*purple) == color) {
                found.push(format!("{scope} {part}: {name}"));
            }
        }
    }
    // and the styles the code falls back to when a scope isn't set
    for index in 0..CODEX_TINTS.len() {
        let fg = theme.codex_tint(index).fg;
        if purples.iter().any(|&(_, purple)| Some(purple) == fg) {
            found.push(format!("codex tint {}", index + 1));
        }
    }
    for (what, style) in [
        ("codex relation", theme.codex_relation()),
        ("codex folio", theme.codex_folio()),
        ("codex cursor", theme.codex_cursor()),
        ("codex archive added", theme.codex_archive("added")),
        ("codex archive changed", theme.codex_archive("changed")),
        ("codex archive deleted", theme.codex_archive("deleted")),
        ("picker match", theme.picker_match()),
    ] {
        for color in [style.fg, style.bg] {
            if purples.iter().any(|&(_, purple)| Some(purple) == color) {
                found.push(what.to_string());
            }
        }
    }
    assert!(found.is_empty(), "purple in the mono theme: {found:#?}");
}

#[test]
fn the_mono_dashboard_logo_is_red() {
    let logo = mono().get("ui.dashboard.logo");
    assert_eq!(logo.fg, Some(vortex_color("red")));
    assert!(logo.add_modifier.contains(Modifier::BOLD));
    assert_eq!(
        mono().get("ui.dashboard.spinner").fg,
        Some(vortex_color("red"))
    );
}

#[test]
fn the_mono_modes_are_told_apart() {
    let theme = mono();
    let modes = ["normal", "insert", "select"];
    let statusline: Vec<Style> = modes
        .iter()
        .map(|mode| theme.get(&format!("ui.statusline.{mode}")))
        .collect();
    let cursor: Vec<Style> = modes
        .iter()
        .map(|mode| theme.get(&format!("ui.cursor.primary.{mode}")))
        .collect();
    for (a, b) in [(0, 1), (0, 2), (1, 2)] {
        assert_ne!(
            statusline[a].bg, statusline[b].bg,
            "the statusline of {} and {}",
            modes[a], modes[b]
        );
        assert_ne!(
            cursor[a].bg, cursor[b].bg,
            "the primary cursor of {} and {}",
            modes[a], modes[b]
        );
    }
}

/// Every syntax and Markdown scope the vortex theme sets is set again in the mono theme, so no
/// color of the vortex theme's syntax shows through: the reds of diffs and errors included, so
/// each choice is written down there.
#[test]
fn the_mono_theme_sets_every_syntax_scope_of_the_vortex_theme() {
    let mono: Value =
        toml::from_str(include_str!("../../mono_theme.toml")).expect("the mono theme parses");
    let own = scope_keys(&mono);
    let missing: Vec<String> = scope_keys(&DEFAULT_THEME_DATA)
        .into_iter()
        .filter(|scope| is_syntax(scope) && !own.contains(scope))
        .collect();
    assert!(missing.is_empty(), "left to the vortex theme: {missing:#?}");
}

/// Alabaster Mono's weights: bold only for Markdown's headings and bold text and for errors,
/// italic only for Markdown's italic text; never in code.
#[test]
fn the_mono_syntax_has_no_bold_or_italic_beyond_alabaster_monos() {
    let theme = mono();
    let mut found = Vec::new();
    for (scope, style) in all_styles(&theme) {
        if !is_syntax(scope) {
            continue;
        }
        let bold_allowed = scope.starts_with("markup.heading") || scope == "markup.bold";
        if style.add_modifier.contains(Modifier::BOLD) && !bold_allowed {
            found.push(format!("{scope}: bold"));
        }
        if style.add_modifier.contains(Modifier::ITALIC) && scope != "markup.italic" {
            found.push(format!("{scope}: italic"));
        }
    }
    assert!(found.is_empty(), "{found:#?}");
    assert!(theme.get("error").add_modifier.contains(Modifier::BOLD));
}

/// The few colors of the syntax are the vortex theme's reds, by meaning; additions, info and
/// hints are greys, not a hue.
#[test]
fn the_mono_colors_are_the_vortex_reds_by_meaning() {
    let theme = mono();
    let fg = |scope: &str| theme.get(scope).fg;
    let underline = |scope: &str| theme.get(scope).underline_color;
    let red = Some(vortex_color("red"));
    let faded = Some(vortex_color("red_faded"));
    let light = Some(vortex_color("red_light"));
    assert_eq!(fg("diff.minus"), red);
    assert_eq!(fg("error"), red);
    assert_eq!(underline("diagnostic.error"), red);
    assert_eq!(fg("diff.delta"), faded);
    assert_eq!(fg("warning"), faded);
    assert_eq!(underline("diagnostic.warning"), faded);
    assert_eq!(fg("diff.delta.conflict"), light);
    assert_eq!(fg("conflict"), light);
    let greys: Vec<Color> = ["n_8", "n_9", "n_10", "n_11"]
        .iter()
        .map(|name| vortex_color(name))
        .collect();
    for scope in ["diff.plus", "info", "hint"] {
        let color = fg(scope).unwrap();
        assert!(greys.contains(&color), "{scope}: {color:?} is not a grey");
    }
    assert_eq!(fg("diff.plus"), Some(vortex_color("n_11")));
}

/// A picker's fuzzy matches are red in the mono theme, through their own scope, while `special`
/// (Rust's `?` and `derive`) stays plain text; a theme without the scope keeps `special`.
#[test]
fn the_mono_picker_matches_are_red_and_special_is_plain() {
    let theme = mono();
    assert_eq!(theme.picker_match().fg, Some(vortex_color("red_light")));
    assert!(theme.picker_match().add_modifier.contains(Modifier::BOLD));
    assert_eq!(theme.get("special").fg, theme.get("ui.text").fg);
    let vortex = Loader::new(&[]).load(DEFAULT_THEME_NAME).unwrap();
    assert_eq!(vortex.picker_match().fg, vortex.get("special").fg);
}
