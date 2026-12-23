//! Full-speed runs and the DAP client's fast path.

use crate::debug::playback;
use std::path::PathBuf;
use std::time::Instant;
use vortex_dap::registry::DebugAdapterId;
use vortex_view::debug::engine::{FullSpeed, HiddenFile, SessionState, TaskKind};
use vortex_view::debug::lineline::MarkKind;
use vortex_view::debug::spectator::ThreadKey;
use vortex_view::Editor;

// ---------------------------------------------------------------------------------------------
// Full-speed runs
// ---------------------------------------------------------------------------------------------

use super::{
    animate, finish, first_files, first_in_line, fit, go, mine, run_files, run_files_staged,
    Action, FileJob,
};

/// Debug mode's `L` (the engine's continue): lifts every hidden breakpoint of the session, continues `key` at full speed, and
/// puts them back at the next stop. Returns false when the session has no hidden breakpoints in
/// place (the caller continues as usual).
pub fn full_speed(editor: &mut Editor, key: ThreadKey) -> bool {
    if editor.debug.engine.task.is_some() && editor.debug.engine.is_on(key.session) {
        // a continue now would only reach the next hidden breakpoint: it runs once the set is in
        editor.debug.engine.pending_full_speed = Some(key);
        crate::debug::mode::say(editor, "full speed once the hidden breakpoints are in");
        return true;
    }
    if !editor.debug.engine.is_ready(key.session) {
        return false;
    }
    let session = key.session;
    let files: Vec<PathBuf> = editor.debug.engine.sessions[&session]
        .files
        .keys()
        .cloned()
        .collect();
    let token = editor
        .debug
        .engine
        .start_task(TaskKind::Lift, session, files.len());
    if let Some(state) = editor.debug.engine.sessions.get_mut(&session) {
        state.state = SessionState::Lifted;
        state.ids.clear();
        state.file_ids.clear();
    }
    sync_ids(editor, session);
    animate(editor);
    let jobs = files
        .into_iter()
        .map(|path| FileJob {
            mine: mine(editor, &path),
            path,
            action: Action::Lift,
        })
        .collect();
    let at = editor.debug.engine.record.counter();
    log::info!("continuing at full speed to the next breakpoint");
    run_files(editor, session, token, jobs, move |editor| {
        finish(editor, session, token, TaskKind::Lift);
        if editor.debug.adapters.get_client(session).is_none() {
            return;
        }
        editor.debug.engine.full_speed = Some(FullSpeed {
            session,
            since: Some(Instant::now()),
            at,
        });
        super::super::threads::continue_thread(editor, key);
    });
    true
}

/// The full-speed run of `session` ended at a stop: its gap is marked, and the hidden
/// breakpoints go back.
pub(super) fn end_full_speed(editor: &mut Editor, session: DebugAdapterId) {
    let Some(run) = editor
        .debug
        .engine
        .full_speed
        .take_if(|run| run.session == session)
    else {
        return;
    };
    let duration = run.since.map(|since| since.elapsed()).unwrap_or_default();
    editor
        .debug
        .engine
        .record
        .mark(MarkKind::FullSpeed { duration });
    restore(editor, session);
}

/// Puts the hidden breakpoints of `session` back after a full-speed run.
fn restore(editor: &mut Editor, session: DebugAdapterId) {
    let Some(state) = editor.debug.engine.sessions.get(&session) else {
        return;
    };
    let files: Vec<(PathBuf, HiddenFile)> = state
        .files
        .iter()
        .map(|(path, file)| (path.clone(), file.clone()))
        .collect();
    let token = editor
        .debug
        .engine
        .start_task(TaskKind::Restore, session, files.len());
    if let Some(state) = editor.debug.engine.sessions.get_mut(&session) {
        state.state = SessionState::Installing;
    }
    animate(editor);
    let jobs = files
        .into_iter()
        .map(|(path, file)| {
            let mine = mine(editor, &path);
            let mine_lines: Vec<usize> = mine.iter().map(|(line, _)| *line).collect();
            let hidden = fit(
                editor.debug.engine.sessions[&session].lines_to_send(&path, &mine_lines),
                mine.len(),
            );
            FileJob {
                path,
                mine,
                action: Action::Send {
                    hidden,
                    found: (file.found, file.lines),
                },
            }
        })
        .collect::<Vec<_>>();
    let mut jobs = jobs;
    let first = first_in_line(&mut jobs, &first_files(editor, session));
    let rest = first < jobs.len();
    run_files_staged(
        editor,
        session,
        token,
        jobs,
        first,
        move |editor| go(editor, session, token, rest),
        move |editor| finish(editor, session, token, TaskKind::Restore),
    );
}

// ---------------------------------------------------------------------------------------------
// The client's fast path
// ---------------------------------------------------------------------------------------------

/// Gives the client of `session` the ids of the hidden breakpoints (and turns its fast path on
/// or off).
pub fn sync_ids(editor: &Editor, session: DebugAdapterId) {
    let Some(client) = editor.debug.adapters.get_client(session) else {
        return;
    };
    let mut filter = client.hit_filter().lock().unwrap();
    filter.enabled = editor.debug.engine.is_ready(session);
    filter.lines.clear();
    filter.strays.clear();
    if let Some(state) = editor.debug.engine.sessions.get(&session) {
        for (id, entry) in &state.ids {
            if entry.stray {
                filter.strays.insert(*id);
            } else {
                filter.lines.insert(*id);
            }
        }
    }
}

/// Tells every client which thread the editor watches (the spectated one).
pub fn sync_watch(editor: &Editor) {
    let spectated = spectated(editor);
    for (id, client) in editor.debug.adapters.iter() {
        let mut filter = client.hit_filter().lock().unwrap();
        filter.pick = spectated.is_none();
        filter.watched = spectated
            .filter(|key| key.session == id)
            .map(|key| key.thread);
        filter.frozen = editor
            .debug
            .spectator
            .frozen
            .iter()
            .filter(|key| key.session == id)
            .map(|key| key.thread)
            .collect();
        filter.alone = hits_alone(editor, id);
    }
}

/// Whether the hits the engine continues by itself go with `singleThread`: in a session whose
/// threads stop one by one (each continues alone), and in any session with a frozen thread, so
/// that no continue of another thread's hit runs it (an all-stop adapter otherwise runs every
/// thread at a continue).
pub(super) fn hits_alone(editor: &Editor, session: DebugAdapterId) -> bool {
    let spectator = &editor.debug.spectator;
    playback::supports_single_thread(editor, session)
        && (spectator.non_stop.contains(&session)
            || spectator.frozen.iter().any(|key| key.session == session))
}

/// The spectated thread, while its session lives (no fallback to the current thread: at the
/// program's first line nothing is spectated yet).
pub(super) fn spectated(editor: &Editor) -> Option<ThreadKey> {
    editor
        .debug
        .spectator
        .spectated
        .filter(|key| editor.debug.adapters.get_client(key.session).is_some())
}
