//! From the code to the variable (`ret` in view mode): the variable under the cursor, shown in the
//! debug panel wherever it is in the tree.
//!
//! The expression is the syntax tree's: on a field, everything up to it. What its first name means
//! is the language server's to say ([`super::declarations`]): a name declared in another function,
//! or hidden by another declaration at the frame's line, isn't a variable of the frame. What isn't
//! among the frame's variables is evaluated as a hover, and shown as a watch for this stop only.

use vortex_dap::Requester;
use vortex_event::TaskController;
use vortex_view::{
    debug::{Status, Tree, VarNode, VarPath, Watch},
    DocumentId, Editor,
};

use super::{
    declarations::{self, Declaration},
    follow, load, mode, names, overwrite, panel,
};
use crate::job;

/// The one that is looked for: another drops it.
#[derive(Default)]
struct Looking(TaskController);

/// What is looked for: the expression, and where it stands.
#[derive(Clone)]
struct Wanted {
    expression: String,
    doc: DocumentId,
    /// The start of the name under the cursor's first name.
    at: usize,
    /// The 0-based line of the frame shown.
    line: usize,
    /// The function of the frame shown, as the adapter calls it.
    function: String,
    /// The cursor is in the frame's function.
    inside: bool,
    generation: u64,
    rewinding: bool,
}

/// Shows the variable under the cursor in the panel.
pub fn at_cursor(editor: &mut Editor) {
    if !editor.debug.viewing() {
        editor.debug.note(mode::VIEW_TO_MOVE);
        return;
    }
    let (view, doc) = vortex_view::current_ref!(editor);
    let text = doc.text().slice(..);
    let cursor = doc.selection(view.id).primary().cursor(text);
    let Some((expression, at)) = names::expression_at(doc, cursor) else {
        mode::answer(editor, "no variable under the cursor");
        return;
    };
    let (id, path, line) = (
        doc.id(),
        doc.path().map(ToOwned::to_owned),
        text.char_to_line(cursor),
    );
    if !super::bar::has_session(editor) && !editor.debug.is_rewinding() {
        mode::answer(editor, format!("{expression}: no session"));
        return;
    }
    let history = &editor.debug.spectator.history;
    let frame = match history.current() {
        Some(stop) => stop.frames.get(history.frame),
        None if !matches!(editor.debug.status, Status::Stopped { .. })
            || editor.debug.spectator.is_playing() =>
        {
            mode::answer(editor, format!("{expression}: the program is running"));
            return;
        }
        None => editor.debug.adapters.current_stack_frame(),
    };
    let Some(frame) = frame else {
        mode::answer(editor, format!("{expression}: no frame to look in"));
        return;
    };
    let frame_line = frame.line.saturating_sub(1);
    let same_file = frame
        .source
        .as_ref()
        .and_then(|source| source.path.as_deref())
        == path.as_deref();
    let doc = vortex_view::doc!(editor, &id);
    let around = |line| names::function_around(doc, line);
    let inside = same_file && around(line) == around(frame_line);
    let wanted = Wanted {
        expression,
        doc: id,
        at,
        line: frame_line,
        function: frame.name.clone(),
        inside,
        generation: editor.debug.generation,
        rewinding: editor.debug.is_rewinding(),
    };
    let name = first_name(&wanted.expression);
    let handle = editor.extensions.get_or_default::<Looking>().0.restart();
    declarations::find(editor, id, &name, line, at, handle, move |editor, found| {
        look(editor, wanted, found)
    });
}

/// The variable an expression starts with (all of it, when it starts with something else).
fn first_name(expression: &str) -> String {
    let end = expression
        .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '$' | '@')))
        .unwrap_or(expression.len());
    expression[..end].to_owned()
}

fn say(editor: &mut Editor, wanted: &Wanted, why: impl std::fmt::Display) {
    mode::answer(editor, format!("{}: {why}", wanted.expression));
}

/// The declarations of the name are known, as far as a server can tell: looks for the variable of
/// the frame.
fn look(editor: &mut Editor, wanted: Wanted, found: Vec<Declaration>) {
    if editor.debug.generation != wanted.generation
        || editor.debug.is_rewinding() != wanted.rewinding
    {
        return;
    }
    let Some(doc) = editor.document(wanted.doc) else {
        return;
    };
    let ours = found.iter().position(|place| place.holds(wanted.at));
    let declared = ours.map(|index| &found[index]);
    // declared outside every function, it is the same everywhere
    let global = declared.is_some_and(|place| {
        place.elsewhere
            || place
                .line
                .is_some_and(|line| names::function_around(doc, line).is_none())
    });
    let not_here = format!("not in scope here ({})", wanted.function);
    if !wanted.inside && !global {
        say(editor, &wanted, not_here);
        return;
    }
    if wanted.inside && !global && found.len() > 1 {
        let meant = declarations::meant(doc, &found, wanted.line).map(|(index, _)| index);
        if ours.is_some() && meant.is_some() && meant != ours && !named_by_line(editor, declared) {
            say(editor, &wanted, not_here);
            return;
        }
    }
    let line = declared.and_then(|place| place.line).map(|line| line + 1);
    let Some((name, fields)) = names::fields(&wanted.expression) else {
        evaluate(editor, wanted);
        return;
    };
    let scopes = editor.debug.shown_scopes();
    let mut root = None;
    for scope in scopes {
        let same = scope
            .children
            .iter()
            .flatten()
            .filter(|node| follow::split_name(&node.name).0 == name);
        let same: Vec<&VarNode> = same.collect();
        let node = match same.as_slice() {
            [] => continue,
            [node] => {
                let at = follow::split_name(&node.name).1;
                (at.is_none() || line.is_none() || at == line).then_some(*node)
            }
            several => several
                .iter()
                .copied()
                .find(|node| line.is_some() && follow::split_name(&node.name).1 == line),
        };
        let Some(node) = node else {
            let why = match line {
                Some(_) => not_here,
                None => "several variables have this name, and which one it is isn't known".into(),
            };
            say(editor, &wanted, why);
            return;
        };
        root = Some(VarPath {
            tree: Tree::Scopes,
            names: vec![scope.name.clone(), node.name.clone()],
        });
        break;
    }
    match root {
        Some(root) => walk(editor, wanted, root, fields),
        None => evaluate(editor, wanted),
    }
}

/// Whether the adapter lists the variable declared there, with the line of its declaration.
fn named_by_line(editor: &Editor, declared: Option<&Declaration>) -> bool {
    let line = declared.and_then(|place| place.line).map(|line| line + 1);
    line.is_some()
        && editor
            .debug
            .shown_scopes()
            .iter()
            .flat_map(|scope| scope.children.iter().flatten())
            .any(|node| follow::split_name(&node.name).1 == line)
}

/// Goes from the variable at `path` down to the field, loading the way.
fn walk(editor: &mut Editor, wanted: Wanted, mut path: VarPath, fields: Vec<String>) {
    let mut fields = fields.into_iter();
    while let Some(field) = fields.next() {
        let Some(node) = editor.debug.node(&path) else {
            return;
        };
        match &node.children {
            Some(children) if children.iter().any(|child| child.name == field) => {
                path.names.push(field);
            }
            None if node.reference > 0 && !wanted.rewinding => {
                let Some((requester, ..)) = load::frame_context(editor) else {
                    return;
                };
                let reference = node.reference;
                let left: Vec<String> = [field].into_iter().chain(fields).collect();
                let scope = load::scope_at(editor, &path);
                load_and_walk(requester, reference, scope, wanted, path, left);
                return;
            }
            // not a field the adapter lists: a method, a base's field, a pointer it doesn't follow
            _ => {
                evaluate(editor, wanted);
                return;
            }
        }
    }
    show(editor, &wanted, path);
}

fn load_and_walk(
    requester: Requester,
    reference: usize,
    scope: Option<(usize, String)>,
    wanted: Wanted,
    path: VarPath,
    left: Vec<String>,
) {
    tokio::spawn(async move {
        let children = load::children_of(&requester, reference, scope).await;
        job::dispatch(move |editor, _| {
            if editor.debug.generation != wanted.generation {
                return;
            }
            match children {
                Ok(children) => {
                    let children = children.into_iter().map(load::variable_node).collect();
                    editor.debug.set_children(&path, children);
                    walk(editor, wanted, path, left);
                }
                Err(err) => say(editor, &wanted, err),
            }
        })
        .await;
    });
}

/// Why a value that is there can't be seen.
fn no_value(value: &str) -> Option<&'static str> {
    let value = value.to_lowercase();
    ["optimized out", "optimised out", "optimized away"]
        .iter()
        .any(|gone| value.contains(gone))
        .then_some("optimized out")
        .or_else(|| {
            let missing = value.contains("not available") || value.contains("unavailable");
            missing.then_some("its value isn't available here (optimized out)")
        })
}

fn show(editor: &mut Editor, wanted: &Wanted, path: VarPath) {
    let why = editor
        .debug
        .node(&path)
        .and_then(|node| no_value(&node.value));
    panel::show_var(editor, &path);
    if let Some(why) = why {
        say(editor, wanted, why);
    } else if overwrite::is_on(editor) {
        overwrite::edit(editor, path);
    }
}

/// Not among the variables: evaluated as a hover, and shown as a watch for this stop.
fn evaluate(editor: &mut Editor, wanted: Wanted) {
    if wanted.rewinding {
        say(editor, &wanted, "not recorded at this stop");
        return;
    }
    let watches = &editor.debug.watches;
    let watched = watches
        .iter()
        .position(|watch| watch.expression == wanted.expression && watch.node.is_some());
    if let Some(index) = watched {
        let path = watch_path(index, &wanted.expression);
        show(editor, &wanted, path);
        return;
    }
    let Some((requester, frame, ..)) = load::frame_context(editor) else {
        return;
    };
    tokio::spawn(async move {
        let expression = wanted.expression.clone();
        let result = requester
            .evaluate(expression.clone(), Some(frame), Some("hover"))
            .await;
        job::dispatch(move |editor, _| {
            if editor.debug.generation != wanted.generation {
                return;
            }
            let err = result.as_ref().err().map(ToString::to_string);
            if let Some(err) = err {
                match no_value(&err) {
                    Some(why) => say(editor, &wanted, why),
                    None => say(editor, &wanted, format!("not in scope here: {err}")),
                }
                return;
            }
            editor.debug.watches.retain(|watch| !watch.temporary);
            editor.debug.watches.push(Watch {
                node: Some(load::evaluation_node(&expression, result)),
                temporary: true,
                expression,
            });
            let path = watch_path(editor.debug.watches.len() - 1, &wanted.expression);
            show(editor, &wanted, path);
        })
        .await;
    });
}

fn watch_path(index: usize, expression: &str) -> VarPath {
    VarPath {
        tree: Tree::Watch(index),
        names: vec![expression.to_owned()],
    }
}
