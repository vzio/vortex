//! Installing, lifting and reinstalling the hidden breakpoints, and the breakpoint events.

use crate::debug::breakpoints::Sent;
use crate::debug::{breakpoints, playback};
use crate::job;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;
use vortex_dap as dap;
use vortex_dap::registry::DebugAdapterId;
use vortex_view::debug::engine::{SessionEngine, SessionState, TaskKind};
use vortex_view::debug::spectator::Follow;
use vortex_view::debug::LineKind;
use vortex_view::Editor;

use super::{
    animate, extensions, finish, first_files, first_in_line, fit, gather, mine, record_ids,
    remembered, run_files_staged, sync_ids, sync_watch, Action, FileJob, MAX_FILES,
    SOURCES_TIMEOUT,
};

/// Installs the hidden breakpoints of a new session (at its configuration, before
/// `configurationDone`), then calls `then` with the files it covered: the rest of your
/// breakpoints are sent by the configuration.
pub fn install(
    editor: &mut Editor,
    session: DebugAdapterId,
    then: impl FnOnce(&mut Editor, HashSet<PathBuf>) + Send + 'static,
) {
    let follow = editor.debug.spectator.follow;
    editor
        .debug
        .engine
        .sessions
        .insert(session, SessionEngine::new(follow));
    let token = editor
        .debug
        .engine
        .start_task(TaskKind::Install, session, 0);
    animate(editor);
    gather_then(editor, session, follow, move |editor, files, capped| {
        warn_capped(editor, capped);
        let jobs = files
            .into_iter()
            .map(|(path, lines)| FileJob {
                mine: mine(editor, &path),
                action: Action::Discover {
                    lines,
                    known: remembered(editor, &path),
                },
                path,
            })
            .collect::<Vec<_>>();
        let mut jobs = jobs;
        let first = first_in_line(&mut jobs, &first_files(editor, session));
        let rest = first < jobs.len();
        let covered: HashSet<PathBuf> = jobs.iter().map(|job| job.path.clone()).collect();
        // the program starts once the files likely to run first are in; the rest go in behind it
        run_files_staged(
            editor,
            session,
            token,
            jobs,
            first,
            move |editor| {
                go(editor, session, token, rest);
                then(editor, covered);
            },
            move |editor| finish(editor, session, token, TaskKind::Install),
        );
    });
}

/// The files first in line are in: the hidden breakpoints work from here, while the rest (if
/// any) go in behind the program, whose lines in them aren't hit until they do.
pub(super) fn go(editor: &mut Editor, session: DebugAdapterId, token: u64, rest: bool) {
    let Some(state) = editor.debug.engine.sessions.get_mut(&session) else {
        return;
    };
    if state.state == SessionState::Installing {
        state.state = SessionState::Ready;
    }
    state.partial = rest;
    if let Some(task) = editor.debug.engine.task_mut(token) {
        task.running = rest;
        log::info!(
            "hidden breakpoints: {}/{} files in after {:?}, the program goes on",
            task.files_done,
            task.files_total,
            task.started.elapsed()
        );
        if rest {
            let text = format!(
                "{}/{} files have their hidden breakpoints: the program goes on, and lines in \
                 the rest aren't counted until they are in",
                task.files_done, task.files_total
            );
            editor.debug.console.line(LineKind::Info, text);
        }
    }
    sync_ids(editor, session);
    sync_watch(editor);
    if std::mem::take(&mut editor.debug.engine.pending_advance) {
        let spectator = &editor.debug.spectator;
        if spectator.is_playing() && spectator.step.is_none() {
            playback::advance(editor);
        }
    }
}

fn warn_capped(editor: &mut Editor, capped: bool) {
    if capped {
        let text = format!(
            "Only the first {MAX_FILES} files get hidden breakpoints (own-paths in the debugger \
             config narrows the folders)"
        );
        editor.debug.console.line(LineKind::Info, text.clone());
        crate::debug::mode::say(editor, text);
    }
}

/// Gathers the files `follow` covers in the background, then calls `then` in the editor.
fn gather_then(
    editor: &mut Editor,
    session: DebugAdapterId,
    follow: Follow,
    then: impl FnOnce(&mut Editor, Vec<(PathBuf, usize)>, bool) + Send + 'static,
) {
    let Some(client) = editor.debug.adapters.get_client(session) else {
        return;
    };
    let rules = playback::origin_rules(editor, session);
    let roots = rules.roots.clone();
    let extensions = extensions(editor, session);
    let requester = client.requester();
    let sources = follow != Follow::Own
        && client
            .caps
            .as_ref()
            .and_then(|caps| caps.supports_loaded_sources_request)
            .unwrap_or_default();
    // files of the frames seen that no hidden breakpoints cover yet
    let mut extra: Vec<PathBuf> = editor
        .debug
        .engine
        .sessions
        .get(&session)
        .map(|state| state.uncovered.iter().cloned().collect())
        .unwrap_or_default();
    tokio::spawn(async move {
        if sources {
            if let Ok(Ok(list)) =
                tokio::time::timeout(SOURCES_TIMEOUT, requester.loaded_sources()).await
            {
                extra.extend(list.into_iter().filter_map(|source| source.path));
            }
        }
        let gathered =
            tokio::task::spawn_blocking(move || gather(roots, extensions, rules, follow, extra))
                .await
                .unwrap_or_default();
        job::dispatch(move |editor, _| then(editor, gathered.0, gathered.1)).await;
    });
}

/// `e`: the follow mode changed. Sessions with hidden breakpoints get the new set, sent again
/// whole: the files it no longer covers lose theirs.
pub fn follow_changed(editor: &mut Editor) {
    let follow = editor.debug.spectator.follow;
    if follow != Follow::Own {
        let text = format!(
            "{}: hidden breakpoints on every line of {} too (work in progress): absurdly slow, \
             and programs with timeouts may fail",
            follow.label(),
            if follow == Follow::Lib {
                "the libraries"
            } else {
                "the libraries and the runtime"
            }
        );
        editor.debug.console.line(LineKind::Error, text.clone());
        editor.set_error(text);
    }
    let sessions: Vec<DebugAdapterId> = editor
        .debug
        .engine
        .sessions
        .iter()
        .filter(|(_, state)| state.state != SessionState::Off || !state.known.is_empty())
        .map(|(id, _)| *id)
        .collect();
    for session in sessions {
        let state = &editor.debug.engine.sessions[&session];
        if state.follow == follow {
            continue;
        }
        if editor.debug.engine.task.is_some() || state.state == SessionState::Lifted {
            // after the task (or the full-speed run): it reinstalls then
            editor.debug.engine.refollow = true;
            continue;
        }
        reinstall(editor, session, follow);
    }
}

fn reinstall(editor: &mut Editor, session: DebugAdapterId, follow: Follow) {
    let token = editor
        .debug
        .engine
        .start_task(TaskKind::Reinstall, session, 0);
    if let Some(state) = editor.debug.engine.sessions.get_mut(&session) {
        state.follow = follow;
        state.state = SessionState::Installing;
    }
    animate(editor);
    gather_then(editor, session, follow, move |editor, files, capped| {
        warn_capped(editor, capped);
        let Some(state) = editor.debug.engine.sessions.get(&session) else {
            return;
        };
        let wanted: HashSet<&PathBuf> = files.iter().map(|(path, _)| path).collect();
        let mut jobs: Vec<FileJob> = state
            .files
            .keys()
            .filter(|path| !wanted.contains(path))
            .map(|path| FileJob {
                path: path.clone(),
                mine: Vec::new(),
                action: Action::Remove,
            })
            .collect();
        // the whole set again (what was found before isn't asked again)
        for (path, lines) in &files {
            jobs.push(FileJob {
                path: path.clone(),
                mine: Vec::new(),
                action: Action::Discover {
                    lines: *lines,
                    known: state.known.get(path).cloned(),
                },
            });
        }
        for job in &mut jobs {
            job.mine = mine(editor, &job.path);
        }
        let first = first_in_line(&mut jobs, &first_files(editor, session));
        let rest = first < jobs.len();
        run_files_staged(
            editor,
            session,
            token,
            jobs,
            first,
            move |editor| go(editor, session, token, rest),
            move |editor| finish(editor, session, token, TaskKind::Reinstall),
        );
    });
}

/// The hidden lines of `path` that a send of your breakpoints to `session` carries along.
pub fn hidden_lines(
    editor: &Editor,
    session: DebugAdapterId,
    path: &Path,
    mine: &[Sent],
) -> Vec<usize> {
    let Some(state) = editor.debug.engine.sessions.get(&session) else {
        return Vec::new();
    };
    if !matches!(state.state, SessionState::Ready | SessionState::Installing) {
        return Vec::new();
    }
    let count = mine.len();
    let mine: Vec<usize> = mine.iter().map(|(line, _)| *line).collect();
    fit(state.lines_to_send(path, &mine), count)
}

/// The hidden part of an answer to a send of your breakpoints (see [`hidden_lines`]).
pub fn apply_hidden(
    editor: &mut Editor,
    session: DebugAdapterId,
    path: &Path,
    hidden: &[usize],
    answers: &[dap::Breakpoint],
) {
    if hidden.is_empty()
        && !editor
            .debug
            .engine
            .sessions
            .get(&session)
            .is_some_and(|state| state.file_ids.contains_key(path))
    {
        return;
    }
    record_ids(editor, session, path, hidden, answers);
}

/// The adapter's `breakpoint` event about a hidden breakpoint: verified where asked, moved (a
/// stray, dropped at the next send), or removed. Returns whether the id was a hidden one.
pub fn breakpoint_event(
    editor: &mut Editor,
    session: DebugAdapterId,
    reason: &str,
    answer: &dap::Breakpoint,
) -> bool {
    let Some(id) = answer.id else {
        return false;
    };
    let Some(state) = editor.debug.engine.sessions.get_mut(&session) else {
        return false;
    };
    let Some(entry) = state.ids.get_mut(&id) else {
        return false;
    };
    match reason {
        "removed" => {
            if let Some(entry) = state.ids.remove(&id) {
                if let Some(ids) = state.file_ids.get_mut(&*entry.path) {
                    ids.retain(|other| *other != id);
                }
            }
        }
        _ => {
            let stray = answer.verified && answer.line.is_some_and(|moved| moved != entry.line + 1);
            if stray && !entry.stray {
                entry.stray = true;
                let (path, line) = (entry.path.to_path_buf(), entry.line);
                if let Some(file) = state.files.get_mut(&path) {
                    file.strays.insert(line);
                }
                drop_strays_soon(editor, path);
            }
        }
    }
    sync_ids(editor, session);
    true
}

/// Sends a file again without its strays, once the adapter's events about it settled.
fn drop_strays_soon(editor: &mut Editor, path: PathBuf) {
    if !editor.debug.engine.redo.insert(path) || editor.debug.engine.redo.len() > 1 {
        return;
    }
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(300)).await;
        job::dispatch(|editor, _| {
            let paths = std::mem::take(&mut editor.debug.engine.redo);
            for path in paths {
                breakpoints::sync(editor, &path);
            }
        })
        .await;
    });
}
