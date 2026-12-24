//! `:git-log NAME`, the log of a branch, a tag or a commit: finding what the name stands for and
//! completing it, both off the main thread.

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use vortex_core::fuzzy::fuzzy_match;
use vortex_vcs::{LogRev, Ref};
use vortex_view::Editor;

use super::{log_picker, trust_full};
use crate::compositor::{self, Compositor};
use crate::job;
use crate::ui::{overlay::overlaid, prompt::Completion, Prompt};

/// Opens the log of `name`, once it is known what it stands for.
pub(crate) fn open(cx: &mut compositor::Context, name: String) {
    let cwd = vortex_stdx::env::current_working_dir();
    if !cwd.exists() {
        cx.editor
            .set_error("Current working directory does not exist");
        return;
    }
    let trust_full = trust_full(cx.editor, &cwd);
    let providers = cx.editor.diff_providers.clone();
    tokio::task::spawn_blocking(move || {
        let id = providers
            .repo_state(&cwd, trust_full)
            .map_err(|_| "Not in a git repository".to_string())
            .and_then(|_| {
                providers
                    .resolve_rev(&cwd, trust_full, &name)
                    .map_err(|err| err.to_string())
            });
        job::dispatch_blocking(move |editor, compositor| match id {
            Ok(id) => {
                let rev = LogRev { name, id };
                let log = log_picker(editor, cwd, trust_full, Some(rev));
                compositor.push(Box::new(overlaid(log)));
            }
            Err(err) => editor.set_error(err),
        });
    });
}

/// How long the branches and tags read for a completion are taken to be the same.
const FRESH_FOR: Duration = Duration::from_secs(10);

/// The branches and tags, as last read for the completion: an editor's, in its `extensions`.
#[derive(Default)]
struct Cache(RefCell<State>);

#[derive(Default)]
struct State {
    /// The directory the names were read in.
    cwd: PathBuf,
    refs: Vec<Ref>,
    read_at: Option<Instant>,
    reading: bool,
    /// Whether the prompt is being given what was just read, which mustn't be read again.
    delivering: bool,
}

/// The completions of `:git-log`: local branches, then remote ones, then tags. They are read in
/// the background when the argument is begun (or what was read is old), and the prompt takes them
/// as they arrive.
pub(crate) fn complete(editor: &Editor, input: &str) -> Vec<Completion> {
    let cache = editor.extensions.shared::<Cache>();
    let mut state = cache.0.borrow_mut();
    let cwd = vortex_stdx::env::current_working_dir();
    if state.cwd != cwd {
        *state = State {
            cwd: cwd.clone(),
            ..State::default()
        };
    }
    let old = state.read_at.is_none_or(|at| at.elapsed() > FRESH_FOR);
    if !state.reading && !state.delivering && (input.is_empty() || old) {
        state.reading = true;
        read(editor, cwd);
    }
    let names = state.refs.iter().map(|r| r.name.as_str());
    fuzzy_match(input, names, true)
        .into_iter()
        .map(|(name, _)| ((0..), name.to_string().into()))
        .collect()
}

/// Reads the branches and tags of the repository of `cwd`, and completes the open prompt anew
/// when they aren't what it was completed with.
fn read(editor: &Editor, cwd: PathBuf) {
    let trust_full = trust_full(editor, &cwd);
    let providers = editor.diff_providers.clone();
    tokio::task::spawn_blocking(move || {
        let refs = providers.refs(&cwd, trust_full).unwrap_or_else(|err| {
            log::debug!("branches and tags: {err}");
            Vec::new()
        });
        job::dispatch_blocking(move |editor: &mut Editor, compositor: &mut Compositor| {
            deliver(editor, compositor, cwd, refs)
        });
    });
}

fn deliver(editor: &mut Editor, compositor: &mut Compositor, cwd: PathBuf, refs: Vec<Ref>) {
    let cache = editor.extensions.shared::<Cache>();
    {
        let mut state = cache.0.borrow_mut();
        // read where the editor no longer is
        if state.cwd != cwd {
            return;
        }
        state.reading = false;
        state.read_at = Some(Instant::now());
        if state.refs == refs {
            return;
        }
        state.refs = refs;
        state.delivering = true;
    }
    if let Some(prompt) = compositor.find::<Prompt>() {
        prompt.recalculate_completion(editor);
    }
    cache.0.borrow_mut().delivering = false;
}
