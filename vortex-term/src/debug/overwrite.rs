//! Overwriting the program's data: one mode for variables, watches and memory.
//!
//! - `O` in debug mode turns it on, only while the program is paused and live; it turns itself off
//!   when the program moves, in a rewind, and when debug mode ends. While it is on, `ret` in the
//!   panel edits the value under the cursor in its row, and the memory views overwrite.
//! - What was written is **read back**: the values of the frame, the watches and the memory views
//!   are loaded again, and the row shows what the program holds, never what was typed. What
//!   differs is marked as changed by hand (`vortex_view::debug::by_hand`), and the stop is recorded
//!   again ([`super::record::again`]), so that a rewind doesn't show it as the program's doing.
//! - A refusal stays beside the value, in the adapter's words, until the program moves or the value
//!   is written.

use std::collections::HashMap;

use anyhow::{anyhow, bail};
use vortex_dap::Requester;
use vortex_view::{
    debug::{
        by_hand::Frame, spectator::Mode, Role, Row, Section, Status, Target, Tree, VarNode, VarPath,
    },
    input::KeyEvent,
    keyboard::{KeyCode, KeyModifiers},
    Editor,
};

use super::{
    follow,
    load::{self, Written},
    mode, record, rewind,
};
use crate::job;

/// A value being typed in its row.
struct Edit {
    frame: Frame,
    path: VarPath,
    text: Vec<char>,
    cursor: usize,
}

#[derive(Default)]
struct Overwriting {
    on: bool,
    edit: Option<Edit>,
    /// What the adapter said when it refused a value.
    refused: HashMap<(Frame, VarPath), String>,
    /// The program's move all this is about: none of it outlives it.
    moves: u64,
}

fn state(editor: &Editor) -> Option<&Overwriting> {
    let state = editor.extensions.get::<Overwriting>()?;
    (state.moves == editor.debug.by_hand.moves).then_some(state)
}

fn state_mut(editor: &mut Editor) -> &mut Overwriting {
    let moves = editor.debug.by_hand.moves;
    let state = editor.extensions.get_or_default::<Overwriting>();
    if state.moves != moves {
        *state = Overwriting {
            moves,
            ..Overwriting::default()
        };
    }
    state
}

/// Why the program's data can't be changed now, if it can't.
pub fn unavailable(editor: &Editor) -> Option<&'static str> {
    let debug = &editor.debug;
    if debug.is_rewinding() {
        return Some(rewind::READ_ONLY);
    }
    if !super::bar::has_session(editor) {
        return Some("no session: nothing to overwrite");
    }
    let moving = debug.spectator.mode != Mode::Paused || debug.spectator.step.is_some();
    if moving || !matches!(debug.status, Status::Stopped { .. }) {
        return Some("the program is running: pause it to overwrite its data");
    }
    None
}

pub fn is_on(editor: &Editor) -> bool {
    state(editor).is_some_and(|state| state.on) && unavailable(editor).is_none()
}

/// `O`: turns the overwriting on, or off.
pub fn toggle(editor: &mut Editor) {
    if is_on(editor) {
        off(editor);
        return;
    }
    if let Some(why) = unavailable(editor) {
        mode::answer(editor, why);
        return;
    }
    let caps = editor.debug.adapters.get_active_client();
    let writes = caps
        .and_then(|client| client.caps.as_ref())
        .is_some_and(|caps| {
            [
                caps.supports_set_variable,
                caps.supports_set_expression,
                caps.supports_write_memory_request,
            ]
            .contains(&Some(true))
        });
    if !writes {
        editor.set_error("The debug adapter can't change values");
        return;
    }
    if let Some(mode) = editor.debug.mode.as_mut() {
        mode.note = None;
    }
    state_mut(editor).on = true;
    super::memory::overwrite(editor, true);
}

/// Turns the overwriting off.
pub fn off(editor: &mut Editor) {
    if !state(editor).is_some_and(|state| state.on) {
        return;
    }
    let state = state_mut(editor);
    state.on = false;
    state.edit = None;
    super::memory::overwrite(editor, false);
}

// Typing a value

/// Starts typing the value at `path` in its row, from the current one.
pub fn edit(editor: &mut Editor, path: VarPath) {
    let Some(node) = editor.debug.node(&path).filter(|node| !node.error) else {
        mode::answer(editor, "no value to overwrite");
        return;
    };
    let Some(frame) = load::selected_frame(editor) else {
        return;
    };
    let text: Vec<char> = node.value.replace('\n', "⏎").chars().collect();
    let state = state_mut(editor);
    state.refused.remove(&(frame, path.clone()));
    state.edit = Some(Edit {
        frame,
        path,
        cursor: text.len(),
        text,
    });
}

/// A key while a value is typed: `false` when none is.
pub fn key(editor: &mut Editor, key: KeyEvent) -> bool {
    use KeyCode::*;
    let frame = load::selected_frame(editor);
    let here = |edit: &Edit| Some(edit.frame) == frame;
    if !state(editor).is_some_and(|state| state.edit.as_ref().is_some_and(here)) {
        return false;
    }
    let ctrl = key.modifiers == KeyModifiers::CONTROL;
    let plain = key.modifiers.is_empty() || key.modifiers == KeyModifiers::SHIFT;
    let state = state_mut(editor);
    let Some(edit) = state.edit.as_mut() else {
        return false;
    };
    let len = edit.text.len();
    match key.code {
        Esc => state.edit = None,
        Enter => {
            if let Some(Edit { path, text, .. }) = state.edit.take() {
                let text: String = text.into_iter().collect();
                if let Err(err) = set_value(editor, path.clone(), text.replace('⏎', "\n")) {
                    refuse(editor, path, err.to_string());
                }
            }
        }
        Left => edit.cursor = edit.cursor.saturating_sub(1),
        Right => edit.cursor = (edit.cursor + 1).min(len),
        Home => edit.cursor = 0,
        End => edit.cursor = len,
        Char('a') if ctrl => edit.cursor = 0,
        Char('e') if ctrl => edit.cursor = len,
        Char('u') if ctrl => {
            edit.text.drain(..edit.cursor);
            edit.cursor = 0;
        }
        Char('k') if ctrl => edit.text.truncate(edit.cursor),
        Char('w') if ctrl => {
            let before = &edit.text[..edit.cursor];
            let word = before.iter().rposition(|c| !c.is_whitespace());
            let start = word.map_or(0, |end| {
                let space = before[..end].iter().rposition(|c| c.is_whitespace());
                space.map_or(0, |space| space + 1)
            });
            edit.text.drain(start..edit.cursor);
            edit.cursor = start;
        }
        Backspace if edit.cursor > 0 => {
            edit.cursor -= 1;
            edit.text.remove(edit.cursor);
        }
        Delete if edit.cursor < len => {
            edit.text.remove(edit.cursor);
        }
        Char(c) if plain => {
            edit.text.insert(edit.cursor, c);
            edit.cursor += 1;
        }
        _ => {}
    }
    true
}

/// Puts the value being typed and the refusals in the panel's rows of `section`, `width` columns
/// wide.
pub fn decorate(editor: &Editor, section: Section, width: u16, rows: &mut [Row]) {
    if !matches!(section, Section::Variables | Section::Watch) {
        return;
    }
    let (Some(state), Some(frame), false) = (
        state(editor),
        load::selected_frame(editor),
        editor.debug.is_rewinding(),
    ) else {
        return;
    };
    let edit = state.edit.as_ref().filter(|edit| edit.frame == frame);
    for row in rows {
        let Target::Var(path) = &row.target else {
            continue;
        };
        if let Some(edit) = edit.filter(|edit| edit.path == *path) {
            let name: Vec<_> = row
                .parts
                .iter()
                .take_while(|(_, role)| !matches!(role, Role::Value | Role::Changed))
                .cloned()
                .collect();
            let taken: usize = name.iter().map(|(text, _)| text.chars().count()).sum();
            let room = (width as usize)
                .saturating_sub(taken + row.depth as usize * 2 + 6)
                .max(8);
            // the part around the cursor
            let from = (edit.cursor + 1).saturating_sub(room);
            let shown = |range: std::ops::Range<usize>| -> String {
                let end = range.end.min(edit.text.len());
                edit.text[range.start.min(end)..end].iter().collect()
            };
            row.parts = name;
            row.parts.extend([
                (shown(from..edit.cursor), Role::Edit),
                (
                    edit.text.get(edit.cursor).copied().unwrap_or(' ').into(),
                    Role::EditCursor,
                ),
                (shown(edit.cursor + 1..from + room), Role::Edit),
            ]);
        } else if let Some(why) = state.refused.get(&(frame, path.clone())) {
            let why = why.replace('\n', " ");
            // beside the value, before its type
            let at = row
                .parts
                .iter()
                .position(|(_, role)| matches!(role, Role::Value | Role::Changed))
                .map_or(row.parts.len(), |at| at + 1);
            row.parts.insert(at, (format!("  ✗ {why}"), Role::Error));
        }
    }
}

// Writing

fn refuse(editor: &mut Editor, path: VarPath, why: String) {
    if let Some(frame) = load::selected_frame(editor) {
        state_mut(editor).refused.insert((frame, path), why);
    }
}

enum Container {
    Scope(usize, String),
    Inside(usize),
}

/// The request that changes a value.
enum How {
    /// The variable of this name in this container: the scope of this name in this frame, or the
    /// variable with this reference.
    Variable(Container, String),
    /// What this expression gives in this frame.
    Expression(String, Option<usize>),
}

fn how(editor: &Editor, path: &VarPath) -> anyhow::Result<How> {
    let client = editor
        .debug
        .adapters
        .get_active_client()
        .ok_or_else(|| anyhow!("No debug session"))?;
    let caps = client.caps.as_ref();
    let set_variable = caps.and_then(|caps| caps.supports_set_variable) == Some(true);
    let set_expression = caps.and_then(|caps| caps.supports_set_expression) == Some(true);
    let node = editor
        .debug
        .node(path)
        .ok_or_else(|| anyhow!("The value is gone"))?;
    if !set_variable && !set_expression {
        bail!("The debug adapter can't change values");
    }
    if set_variable {
        if let Some(container) = editor.debug.container_reference(path) {
            let parent = VarPath {
                tree: path.tree.clone(),
                names: path.names[..path.names.len() - 1].to_vec(),
            };
            let container = match load::scope_at(editor, &parent) {
                Some((frame, scope)) => Container::Scope(frame, scope),
                None => Container::Inside(container),
            };
            return Ok(How::Variable(container, node.name.clone()));
        }
        // a watch that is the name of a variable shown is that variable
        if let (Tree::Watch(_), [expression]) = (&path.tree, path.names.as_slice()) {
            let named = |variable: &&VarNode| follow::split_name(&variable.name).0 == expression;
            let scope = editor
                .debug
                .scopes
                .iter()
                .find(|scope| scope.children.iter().flatten().any(|v| named(&v)))
                .filter(|_| !set_expression);
            if let Some(scope) = scope {
                let mut variables = scope.children.iter().flatten().filter(named);
                // shadowed: which one the expression means isn't said
                if let (Some(variable), None, Some((_, frame, _, _))) = (
                    variables.next(),
                    variables.next(),
                    load::frame_context(editor),
                ) {
                    let scope = Container::Scope(frame, scope.name.clone());
                    return Ok(How::Variable(scope, variable.name.clone()));
                }
            }
        }
    }
    let expression = match (&node.evaluate_name, &path.tree) {
        (Some(expression), _) => expression.clone(),
        (None, Tree::Watch(_)) if path.names.len() == 1 => node.name.clone(),
        _ => bail!("This value can't be changed"),
    };
    if !set_expression {
        bail!("The debug adapter can only change variables, not what an expression gives");
    }
    let frame = load::frame_context(editor).map(|(_, frame, _, _)| frame);
    Ok(How::Expression(expression, frame))
}

/// Sets the value of the variable or watch at `path` (DAP `setVariable`, or `setExpression` for a
/// watch or when the adapter only has that), then reads everything back. A refusal stays beside
/// the value.
pub fn set_value(editor: &mut Editor, path: VarPath, value: String) -> anyhow::Result<()> {
    if let Some(why) = unavailable(editor) {
        bail!(why);
    }
    how(editor, &path)?;
    let moves = editor.debug.by_hand.moves;
    // the stop has to be recorded with what the program left first
    let settled = record::settled(editor);
    if settled.is_none() {
        send(editor, path, value);
        return Ok(());
    }
    tokio::spawn(async move {
        if let Some(settled) = settled {
            let _ = settled.await;
        }
        job::dispatch(move |editor, _| {
            // the adapter's references are the stop's: another stop's could be anything
            if editor.debug.by_hand.moves == moves {
                send(editor, path, value);
            } else {
                mode::answer(editor, "the program went on: nothing was written");
            }
        })
        .await;
    });
    Ok(())
}

fn send(editor: &mut Editor, path: VarPath, value: String) {
    let how = match how(editor, &path) {
        Ok(how) => how,
        Err(err) => return refuse(editor, path, err.to_string()),
    };
    let Some(client) = editor.debug.adapters.get_active_client() else {
        return;
    };
    let requester = client.requester();
    let moves = editor.debug.by_hand.moves;
    let Some(frame) = load::selected_frame(editor) else {
        return;
    };
    let mut stops = editor.debug.spectator.history.stops.iter().rev();
    let step = stops.find(|stop| stop.key == frame.0).map(|stop| stop.step);
    tokio::spawn(async move {
        let result = match how {
            How::Variable(container, name) => {
                set_variable(&requester, container, name, value.clone()).await
            }
            How::Expression(expression, frame) => requester
                .set_expression(expression, value.clone(), frame)
                .await
                .map(|response| response.value),
        };
        job::dispatch(move |editor, _| {
            let went_on = editor.debug.by_hand.moves != moves;
            match result {
                Ok(answer) => {
                    if went_on {
                        // it can't be read back any more: the adapter's word for it
                        let held = Some(answer).filter(|answer| !answer.is_empty());
                        mark(editor, step, frame.1, &path, held.unwrap_or(value));
                    } else {
                        state_mut(editor).refused.remove(&(frame, path));
                    }
                }
                Err(err) if went_on => {
                    editor.set_error(format!("Couldn't change the value: {err}"));
                }
                Err(err) => {
                    let refused = &mut state_mut(editor).refused;
                    refused.insert((frame, path), err.to_string());
                }
            }
            if !went_on {
                // (after a refusal, it may have changed anyway)
                load::after_writing(editor, Written::Data);
            }
        })
        .await;
    });
}

/// Sets the variable `name` of `container`; gives the value the adapter answers.
async fn set_variable(
    requester: &Requester,
    container: Container,
    name: String,
    value: String,
) -> vortex_dap::Result<String> {
    let _held = requester.hold_frame().await;
    let reference = match container {
        Container::Inside(reference) => reference,
        Container::Scope(frame, scope) => load::scope_reference(requester, frame, &scope)
            .await?
            .ok_or_else(|| anyhow!("The scope is gone"))?,
    };
    let response = requester.set_variable(reference, name, value).await?;
    Ok(response.value)
}

/// Marks the value at `path` of the stop recorded as `step` as changed by hand to `value`.
fn mark(editor: &mut Editor, step: Option<usize>, frame: usize, path: &VarPath, value: String) {
    let history = &mut editor.debug.spectator.history;
    let Some(stop) = step.and_then(|step| history.stop_mut(step)) else {
        return;
    };
    let mut nodes = match path.tree {
        Tree::Scopes => stop.scopes.get_mut(frame).and_then(Option::as_mut),
        Tree::Watch(_) => None,
    };
    let Some((last, way)) = path.names.split_last() else {
        return;
    };
    for name in way {
        nodes = nodes
            .and_then(|nodes| nodes.iter_mut().find(|node| node.name == *name))
            .and_then(|node| node.children.as_mut());
    }
    if let Some(node) = nodes.and_then(|nodes| nodes.iter_mut().find(|node| node.name == *last)) {
        let left = std::mem::replace(&mut node.value, value);
        node.by_hand.get_or_insert(left);
        history.again += 1;
    }
}
