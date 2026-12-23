//! The last row of a terminal's window: a thin line instead of a statusline, in the colour of the
//! borders between windows, with a label on its right that says what runs, where, and the mode.
//!
//! ```text
//! ───────────────────────────────── zsh · ~/vortex · INS ─
//! ```

use tui::buffer::Buffer as Surface;
use vortex_core::unicode::width::{UnicodeWidthChar, UnicodeWidthStr};
use vortex_view::{
    document::Mode,
    effects::DashboardCharset,
    graphics::{Color, Modifier, Rect, Style},
    screen::ScreenId,
    terminal::{ShellStatus, Terminal},
    Editor,
};

/// The most columns the folder takes: the line stays a line in a wide window.
const FOLDER: usize = 40;
/// The fewest columns of a shortened folder: with less room it goes.
const SHORTEST_FOLDER: usize = 8;

/// The characters of the line.
struct Charset {
    line: &'static str,
    /// Between the parts of the label.
    dot: &'static str,
    /// In place of the start of a folder.
    ellipsis: &'static str,
}

const BLOCKS: Charset = Charset {
    line: tui::symbols::line::HORIZONTAL,
    dot: " · ",
    ellipsis: "…",
};
const ASCII: Charset = Charset {
    line: "-",
    dot: " | ",
    ellipsis: "...",
};

/// Draws the line of the terminal of `screen` in `row`. `mode` is the name of the sticky menu that
/// is open, in place of the mode's.
pub fn render(
    editor: &Editor,
    screen: ScreenId,
    row: Rect,
    surface: &mut Surface,
    focused: bool,
    mode: Option<&str>,
) {
    let Some(terminal) = editor.terminals.get(screen) else {
        return;
    };
    let theme = &editor.theme;
    let charset = match theme.effects().dashboard_charset {
        DashboardCharset::Ascii => &ASCII,
        DashboardCharset::Blocks => &BLOCKS,
    };
    surface.set_style(row, theme.get("ui.background"));
    let border = theme.get("ui.window");
    for x in row.left()..row.right() {
        surface[(x, row.y)]
            .set_symbol(charset.line)
            .set_style(border);
    }

    let mode = match mode {
        Some(mode) if focused => mode.to_string(),
        _ => mode_name(editor, terminal, focused),
    };
    let folder = terminal
        .shell
        .cwd()
        .map(|cwd| vortex_stdx::path::fold_home_dir(&cwd).display().to_string())
        .unwrap_or_default();
    // the label between two spaces, and a piece of the line on each side
    let room = (row.width as usize).saturating_sub(4);
    let label = label(&program(terminal), &folder, &mode, room, charset);
    let width = label.width() as u16 + 2;
    if label.is_empty() || width + 1 > row.width {
        return;
    }
    surface.set_string(
        row.right() - 1 - width,
        row.y,
        &format!(" {label} "),
        label_style(editor, terminal.shell.status(), focused),
    );
}

/// Draws the border on the right of a terminal's window, `area`, unless it is at the edge of the
/// screen: the one a text window has, so the window is the same in both of a terminal's modes.
pub fn render_border(editor: &Editor, area: Rect, surface: &mut Surface) {
    let x = area.right();
    if x >= editor.tree.area().right() {
        return;
    }
    let style = editor.theme.get("ui.window");
    for y in area.top()..area.bottom() {
        surface[(x, y)]
            .set_symbol(tui::symbols::line::VERTICAL)
            .set_style(style);
    }
}

/// The mode a terminal is in. One without the focus types as soon as it has it, unless its lines
/// are shown.
fn mode_name(editor: &Editor, terminal: &Terminal, focused: bool) -> String {
    let config = editor.config();
    let names = &config.statusline.mode;
    let mode = match editor.mode() {
        mode if focused => mode,
        _ if terminal.viewing() => Mode::Normal,
        _ => Mode::Insert,
    };
    match mode {
        Mode::Insert => names.insert.clone(),
        Mode::Select => names.select.clone(),
        Mode::Normal => names.normal.clone(),
    }
}

/// The program that runs, or else the shell.
fn program(terminal: &Terminal) -> String {
    let running = terminal.shell.status() == ShellStatus::Running;
    running
        .then(|| terminal.shell.last_command())
        .flatten()
        .and_then(|command| program_of(&command))
        .unwrap_or_else(|| terminal.shell.name())
}

/// The program a command line starts, without its folder: `make` of `CC=clang /usr/bin/make -j4`.
fn program_of(command: &str) -> Option<String> {
    let is_assignment = |word: &str| {
        word.split_once('=').is_some_and(|(name, _)| {
            !name.is_empty() && name.chars().all(|c| c == '_' || c.is_ascii_alphanumeric())
        })
    };
    let word = command
        .split_whitespace()
        .find(|word| !is_assignment(word))?;
    let name = word.rsplit('/').find(|part| !part.is_empty())?;
    // a subshell, a quoted name, a group: the shell's name says more than a piece of it
    let plain = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '+');
    name.chars().all(plain).then(|| name.to_string())
}

/// The label in at most `room` columns: the folder is shortened from the left, then it goes, then
/// the program. The mode stays, unless there is no room for it either.
fn label(program: &str, folder: &str, mode: &str, room: usize, charset: &Charset) -> String {
    let dot = charset.dot;
    let short = format!("{program}{dot}{mode}");
    if short.width() > room {
        return match mode.width() <= room {
            true => mode.to_string(),
            false => String::new(),
        };
    }
    let left = (room - short.width())
        .saturating_sub(dot.width())
        .min(FOLDER);
    let folder = if folder.width() <= left {
        folder.to_string()
    } else if left >= SHORTEST_FOLDER {
        let mut start = folder.len();
        let mut width = charset.ellipsis.width();
        for (index, c) in folder.char_indices().rev() {
            width += c.width().unwrap_or(0);
            if width > left {
                break;
            }
            start = index;
        }
        format!("{}{}", charset.ellipsis, &folder[start..])
    } else {
        String::new()
    };
    match folder.is_empty() {
        true => short,
        false => format!("{program}{dot}{folder}{dot}{mode}"),
    }
}

/// The colour of the shell's state, or of plain dim text at a prompt; dimmer without the focus.
fn label_style(editor: &Editor, status: ShellStatus, focused: bool) -> Style {
    let theme = &editor.theme;
    let state = match status {
        ShellStatus::Idle => None,
        ShellStatus::Running => Some(("ui.terminal.label.running", Color::Yellow)),
        ShellStatus::Finished(0) => Some(("ui.terminal.label.success", Color::Green)),
        ShellStatus::Finished(_) => Some(("ui.terminal.label.failure", Color::Red)),
    };
    let dim = Style::default().add_modifier(Modifier::DIM);
    let background = theme.get("ui.background");
    background.patch(match state {
        Some((scope, color)) => {
            let style = theme
                .try_get_exact(scope)
                .unwrap_or_else(|| Style::default().fg(color));
            match focused {
                true => style,
                false => style.patch(dim),
            }
        }
        None if focused => theme
            .try_get_exact("ui.terminal.label.focused")
            .unwrap_or_else(|| theme.get("ui.text")),
        None => theme
            .try_get_exact("ui.terminal.label")
            .or_else(|| theme.try_get_exact("ui.text.inactive"))
            .unwrap_or_else(|| theme.get("ui.text").patch(dim)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_loses_the_folder_then_the_program() {
        let label = |room| label("zsh", "~/src/vortex/docs", "INS", room, &BLOCKS);
        assert_eq!(label(80), "zsh · ~/src/vortex/docs · INS");
        assert_eq!(label(29), "zsh · ~/src/vortex/docs · INS");
        assert_eq!(label(28), "zsh · …src/vortex/docs · INS");
        assert_eq!(label(20), "zsh · …ex/docs · INS");
        assert_eq!(label(19), "zsh · INS");
        assert_eq!(label(9), "zsh · INS");
        assert_eq!(label(8), "INS");
        assert_eq!(label(3), "INS");
        assert_eq!(label(2), "");
    }

    #[test]
    fn a_long_folder_leaves_room_for_the_line() {
        let folder = "/a/very/long/way/down/into/the/folders/of/a/repository";
        let label = label("zsh", folder, "INS", 200, &ASCII);
        assert_eq!(
            label,
            "zsh | ...down/into/the/folders/of/a/repository | INS"
        );
    }

    #[test]
    fn the_program_of_a_command_line() {
        let program = |command| program_of(command);
        assert_eq!(program("cargo test --workspace").as_deref(), Some("cargo"));
        assert_eq!(
            program("CC=clang J=4 /usr/bin/make -j4").as_deref(),
            Some("make")
        );
        assert_eq!(program("./run.sh").as_deref(), Some("run.sh"));
        assert_eq!(program("(cd docs; ls)"), None);
        assert_eq!(program("A=1"), None);
        assert_eq!(program(""), None);
    }
}
