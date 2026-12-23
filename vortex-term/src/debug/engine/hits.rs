//! The hits of the hidden breakpoints: what to do at each stop, and the manual steps.

use crate::debug::playback;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use vortex_dap::events::StoppedBody;
use vortex_dap::hits::Taken;
use vortex_dap::registry::DebugAdapterId;
use vortex_dap::{StackFrame, StepKind};
use vortex_view::debug::engine::{
    self, decide_line, HitKind, LineDecision, ManualStep, SessionState, TaskKind, LINE_REASON,
};
use vortex_view::debug::lineline::Why;
use vortex_view::debug::spectator::{Follow, ThreadKey};
use vortex_view::Editor;

// ---------------------------------------------------------------------------------------------
// Hits
// ---------------------------------------------------------------------------------------------

use super::{
    animate, count_lines, end_full_speed, finish, hits_alone, mine, run_files, spectated,
    sync_watch, Action, FileJob,
};

/// What a `stopped` event became.
#[derive(Debug)]
pub enum Outcome {
    /// Taken by the engine (recorded, continued): nothing else to do. Whether to redraw.
    Done(bool),
    /// A stop to handle as usual, with this reason ([`LINE_REASON`] for a line of the spectated
    /// thread).
    Proceed(String),
}

/// Whether `id` is one of your breakpoints in `session`, and which.
fn my_breakpoint(
    editor: &Editor,
    session: DebugAdapterId,
    id: usize,
) -> Option<(&Path, &vortex_view::editor::Breakpoint)> {
    editor.debug.breakpoints.iter().find_map(|(path, list)| {
        list.iter()
            .find(|breakpoint| {
                breakpoint
                    .sessions
                    .iter()
                    .any(|entry| entry.session == session && entry.id == Some(id))
            })
            .map(|breakpoint| (path.as_path(), breakpoint))
    })
}

/// Notes that the hit of `key` doesn't keep the program stopped: [`settle`] continues it, unless
/// another event of the same stop does.
fn pass(editor: &mut Editor, key: ThreadKey) {
    editor.debug.engine.passing = Some(key);
}

/// The engine is done with a `stopped` event (`more`: others of the same stop follow). Once the
/// last is here, the program goes on if every thread that stopped is to go on.
pub fn settle(editor: &mut Editor, session: DebugAdapterId, outcome: &Outcome, more: bool) {
    let engine = &mut editor.debug.engine;
    engine.kept |= matches!(outcome, Outcome::Proceed(_));
    if more {
        return;
    }
    let kept = std::mem::take(&mut engine.kept);
    let passing = engine.passing.take();
    if let Some(key) = passing.filter(|key| key.session == session && !kept) {
        continue_hit(editor, key);
    }
}

/// Continues a thread whose hit the engine took.
fn continue_hit(editor: &mut Editor, key: ThreadKey) {
    let Some(client) = editor.debug.adapters.get_client(key.session) else {
        return;
    };
    let requester = client.requester();
    let alone = hits_alone(editor, key.session);
    editor.debug.stops.sending(key);
    let request = requester.continue_with(key.thread, alone);
    tokio::spawn(async move {
        if let Err(err) = request.await {
            log::debug!("continue of a hit: {err}");
        }
    });
}

/// A `stopped` event of `session`, before anything else sees it.
pub fn on_stopped(
    editor: &mut Editor,
    session: DebugAdapterId,
    body: &StoppedBody,
    taken: Option<Taken>,
) -> Outcome {
    let reason = body.reason.clone();
    if !editor.debug.engine.is_on(session) && taken.is_none() {
        return Outcome::Proceed(reason);
    }
    let Some(thread) = body.thread_id else {
        return Outcome::Proceed(reason);
    };
    let key = ThreadKey { session, thread };
    let ids: Vec<usize> = body
        .hit_breakpoint_ids
        .iter()
        .flatten()
        .filter_map(|id| usize::try_from(*id).ok())
        .collect();
    let spectated = spectated(editor);
    match taken {
        Some(Taken::Continued) => {
            // the client continued it: only the record
            editor.debug.stops.sending(key);
            if let HitKind::Line { path, line } =
                editor.debug.engine.classify(session, &ids, |_| false)
            {
                let engine = &mut editor.debug.engine;
                engine
                    .record
                    .hit(key, Some((&path, line)), Why::Line, spectated);
                engine.others_since += 1;
            }
            return Outcome::Done(editor.debug.engine.redraw_due());
        }
        Some(Taken::Stray) => return Outcome::Done(false),
        None => {}
    }
    // a full-speed run ends at a stop that stays: not at a stray hit, nor at a hit of one of your
    // breakpoints whose type doesn't match (both are continued)
    if body.reason == "breakpoint" && !ids.is_empty() {
        let kind = editor.debug.engine.classify(session, &ids, |id| {
            my_breakpoint(editor, session, id).is_some()
        });
        // during a full-speed run, a hit of a breakpoint nobody knows is a hidden one's that was on
        // its way when they were lifted (run to cursor's temporary one isn't set then): a stray
        let engine = &editor.debug.engine;
        let lifted = (engine
            .full_speed
            .as_ref()
            .is_some_and(|run| run.session == session)
            || engine
                .sessions
                .get(&session)
                .is_some_and(|state| state.state == SessionState::Lifted))
            && editor.debug.spectator.run_to.is_none();
        let kind = match kind {
            HitKind::Unknown if lifted => HitKind::Stray,
            kind => kind,
        };
        if !matches!(kind, HitKind::Stray | HitKind::Mine(_)) {
            end_full_speed(editor, session);
        }
        match kind {
            HitKind::Stray => {
                pass(editor, key);
                return Outcome::Done(false);
            }
            HitKind::Line { path, line } => {
                let spectator = &editor.debug.spectator;
                let running_to = spectator.run_to.is_some();
                let decision = decide_line(key, spectated, running_to, spectator.mode);
                let watched = match decision {
                    LineDecision::Spectate => Some(key),
                    _ => spectated,
                };
                let engine = &mut editor.debug.engine;
                let at = engine
                    .record
                    .hit(key, Some((&path, line)), Why::Line, watched);
                match decision {
                    LineDecision::Continue => {
                        engine.others_since += 1;
                        pass(editor, key);
                        return Outcome::Done(editor.debug.engine.redraw_due());
                    }
                    LineDecision::Check => {
                        let target = editor.debug.spectator.run_to.as_ref();
                        if !target.is_some_and(|target| target.line == line && target.path == *path)
                        {
                            pass(editor, key);
                            return Outcome::Done(false);
                        }
                    }
                    LineDecision::Spectate => {
                        editor.debug.spectator.spectated = Some(key);
                        sync_watch(editor);
                        crate::debug::mode::say(
                            editor,
                            "Stopped at the first line of your code that ran",
                        );
                    }
                    LineDecision::Stop => {}
                }
                editor.debug.engine.last_stop = Some((key, at));
                return Outcome::Proceed(LINE_REASON.to_owned());
            }
            HitKind::Mine(mine) => {
                let main = editor.debug.engine.record.main_thread;
                let place = my_breakpoint(editor, session, mine[0])
                    .map(|(path, breakpoint)| (path.to_owned(), breakpoint.line));
                let pauses = mine.iter().any(|id| {
                    my_breakpoint(editor, session, *id).is_some_and(|(_, breakpoint)| {
                        engine::breakpoint_pauses(breakpoint, key, main)
                    })
                });
                // a stop at yours ends a full-speed run (its gap is marked before this hit), and
                // takes the camera: the switch is marked at this hit
                if pauses {
                    end_full_speed(editor, session);
                }
                let watched = if pauses { Some(key) } else { spectated };
                let at = editor.debug.engine.record.hit(
                    key,
                    place.as_ref().map(|(path, line)| (path.as_path(), *line)),
                    Why::Breakpoint,
                    watched,
                );
                if !pauses {
                    pass(editor, key);
                    return Outcome::Done(false);
                }
                editor.debug.engine.manual = None;
                editor.debug.engine.last_stop = Some((key, at));
                return Outcome::Proceed(reason);
            }
            HitKind::Unknown => {}
        }
    }
    // an exception, a pause, a step, the entry: recorded, placed once its frames load (a
    // breakpoint neither yours nor hidden is run to cursor's temporary one)
    end_full_speed(editor, session);
    editor.debug.engine.manual = None;
    let why = match Why::from_reason(&reason) {
        Why::Breakpoint => Why::Other,
        why => why,
    };
    let at = editor.debug.engine.record.hit(key, None, why, spectated);
    editor.debug.engine.last_stop = Some((key, at));
    editor.debug.engine.unplaced = Some((key, at));
    Outcome::Proceed(reason)
}

/// The frames of a stop loaded: places a stop that wasn't a line on the lineline, and notes the
/// files of followed frames no hidden breakpoints cover (the stepping fallback covers them; `lib`
/// and `std` install them in the background).
pub fn on_frames(editor: &mut Editor, key: ThreadKey, frames: &[StackFrame]) {
    let place = |frame: &StackFrame| {
        Some((
            frame.source.as_ref()?.path.clone()?,
            frame.line.saturating_sub(1),
        ))
    };
    if let Some((unplaced_key, at)) = editor.debug.engine.unplaced.take() {
        if unplaced_key == key {
            if let Some((path, line)) = frames.first().and_then(place) {
                editor.debug.engine.record.relocate(at, &path, line);
            }
        }
    }
    if !editor.debug.engine.is_ready(key.session) {
        return;
    }
    let follow = editor.debug.spectator.follow;
    if follow == Follow::Own {
        return;
    }
    let rules = playback::origin_rules(editor, key.session);
    let Some(state) = editor.debug.engine.sessions.get_mut(&key.session) else {
        return;
    };
    let mut new = BTreeSet::new();
    for frame in frames {
        let Some((path, _)) = place(frame) else {
            continue;
        };
        if follow.allows(rules.classify(frame))
            && !state.covers(&path)
            && state.uncovered.insert(path.clone())
            && path.is_file()
        {
            new.insert(path);
        }
    }
    if !new.is_empty() && editor.debug.engine.task.is_none() {
        install_more(editor, key.session, new);
    }
}

/// Installs a few more files (frames seen in `lib` and `std` mode), in the background.
fn install_more(editor: &mut Editor, session: DebugAdapterId, files: BTreeSet<PathBuf>) {
    let token = editor
        .debug
        .engine
        .start_task(TaskKind::Reinstall, session, files.len());
    animate(editor);
    let jobs = files
        .into_iter()
        .filter_map(|path| {
            let lines = count_lines(&path)?;
            Some(FileJob {
                mine: mine(editor, &path),
                action: Action::Discover { lines, known: None },
                path,
            })
        })
        .collect();
    run_files(editor, session, token, jobs, move |editor| {
        if let Some(state) = editor.debug.engine.sessions.get_mut(&session) {
            let covered: Vec<PathBuf> = state.files.keys().cloned().collect();
            for path in covered {
                state.uncovered.remove(&path);
            }
        }
        finish(editor, session, token, TaskKind::Reinstall)
    });
}

/// How playback advances the spectated thread from `top`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Advance {
    /// `continue` to its next line.
    Continue,
    /// A step: no hidden breakpoints (or none in the followed file it is in: the fallback).
    Step,
    /// Wait: the hidden breakpoints are being put back.
    Wait,
}

pub fn advance_kind(editor: &Editor, key: ThreadKey, top: Option<&StackFrame>) -> Advance {
    let engine = &editor.debug.engine;
    if engine.kind != engine::EngineKind::Breakpoints {
        return Advance::Step;
    }
    let Some(state) = engine.sessions.get(&key.session) else {
        return Advance::Step;
    };
    match state.state {
        SessionState::Off => return Advance::Step,
        SessionState::Installing | SessionState::Lifted => return Advance::Wait,
        SessionState::Ready => {}
    }
    let uncovered = top.is_some_and(|frame| {
        let Some(path) = frame
            .source
            .as_ref()
            .and_then(|source| source.path.as_ref())
        else {
            return false;
        };
        let rules = playback::origin_rules(editor, key.session);
        editor.debug.spectator.follow.allows(rules.classify(frame))
            && !state.covers(path)
            && path.is_file()
    });
    if uncovered {
        Advance::Step
    } else {
        Advance::Continue
    }
}

/// A manual step (debug mode's `.`, `i`, `o`) of `key` with the hidden breakpoints in place: the
/// thread continues and its next hits end the step where a step would have. Returns false when
/// the engine doesn't take it (the caller sends the step).
pub fn manual_step(editor: &mut Editor, key: ThreadKey, kind: StepKind) -> bool {
    if !editor.debug.engine.is_ready(key.session) {
        return false;
    }
    let depth = editor
        .debug
        .adapters
        .get_client(key.session)
        .and_then(|client| client.stack_frames.get(&key.thread))
        .map_or(0, Vec::len);
    if depth == 0 {
        return false;
    }
    editor.debug.engine.manual = Some(ManualStep { key, kind, depth });
    editor.debug.spectator.spectated = Some(key);
    sync_watch(editor);
    super::super::threads::continue_thread(editor, key);
    true
}

/// A line of the stepping thread during a manual step: whether the step ends here (else it
/// continues, quietly).
pub fn manual_step_ends(editor: &mut Editor, key: ThreadKey, frames: &[StackFrame]) -> bool {
    let Some(step) = editor.debug.engine.manual.filter(|step| step.key == key) else {
        return true;
    };
    if step.ends_at(frames.len()) {
        editor.debug.engine.manual = None;
        return true;
    }
    continue_hit(editor, key);
    false
}
