//! The actions of the dashboard: what they are, their rows or menu, and drawing them.

use vortex_core::unicode::width::UnicodeWidthStr;
use vortex_view::graphics::Rect;

use crate::dashboard::wrap::Span;

use super::{layout::center, Canvas, Model, Styles};

pub(super) struct Action {
    pub(super) key: &'static str,
    pub(super) label: &'static str,
    /// The label when the actions are on one row.
    pub(super) short: &'static str,
    pub(super) hint: Option<String>,
}

pub(super) fn actions(model: &Model) -> Vec<Action> {
    let mut actions = vec![
        Action {
            key: "i",
            short: "type",
            label: "Start typing",
            hint: None,
        },
        Action {
            key: "f",
            short: "files",
            label: "Find a file",
            hint: model.hints.files.clone(),
        },
        Action {
            key: "e",
            short: "tree",
            label: "File tree",
            hint: model.hints.tree.clone(),
        },
    ];
    if model.stats.shows_git() {
        actions.push(Action {
            key: "l",
            short: "history",
            label: "Git history",
            hint: model.hints.history.clone(),
        });
        actions.push(Action {
            key: "w",
            short: "watch",
            label: "Watch mode",
            hint: model.hints.watch.clone(),
        });
    }
    actions.push(Action {
        key: "c",
        short: "codex",
        label: "Codex map",
        hint: model.hints.codex.clone(),
    });
    if model.stats.shows_worktrees() {
        actions.push(Action {
            key: "t",
            short: "worktrees",
            label: "Worktrees",
            hint: model.hints.worktrees.clone(),
        });
    }
    actions.push(Action {
        key: "q",
        short: "quit",
        label: "Quit",
        hint: model.hints.quit.clone(),
    });
    actions
}

/// The width of the actions on one row.
pub(super) fn actions_row_width(actions: &[Action]) -> u16 {
    actions
        .iter()
        .map(|action| 3 + 1 + action.short.width() as u16)
        .sum::<u16>()
        + 3 * actions.len().saturating_sub(1) as u16
}

/// The width of the actions as a menu, and of its labels.
pub(super) fn menu_width(actions: &[Action]) -> (u16, u16) {
    pub(super) const LABEL: u16 = 16;
    let hint_width = actions
        .iter()
        .filter_map(|action| action.hint.as_ref())
        .map(|hint| hint.width() as u16)
        .max()
        .unwrap_or(0);
    (3 + 3 + LABEL + hint_width, LABEL)
}

/// The actions on rows of at most `width` columns, as ranges of them: as many on each row as
/// fit, the same number on each when they take two (the last row may have one less).
pub(super) fn row_lines(actions: &[Action], width: u16) -> Vec<std::ops::Range<usize>> {
    if actions_row_width(actions) <= width || actions.is_empty() {
        return std::iter::once(0..actions.len()).collect();
    }
    for rows in 2..=actions.len() {
        let per_row = actions.len().div_ceil(rows);
        let lines: Vec<_> = (0..actions.len())
            .step_by(per_row)
            .map(|start| start..(start + per_row).min(actions.len()))
            .collect();
        if lines
            .iter()
            .all(|line| actions_row_width(&actions[line.clone()]) <= width)
        {
            return lines;
        }
    }
    (0..actions.len()).map(|i| i..i + 1).collect()
}

/// Where the actions go, from row `y`.
pub(super) fn actions_rect(area: Rect, actions: &[Action], y: u16, menu: bool) -> Rect {
    if menu {
        let (width, _) = menu_width(actions);
        Rect::new(center(area, width), y, width, actions.len() as u16)
    } else {
        let lines = row_lines(actions, area.width);
        let width = lines
            .iter()
            .map(|line| actions_row_width(&actions[line.clone()]))
            .max()
            .unwrap_or(0)
            .min(area.width);
        Rect::new(center(area, width), y, width, lines.len() as u16)
    }
}

pub(super) fn draw_actions(
    canvas: &mut Canvas,
    actions: &[Action],
    part: Rect,
    menu: bool,
    s: &Styles,
) {
    let badge = |key: &str| format!(" {key} ");
    let (x, y) = (part.x, part.y);
    if menu {
        // a column: the key, the action, and the keymap's key for it on the right
        let (width, label) = menu_width(actions);
        for (i, action) in actions.iter().enumerate() {
            let row = y + i as u16;
            canvas.text(x, row, &badge(action.key), s.key, 3);
            canvas.text(x + 6, row, action.label, s.action, label);
            if let Some(hint) = &action.hint {
                let w = hint.width() as u16;
                canvas.text(x + width - w, row, hint, s.hint, w);
            }
        }
    } else {
        // a row (or two): the keys and the actions, each row centered
        for (row, line) in row_lines(actions, canvas.area.width)
            .into_iter()
            .enumerate()
        {
            let line = &actions[line];
            let mut spans: Vec<Span> = Vec::new();
            for (i, action) in line.iter().enumerate() {
                if i > 0 {
                    spans.push(("   ".into(), s.action));
                }
                spans.push((badge(action.key), s.key));
                spans.push((format!(" {}", action.short), s.action));
            }
            let width = actions_row_width(line).min(part.width);
            let line_x = x + (part.width - width) / 2;
            canvas.spans(line_x, y + row as u16, &spans, width);
        }
    }
}
