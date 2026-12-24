//! Recording every stop for rewind: the call stack of the thread and the variables of all its
//! frames (within the capture caps) and the watches, loaded in the background while the stop is
//! shown. Playback waits for the recording before its next step, because the references a stop
//! gives are only valid until the program moves.
//!
//! Playing line by line, the frames under the top one are mostly the same calls as at the stop
//! before, waiting at the same lines: those carry the variables recorded then instead of being
//! fetched again (`history::reusable`), and only the frames that changed are fetched. The
//! requests go out together, a level of the tree at a time, at most [`IN_FLIGHT`] at once. An
//! adapter whose references stand for one frame at a time is asked frame by frame.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use futures_util::future::{join_all, BoxFuture, FutureExt};
use tokio::sync::{oneshot, Semaphore};
use vortex_dap::{registry::DebugAdapterId, Requester, StackFrame};
use vortex_view::{
    debug::{
        by_hand,
        history::{self, Caps, MemoryWindow, Snapshot},
        mark_changes,
        spectator::ThreadKey,
        VarNode, Watch,
    },
    Editor,
};

use crate::job;

/// Requests a capture has in flight at most: adapters answer them one by one, but sending the
/// next before the last answer arrives saves the round trips (lldb-dap and js-debug cope with
/// far more).
pub const IN_FLIGHT: usize = 16;

/// What one capture counts as it goes, and the requests it may have in flight.
struct Counters {
    requests: AtomicUsize,
    truncated: AtomicBool,
    in_flight: Semaphore,
}

impl Default for Counters {
    fn default() -> Self {
        Self {
            requests: AtomicUsize::new(0),
            truncated: AtomicBool::new(false),
            in_flight: Semaphore::new(IN_FLIGHT),
        }
    }
}

impl Counters {
    /// Sends a request once a slot is free, and counts it.
    async fn send<T>(&self, request: impl std::future::Future<Output = T>) -> T {
        let _slot = self.in_flight.acquire().await;
        self.requests.fetch_add(1, Ordering::Relaxed);
        request.await
    }
}

/// Records the stop of `key` at `frames` in the background. The receiver fires once the
/// snapshot is kept; `None` when recording is off.
pub fn capture(
    editor: &mut Editor,
    session: DebugAdapterId,
    key: ThreadKey,
    reason: &str,
    frames: Vec<StackFrame>,
) -> Option<oneshot::Receiver<()>> {
    let caps = editor.debug.spectator.caps;
    if !caps.records() {
        return None;
    }
    let requester = editor.debug.adapters.get_client(session)?.requester();
    let watches: Vec<String> = editor
        .debug
        .watches
        .iter()
        .map(|watch| watch.expression.clone())
        .collect();
    // frames playback doesn't follow (the runtime, in `own` mode) keep their own variables, not
    // what is inside them: a deep runtime stack would cost hundreds of requests at every stop
    let rules = super::playback::origin_rules(editor, session);
    let follow = editor.debug.spectator.follow;
    let followed: Vec<bool> = frames
        .iter()
        .map(|frame| follow.allows(rules.classify(frame)))
        .collect();
    // the memory views of the session, around what they show
    let windows = super::memory::to_record(editor, session, caps.memory);
    let step = editor.debug.spectator.history.next_step();
    // the hit the engine recorded for this stop, if it is one
    let counter = editor
        .debug
        .engine
        .last_stop
        .filter(|(stopped, _)| *stopped == key)
        .map(|(_, at)| at);
    let seen = counter.and_then(|_| editor.debug.engine.record.counter().checked_sub(1));
    let thread_name = editor.debug.thread_name(key);
    // what the last recorded stop lends: the frames that can't have changed since
    let recipe = (caps, follow);
    let previous = editor.debug.spectator.history.stops.back();
    let adjacent =
        previous.is_some_and(|previous| straight_from(editor, previous, key, counter, reason));
    let lent = history::reusable(previous, key, recipe, adjacent, &frames);
    let carried: Vec<Option<usize>> = lent
        .iter()
        .map(|other| {
            let previous = previous?;
            let other = (*other)?;
            Some(
                previous
                    .carried
                    .get(other)
                    .copied()
                    .flatten()
                    .unwrap_or(previous.step),
            )
        })
        .collect();
    let reused: Vec<Option<Vec<VarNode>>> = lent
        .iter()
        .map(|other| {
            let previous = previous?;
            let mut scopes = previous.scopes.get((*other)?).cloned().flatten()?;
            // what was changed by hand then is what the program goes on with
            by_hand::unmark(&mut scopes);
            Some(scopes)
        })
        .collect();
    let snapshot = Snapshot {
        step,
        counter,
        seen,
        key,
        thread_name,
        reason: reason.to_owned(),
        frames,
        scopes: reused,
        carried,
        recipe,
        watches: watches.into_iter().map(Watch::new).collect(),
        memory: Vec::new(),
        requests: 0,
        bytes: 0,
        truncated: false,
    };
    let (done, receiver) = oneshot::channel();
    editor.debug.spectator.recording += 1;
    tokio::spawn(async move {
        let snapshot = take(requester, snapshot, followed, windows).await;
        job::dispatch(move |editor, _| keep(editor, snapshot)).await;
        let _ = done.send(());
    });
    Some(receiver)
}

/// Records the last stop of `key` again, after something was written by hand: every value is
/// fetched, and what differs from the values recorded is marked as changed by hand. Dropped when
/// the program moved meanwhile.
pub fn again(editor: &mut Editor, key: ThreadKey) {
    let live = editor
        .debug
        .adapters
        .get_client(key.session)
        .and_then(|client| Some((client.requester(), client.stack_frames.get(&key.thread)?)));
    let Some((requester, frames)) = live else {
        return;
    };
    let stops = &editor.debug.spectator.history.stops;
    let Some(stop) = stops
        .iter()
        .rev()
        .find(|stop| stop.key == key)
        .filter(|stop| stop.frames.first() == frames.first())
    else {
        return;
    };
    let rules = super::playback::origin_rules(editor, key.session);
    let (caps, follow) = stop.recipe;
    let followed = stop
        .frames
        .iter()
        .map(|frame| follow.allows(rules.classify(frame)))
        .collect();
    let windows = super::memory::to_record(editor, key.session, caps.memory);
    let old = stop.clone();
    let expressions = old.watches.iter().map(|watch| watch.expression.clone());
    let blank = Snapshot {
        scopes: vec![None; old.frames.len()],
        carried: vec![None; old.frames.len()],
        watches: expressions.map(Watch::new).collect(),
        memory: Vec::new(),
        truncated: false,
        ..old.clone()
    };
    let moves = editor.debug.by_hand.moves;
    editor.debug.spectator.recording += 1;
    tokio::spawn(async move {
        let mut new = take(requester, blank, followed, windows).await;
        job::dispatch(move |editor, _| {
            recorded(editor);
            if editor.debug.by_hand.moves != moves {
                return;
            }
            for (new, old) in new.scopes.iter_mut().zip(&old.scopes) {
                if let (Some(new), Some(old)) = (new, old) {
                    by_hand::mark_by_hand(new, old);
                }
            }
            by_hand::mark_watches(&mut new.watches, &old.watches);
            let history = &mut editor.debug.spectator.history;
            if let Some(stop) = history.stop_mut(new.step) {
                *stop = new;
                history.again += 1;
            }
        })
        .await;
    });
}

/// Loads what `snapshot` doesn't have yet: the scopes of the frames without any, the values of
/// its watches, and the memory of `windows`. `followed`: the frames playback follows.
async fn take(
    requester: Requester,
    mut snapshot: Snapshot,
    followed: Vec<bool>,
    windows: Vec<super::memory::ToRecord>,
) -> Snapshot {
    let counters = Arc::new(Counters::default());
    let caps = snapshot.recipe.0;
    let mut scopes = std::mem::take(&mut snapshot.scopes);
    let frames: Vec<FrameCapture> = snapshot
        .frames
        .iter()
        .enumerate()
        .filter(|(index, _)| scopes[*index].is_none())
        .map(|(index, frame)| FrameCapture {
            index,
            id: frame.id,
            caps: if followed[index] {
                caps
            } else {
                Caps {
                    depth: Some(caps.depth.map_or(1, |depth| depth.min(1))),
                    ..caps
                }
            },
        })
        .collect();
    for (index, nodes) in capture_frames(&requester, frames, &counters).await {
        scopes[index] = nodes;
    }
    for index in 0..snapshot.watches.len() {
        let expression = snapshot.watches[index].expression.clone();
        let node = match snapshot.frames.first() {
            Some(top) => {
                let evaluate = requester.evaluate(expression.clone(), Some(top.id), Some("watch"));
                match counters.send(evaluate).await {
                    Ok(response) => {
                        let mut node = VarNode {
                            name: expression.clone(),
                            value: response.result,
                            ty: response.ty,
                            reference: response.variables_reference,
                            evaluate_name: Some(expression.clone()),
                            memory_reference: response.memory_reference,
                            ..Default::default()
                        };
                        if node.reference > 0 {
                            node.children = Some(
                                children(
                                    requester.clone(),
                                    node.reference,
                                    None,
                                    caps.depth.map(|depth| depth.saturating_sub(1)),
                                    caps,
                                    counters.clone(),
                                )
                                .await,
                            );
                        }
                        Some(node)
                    }
                    Err(err) => Some(VarNode {
                        name: expression.clone(),
                        value: err.to_string(),
                        error: true,
                        ..Default::default()
                    }),
                }
            }
            None => None,
        };
        snapshot.watches[index].node = node;
    }
    let mut memory = Vec::with_capacity(windows.len());
    for window in &windows {
        let (bytes, requests) = super::memory::read_window(&requester, window).await;
        counters.requests.fetch_add(requests, Ordering::Relaxed);
        memory.push(MemoryWindow {
            screen: window.screen,
            start: window.start,
            bytes,
        });
    }
    snapshot.scopes = scopes;
    snapshot.memory = memory;
    snapshot.requests = counters.requests.load(Ordering::Relaxed);
    snapshot.truncated = counters.truncated.load(Ordering::Relaxed);
    snapshot.measure();
    snapshot
}

/// Whether the stop of `key` comes straight from `previous`, the last recorded stop: on the
/// engine, no line of the thread ran unrecorded in between (the lineline says); stepping, the
/// stop is the end of one step from it. While hidden breakpoints are still going in, lines of
/// files without them run unseen, so nothing is lent.
fn straight_from(
    editor: &Editor,
    previous: &Snapshot,
    key: ThreadKey,
    counter: Option<vortex_view::debug::lineline::Counter>,
    reason: &str,
) -> bool {
    let engine = &editor.debug.engine;
    if engine.sessions.get(&key.session).is_some_and(|state| {
        state.partial || state.state == vortex_view::debug::engine::SessionState::Installing
    }) {
        return false;
    }
    match (previous.counter, counter) {
        (Some(from), Some(to)) => engine.record.adjacent(key, from, to),
        (None, None) => reason == "step",
        _ => false,
    }
}

/// Who waits for what is being recorded.
#[derive(Default)]
struct Waiting(Vec<oneshot::Sender<()>>);

/// Fires once nothing is being recorded; `None` when nothing is.
pub fn settled(editor: &mut Editor) -> Option<oneshot::Receiver<()>> {
    if editor.debug.spectator.recording == 0 {
        return None;
    }
    let (sender, receiver) = oneshot::channel();
    let waiting = editor.extensions.get_or_default::<Waiting>();
    waiting.0.push(sender);
    Some(receiver)
}

/// A stop was recorded.
fn recorded(editor: &mut Editor) {
    let recording = &mut editor.debug.spectator.recording;
    *recording = recording.saturating_sub(1);
    if *recording == 0 {
        // (dropped, a sender fires)
        editor.extensions.remove::<Waiting>();
    }
}

/// Keeps a snapshot, its changes marked against the stop before it in the same function.
fn keep(editor: &mut Editor, mut snapshot: Snapshot) {
    recorded(editor);
    let history = &mut editor.debug.spectator.history;
    if let Some(previous) = history.stops.back() {
        let same_function = previous.key == snapshot.key
            && previous.frames.first().map(|f| &f.name) == snapshot.frames.first().map(|f| &f.name);
        if same_function {
            if let (Some(Some(new)), Some(Some(old))) =
                (snapshot.scopes.first_mut(), previous.scopes.first())
            {
                mark_changes(new, old);
            }
        }
    }
    let limit = editor.debug.spectator.caps.history;
    editor.debug.spectator.history.push(snapshot, limit);
}

/// How deep a scope is recorded: the variables of a frame (`locals`, `arguments`, a return
/// value) down to the depth cap; an expensive scope (as the adapter marks it: js-debug's global
/// object) only its own variables, in the top frame; registers only their groups; and a scope
/// that is the same in every frame (globals, statics: no hint, in a frame that hints its locals)
/// only in the top frame.
fn scope_depth(
    scope: &vortex_dap::Scope,
    top: bool,
    hinted_frame: bool,
    caps: Caps,
) -> Option<usize> {
    match scope.presentation_hint.as_deref() {
        Some("registers") => Some(caps.depth.map_or(1, |depth| depth.min(1))),
        _ if scope.expensive && !top => Some(0),
        _ if scope.expensive => Some(caps.depth.map_or(1, |depth| depth.min(1))),
        Some("locals" | "arguments" | "returnValue") => caps.depth,
        _ if hinted_frame && !top => Some(0),
        _ => caps.depth,
    }
}

/// A frame to fetch.
struct FrameCapture {
    index: usize,
    id: usize,
    caps: Caps,
}

/// A scope whose own variables were read, with how deep it is recorded.
type ReadScope = (VarNode, Option<usize>, Option<Page>);

/// The scopes of `frames`, each with its variables as deep as [`scope_depth`] says; `None` for a
/// frame whose scopes can't be read.
///
/// The frames go out together. When two of them answer with the same reference, it stands for the
/// frame asked last (lldb-dap): they are read one by one then.
async fn capture_frames(
    requester: &Requester,
    frames: Vec<FrameCapture>,
    counters: &Arc<Counters>,
) -> Vec<(usize, Option<Vec<VarNode>>)> {
    let ask = |frame: &FrameCapture| counters.send(requester.scopes(frame.id));
    let held = requester.hold_frame().await;
    let answers = join_all(frames.iter().map(ask)).await;
    let mut seen = std::collections::HashSet::new();
    let shared = answers
        .iter()
        .filter_map(|scopes| scopes.as_ref().ok()?.first())
        .any(|scope| scope.variables_reference > 0 && !seen.insert(scope.variables_reference));
    let mut read: Vec<Option<Vec<ReadScope>>> = Vec::with_capacity(frames.len());
    if shared {
        for frame in &frames {
            read.push(match ask(frame).await {
                Ok(scopes) => Some(read_scopes(requester, frame, scopes, counters).await),
                Err(_) => None,
            });
        }
    } else {
        let frames = frames
            .iter()
            .zip(answers)
            .map(|(frame, scopes)| async move {
                Some(read_scopes(requester, frame, scopes.ok()?, counters).await)
            });
        read = join_all(frames).await;
    }
    // what is inside the scopes' variables has references of its own
    drop(held);
    let indices: Vec<usize> = frames.iter().map(|frame| frame.index).collect();
    let nodes = frames.iter().zip(read).map(|(frame, scopes)| async move {
        let nodes = scopes?
            .into_iter()
            .map(|(mut node, depth, page)| async move {
                if let Some(page) = page {
                    let nodes = page.nodes(requester.clone(), depth, frame.caps, counters.clone());
                    node.children = Some(nodes.await);
                }
                node
            });
        Some(join_all(nodes).await)
    });
    indices.into_iter().zip(join_all(nodes).await).collect()
}

/// The scopes of a frame with their own variables.
async fn read_scopes(
    requester: &Requester,
    frame: &FrameCapture,
    scopes: Vec<vortex_dap::Scope>,
    counters: &Counters,
) -> Vec<ReadScope> {
    let hinted_frame = scopes.iter().any(|scope| {
        matches!(
            scope.presentation_hint.as_deref(),
            Some("locals" | "arguments")
        )
    });
    join_all(scopes.into_iter().map(|scope| async move {
        let depth = scope_depth(&scope, frame.index == 0, hinted_frame, frame.caps);
        let node = VarNode {
            name: scope.name,
            reference: scope.variables_reference,
            expensive: scope.expensive,
            ..Default::default()
        };
        let mut page = None;
        if node.reference > 0 && depth == Some(0) {
            counters.truncated.store(true, Ordering::Relaxed);
        } else if node.reference > 0 {
            let total = match (scope.indexed_variables, scope.named_variables) {
                (None, None) => None,
                (indexed, named) => Some(indexed.unwrap_or(0) + named.unwrap_or(0)),
            };
            page = Some(Page::read(requester, node.reference, total, frame.caps, counters).await);
        }
        (node, depth, page)
    }))
    .await
}

/// The children of `reference`, `levels` deep (`None`: unlimited), at most the collection cap
/// of them, with a last row saying how many more there are.
fn children(
    requester: Requester,
    reference: usize,
    total: Option<usize>,
    levels: Option<usize>,
    caps: Caps,
    counters: Arc<Counters>,
) -> BoxFuture<'static, Vec<VarNode>> {
    async move {
        let page = Page::read(&requester, reference, total, caps, &counters).await;
        page.nodes(requester, levels, caps, counters).await
    }
    .boxed()
}

/// The variables of one reference, as many as the collection cap allows.
struct Page {
    result: vortex_dap::Result<Vec<vortex_dap::Variable>>,
    total: Option<usize>,
}

impl Page {
    async fn read(
        requester: &Requester,
        reference: usize,
        total: Option<usize>,
        caps: Caps,
        counters: &Counters,
    ) -> Self {
        let mut result = counters
            .send(requester.variables_page(reference, caps.collection.map(|_| 0), caps.collection))
            .await;
        // an adapter that answers a page with nothing although the variable has children doesn't
        // page: ask for all of them
        if caps.collection.is_some()
            && total.is_some_and(|total| total > 0)
            && result.as_ref().is_ok_and(Vec::is_empty)
        {
            result = counters
                .send(requester.variables_page(reference, None, None))
                .await;
        }
        Self { result, total }
    }

    /// The variables as nodes, with their children `levels` deep.
    async fn nodes(
        self,
        requester: Requester,
        levels: Option<usize>,
        caps: Caps,
        counters: Arc<Counters>,
    ) -> Vec<VarNode> {
        let total = self.total;
        let variables = match self.result {
            Ok(variables) => variables,
            Err(err) => {
                return vec![VarNode {
                    name: "error".into(),
                    value: err.to_string(),
                    error: true,
                    ..Default::default()
                }]
            }
        };
        let returned = variables.len();
        let shown = caps.collection.map_or(returned, |cap| returned.min(cap));
        let below = levels.map(|levels| levels.saturating_sub(1));
        let mut nodes = join_all(variables.into_iter().take(shown).map(|variable| {
            let requester = requester.clone();
            let counters = counters.clone();
            async move {
                let mut node = VarNode {
                    name: variable.name,
                    value: variable.value,
                    ty: variable.ty,
                    reference: variable.variables_reference,
                    evaluate_name: variable.evaluate_name,
                    memory_reference: variable.memory_reference,
                    ..Default::default()
                };
                if node.reference > 0 && below != Some(0) {
                    let total = match (variable.indexed_variables, variable.named_variables) {
                        (None, None) => None,
                        (indexed, named) => Some(indexed.unwrap_or(0) + named.unwrap_or(0)),
                    };
                    node.children = Some(
                        children(requester, node.reference, total, below, caps, counters).await,
                    );
                } else if node.reference > 0 {
                    counters.truncated.store(true, Ordering::Relaxed);
                }
                node
            }
        }))
        .await;
        let all = total.unwrap_or(returned).max(returned);
        if all > shown {
            counters.truncated.store(true, Ordering::Relaxed);
            nodes.push(VarNode {
                name: "…".into(),
                value: format!("{} more of {all} not recorded", all - shown),
                ..Default::default()
            });
        }
        nodes
    }
}
