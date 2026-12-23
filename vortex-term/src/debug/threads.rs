//! Spectating threads and scheduling them by hand: which thread playback follows, cycling it,
//! freezing and thawing threads, running one thread alone, and continuing or pausing a single
//! thread, so a suspected race can be forced (step A to the check, run B through, continue A).
//!
//! Only what the adapter allows is offered: running one thread alone needs DAP `singleThread`
//! (`supportsSingleThreadExecutionRequests`), except between sessions (js-debug runs each worker
//! in its own session), which never run each other's threads. An adapter without it can still
//! freeze a thread when the debugger's console can suspend one (lldb): the commands are in the
//! adapter's configuration (`thread-commands`).

use vortex_core::syntax::config::ThreadCommands;
use vortex_dap::{registry::DebugAdapterId, StepKind, ThreadId};
use vortex_view::{
    debug::{spectator::ThreadKey, stops::Moment, Section},
    Editor,
};

use super::{load, playback, rewind};
use crate::job;

/// A `continue` or a step of `key` goes out: the moment to give [`mark_resumed`] at its answer.
pub fn sending(editor: &mut Editor, key: ThreadKey) -> Moment {
    let stops = &mut editor.debug.stops;
    stops.interrupted.take_if(|thread| *thread == key);
    stops.sending(key)
}

/// The answer to a request for `key` sent at the moment `sent`: it runs again, and with `every`
/// so does the rest of its session. A thread that stopped since stays stopped: its event can
/// come before the answer, and another thread's breakpoint can come between the two.
pub fn mark_resumed(editor: &mut Editor, key: ThreadKey, sent: Moment, every: bool) {
    let Some(client) = editor.debug.adapters.get_client(key.session) else {
        return;
    };
    let mut threads: Vec<ThreadId> = vec![key.thread];
    if every {
        threads.extend(client.thread_states.keys().copied());
        threads.extend(client.thread_id);
    }
    threads.retain(|thread| {
        let key = ThreadKey {
            session: key.session,
            thread: *thread,
        };
        !editor.debug.stops.stopped_since(key, sent)
    });
    resumed(editor, key.session, &threads);
}

/// `threads` of `session` run again. The session shows as running when the thread shown is one
/// of them, unless another thread's stop is being loaded.
pub fn resumed(editor: &mut Editor, session: DebugAdapterId, threads: &[ThreadId]) {
    if threads.is_empty() {
        return;
    }
    let dropped = editor
        .debug
        .stops
        .resumed(|key| key.session == session && threads.contains(&key.thread));
    let loading = editor
        .debug
        .stops
        .loading()
        .is_some_and(|loading| loading.session == session);
    let Some(client) = editor.debug.adapters.get_client_mut(session) else {
        return;
    };
    for thread in threads {
        client.thread_states.insert(*thread, "running".to_owned());
        client.stack_frames.remove(thread);
    }
    let shown = client
        .thread_id
        .is_none_or(|current| threads.contains(&current));
    if shown {
        client.resume_application();
        let active = editor.debug.adapters.get_active_client().map(|c| c.id());
        if active == Some(session) && !loading {
            editor.debug.resumed();
        }
    }
    if dropped && editor.debug.spectator.is_playing() && editor.debug.spectator.step.is_none() {
        // playback waited for that stop to load
        if playback::spectated(editor).is_some_and(|key| playback::is_stopped(editor, key)) {
            playback::advance(editor);
        }
    }
}

/// Why freezing threads or running one alone isn't offered in `session`, if it isn't: the
/// adapter would run every thread of the session on each step.
pub fn scheduling_unavailable(editor: &Editor, session: DebugAdapterId) -> Option<&'static str> {
    if playback::supports_single_thread(editor, session) {
        return None;
    }
    if editor.debug.threads_of(session).len() <= 1 {
        // a session of one thread: its neighbours are other sessions, which it never runs
        return None;
    }
    Some("This debug adapter runs every thread on each step (no singleThread support)")
}

/// Spectates `key`: playback follows it, and when it is stopped the panel and the editor show
/// it.
pub fn spectate(editor: &mut Editor, key: ThreadKey) {
    rewind::to_live(editor);
    if editor.debug.spectator.spectated != Some(key) && editor.debug.spectator.is_playing() {
        playback::pause(editor);
    }
    editor.debug.spectator.spectated = Some(key);
    let name = editor.debug.thread_name(key);
    if playback::is_stopped(editor, key) {
        // the first frame whose code is here: a thread waiting in libc shows where it waits
        let index = editor
            .debug
            .adapters
            .get_client(key.session)
            .and_then(|client| client.stack_frames.get(&key.thread))
            .and_then(|frames| {
                frames.iter().position(|frame| {
                    frame
                        .source
                        .as_ref()
                        .and_then(|source| source.path.as_ref())
                        .is_some_and(|path| path.exists())
                })
            })
            .unwrap_or(0);
        load::select_frame(editor, key, index);
        crate::debug::mode::say(editor, format!("Spectating thread {} {name}", key.thread));
    } else {
        crate::debug::mode::say(
            editor,
            format!("Spectating thread {} {name} (running)", key.thread),
        );
    }
    super::engine::sync_watch(editor);
}

/// Spectates the next (`by` = 1) or previous (-1) thread, across sessions.
pub fn cycle(editor: &mut Editor, by: isize) {
    let all: Vec<ThreadKey> = editor
        .debug
        .all_threads()
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    if all.is_empty() {
        editor.set_error("No threads");
        return;
    }
    let current = playback::spectated(editor).and_then(|key| all.iter().position(|k| *k == key));
    let index = match current {
        Some(index) => (index as isize + by).rem_euclid(all.len() as isize) as usize,
        None => 0,
    };
    spectate(editor, all[index]);
}

/// The thread under the cursor in the call stack, else the spectated one.
pub fn selected_or_spectated(editor: &Editor) -> Option<ThreadKey> {
    if editor.debug_panel_focused() && editor.debug.section == Section::Stack {
        if let Some(key) = super::panel::current_thread(editor) {
            return Some(key);
        }
    }
    playback::spectated(editor)
}

/// Freezes or thaws `key`. A frozen thread never runs: steps and continues of the others run
/// them alone, and it can't be stepped or continued itself. A running thread is paused as it
/// freezes.
pub fn toggle_freeze(editor: &mut Editor, key: ThreadKey) {
    let commands = thread_commands(editor, key.session).is_some();
    if let Some(reason) = scheduling_unavailable(editor, key.session).filter(|_| !commands) {
        editor.set_error(format!("{reason}: threads can't be frozen"));
        return;
    }
    let frozen = editor.debug.spectator.toggle_frozen(key);
    // the client's fast path continues other threads' hits alone while a thread is frozen
    super::engine::sync_watch(editor);
    let name = editor.debug.thread_name(key);
    let stopped = playback::is_stopped(editor, key);
    if commands {
        // the debugger's console suspends it, while the program is stopped
        if stopped {
            send_freeze(editor, key);
        } else {
            let waiting = &mut editor.debug.spectator.to_freeze;
            if !waiting.contains(&key) {
                waiting.push(key);
            }
            if !editor.debug.spectator.is_playing() {
                pause(editor, key);
            }
        }
    } else if frozen && !stopped {
        pause(editor, key);
    }
    let state = if frozen {
        "is frozen: it won't run until thawed"
    } else {
        "is thawed"
    };
    crate::debug::mode::say(editor, format!("Thread {} {name} {state}", key.thread));
}

/// The console's commands that freeze a thread of `session`, when its adapter can't run one
/// thread alone and they are configured.
fn thread_commands(editor: &Editor, session: DebugAdapterId) -> Option<ThreadCommands> {
    if playback::supports_single_thread(editor, session) {
        return None;
    }
    let client = editor.debug.adapters.get_client(session)?;
    client.config.as_ref()?.thread_commands.clone()
}

/// Suspends `key` in the debugger, or lets it run again, as it is marked. The request goes out
/// before the next `continue`. A debugger that couldn't says so, and the mark goes.
fn send_freeze(editor: &mut Editor, key: ThreadKey) {
    let Some(commands) = thread_commands(editor, key.session) else {
        return;
    };
    let Some(client) = editor.debug.adapters.get_client(key.session) else {
        return;
    };
    let frozen = editor.debug.spectator.is_frozen(key);
    let command = if frozen {
        &commands.freeze
    } else {
        &commands.thaw
    };
    let command = command.replace("{thread}", &key.thread.to_string());
    let request = client.requester().console(command);
    tokio::spawn(async move {
        let answer = request.await;
        job::dispatch(move |editor, _| {
            let problem = match answer {
                Ok(answer) => match &commands.done {
                    Some(done) if !answer.result.contains(done.as_str()) => answer.result,
                    _ => return,
                },
                Err(err) => err.to_string(),
            };
            if editor.debug.adapters.get_client(key.session).is_none() {
                return;
            }
            if editor.debug.spectator.is_frozen(key) == frozen {
                editor.debug.spectator.toggle_frozen(key);
                super::engine::sync_watch(editor);
            }
            let what = if frozen { "freeze" } else { "thaw" };
            let problem = problem.lines().next().unwrap_or_default().trim().to_owned();
            editor.set_error(format!(
                "The debugger couldn't {what} thread {}: {problem}",
                key.thread
            ));
        })
        .await;
    });
}

/// The program stopped: the threads marked while it ran are frozen or thawed.
pub fn freeze_waiting(editor: &mut Editor, session: DebugAdapterId) {
    let waiting = &mut editor.debug.spectator.to_freeze;
    let (now, later) = std::mem::take(waiting)
        .into_iter()
        .partition::<Vec<_>, _>(|key| key.session == session);
    *waiting = later;
    for key in now {
        send_freeze(editor, key);
    }
}

/// Turns "only the spectated thread runs" on or off, for steps, continues and playback.
pub fn toggle_solo(editor: &mut Editor) {
    let session = playback::spectated(editor)
        .map(|key| key.session)
        .or_else(|| editor.debug.adapters.get_active_client().map(|c| c.id()));
    if let Some(reason) = session.and_then(|session| scheduling_unavailable(editor, session)) {
        editor.set_error(format!("{reason}: other threads run during steps"));
        return;
    }
    let spectator = &mut editor.debug.spectator;
    spectator.solo = !spectator.solo;
    crate::debug::mode::say(
        editor,
        if editor.debug.spectator.solo {
            "Only the spectated thread runs during steps and continues"
        } else {
            "Every thread that isn't frozen runs during steps and continues"
        },
    );
}

/// `p`: continues `key` if it is stopped, pauses it if it runs.
pub fn pause_or_continue(editor: &mut Editor, key: ThreadKey) {
    rewind::to_live(editor);
    if playback::is_stopped(editor, key) {
        continue_thread(editor, key);
    } else {
        pause(editor, key);
    }
}

/// Pauses one thread (the adapter may stop the others with it).
pub fn pause(editor: &mut Editor, key: ThreadKey) {
    let Some(client) = editor.debug.adapters.get_client(key.session) else {
        return;
    };
    let request = client.requester().pause(key.thread);
    tokio::spawn(async move {
        if let Err(err) = request.await {
            job::dispatch(move |editor, _| editor.set_error(format!("Failed to pause: {err}")))
                .await;
        }
    });
}

/// Continues `key`: alone when it must (solo, or a neighbour is frozen). The answer says
/// whether the adapter continued the other threads too.
pub fn continue_thread(editor: &mut Editor, key: ThreadKey) {
    if editor.debug.spectator.is_frozen(key) {
        editor.set_error("This thread is frozen: thaw it to continue it");
        return;
    }
    let Some(client) = editor.debug.adapters.get_client(key.session) else {
        return;
    };
    let alone = playback::single_thread(editor, key);
    let request = client.requester().continue_with(key.thread, alone);
    let sent = sending(editor, key);
    tokio::spawn(async move {
        let result = request.await;
        job::dispatch(move |editor, _| match result {
            Ok(all) => {
                mark_resumed(editor, key, sent, all != Some(false));
                resume_others(editor, key);
            }
            Err(err) => editor.set_error(format!("Failed to continue: {err}")),
        })
        .await;
    });
}

/// In a session whose threads stop one by one, a step or continue of `key` sent alone because
/// of a frozen neighbour leaves the threads that aren't frozen stopped: they continue too.
fn resume_others(editor: &mut Editor, key: ThreadKey) {
    let spectator = &editor.debug.spectator;
    if spectator.solo || !spectator.non_stop.contains(&key.session) || spectator.frozen.is_empty() {
        return;
    }
    let Some(client) = editor.debug.adapters.get_client(key.session) else {
        return;
    };
    let requester = client.requester();
    let others: Vec<ThreadId> = editor
        .debug
        .threads_of(key.session)
        .iter()
        .map(|thread| thread.id)
        .filter(|thread| {
            *thread != key.thread
                && !editor.debug.spectator.is_frozen(ThreadKey {
                    session: key.session,
                    thread: *thread,
                })
                && client.thread_states.get(thread).map(String::as_str) != Some("running")
        })
        .collect();
    for thread in others {
        let request = requester.continue_with(thread, true);
        let key = ThreadKey {
            session: key.session,
            thread,
        };
        let sent = sending(editor, key);
        tokio::spawn(async move {
            let result = request.await;
            job::dispatch(move |editor, _| match result {
                Ok(_) => mark_resumed(editor, key, sent, false),
                Err(err) => log::debug!("continue of thread {thread}: {err}"),
            })
            .await;
        });
    }
}

/// A step from the editor (debug mode's `.`, `i`, `o`) of the current thread, honouring freeze and solo.
pub fn step(editor: &mut Editor, kind: StepKind) {
    rewind::to_live(editor);
    if editor.debug.spectator.is_playing() {
        playback::pause(editor);
    }
    let Some(client) = editor.debug.adapters.get_active_client() else {
        editor.set_error("No debug session");
        return;
    };
    let Some(thread) = client.thread_id else {
        editor.set_error("The current thread is not stopped");
        return;
    };
    let key = ThreadKey {
        session: client.id(),
        thread,
    };
    if editor.debug.spectator.is_frozen(key) {
        editor.set_error("This thread is frozen: thaw it to step it");
        return;
    }
    if super::engine::manual_step(editor, key, kind) {
        // the hidden breakpoints stop it at its next line, and the step ends where it would
        return;
    }
    let Some(client) = editor.debug.adapters.get_client(key.session) else {
        return;
    };
    let requester = client.requester();
    let alone = playback::single_thread(editor, key);
    let granularity = playback::granularity(editor, key.session);
    let sent = sending(editor, key);
    let request = requester.step(kind, thread, granularity, alone);
    tokio::spawn(async move {
        let result = request.await;
        job::dispatch(move |editor, _| match result {
            Ok(()) => {
                mark_resumed(editor, key, sent, false);
                resume_others(editor, key);
            }
            Err(err) => editor.set_error(format!("Failed to step: {err}")),
        })
        .await;
    });
}

/// The adapter's `thread` event: a short notice, and the thread list follows.
pub fn event(editor: &mut Editor, session: DebugAdapterId, reason: &str, thread: ThreadId) {
    let key = ThreadKey { session, thread };
    match reason {
        "started" => {
            editor.debug.engine.record.thread_started(key);
            let mut threads = editor.debug.threads_of(session).to_vec();
            if !threads.iter().any(|t| t.id == thread) {
                threads.push(vortex_dap::Thread {
                    id: thread,
                    name: format!("Thread {thread}"),
                });
                editor.debug.set_threads(session, threads);
            }
            log::info!("thread {thread} joined");
        }
        "exited" => {
            editor.debug.engine.record.thread_exited(key);
            editor.debug.stops.exited(key);
            let mut threads = editor.debug.threads_of(session).to_vec();
            threads.retain(|t| t.id != thread);
            editor.debug.set_threads(session, threads);
            if let Some(client) = editor.debug.adapters.get_client_mut(session) {
                client.thread_states.remove(&thread);
                client.stack_frames.remove(&thread);
            }
            let spectator = &mut editor.debug.spectator;
            spectator.frozen.remove(&key);
            if spectator.spectated == Some(key) {
                spectator.spectated = None;
                if spectator.is_playing() {
                    spectator.pause();
                }
                log::info!("thread {thread} left: it was spectated");
            } else {
                log::info!("thread {thread} left");
            }
        }
        _ => {}
    }
}
