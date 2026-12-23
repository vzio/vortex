//! The last row of a terminal's window: a thin line with a label on its right, in place of a
//! statusline (`terminal/line.rs`), against a real shell.

use termina::event::Event;
use vortex_term::application::Application;
use vortex_view::{
    graphics::{Color, Modifier, Style},
    Theme, ViewId,
};

use super::git_log::screen_rows;
use super::helpers::AppBuilder;
use super::terminal::{area_of, config_with_shell, has_prompt, open_panel, Harness};

/// The last row of the window: its text, and the style of its label (of its first letter).
fn last_row(app: &Application, view: ViewId) -> (String, Style) {
    let area = area_of(app, view);
    let y = area.bottom() - 1;
    let screen = app.screen();
    let cells: Vec<_> = (area.left()..area.right())
        .map(|x| screen.get(x, y).unwrap())
        .collect();
    let text = cells.iter().map(|cell| cell.symbol.as_str()).collect();
    let label = cells
        .iter()
        .find(|cell| cell.symbol.chars().all(|c| c.is_alphanumeric()))
        .map_or(Style::default(), |cell| cell.style());
    (text, label)
}

fn scratch_row(app: &Application) -> String {
    last_row(app, scratch(app)).0
}

fn scratch(app: &Application) -> ViewId {
    let screen = app.editor.terminals.scratch.expect("a scratch terminal");
    app.editor.view_of(screen).expect("shown")
}

fn focus(app: &Application) -> ViewId {
    app.editor.tree.focus
}

fn theme(extra: &str) -> Theme {
    let theme = format!(
        r##"
"ui.selection" = {{ bg = "#101010" }}
"ui.window" = "#111111"
"ui.text" = "#222222"
"ui.terminal.label" = "#333333"
"ui.terminal.label.focused" = "#444444"
"ui.terminal.label.running" = "#555555"
"ui.terminal.label.success" = "#666666"
"ui.terminal.label.failure" = "#777777"
{extra}"##
    );
    Theme::from(toml::from_str::<toml::Value>(&theme).unwrap())
}

const FOCUSED: Color = Color::Rgb(0x44, 0x44, 0x44);
const RUNNING: Color = Color::Rgb(0x55, 0x55, 0x55);
const SUCCESS: Color = Color::Rgb(0x66, 0x66, 0x66);
const FAILURE: Color = Color::Rgb(0x77, 0x77, 0x77);

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_has_a_line_and_a_label() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    h.app.editor.theme = theme("");
    open_panel(&mut h).await?;
    let folder = |app: &Application| {
        let cwd = app.editor.terminals.scratch().unwrap().shell.cwd();
        cwd.map(|cwd| {
            let folder = vortex_stdx::path::fold_home_dir(&cwd);
            folder.file_name().unwrap().to_string_lossy().into_owned()
        })
    };
    let row = scratch_row(&h.app);
    assert!(row.starts_with("──────────"), "{row}");
    assert!(row.contains("─ sh · "), "{row}");
    assert!(row.ends_with(" · INS ─"), "{row}");
    if let Some(folder) = folder(&h.app) {
        assert!(row.contains(&format!("{folder} · INS")), "{row}");
    }
    let (_, label) = last_row(&h.app, scratch(&h.app));
    assert_eq!(label.fg, Some(FOCUSED));
    let area = area_of(&h.app, scratch(&h.app));
    let line = h.app.screen().get(area.x, area.bottom() - 1).unwrap();
    assert_eq!(line.style().fg, Some(Color::Rgb(0x11, 0x11, 0x11)));

    // its lines, in normal mode, have the same one, and the modes their names
    h.keys("<C-space>").await?;
    let normal = scratch_row(&h.app);
    assert_eq!(normal, row.replace("INS", "NOR"));
    h.keys("v").await?;
    assert_eq!(scratch_row(&h.app), row.replace("INS", "SEL"));
    h.keys("<esc>").await?;

    // without the focus: still the same row, the mode is the one the terminal is in
    h.keys("i").await?;
    h.keys("<C-space><C-w>w").await?;
    let other = focus(&h.app);
    assert_ne!(other, scratch(&h.app));
    let unfocused = scratch_row(&h.app);
    assert!(unfocused == normal || unfocused == row, "{unfocused}");
    let (_, label) = last_row(&h.app, scratch(&h.app));
    assert_eq!(label.fg, Some(Color::Rgb(0x33, 0x33, 0x33)));
    // a text window keeps its statusline
    let (text, _) = last_row(&h.app, other);
    assert!(text.contains("[scratch]") && !text.contains('─'), "{text}");
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn the_label_says_what_runs_and_how_it_ended() -> anyhow::Result<()> {
    if std::process::Command::new("bash")
        .arg("--version")
        .output()
        .is_err()
    {
        return Ok(());
    }
    let mut h = Harness::new(AppBuilder::new().with_config(config_with_shell(&["bash"])))?;
    h.app.editor.theme = theme("");
    open_panel(&mut h).await?;
    let label = |app: &Application| last_row(app, scratch(app));
    assert!(label(&h.app).0.contains(" bash · "), "{:?}", label(&h.app));

    h.keys("LC_ALL=C sleep 60<ret>").await?;
    h.until("the program", |app| label(app).0.contains(" sleep · "))
        .await;
    assert_eq!(label(&h.app).1.fg, Some(RUNNING));
    h.keys("<C-c>").await?;
    h.until("it to end", |app| label(app).0.contains(" bash · "))
        .await;
    assert_eq!(label(&h.app).1.fg, Some(FAILURE));
    h.keys("true<ret>").await?;
    h.until("a success", |app| label(app).1.fg == Some(SUCCESS))
        .await;
    assert!(!label(&h.app).1.add_modifier.contains(Modifier::DIM));

    // the shell's folder, as it moves
    h.keys("cd /usr/bin<ret>").await?;
    h.until("the folder", |app| label(app).0.contains(" · /usr/bin · "))
        .await;
    // dimmer without the focus
    h.keys("<C-space><C-w>w").await?;
    assert_eq!(label(&h.app).1.fg, Some(SUCCESS));
    assert!(label(&h.app).1.add_modifier.contains(Modifier::DIM));
    h.finish().await
}

#[tokio::test(flavor = "multi_thread")]
async fn ascii_and_narrow_windows() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    h.app.editor.theme = theme("[effects]\ndashboard-charset = \"ascii\"\n");
    open_panel(&mut h).await?;
    let row = scratch_row(&h.app);
    assert!(row.starts_with("-----"), "{row}");
    assert!(row.contains(" sh | "), "{row}");
    assert!(row.ends_with(" | INS -") && row.is_ascii(), "{row}");

    // the folder goes, then the shell
    let mut seen = Vec::new();
    for columns in [40, 16, 10, 7] {
        let rows = h.app.screen().area.height;
        h.app.resize_screen(columns, rows);
        let size = termina::WindowSize {
            cols: columns,
            rows,
            pixel_width: None,
            pixel_height: None,
        };
        h.tx.send(Ok(Event::WindowResized(size)))?;
        h.keys("").await?;
        seen.push(scratch_row(&h.app));
    }
    assert!(seen[0].contains(" sh | ") && seen[0].ends_with(" | INS -"));
    assert_eq!(seen[1..], ["----- sh | INS -", "---- INS -", "- INS -"]);
    h.finish().await
}

/// A terminal in a window of its own has the line of the scratch one.
#[tokio::test(flavor = "multi_thread")]
async fn every_terminal_has_the_same_line() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    h.keys(":terminal<ret>").await?;
    h.until("the shell's prompt", has_prompt).await;
    let (row, _) = last_row(&h.app, focus(&h.app));
    assert!(
        row.contains("─ sh · ") && row.ends_with(" · INS ─"),
        "{row}"
    );
    assert!(!screen_rows(&h.app).iter().any(|row| row.contains(" SH ")));
    h.finish().await
}

/// Two terminals side by side have the border of two windows between them, in both modes.
#[tokio::test(flavor = "multi_thread")]
async fn terminals_side_by_side_have_a_border() -> anyhow::Result<()> {
    let mut h = Harness::sh()?;
    h.keys(":terminal<ret>").await?;
    h.until("the shell's prompt", has_prompt).await;
    let left = area_of(&h.app, focus(&h.app));
    h.keys("<C-space>:vterminal<ret>").await?;
    h.until("the shell's prompt", has_prompt).await;
    let border = |app: &Application| -> String {
        let x = area_of(app, focus(app)).left() - 1;
        let rows = left.top()..left.bottom();
        rows.map(|y| app.screen().get(x, y).unwrap().symbol.to_string())
            .collect()
    };
    let expected = "│".repeat(left.height as usize);
    assert_eq!(border(&h.app), expected);
    h.keys("<C-space><C-w>h<C-space>").await?;
    let x = area_of(&h.app, focus(&h.app)).right();
    let cell = h.app.screen().get(x, left.top()).unwrap();
    assert_eq!(cell.symbol.as_str(), "│", "the left one in normal mode");
    h.finish().await
}
