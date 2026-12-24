//! `/`, `n` and `N` in the hex view. What the view has read already answers at once; past it the
//! file is read on another thread, and the statusline of the view counts how much was. The matches
//! on screen are highlighted by the drawing, whatever the search does.
//!
//! A search ends where it finds: the cursor goes to the match, also if it moved meanwhile. `Esc`
//! stops it, and so do another search, closing the view and reading the file again.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use vortex_view::{
    hex::{
        self,
        search::{Found, Near, Progress, Query, Searching},
        HexView,
    },
    screen::ScreenId,
    Editor,
};

use super::{state, Context, Target};
use crate::{
    compositor, job,
    ui::{self, hex_view, PromptEvent},
};

/// How often the count of what was read is drawn again.
const COUNT_EVERY: Duration = Duration::from_millis(100);

pub(super) fn prompt(cx: &mut Context) {
    let prompt = ui::Prompt::new(
        "search bytes:".into(),
        Some('/'),
        ui::completers::none,
        move |cx: &mut compositor::Context, input: &str, event: PromptEvent| {
            if event != PromptEvent::Validate || input.is_empty() {
                return;
            }
            match hex::parse_pattern(input) {
                Ok(pattern) => {
                    if let Some(state) = state(cx.editor) {
                        state.buffer.search = Some(pattern);
                        state.searching = None;
                    }
                    go(cx.editor, true, 1);
                }
                Err(message) => cx.editor.set_error(message),
            }
        },
    );
    cx.push_layer(Box::new(prompt));
}

/// Goes to the `count`th match of the last search, after the cursor (`forward`) or before it.
/// Asked again while it is still searching the same way, it goes that many matches further.
pub(super) fn go(editor: &mut Editor, forward: bool, count: usize) {
    let Some(state) = state(editor) else {
        return;
    };
    let Some(pattern) = state.buffer.search.clone() else {
        editor.set_status("no search yet");
        return;
    };
    if let Some(searching) = &mut state.searching {
        if searching.pattern == pattern && searching.forward == forward {
            searching.more += count;
            return;
        }
    }
    let Some(screen) = editor.tree.focused_screen() else {
        return;
    };
    let Some(target) = Target::of(editor) else {
        return;
    };
    let offset = target.cursor().offset;
    start(editor, screen, offset, pattern, forward, count);
}

/// Looks for the match from the cursor's `offset`: near it at once, else in the background.
fn start(
    editor: &mut Editor,
    screen: ScreenId,
    offset: u64,
    pattern: Vec<u8>,
    forward: bool,
    count: usize,
) {
    let Some(state) = editor.screens.state_mut::<HexView>(screen) else {
        return;
    };
    state.searching = None;
    let query = Query {
        pattern,
        from: if forward { offset + 1 } else { offset },
        forward,
        nth: count,
    };
    let near = match state.buffer.find_near(&query) {
        Near::Found(found) => Some(found),
        Near::Nowhere => None,
        Near::Further => return start_background(state, screen, query),
    };
    arrive(editor, screen, &query.pattern, near);
}

fn start_background(state: &mut HexView, screen: ScreenId, query: Query) {
    let Some(haystack) = state.buffer.haystack() else {
        return;
    };
    let progress = Arc::<Progress>::default();
    state.searching = Some(Searching {
        pattern: query.pattern.clone(),
        forward: query.forward,
        more: 0,
        progress: progress.clone(),
    });
    tokio::task::spawn_blocking(move || {
        let mut counted = Instant::now();
        let found = haystack.find(&query, &progress, || {
            if counted.elapsed() >= COUNT_EVERY {
                counted = Instant::now();
                vortex_event::request_redraw();
            }
        });
        if !progress.is_stopped() {
            job::dispatch_blocking(move |editor, _| finished(editor, screen, progress, found));
        }
    });
}

/// The search that counts in `progress` read the file: goes to what it found, and on when more
/// was asked for meanwhile.
fn finished(editor: &mut Editor, screen: ScreenId, progress: Arc<Progress>, found: Option<Found>) {
    let Some(state) = editor.screens.state_mut::<HexView>(screen) else {
        return;
    };
    // (stopped, or another one began, while this was on its way)
    let its = |searching: &mut Searching| Arc::ptr_eq(&searching.progress, &progress);
    let Some(searching) = state.searching.take_if(its) else {
        return;
    };
    let (pattern, forward, more) = (searching.pattern.clone(), searching.forward, searching.more);
    let Some(at) = found.map(|found| found.at) else {
        return arrive(editor, screen, &pattern, None);
    };
    if !state.buffer.is_at(&pattern, at) {
        // overwritten since: the next one
        return start(editor, screen, at, pattern, forward, more + 1);
    }
    arrive(editor, screen, &pattern, found);
    if more > 0 {
        start(editor, screen, at, pattern, forward, more);
    }
}

/// The cursor goes to the match, or an error says that there is none.
fn arrive(editor: &mut Editor, screen: ScreenId, pattern: &[u8], found: Option<Found>) {
    let view = editor.view_of(screen);
    let Some(mut target) = view.and_then(|view| Target::at(editor, view)) else {
        return;
    };
    match found {
        Some(found) => {
            target.move_to(found.at);
            if found.wrapped {
                editor.set_status("Wrapped around document");
            }
        }
        None => {
            // memory is too big to search through: only the bytes read so far are searched
            let read = target.hex.memory().map(|memory| memory.cached_bytes());
            match read {
                Some(read) => editor.set_error(format!(
                    "not found in the {} of memory read so far: {}",
                    hex_view::size(read),
                    hex::hex_text(pattern)
                )),
                None => editor.set_error(format!("not found: {}", hex::hex_text(pattern))),
            }
        }
    }
}
