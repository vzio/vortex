//! The picker of the program's threads: one row each, saying where it is, with its place
//! previewed. Opening it is the only moment the adapter is asked for the stacks of the threads.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use futures_util::future::join_all;
use vortex_dap::{registry::DebugAdapterId, Client, StackFrame, Thread, ThreadId};
use vortex_view::{
    debug::{
        spectator::{short_path, OriginRules},
        state_label,
        stops::Moment,
        Status,
    },
    Editor,
};

use super::{cursors, playback};
use crate::{
    commands::Context,
    compositor::Compositor,
    job::Callback,
    ui::{self, Picker},
};

struct ThreadRow {
    thread: Thread,
    number: String,
    name: String,
    state: String,
    /// `path:line`, or empty when the thread's place isn't known.
    place: String,
    path: Option<PathBuf>,
    /// 0-based.
    line: usize,
    /// 0-based.
    end_line: usize,
    function: String,
}

/// Whether a thread in `state` has a stack to ask for; `stopped` is the session's, for a thread
/// no event has named.
fn is_stopped(state: Option<&String>, stopped: bool) -> bool {
    state.map_or(stopped, |state| state != "running")
}

/// Picks a thread of the session the panel follows and runs `callback_fn` on it. With one
/// thread there is nothing to pick.
pub fn open(cx: &mut Context, callback_fn: impl Fn(&mut Editor, &Thread) + Send + 'static) {
    let stopped = matches!(cx.editor.debug.status, Status::Stopped { .. });
    let asked = cx.editor.debug.stops.now();
    let debugger = debugger!(cx.editor);
    let session = debugger.id();
    let requester = debugger.requester();
    let states = debugger.thread_states.clone();
    let loaded: HashSet<ThreadId> = debugger.stack_frames.keys().copied().collect();

    let callback = Box::pin(async move {
        let threads = requester.threads().await?;
        let mut stacks = HashMap::new();
        if threads.len() > 1 {
            let missing: Vec<ThreadId> = threads
                .iter()
                .map(|thread| thread.id)
                .filter(|id| !loaded.contains(id) && is_stopped(states.get(id), stopped))
                .collect();
            let answers = join_all(missing.iter().map(|id| requester.stack_trace(*id))).await;
            for (id, answer) in missing.into_iter().zip(answers) {
                match answer {
                    Ok((frames, _)) => {
                        stacks.insert(id, frames);
                    }
                    Err(err) => log::error!("no stack for thread {id}: {err}"),
                }
            }
        }
        let call: Callback = Callback::EditorCompositor(Box::new(
            move |editor: &mut Editor, compositor: &mut Compositor| {
                if threads.len() == 1 {
                    callback_fn(editor, &threads[0]);
                    return;
                }
                keep(editor, session, stacks, asked);
                let Some(rows) = rows(editor, session, threads) else {
                    return;
                };
                compositor.push(Box::new(picker(rows, callback_fn)));
            },
        ));
        Ok(call)
    });
    cx.jobs.callback(callback);
}

/// Keeps the stacks just loaded, so that choosing a thread is immediate.
fn keep(
    editor: &mut Editor,
    session: DebugAdapterId,
    stacks: HashMap<ThreadId, Vec<StackFrame>>,
    asked: Moment,
) {
    let debug = &mut editor.debug;
    let Some(client) = debug.adapters.get_client_mut(session) else {
        return;
    };
    for (thread, frames) in stacks {
        // one that runs again, or has stopped again, has left the place
        let key = super::spectator_key(session, thread);
        if !debug.stops.stopped_since(key, asked)
            && client.thread_states.get(&thread).map(String::as_str) != Some("running")
        {
            client.stack_frames.entry(thread).or_insert(frames);
        }
    }
}

/// The rows of `threads`; `None` when their session has ended.
fn rows(editor: &Editor, session: DebugAdapterId, threads: Vec<Thread>) -> Option<Vec<ThreadRow>> {
    let client = editor.debug.adapters.get_client(session)?;
    let rules = playback::origin_rules(editor, session);
    let stopped = matches!(editor.debug.status, Status::Stopped { .. });
    let cwd = vortex_stdx::env::current_working_dir();
    let rows = threads
        .into_iter()
        .map(|thread| row(editor, client, thread, &rules, stopped, &cwd));
    Some(rows.collect())
}

fn row(
    editor: &Editor,
    client: &Client,
    thread: Thread,
    rules: &OriginRules,
    stopped: bool,
    cwd: &Path,
) -> ThreadRow {
    let key = super::spectator_key(client.id(), thread.id);
    let number = cursors::number(editor, key);
    let name = if thread.id.to_string() == number {
        thread.name.clone()
    } else {
        format!("{} {}", thread.name, thread.id)
    };
    let mut state = match client.thread_states.get(&thread.id) {
        Some(state) => state_label(state),
        None if stopped => "stopped",
        None => "unknown",
    }
    .to_owned();
    if editor.debug.spectator.is_frozen(key) {
        state.push_str(" ❄ frozen");
    }
    // the first frame whose code playback follows: a thread waiting in libc shows where it waits
    let follow = editor.debug.spectator.follow;
    let frame = client.stack_frames.get(&thread.id).and_then(|frames| {
        frames
            .iter()
            .find(|frame| follow.allows(rules.classify(frame)))
            .or_else(|| frames.first())
    });
    let path = frame.and_then(|frame| frame.source.as_ref()?.path.clone());
    let place = match (frame, &path) {
        (Some(frame), Some(path)) => {
            format!("{}:{}", short_path(path, cwd).display(), frame.line)
        }
        _ => String::new(),
    };
    let line = frame.map_or(0, |frame| frame.line.saturating_sub(1));
    let end_line = frame
        .and_then(|frame| frame.end_line)
        .map_or(line, |end| end.saturating_sub(1));
    let function = frame.map_or_else(String::new, |frame| frame.name.clone());
    ThreadRow {
        thread,
        number,
        name,
        state,
        place,
        path,
        line,
        end_line,
        function,
    }
}

fn picker(
    rows: Vec<ThreadRow>,
    callback_fn: impl Fn(&mut Editor, &Thread) + Send + 'static,
) -> Picker<ThreadRow, ()> {
    let columns = [
        ui::PickerColumn::new("#", |row: &ThreadRow, _| row.number.as_str().into()),
        ui::PickerColumn::new("name", |row: &ThreadRow, _| row.name.as_str().into()),
        ui::PickerColumn::new("state", |row: &ThreadRow, _| row.state.as_str().into()),
        ui::PickerColumn::new("where", |row: &ThreadRow, _| row.place.as_str().into()),
        ui::PickerColumn::new("function", |row: &ThreadRow, _| {
            row.function.as_str().into()
        }),
    ];
    // typing filters by name
    Picker::new(columns, 1, rows, (), move |cx, row, _action| {
        callback_fn(cx.editor, &row.thread)
    })
    .with_preview(|_editor, row| {
        let path = row.path.as_deref()?;
        Some((path.into(), Some((row.line, row.end_line))))
    })
}
