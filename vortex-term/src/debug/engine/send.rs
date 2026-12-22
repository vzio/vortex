//! Sending the hidden breakpoints, file by file: the jobs, the answers and the end of a task.

use crate::debug::breakpoints::Sent;
use crate::debug::{breakpoints, playback, threads};
use crate::job;
use futures_util::StreamExt;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use vortex_dap::registry::DebugAdapterId;
use vortex_dap::{self as dap, Requester, SourceBreakpoint};
use vortex_view::debug::engine::{self, Found, Hidden, HiddenFile, SessionState, TaskKind};
use vortex_view::debug::lineline::MarkKind;
use vortex_view::debug::LineKind;
use vortex_view::Editor;

use super::{
    follow_changed, full_speed, spectated, sync_ids, sync_watch, IN_FLIGHT, LOCATIONS_TIMEOUT,
    MAX_REQUEST_LINES, SEND_TIMEOUT,
};

// ---------------------------------------------------------------------------------------------
// Sending hidden breakpoints, file by file
// ---------------------------------------------------------------------------------------------

/// What to do with a file.
#[derive(Debug)]
pub(super) enum Action {
    /// Find its executable lines (unless they are known) and install them.
    Discover {
        lines: usize,
        known: Option<(Found, Vec<usize>)>,
    },
    /// Send these hidden lines (found before).
    Send {
        hidden: Vec<usize>,
        found: (Found, Vec<usize>),
    },
    /// Send your breakpoints alone, keeping what was found (a full-speed run).
    Lift,
    /// Send your breakpoints alone, and forget the file (the follow mode no longer covers it).
    Remove,
}

#[derive(Debug)]
pub(super) struct FileJob {
    pub(super) path: PathBuf,
    pub(super) mine: Vec<Sent>,
    pub(super) action: Action,
}

struct FileResult {
    path: PathBuf,
    mine: Vec<Sent>,
    /// The hidden lines sent last, in the order of the answer.
    hidden: Vec<usize>,
    /// The executable lines found (`None`: lifted or removed).
    found: Option<(Found, Vec<usize>)>,
    remove: bool,
    answer: dap::Result<Option<Vec<dap::Breakpoint>>>,
}

fn hidden_breakpoint(line: usize) -> SourceBreakpoint {
    SourceBreakpoint {
        line: line + 1,
        column: None,
        condition: None,
        hit_condition: None,
        log_message: None,
    }
}

async fn send(
    requester: &Requester,
    path: &Path,
    mine: &[Sent],
    hidden: &[usize],
) -> dap::Result<Option<Vec<dap::Breakpoint>>> {
    let breakpoints = mine
        .iter()
        .map(|(_, breakpoint)| breakpoint.clone())
        .chain(hidden.iter().map(|line| hidden_breakpoint(*line)))
        .collect();
    requester
        .set_breakpoints_within(path.to_owned(), breakpoints, SEND_TIMEOUT)
        .await
}

async fn run_job(requester: Requester, locations: bool, job: FileJob) -> FileResult {
    let FileJob { path, mine, action } = job;
    let mine_lines: Vec<usize> = mine.iter().map(|(line, _)| *line).collect();
    let without_mine = |lines: &[usize]| -> Vec<usize> {
        lines
            .iter()
            .copied()
            .filter(|line| !mine_lines.contains(line))
            .collect()
    };
    let result = |hidden, found, remove, answer| FileResult {
        path: path.clone(),
        mine: mine.clone(),
        hidden,
        found,
        remove,
        answer,
    };
    match action {
        Action::Lift | Action::Remove => {
            let answer = send(&requester, &path, &mine, &[]).await;
            let remove = matches!(action, Action::Remove);
            result(Vec::new(), None, remove, answer)
        }
        Action::Send { hidden, found } => {
            let answer = send(&requester, &path, &mine, &hidden).await;
            result(hidden, Some(found), false, answer)
        }
        Action::Discover { lines, known } => {
            let mut found = known;
            if found.is_none() && locations {
                let request = requester.breakpoint_locations(path.clone(), 1, lines.max(1));
                if let Ok(Ok(lines)) = tokio::time::timeout(LOCATIONS_TIMEOUT, request).await {
                    if !lines.is_empty() {
                        found = Some((
                            Found::Locations,
                            lines
                                .into_iter()
                                .map(|line| line.saturating_sub(1))
                                .collect(),
                        ));
                    }
                }
            }
            if let Some(found) = found {
                let hidden = fit(without_mine(&found.1), mine.len());
                let answer = send(&requester, &path, &mine, &hidden).await;
                return result(hidden, Some(found), false, answer);
            }
            // a breakpoint on every line, keeping the ones verified on the line asked for: in
            // chunks, since a request may not be too big (each replaces the one before)
            let all = without_mine(&(0..lines).collect::<Vec<_>>());
            let mut verified = Vec::new();
            let mut pending = Vec::new();
            let mut last = None;
            for chunk in all.chunks(MAX_REQUEST_LINES.saturating_sub(mine.len()).max(1)) {
                let answer = send(&requester, &path, &mine, chunk).await;
                let Ok(Some(answers)) = &answer else {
                    return result(chunk.to_vec(), None, false, answer);
                };
                for (index, answer) in answers.iter().enumerate() {
                    let asked = match index.checked_sub(mine.len()) {
                        Some(index) => chunk.get(index).copied(),
                        // your breakpoints say whether their lines have code too
                        None => mine.get(index).map(|(line, _)| *line),
                    };
                    let Some(asked) = asked else {
                        continue;
                    };
                    match (answer.verified, answer.line) {
                        (true, Some(line)) if line == asked + 1 => verified.push(asked),
                        (true, None) => verified.push(asked),
                        // not resolved yet (js-debug, before the script loads): its event says
                        (false, None) if index >= mine.len() => pending.push(asked),
                        _ => {}
                    }
                }
                last = Some((chunk.to_vec(), answer));
            }
            verified.sort_unstable();
            verified.dedup();
            let found = if !verified.is_empty() || pending.is_empty() {
                (Found::Verified, verified)
            } else {
                (Found::Pending, pending)
            };
            let hidden = fit(without_mine(&found.1), mine.len());
            if let Some((sent, answer)) = last.filter(|(sent, _)| *sent == hidden) {
                return result(sent, Some(found), false, answer);
            }
            let answer = send(&requester, &path, &mine, &hidden).await;
            result(hidden, Some(found), false, answer)
        }
    }
}

/// The hidden lines that fit in one request with `mine` of yours.
pub(super) fn fit(mut hidden: Vec<usize>, mine: usize) -> Vec<usize> {
    hidden.truncate(MAX_REQUEST_LINES.saturating_sub(mine));
    hidden
}

/// A file's answer: your breakpoints' part goes to them, the hidden part to the engine.
fn apply_result(editor: &mut Editor, session: DebugAdapterId, token: u64, result: FileResult) {
    let FileResult {
        path,
        mine,
        hidden,
        found,
        remove,
        answer,
    } = result;
    if !editor.debug.engine.sessions.contains_key(&session) {
        return;
    }
    let answers = match answer {
        Ok(answers) => answers.unwrap_or_default(),
        Err(err) => {
            breakpoints::apply(editor, session, &path, &mine, Err(err));
            return;
        }
    };
    let (yours, theirs) = answers.split_at(mine.len().min(answers.len()));
    breakpoints::apply(editor, session, &path, &mine, Ok(Some(yours.to_vec())));
    let state = editor.debug.engine.sessions.get_mut(&session).unwrap();
    if remove {
        state.files.remove(&path);
    } else if let Some((how, lines)) = found {
        state.known.insert(path.clone(), (how, lines.clone()));
        if how != Found::Pending {
            if let Ok(modified) = std::fs::metadata(&path).and_then(|meta| meta.modified()) {
                editor
                    .debug
                    .engine
                    .remembered
                    .insert(path.clone(), (modified, how, lines.clone()));
            }
        }
        let state = editor.debug.engine.sessions.get_mut(&session).unwrap();
        let strays = state
            .files
            .get(&path)
            .map(|file| file.strays.clone())
            .unwrap_or_default();
        state.files.insert(
            path.clone(),
            HiddenFile {
                lines,
                found: how,
                strays,
            },
        );
    }
    record_ids(editor, session, &path, &hidden, theirs);
    let executable = editor.debug.engine.sessions[&session]
        .files
        .get(&path)
        .map_or(0, |file| file.lines.len());
    if executable > hidden.len() + mine.len() {
        editor.debug.console.line(
            LineKind::Info,
            format!(
                "{}: {executable} lines with code, the first {} get hidden breakpoints (a \
                 request may hold {MAX_REQUEST_LINES})",
                path.display(),
                hidden.len()
            ),
        );
    }
    if let Some(task) = editor.debug.engine.task_mut(token) {
        task.files_done += 1;
        task.lines += hidden.len();
    }
}

/// Keeps the ids of the hidden breakpoints of `path` from an answer, and marks the ones the
/// adapter moved off their line as strays. The client's fast path learns them at once.
pub(super) fn record_ids(
    editor: &mut Editor,
    session: DebugAdapterId,
    path: &Path,
    hidden: &[usize],
    answers: &[dap::Breakpoint],
) {
    let Some(state) = editor.debug.engine.sessions.get_mut(&session) else {
        return;
    };
    let shared: Arc<Path> = Arc::from(path);
    let old = state.file_ids.remove(path).unwrap_or_default();
    for id in &old {
        state.ids.remove(id);
    }
    let mut new = Vec::with_capacity(hidden.len());
    let mut strays = Vec::new();
    for (line, answer) in hidden.iter().zip(answers) {
        let Some(id) = answer.id else {
            continue;
        };
        let stray = answer.verified && answer.line.is_some_and(|moved| moved != line + 1);
        if stray {
            strays.push(*line);
        }
        new.push(id);
        state.ids.insert(
            id,
            Hidden {
                path: shared.clone(),
                line: *line,
                stray,
            },
        );
    }
    if let Some(file) = state.files.get_mut(path) {
        file.strays.extend(strays);
    }
    let Some(client) = editor.debug.adapters.get_client(session) else {
        state.file_ids.insert(path.to_owned(), new);
        return;
    };
    let mut filter = client.hit_filter().lock().unwrap();
    for id in &old {
        filter.lines.remove(id);
        filter.strays.remove(id);
    }
    for id in &new {
        if state.ids[id].stray {
            filter.strays.insert(*id);
        } else {
            filter.lines.insert(*id);
        }
    }
    drop(filter);
    state.file_ids.insert(path.to_owned(), new);
}

/// The files likely to run first, which go in before the program is let go: the open buffers,
/// the launch's program when it is a source file, the files with your breakpoints, and the file
/// the spectated thread is in.
pub(super) fn first_files(editor: &Editor, session: DebugAdapterId) -> HashSet<PathBuf> {
    let mut first: HashSet<PathBuf> = editor
        .documents()
        .filter_map(|doc| doc.path().map(Path::to_path_buf))
        .collect();
    first.extend(
        editor
            .debug
            .breakpoints
            .iter()
            .filter(|(_, breakpoints)| !breakpoints.is_empty())
            .map(|(path, _)| path.clone()),
    );
    let args = editor
        .debug
        .adapters
        .get_client(session)
        .and_then(|client| client.starting_request_args());
    if let Some(program) = args.and_then(|args| args.get("program")?.as_str()) {
        let cwd = args.and_then(|args| args.get("cwd")?.as_str());
        let program = Path::new(program);
        first.insert(match cwd {
            Some(cwd) if program.is_relative() => Path::new(cwd).join(program),
            _ => program.to_owned(),
        });
    }
    if let Some(key) = spectated(editor).filter(|key| key.session == session) {
        let frames = editor
            .debug
            .adapters
            .get_client(session)
            .and_then(|client| client.stack_frames.get(&key.thread));
        if let Some(path) = frames
            .and_then(|frames| frames.first())
            .and_then(|frame| frame.source.as_ref()?.path.clone())
        {
            first.insert(path);
        }
    }
    first
}

/// Puts the jobs of the files likely to run first ahead of the rest, and returns how many there
/// are. None of them: all of them count as first (nothing tells which code matters, so the
/// program waits for all of it, as small programs do anyway).
pub(super) fn first_in_line(jobs: &mut [FileJob], first: &HashSet<PathBuf>) -> usize {
    jobs.sort_by_key(|job| !first.contains(&job.path));
    match jobs.iter().filter(|job| first.contains(&job.path)).count() {
        0 => jobs.len(),
        count => count,
    }
}

/// Runs `jobs` in the background for task `token`, then `then` in the editor.
pub(super) fn run_files(
    editor: &mut Editor,
    session: DebugAdapterId,
    token: u64,
    jobs: Vec<FileJob>,
    then: impl FnOnce(&mut Editor) + Send + 'static,
) {
    let all = jobs.len();
    run_files_staged(editor, session, token, jobs, all, |_| {}, then);
}

/// Runs `jobs` in the background for task `token`: `at_first` in the editor once the first
/// `first` jobs are done (the rest still going), then `then` once they all are.
pub(super) fn run_files_staged(
    editor: &mut Editor,
    session: DebugAdapterId,
    token: u64,
    jobs: Vec<FileJob>,
    first: usize,
    at_first: impl FnOnce(&mut Editor) + Send + 'static,
    then: impl FnOnce(&mut Editor) + Send + 'static,
) {
    let Some(client) = editor.debug.adapters.get_client(session) else {
        return;
    };
    let requester = client.requester();
    let locations = client
        .caps
        .as_ref()
        .and_then(|caps| caps.supports_breakpoint_locations_request)
        .unwrap_or_default();
    if let Some(task) = editor.debug.engine.task_mut(token) {
        task.files_total = jobs.len();
    }
    tokio::spawn(async move {
        let mut results =
            futures_util::stream::iter(jobs.into_iter().enumerate().map(|(index, job)| {
                let requester = requester.clone();
                async move { (index < first, run_job(requester, locations, job).await) }
            }))
            .buffer_unordered(IN_FLIGHT);
        let mut at_first = Some(at_first);
        let mut first_left = first;
        if first_left == 0 {
            if let Some(at_first) = at_first.take() {
                job::dispatch(move |editor, _| at_first(editor)).await;
            }
        }
        while let Some((is_first, result)) = results.next().await {
            job::dispatch(move |editor, _| apply_result(editor, session, token, result)).await;
            if is_first {
                first_left -= 1;
                if first_left == 0 {
                    if let Some(at_first) = at_first.take() {
                        job::dispatch(move |editor, _| at_first(editor)).await;
                    }
                }
            }
        }
        if let Some(at_first) = at_first.take() {
            job::dispatch(move |editor, _| at_first(editor)).await;
        }
        job::dispatch(move |editor, _| then(editor)).await;
    });
}

/// The executable lines of `path` found in an earlier session, if the file hasn't changed since.
pub(super) fn remembered(editor: &Editor, path: &Path) -> Option<(Found, Vec<usize>)> {
    let (modified, found, lines) = editor.debug.engine.remembered.get(path)?;
    let now = std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()?;
    (now == *modified).then(|| (*found, lines.clone()))
}

/// Your breakpoints in `path`, as sent.
pub(super) fn mine(editor: &Editor, path: &Path) -> Vec<Sent> {
    breakpoints::path_to_send(editor, path)
}

/// Redraws a few times a second while a task runs, so the loading animation moves.
pub(super) fn animate(editor: &mut Editor) {
    let alive = Arc::new(AtomicBool::new(true));
    if let Some(old) = editor.debug.engine.animation.replace(alive.clone()) {
        old.store(false, Ordering::Relaxed);
    }
    tokio::spawn(async move {
        while alive.load(Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_millis(100)).await;
            job::dispatch(|_, _| {}).await;
        }
    });
}

/// The task `token` is over: the engine is ready (or off), and what waited on it goes on.
pub(super) fn finish(editor: &mut Editor, session: DebugAdapterId, token: u64, kind: TaskKind) {
    let elapsed = editor
        .debug
        .engine
        .task_mut(token)
        .map(|task| task.started.elapsed());
    if elapsed.is_some() {
        editor.debug.engine.task = None;
        if let Some(alive) = editor.debug.engine.animation.take() {
            alive.store(false, Ordering::Relaxed);
        }
    }
    let Some(state) = editor.debug.engine.sessions.get_mut(&session) else {
        return;
    };
    if std::mem::take(&mut state.partial) {
        // the program ran while the last files went in: coverage is whole from here
        editor.debug.engine.record.mark(MarkKind::Covered);
    }
    let Some(state) = editor.debug.engine.sessions.get_mut(&session) else {
        return;
    };
    let count = state.count();
    let files = state
        .files
        .values()
        .filter(|file| !file.lines.is_empty())
        .count();
    state.state = match kind {
        TaskKind::Lift => SessionState::Lifted,
        _ if count == 0 => SessionState::Off,
        _ => SessionState::Ready,
    };
    let off = state.state == SessionState::Off;
    sync_ids(editor, session);
    sync_watch(editor);
    log::info!("hidden breakpoints: {count} in {files} files, {kind:?} done after {elapsed:?}");
    let time = elapsed.map(vortex_view::debug::timing::format_duration);
    match kind {
        TaskKind::Install | TaskKind::Reinstall if off => {
            let text = "No line breakpoints verified in your code: playback steps instead";
            editor.debug.console.line(LineKind::Info, text.to_owned());
            crate::debug::mode::say(editor, text);
        }
        TaskKind::Install | TaskKind::Reinstall => {
            let text = format!(
                "{} hidden breakpoint{} in {files} file{}{}",
                engine::thousands(count),
                if count == 1 { "" } else { "s" },
                if files == 1 { "" } else { "s" },
                time.map(|time| format!(" ({time})")).unwrap_or_default()
            );
            editor.debug.console.line(LineKind::Info, text);
        }
        _ => {}
    }
    if kind != TaskKind::Lift && editor.debug.engine.refollow {
        editor.debug.engine.refollow = false;
        follow_changed(editor);
    }
    if kind != TaskKind::Lift {
        if let Some(key) = editor.debug.engine.pending_full_speed.take() {
            if !full_speed(editor, key) {
                threads::continue_thread(editor, key);
            }
            return;
        }
    }
    if kind != TaskKind::Lift && std::mem::take(&mut editor.debug.engine.pending_advance) {
        let spectator = &editor.debug.spectator;
        if spectator.is_playing() && spectator.step.is_none() {
            playback::advance(editor);
        }
    }
}
