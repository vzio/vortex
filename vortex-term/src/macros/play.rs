//! Playing a macro (this fork): one step at a time at `macro-speed`, each step drawn.
//!
//! `q` (and a saved macro from `space a`) starts a [`Playback`]: its steps wait in a queue, and
//! the application's event loop plays the next one when its time comes ([`deadline`], then
//! [`tick`]) and draws the editor after it. At `macro-speed = 0` the steps play all at once,
//! as before. The first step plays at once, then one every `1 / macro-speed` seconds, on a clock
//! that starts with the macro, so a slow frame doesn't slow the macro down.
//!
//! While a macro plays:
//! - `Esc` stops it where it is ([`stop`]): what it did so far stays;
//! - every other key, click and paste is dropped ([`takes`]), so none mixes into the macro;
//! - a macro it plays (`q` inside it) plays inside it, its steps first.
//!
//! The whole macro, a count's repeats included, is one undo step, whether it finished or was
//! stopped: [`finish`] folds what each document committed since it began into one revision.
//!
//! Nothing here runs while no macro plays: the event loop asks for [`deadline`] only, and
//! [`takes`] returns at once.

use std::time::Instant;

use vortex_view::{
    document::Mode,
    input::{Event, KeyEvent},
    key_macro::{Playback, Queued, Step},
    keyboard::KeyCode,
    Editor,
};

use crate::events::PlaybackEnded;
use crate::{
    compositor::{self, Compositor},
    ui::{modebar, EditorView},
};

/// The speed of `:macro-watch` while `macro-speed` is `0`.
pub const WATCH_SPEED: u32 = 20;

/// The register a saved macro plays from: none, it can't play itself.
pub const SAVED: char = '\0';

/// The speed `:macro-watch` plays at: `macro-speed`, or [`WATCH_SPEED`] while it is `0`.
pub fn watch_speed(editor: &Editor) -> u32 {
    match editor.config().macro_speed {
        0 => WATCH_SPEED,
        speed => speed,
    }
}

/// Plays the macro of `register` `count` times, at `speed` steps per second (`macro-speed`
/// when `None`). Returns whether a new playback began: its first step is due at once (the
/// event loop plays it, or the caller with [`tick`]).
pub fn replay_register(
    editor: &mut Editor,
    register: char,
    count: usize,
    speed: Option<u32>,
) -> bool {
    if editor.macros.replaying.contains(&register) {
        editor.set_error(format!(
            "Cannot replay from register [{}] because already replaying from same register",
            register
        ));
        return false;
    }
    let text = editor
        .registers
        .read(register, editor)
        .filter(|values| values.len() == 1)
        .and_then(|mut values| values.next())
        .map(|text| text.into_owned());
    let Some(text) = text else {
        editor.set_error(format!("Register [{}] empty", register));
        return false;
    };
    let steps = match vortex_view::key_macro::parse(&text) {
        Ok(steps) => steps,
        Err(err) => {
            editor.set_error(format!("Invalid macro: {}", err));
            return false;
        }
    };
    let name = format!("[{register}]");
    begin(editor, register, name, &steps, count, speed)
}

/// Starts playing `steps` `times` times from `register`, shown as `name`; inside a playing
/// macro, they go first in its queue. Returns whether a new playback began (its first step is
/// then due at once: [`tick`] plays it).
pub fn begin(
    editor: &mut Editor,
    register: char,
    name: String,
    steps: &[Step],
    times: usize,
    speed: Option<u32>,
) -> bool {
    editor.macros.replaying.push(register);
    if let Some(playback) = &mut editor.macros.playback {
        playback.push_front(register, steps, times);
        return false;
    }
    // inside a key's macro of the keymap (`"@..."`), which plays its keys at once, at once too:
    // its next keys come right after
    let speed = if editor.macros.replaying.len() > 1 {
        0
    } else {
        speed.unwrap_or(editor.config().macro_speed)
    };
    editor.macros.started += 1;
    let mut playback = Playback {
        queue: Default::default(),
        interval: Playback::interval(speed),
        started: Instant::now(),
        played: 0,
        total: 0,
        name,
        token: editor.macros.started,
        undo: editor.undo_bases(),
    };
    playback.push_front(register, steps, times);
    editor.macros.playback = Some(playback);
    true
}

/// When the playing macro's next step is due; `None` while no macro plays.
pub fn deadline(editor: &Editor) -> Option<Instant> {
    editor.macros.playback.as_ref().map(Playback::next_at)
}

/// Plays what is due: the next step (all of them at `macro-speed = 0`), and finishes the macro
/// after its last.
pub fn tick(compositor: &mut Compositor, cx: &mut compositor::Context) {
    loop {
        let Some(playback) = cx.editor.macros.playback.as_mut() else {
            return;
        };
        let instant = playback.interval.is_none();
        match playback.queue.pop_front() {
            None => {
                finish(cx.editor);
                return;
            }
            Some(Queued::End(register)) => end_register(cx.editor, register),
            Some(Queued::Step(step)) => {
                playback.played += 1;
                match step {
                    Step::Key(key) => {
                        compositor.handle_event(&Event::Key(key), cx);
                    }
                    Step::Literal(literal) => super::literal::play(cx.editor, &literal),
                }
                // the macros whose last step that was are over
                while let Some(playback) = cx.editor.macros.playback.as_mut() {
                    match playback.queue.front() {
                        Some(Queued::End(register)) => {
                            let register = *register;
                            playback.queue.pop_front();
                            end_register(cx.editor, register);
                        }
                        _ => break,
                    }
                }
                let over = cx
                    .editor
                    .macros
                    .playback
                    .as_ref()
                    .is_none_or(|playback| playback.queue.is_empty());
                if over {
                    finish(cx.editor);
                    return;
                }
                if !instant {
                    #[cfg(feature = "integration")]
                    frames::record(cx.editor);
                    return;
                }
            }
        }
    }
}

/// A macro played from `register` is over: it may play again.
fn end_register(editor: &mut Editor, register: char) {
    if let Some(index) = editor.macros.replaying.iter().rposition(|r| *r == register) {
        editor.macros.replaying.remove(index);
    }
}

/// The macro is over: it becomes one undo step.
fn finish(editor: &mut Editor) {
    let Some(playback) = editor.macros.playback.take() else {
        return;
    };
    #[cfg(feature = "integration")]
    if playback.interval.is_some() {
        frames::record(editor);
    }
    // nothing else plays once it is over (a key's macro of the keymap that played it included)
    editor.macros.replaying.clear();
    editor.squash_undo(&playback.undo);
    vortex_event::dispatch(PlaybackEnded { editor });
}

/// `Esc` while a macro plays: it stops where it is, and what it left half done is left as
/// `Esc` leaves it (insert mode ends, a prompt or a menu closes). What it did is one undo step.
pub fn stop(compositor: &mut Compositor, cx: &mut compositor::Context) {
    let Some(playback) = cx.editor.macros.playback.as_mut() else {
        return;
    };
    playback.queue.clear();
    // an `Esc` only where it leaves something half done: in normal mode with nothing open or
    // pending it would leave watch mode, or go back on a screen
    let pending = compositor
        .find::<EditorView>()
        .is_some_and(|view| !view.keymaps.pending().is_empty() || view.awaits_char());
    let half_done = cx.editor.mode != Mode::Normal
        || compositor.layer_count() > 1
        || pending
        || cx.editor.count.is_some()
        || cx.editor.selected_register.is_some();
    if half_done {
        // still marked as playing, so that a recording doesn't keep the `Esc`
        let esc = KeyEvent {
            code: KeyCode::Esc,
            modifiers: vortex_view::keyboard::KeyModifiers::NONE,
        };
        compositor.handle_event(&Event::Key(esc), cx);
    }
    finish(cx.editor);
}

/// Whether the playing macro takes `event` from the user: `Esc` stops it ([`stop`]), and other
/// keys, clicks and pastes are dropped. Returns `None` while no macro plays.
pub fn takes(event: &Event, editor: &Editor) -> Option<Taken> {
    editor.macros.playback.as_ref()?;
    match event {
        Event::Key(key) if key.code == KeyCode::Esc && key.modifiers.is_empty() => {
            Some(Taken::Stop)
        }
        Event::Key(_) | Event::Mouse(_) | Event::Paste(_) => Some(Taken::Dropped),
        _ => None,
    }
}

/// The rows of the mode bar while a macro plays one step at a time.
pub const BAR_ROWS: u16 = 1;

/// Whether the mode bar shows the playing macro: while one plays one step at a time (one that
/// plays at once is over before anything is drawn).
pub fn shows_bar(editor: &Editor) -> bool {
    editor
        .macros
        .playback
        .as_ref()
        .is_some_and(|playback| playback.interval.is_some())
}

/// The mode bar of a playing macro: what plays, how far it is, and `Esc` to stop it.
pub fn bar(editor: &Editor) -> Option<modebar::Bar> {
    let playback = editor.macros.playback.as_ref()?;
    let name = format!("MACRO {}", playback.name);
    let stop = modebar::Segment {
        part: modebar::Part::Keys,
        content: modebar::Content::Badge(modebar::Badge {
            command: crate::commands::MappableCommand::no_op,
            label: "stop".into(),
            key: Some("Esc".to_owned()),
        }),
        scopes: Vec::new(),
    };
    Some(modebar::Bar {
        rows: vec![modebar::Row {
            left: vec![modebar::Segment::state(format!("▶ {name}"))],
            middle: vec![modebar::Segment::info(format!(
                "step {} of {}",
                playback.played, playback.total
            ))],
            right: vec![stop],
            line: None,
        }],
    })
}

/// What [`takes`] does with an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    Stop,
    Dropped,
}

/// The texts drawn while a macro played, for the tests: one per step, and the last once it
/// finished.
#[cfg(feature = "integration")]
pub mod frames {
    use std::cell::RefCell;

    use vortex_view::Editor;

    // Process-wide: a seam for the tests, in no other build.
    thread_local! {
        static FRAMES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    pub(super) fn record(editor: &Editor) {
        let text = vortex_view::doc!(editor).text().to_string();
        FRAMES.with(|frames| frames.borrow_mut().push(text));
    }

    /// The frames since the last call.
    pub fn take() -> Vec<String> {
        FRAMES.with(|frames| std::mem::take(&mut *frames.borrow_mut()))
    }
}
